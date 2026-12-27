//! Où est installé ce Récif, et d'où lui viendrait une version neuve.

use std::path::{Path, PathBuf};

use recif_pose::cles::{CLES, PUBLIE};
use recif_pose::manifeste::EXE;
use recif_pose::source::{Dossier, GitHub};
use recif_pose::{Etats, Lieux, Panne, Source};

use crate::vie::nom::{self, NOM, nom_de_l_instance};

/// Une fausse Release, pour la répétition générale : une version publiée n'en veut pas.
const FAUSSE_RELEASE: &str = "RECIF_MAJ_DOSSIER";

/// Cette installation-ci.
#[derive(Clone)]
pub struct Ici {
    pub lieux: Lieux,
    pub instance: String,
}

impl Ici {
    /// `None` : ce programme n'est pas un Récif installé. L'instance ordinaire ne l'est que dans son dossier ; celle d'un
    /// autre nom l'est où elle se trouve, avec un dossier de mise à jour à elle.
    pub fn trouver() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        if !exe.file_name()?.eq_ignore_ascii_case(EXE) {
            return None;
        }
        let (programme, instance) = (exe.parent()?, nom_de_l_instance());
        let local = local()?;
        if instance == NOM && !est_le_meme(programme, &dossier_de_recif(&local)) {
            return None;
        }
        Some(Self::dans(programme, instance, &local))
    }

    /// Celle que ce dossier contient, pour le veilleur : son programme est à côté de `recif.exe`, ou n'importe où.
    pub fn donnee(programme: &Path) -> Option<Self> {
        Some(Self::dans(programme, nom_de_l_instance(), &local()?))
    }

    fn dans(programme: &Path, instance: String, local: &Path) -> Self {
        let connu = recif_sys::dossiers::appdata;
        let donnees = crate::dossier_des_donnees(std::env::var_os("APPDATA"), connu);
        let etats = donnees.map(|dossier| Etats {
            dossier,
            noms: a_garder(&instance),
        });
        let lieux = Lieux {
            programme: programme.to_owned(),
            maj: local
                .join("Recif")
                .join(nom::dossier_de_la_mise_a_jour(&instance)),
            etats,
            porte: recif_lien::lieu::dossier_de_la_porte().ok(),
            cles: CLES.to_vec(),
            actuelle: actuelle(),
        };
        Self { lieux, instance }
    }

    /// Vrai si ce Récif cherche des versions neuves : le Récif ordinaire, publié (R3000), ou la répétition générale.
    pub fn cherche(&self) -> bool {
        fausse_release().is_some() || (PUBLIE && self.instance == NOM)
    }

    /// `None` s'il ne cherche pas.
    pub fn source(&self) -> Option<Result<Box<dyn Source>, Panne>> {
        if let Some(dossier) = fausse_release() {
            return Some(Ok(Box::new(dossier)));
        }
        if self.instance != NOM {
            return None;
        }
        let source = GitHub::nouveau(self.lieux.actuelle)?;
        Some(source.map(|source| Box::new(source) as Box<dyn Source>))
    }
}

/// Vrai si ce Récif cherche dans une fausse Release : il n'attend pas une minute pour le faire.
pub fn fausse_release() -> Option<Dossier> {
    Dossier::nouveau(PathBuf::from(std::env::var_os(FAUSSE_RELEASE)?))
}

pub fn actuelle() -> recif_pose::Version {
    let texte = env!("CARGO_PKG_VERSION");
    texte.parse().expect("le numéro de Récif s'écrit x.y.z")
}

fn local() -> Option<PathBuf> {
    let variable = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let absolu = |dossier: &PathBuf| dossier.is_absolute();
    (variable.filter(absolu)).or_else(|| recif_sys::dossiers::appdata_local().filter(absolu))
}

/// Où Récif s'installe.
fn dossier_de_recif(local: &Path) -> PathBuf {
    local.join("Programs").join("Recif")
}

fn est_le_meme(un: &Path, autre: &Path) -> bool {
    let plat = |chemin: &Path| {
        let chemin = std::fs::canonicalize(chemin).unwrap_or_else(|_| chemin.to_owned());
        chemin.to_string_lossy().to_lowercase()
    };
    plat(un) == plat(autre)
}

/// Ce que Récif retient de l'utilisateur. Les archives et les lots en route n'y sont pas : ils décrivent le disque tel qu'il
/// est, et en rendre d'anciens ferait réparer ce qui ne l'est plus.
fn a_garder(instance: &str) -> Vec<String> {
    let fichiers = [
        nom::fichier_de_l_etat,
        nom::fichier_des_reglages,
        nom::fichier_des_pages,
        nom::fichier_des_etiquettes,
        nom::fichier_des_jeux,
        nom::fichier_des_recents,
    ];
    fichiers.iter().map(|fichier| fichier(instance)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_dossiers_d_une_instance_sont_a_elle() {
        let local = Path::new(r"C:\Local");
        let ordinaire = Ici::dans(Path::new(r"C:\R"), NOM.into(), local);
        assert_eq!(ordinaire.lieux.maj, Path::new(r"C:\Local\Recif\maj"));
        assert_eq!(ordinaire.lieux.exe(), Path::new(r"C:\R\recif.exe"));
        let autre = Ici::dans(Path::new(r"C:\R"), "essai".into(), local);
        assert_eq!(autre.lieux.maj, Path::new(r"C:\Local\Recif\maj-essai"));
        assert!(
            !autre.cherche() && autre.source().is_none(),
            "une instance nommée ne demande rien à GitHub"
        );
        assert_eq!(a_garder("essai")[0], "etat-essai.json");
        assert_eq!(a_garder(NOM)[1], "reglages.toml");
    }

    #[test]
    fn un_essai_n_est_pas_un_recif_installe() {
        assert!(Ici::trouver().is_none());
    }

    #[test]
    fn le_dossier_se_reconnait_sans_la_casse() {
        assert!(est_le_meme(
            Path::new(r"Z:\Rien\RECIF"),
            Path::new(r"z:\rien\recif")
        ));
        assert!(!est_le_meme(
            Path::new(r"Z:\Rien\Recif"),
            Path::new(r"Z:\Rien")
        ));
    }
}
