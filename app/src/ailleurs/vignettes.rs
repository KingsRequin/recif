//! Les miniatures d'un téléphone : l'image que la photo porte dans son en-tête, sinon la photo entière si elle n'est pas trop
//! grosse. Deux à la fois, chacune sur sa session, une seule pendant que l'aperçu lit ([`super::places`]) ; le téléphone est peu
//! puissant et sur batterie : ce qui ne sert plus s'arrête.

use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use recif_apercu::com::ComDuFil;
use recif_apercu::image::decoder_octets_sous;
use recif_core::apercu::exif::{redresser, vignette_exif};
use recif_core::apercu::{Genre, Jeton, genre_de};
use recif_core::distant::{EntreeDistante, Genre as GenreDistant, LieuDistant, Panne};
use recif_core::image::ImageRgba;
use recif_distant::Lointain;

use super::{Session, Usage, regarder_pour};
use crate::journal;
use crate::ouvriers::{Retour, en_insistant, nouvelle_generation};
use crate::pixels::{ImagePrete, Pixels};

/// L'en-tête d'une photo, où est sa petite image.
pub const EN_TETE: u64 = 128 << 10;
/// Une image plus grosse, qui n'en porte pas, garde son pictogramme.
pub const ENTIERE_MAX: u64 = 8 << 20;
/// Celle d'un en-tête est petite : agrandie jusque-là, elle remplit sa case.
const AGRANDIE: f32 = 2.0;
const A_LA_FOIS: u8 = 2;
/// Au-delà, une image qui se décode d'un bloc garde son pictogramme.
const MEMOIRE: u64 = 128 << 20;

thread_local! {
    /// COM pour ce fil, gardé jusqu'à sa fin ; `None` s'il est refusé : aucune image ne se décode alors.
    static COM: Option<ComDuFil> = ComDuFil::initialiser().ok();
}

/// Une miniature voulue.
#[derive(Clone)]
pub struct Voulue {
    /// Sous laquelle la liste l'attend.
    pub cle: u64,
    pub lieu: LieuDistant,
    pub taille: u64,
    pub modifie: Option<i64>,
    /// Le côté du carré où elle tient, en pixels.
    pub cote_px: u32,
}

/// Ce qui revient à la liste.
#[derive(Debug)]
pub enum Rendue {
    Image(ImagePrete),
    /// L'hôte n'est plus joint : ce que cette génération attendait ne viendra pas.
    Perdues(u64),
}

/// Vrai si `element` peut avoir une miniature.
pub fn en_a_une(element: &EntreeDistante) -> bool {
    let etat = &element.etat;
    let nom = element.nom.affiche();
    etat.genre == GenreDistant::Fichier
        && etat.taille > 0
        && genre_de(nom.as_ref()) == Genre::Image
        && (etat.taille <= ENTIERE_MAX || est_un_jpeg(&nom))
}

fn est_un_jpeg(nom: &str) -> bool {
    let type_ = nom.rsplit_once('.').map(|(_, type_)| type_.to_lowercase());
    type_.is_some_and(|type_| ["jpg", "jpeg", "jpe", "jfif"].contains(&type_.as_str()))
}

/// Les miniatures d'une liste.
pub struct Vignettes {
    courante: Arc<AtomicU64>,
    retour: Retour<Rendue>,
}

impl Vignettes {
    pub fn nouvelles(retour: Retour<Rendue>) -> Self {
        Self {
            courante: Arc::default(),
            retour,
        }
    }

    /// Oublie ce qui est demandé, et arrête ce qui se lit.
    pub fn arreter(&self) {
        self.courante
            .store(nouvelle_generation(), Ordering::Release);
    }

    /// Fait venir celles-ci, la première d'abord, à la place des autres ; elles sont toutes du même hôte. Rend leur génération.
    pub fn demander(&self, voulues: Vec<Voulue>) -> u64 {
        let generation = nouvelle_generation();
        self.courante.store(generation, Ordering::Release);
        let Some(hote) = voulues.first().map(|voulue| voulue.lieu.hote.clone()) else {
            return generation;
        };
        let file = Arc::new(Mutex::new(VecDeque::from(voulues)));
        for rang in 0..A_LA_FOIS {
            let jeton = Jeton::new(Arc::clone(&self.courante), generation);
            let (file, retour) = (Arc::clone(&file), Arc::clone(&self.retour));
            let _ = regarder_pour(&hote, Usage::Vignettes(rang), move |session| {
                servir(session, &file, &jeton, generation, &*retour);
            });
        }
        generation
    }
}

impl Drop for Vignettes {
    fn drop(&mut self) {
        self.arreter();
    }
}

fn servir(
    session: &mut Session,
    file: &Mutex<VecDeque<Voulue>>,
    jeton: &Jeton,
    generation: u64,
    retour: &(dyn Fn(Rendue) + Send + Sync),
) {
    let (debut, mut combien, mut octets) = (Instant::now(), 0, 0);
    let places = Arc::clone(session.places());
    // Le verrou ne dure que le temps d'en prendre une, ou de la rendre.
    let en_file = || file.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        let suivante = en_file().pop_front();
        let Some(voulue) = suivante else {
            break;
        };
        let Some(place) = places.miniature(jeton) else {
            break;
        };
        let une_fois = |lointain: &mut dyn Lointain| {
            vignette(lointain, &voulue, jeton, &|| place.doit_ceder())
        };
        let lue = en_insistant(session, jeton, || true, une_fois);
        let cede = place.a_cede();
        drop(place);
        let pixels = match lue {
            Ok((image, lus)) => {
                octets += lus;
                image.as_ref().map(Pixels::de)
            }
            Err(Panne::Arretee) if cede && !jeton.perime() => {
                en_file().push_front(voulue);
                continue;
            }
            Err(Panne::Arretee) => break,
            Err(panne) if panne.ferme_la_session() || panne.empeche_la_connexion() => {
                retour(Rendue::Perdues(generation));
                break;
            }
            Err(_) => None,
        };
        combien += 1;
        let cle = voulue.cle;
        retour(Rendue::Image(ImagePrete { cle, pixels }));
    }
    if combien > 0 {
        journal::debug(format_args!(
            "miniatures d'un téléphone : {combien}, {octets} octets, en {} ms",
            debut.elapsed().as_millis()
        ));
    }
}

/// La miniature, si l'image en a une ou se décode, et n'a pas changé en route, et les octets gardés pour elle. `ceder`, demandé à
/// chaque bloc, l'arrête.
pub fn vignette(
    lointain: &mut dyn Lointain,
    voulue: &Voulue,
    jeton: &Jeton,
    ceder: &dyn Fn() -> bool,
) -> Result<(Option<ImageRgba>, u64), Panne> {
    let (image, lus) = sans_verifier(lointain, voulue, jeton, ceder)?;
    if image.is_none() {
        return Ok((None, lus));
    }
    let apres = lointain.etat_suivi(&voulue.lieu.chemin, jeton)?;
    let la_meme = (apres.taille, apres.modifie) == (voulue.taille, voulue.modifie);
    Ok((image.filter(|_| la_meme), lus))
}

fn sans_verifier(
    lointain: &mut dyn Lointain,
    voulue: &Voulue,
    jeton: &Jeton,
    ceder: &dyn Fn() -> bool,
) -> Result<(Option<ImageRgba>, u64), Panne> {
    let mut lus = 0;
    let nom = voulue.lieu.chemin.nom().map(|nom| nom.affiche());
    if est_un_jpeg(&nom.unwrap_or_default()) {
        let debut = lire(lointain, voulue, EN_TETE, jeton, ceder)?;
        lus += debut.len() as u64;
        if let Some(trouvee) = vignette_exif(&debut)
            && let Some(image) = decoder(&debut[trouvee.octets], voulue.cote_px, AGRANDIE, jeton)
        {
            return Ok((Some(redresser(image, trouvee.orientation)), lus));
        }
        if voulue.taille <= EN_TETE {
            return Ok((decoder(&debut, voulue.cote_px, 1.0, jeton), lus));
        }
    }
    if voulue.taille > ENTIERE_MAX {
        return Ok((None, lus));
    }
    let entiere = lire(lointain, voulue, ENTIERE_MAX, jeton, ceder)?;
    lus += entiere.len() as u64;
    Ok((decoder(&entiere, voulue.cote_px, 1.0, jeton), lus))
}

fn lire(
    lointain: &mut dyn Lointain,
    voulue: &Voulue,
    au_plus: u64,
    jeton: &Jeton,
    ceder: &dyn Fn() -> bool,
) -> Result<Vec<u8>, Panne> {
    let mut octets = Vec::new();
    lointain.lire(&voulue.lieu.chemin, Some(au_plus), jeton, &mut |bloc| {
        octets.extend_from_slice(bloc);
        match ceder() {
            true => ControlFlow::Break(()),
            false => ControlFlow::Continue(()),
        }
    })?;
    Ok(octets)
}

/// Une image malformée n'a pas de miniature, et n'emporte pas le fil des suivantes.
fn decoder(octets: &[u8], cote_px: u32, agrandie: f32, jeton: &Jeton) -> Option<ImageRgba> {
    COM.with(Option::is_some).then_some(())?;
    let decodee = catch_unwind(AssertUnwindSafe(|| {
        decoder_octets_sous(octets, (cote_px, cote_px), agrandie, MEMOIRE, jeton)
    }));
    Some(decodee.ok()?.ok()?.image)
}

#[cfg(test)]
pub(crate) mod tests;
