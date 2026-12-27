//! Les PDF, par `Windows.Data.Pdf` (R280) : un document s'ouvre une fois, donne ses pages et leurs
//! dimensions, puis rend chaque page aux pixels de l'écran. Il se garde le temps du sujet sans
//! retenir son fichier (`flux.rs`, R417) ; son titre et son auteur, que Windows ne donne pas, sont
//! lus dans `fiche.rs` (R421).
//!
//! Une opération de Windows s'attend sans pouvoir s'interrompre (`join`, sur un fil en MTA), et
//! rien ne lui fait rendre sa mémoire : Récif n'ouvre pas de [`Document`] lui-même, il en charge un
//! processus enfant (`atelier.rs`, `echange.rs`, R423).

pub mod atelier;
mod echange;
#[cfg(feature = "garde-essais")]
pub mod essais;
mod fiche;
mod flux;
mod objets;
mod ouvert;

use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use recif_core::apercu::Jeton;
use recif_core::image::ImageRgba;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Win32::Foundation::ERROR_WRONG_PASSWORD;
use windows::Win32::Graphics::Imaging::CLSID_WICBmpEncoder;

pub use self::atelier::Atelier;
pub use self::echange::servir;
use self::flux::{Source, flux_de};
pub use self::ouvert::PdfOuvert;
use crate::Echec;
use crate::com::ComDuFil;
use crate::image::decoder_octets;

/// Windows garde tout ce qu'il lit d'un document tant qu'il est ouvert : au-delà de ces octets lus,
/// Récif le rouvre, et la mémoire est rendue (R417).
const LUS_AU_PLUS: u64 = 32 << 20;

/// Un PDF ouvert ; il se rend à Windows sur un fil à lui : un long
/// document y met plus de 10 ms.
struct Document {
    /// Absent une fois rendu (`Drop`).
    pdf: Mutex<Option<PdfDocument>>,
    source: Arc<Source>,
    tailles: Vec<(f32, f32)>,
    titre: Option<String>,
    auteur: Option<String>,
}

impl Document {
    /// Ouvre le PDF `chemin`, quel qu'il soit : long, caché, préfixé de `\\?\` ou sur un partage.
    fn ouvrir(chemin: &Path, jeton: &Jeton) -> Result<Self, Echec> {
        let source = Source::nouvelle(chemin)?;
        if source.taille() == 0 {
            return Err(Echec::Vide);
        }
        let _tenue = source.tenir();
        let pdf = charger(&source).map_err(|erreur| match erreur {
            // Un chiffrement que Windows ne connaît pas (AES-256 de PDF 2.0).
            Echec::Illisible if fiche::est_chiffre(&source) => Echec::Protege,
            echec => echec,
        })?;
        let pages = pdf.PageCount().map_err(echec)?;
        let mut tailles = Vec::new();
        for numero in 0..pages {
            if jeton.perime() {
                return Err(Echec::Annule);
            }
            // Une page abîmée laisse les autres : sa place, puis son échec.
            let taille = pdf.GetPage(numero).and_then(|page| page.Size());
            let taille = taille.map(|t| (t.Width, t.Height)).unwrap_or_default();
            tailles.push(taille);
        }
        if tailles.is_empty() {
            return Err(Echec::Illisible);
        }
        let (titre, auteur) = fiche::lire(&source);
        Ok(Self {
            pdf: Mutex::new(Some(pdf)),
            source: Arc::clone(&source),
            tailles,
            titre,
            auteur,
        })
    }

    /// Les dimensions de chaque page, tournée comme on la voit ; (0, 0) pour une page abîmée.
    fn tailles(&self) -> &[(f32, f32)] {
        &self.tailles
    }

    /// La page `numero` (depuis 0), de `taille` pixels exactement, sur du papier blanc.
    fn page(&self, numero: u32, taille: (u32, u32), jeton: &Jeton) -> Result<ImageRgba, Echec> {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        let _tenue = self.source.tenir();
        let octets = self.bitmap(numero, taille, jeton)?;
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        let image = decoder_octets(&octets, taille, 1.0, jeton)?.image;
        if (image.largeur, image.hauteur) != taille {
            return Err(Echec::Illisible);
        }
        Ok(image)
    }

    /// Le document de Windows, rouvert s'il a trop gardé de ce qu'il a lu.
    fn pdf(&self) -> Result<PdfDocument, Echec> {
        let mut pdf = self.pdf.lock().unwrap_or_else(PoisonError::into_inner);
        match &*pdf {
            Some(pdf) if self.source.lus() <= LUS_AU_PLUS => Ok(pdf.clone()),
            _ => {
                self.source.oublier_le_compte();
                Ok(pdf.insert(charger(&self.source)?).clone())
            }
        }
    }

    /// La page en BMP : la compresser en PNG prend plus de temps que la dessiner (R416).
    fn bitmap(&self, numero: u32, taille: (u32, u32), jeton: &Jeton) -> Result<Vec<u8>, Echec> {
        let page = self.pdf()?.GetPage(numero).map_err(echec)?;
        let sortie = InMemoryRandomAccessStream::new().map_err(echec)?;
        let dessin = || {
            let options = PdfPageRenderOptions::new()?;
            options.SetDestinationWidth(taille.0)?;
            options.SetDestinationHeight(taille.1)?;
            // Du papier reste du papier, même quand Windows est en contraste élevé.
            options.SetIsIgnoringHighContrast(true)?;
            options.SetBitmapEncoderId(CLSID_WICBmpEncoder)?;
            page.RenderWithOptionsToStreamAsync(&sortie, &options)?
                .join()
        };
        dessin().map_err(echec)?;
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        let octets = || {
            let taille = sortie.Size()? as u32;
            let lecteur = DataReader::CreateDataReader(&sortie.GetInputStreamAt(0)?)?;
            lecteur.LoadAsync(taille)?.join()?;
            let mut octets = vec![0; taille as usize];
            lecteur.ReadBytes(&mut octets)?;
            Ok(octets)
        };
        octets().map_err(echec)
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        let pdf = self.pdf.get_mut().unwrap_or_else(PoisonError::into_inner);
        let Some(pdf) = pdf.take() else {
            return;
        };
        // Sans fil, la fermeture est rendue, et le document avec elle, ici même.
        let _ = thread::Builder::new()
            .name("recif-pdf-fin".to_owned())
            .spawn(move || {
                let _com = ComDuFil::initialiser();
                drop(pdf);
            });
    }
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Document({} pages)", self.tailles.len())
    }
}

fn charger(source: &Arc<Source>) -> Result<PdfDocument, Echec> {
    flux_de(source)
        .and_then(|flux| PdfDocument::LoadFromStreamAsync(&flux)?.join())
        .map_err(echec)
}

/// L'échec que dit un code de Windows : un mot de passe requis, ou un fichier illisible.
fn echec_de_hresult(code: i32) -> Echec {
    if code == ERROR_WRONG_PASSWORD.to_hresult().0 {
        Echec::Protege
    } else {
        Echec::Illisible
    }
}

fn echec(erreur: windows::core::Error) -> Echec {
    echec_de_hresult(erreur.code().0)
}

#[cfg(test)]
mod tests;
