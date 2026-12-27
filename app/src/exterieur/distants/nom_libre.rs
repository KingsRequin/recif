//! Le nom qu'une arrivée peut prendre, quand le sien l'est déjà (R2215).

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::Path;

use recif_core::annulation::{ALaCorbeille, Faite};
use recif_core::chemin::{CleDeChemin, chemin_exact};
use recif_core::distant::SiPris;
use recif_core::noms::nom_de_copie;
use recif_sys::operations::Demande;

use super::rapporter::{Arrivees, Rapport, Travail};

const VENU_ENTRE_TEMPS: &str = "son nom a été pris pendant la copie.";
const DU_LOT: &str = "un autre élément copié avait déjà pris son nom.";
const NOM_DOUTEUX: &str = "Récif n'est pas sûr que l'ancien porte vraiment ce nom.";
const PAS_JETE: &str = "l'ancien n'a pas pu aller à la corbeille.";

/// Le nom qu'une arrivée peut prendre.
pub(super) struct Libre {
    pub nom: OsString,
    /// L'ancien qui le lui a laissé, à la corbeille.
    pub ancien: Vec<ALaCorbeille>,
    /// « Remplacer » a gardé les deux : pourquoi.
    pub reste: Option<String>,
}

impl Libre {
    fn sous(nom: OsString) -> Self {
        Self {
            nom,
            ancien: Vec::new(),
            reste: None,
        }
    }
}

impl Travail<'_> {
    /// Le nom à donner à l'arrivée `nom` ; `None` si elle s'ignore (R2215).
    pub(super) fn nom_libre(
        &self,
        rapport: &Rapport,
        nom: OsString,
        est_dossier: bool,
        arrivees: &mut Arrivees,
    ) -> Option<Libre> {
        let voulu = rapport.dossier.join(&nom);
        let Ok(deja) = fs::symlink_metadata(chemin_exact(&voulu)) else {
            return Some(Libre::sous(nom));
        };
        let deux_fichiers = deja.is_file() && !est_dossier;
        let reste = match rapport.si_pris {
            SiPris::Ignorer => return None,
            SiPris::GarderLesDeux => None,
            SiPris::Remplacer if arrivees.poses.contains(&CleDeChemin::de(&voulu)) => {
                Some(DU_LOT.to_owned())
            }
            SiPris::Remplacer if !rapport.cites.contains(&CleDeChemin::de(&nom)) => {
                Some(VENU_ENTRE_TEMPS.to_owned())
            }
            // La question l'a déjà dit : un dossier ne se remplace pas.
            SiPris::Remplacer if !deux_fichiers => None,
            SiPris::Remplacer if !porte_ce_nom(&voulu) => Some(NOM_DOUTEUX.to_owned()),
            SiPris::Remplacer => {
                let cibles = vec![voulu.clone()];
                let jete = (self.corbeille)(Demande::Corbeille { cibles });
                if let Some(Faite::Corbeille { elements }) = jete.faite
                    && !elements.is_empty()
                {
                    return Some(Libre {
                        ancien: elements,
                        ..Libre::sous(nom)
                    });
                }
                if !est_pris(&rapport.dossier, &nom) {
                    match jete.effaces.is_empty() {
                        true => arrivees.egares += 1,
                        false => arrivees.effaces.push(voulu),
                    }
                    return Some(Libre::sous(nom));
                }
                let dit = jete.erreurs.into_iter().next().unwrap_or_default();
                Some(format!("{PAS_JETE} {dit}"))
            }
        };
        let copie = nom_de_copie(&nom, est_dossier, |nom| est_pris(&rapport.dossier, nom));
        Some(Libre {
            reste,
            ..Libre::sous(copie)
        })
    }
}

/// Faux si `chemin` ne mène à un fichier que par son nom court (« PHOTOS~1.JPG ») : c'en est un autre.
fn porte_ce_nom(chemin: &Path) -> bool {
    let vrai = fs::canonicalize(chemin_exact(chemin));
    let nom = |chemin: &Path| chemin.file_name().map(CleDeChemin::de);
    vrai.is_ok_and(|vrai| nom(&vrai) == nom(chemin))
}

/// Vrai si quelque chose porte ce nom, ou si rien ne dit le contraire.
pub(super) fn est_pris(dossier: &Path, nom: &OsStr) -> bool {
    match fs::symlink_metadata(chemin_exact(&dossier.join(nom))) {
        Ok(_) => true,
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}
