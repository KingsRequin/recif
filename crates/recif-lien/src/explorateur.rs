//! L'interrupteur « Ouvrir les dossiers de Windows dans Récif » : les dossiers que les autres applis ouvrent vont à la
//! porte. Éteint, le registre est comme avant. Win+E n'y est pour rien : il a son réglage ([`crate::reglages`]) et son
//! écoute.

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

use crate::cles::{Brut, Cle, PORTE, meme_nom};
use crate::pose::{Etat, Pose};
use crate::registre::{RegistreEcrit, sous_cles_vues};

/// Sa sauvegarde, à côté de la porte.
pub const SAUVEGARDE: &str = "explorateur.json";

/// Les verbes d'un dossier, d'un disque et d'un objet du shell.
const VERBES: &str = r"Folder\shell";

/// Les clés de l'interrupteur, qui visent cette `porte`. `DelegateExecute` vide est obligatoire : celui de la machine
/// l'emporterait sur la commande.
pub fn cles(porte: &Path) -> Vec<Cle> {
    ["open", "explore"]
        .map(|verbe| {
            let mut commande = std::ffi::OsString::from("\"");
            commande.push(porte);
            commande.push(r#"" "%1""#);
            Cle {
                chemin: format!(r"{VERBES}\{verbe}\command"),
                valeurs: vec![
                    ("", Brut::texte(commande)),
                    ("DelegateExecute", Brut::texte("")),
                ],
                anciennes: Vec::new(),
            }
        })
        .into()
}

/// Ce que Windows voit de nos clés, et comment il l'apprend.
pub trait Vue {
    /// Les verbes des dossiers, tels que Windows les réunit (ceux de la machine et ceux de l'utilisateur).
    fn verbes(&self) -> io::Result<Vec<String>>;
    /// Des associations ont changé.
    fn prevenir(&self);
}

/// La vraie.
pub struct VueDeWindows;

impl Vue for VueDeWindows {
    fn verbes(&self) -> io::Result<Vec<String>> {
        let verbes = sous_cles_vues(VERBES)?.into_iter();
        Ok(verbes.map(|verbe| format!(r"{VERBES}\{verbe}")).collect())
    }

    fn prevenir(&self) {
        if crate::EN_ESSAI {
            panic!("garde-fou du registre : un essai allait prévenir Windows");
        }
        // SAFETY: aucun pointeur ; cet événement n'en prend pas.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
}

/// Celle d'une racine d'essai, que Windows ne lit pas.
pub struct SansVue;

impl Vue for SansVue {
    fn verbes(&self) -> io::Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn prevenir(&self) {}
}

/// Tout se relit au registre : rien ne se retient de son état.
pub struct Interrupteur<'a> {
    pub registre: &'a dyn RegistreEcrit,
    pub vue: &'a dyn Vue,
    /// Là où vit la porte.
    pub dossier: &'a Path,
}

impl Interrupteur<'_> {
    pub fn etat(&self) -> io::Result<Etat> {
        let etat = self.avec(|pose| pose.etat(self.registre))?;
        // Un disque qui refuse de répondre ne prouve pas qu'elle est partie.
        let partie = etat != Etat::Eteint && matches!(self.porte().try_exists(), Ok(false));
        Ok(if partie { Etat::SansPorte } else { etat })
    }

    fn porte(&self) -> PathBuf {
        self.dossier.join(PORTE)
    }

    /// Vrai si elle est posée : il peut s'allumer.
    pub fn a_la_porte(&self) -> bool {
        self.porte().is_file()
    }

    /// Éteint, si la porte est partie (supprimée, ou en quarantaine). Vrai s'il l'a fait.
    pub fn eteindre_sans_porte(&self) -> io::Result<bool> {
        let partie = self.etat()? == Etat::SansPorte;
        if partie {
            self.eteindre()?;
        }
        Ok(partie)
    }

    /// En erreur, le registre est comme avant.
    pub fn allumer(&self) -> io::Result<()> {
        if !self.a_la_porte() {
            let absente = "le programme du lien n'est pas installé";
            return Err(io::Error::new(io::ErrorKind::NotFound, absente));
        }
        let avant = self.vue.verbes()?;
        self.avec(|pose| pose.prendre(self.registre))?;
        // La documentation dit qu'une clé « shell » de l'utilisateur peut cacher celle de la machine : des entrées du
        // clic droit s'en iraient.
        let cachee = self.vue.verbes().and_then(|apres| {
            let reste = |verbe: &&String| !apres.iter().any(|autre| meme_nom(autre, verbe));
            match avant.iter().find(reste) {
                Some(verbe) => Err(io::Error::other(format!("Windows ne voit plus {verbe}"))),
                None => Ok(()),
            }
        });
        let issue = match cachee {
            Ok(()) => Ok(()),
            Err(echec) => match self.avec(|pose| pose.rendre(self.registre)) {
                Ok(()) => Err(echec),
                Err(suite) => Err(io::Error::other(format!(
                    "{echec} ; puis, en remettant tout comme avant : {suite}"
                ))),
            },
        };
        self.vue.prevenir();
        issue
    }

    /// Rend ce qui est encore à nous, puis relit : en erreur s'il en reste.
    pub fn eteindre(&self) -> io::Result<()> {
        if matches!(self.etat(), Ok(Etat::Eteint)) {
            // Une sauvegarde ou des clés vides ont pu rester d'un retour coupé.
            return self.avec(|pose| pose.rendre(self.registre));
        }
        let issue = self.avec(|pose| pose.rendre(self.registre));
        self.vue.prevenir();
        issue?;
        match self.etat()? {
            Etat::Eteint => Ok(()),
            _ => Err(io::Error::other("des clés sont encore à Récif")),
        }
    }

    fn avec<T>(&self, geste: impl FnOnce(Pose) -> T) -> T {
        geste(Pose {
            cles: &cles(&self.porte()),
            sauvegarde: &self.dossier.join(SAUVEGARDE),
        })
    }
}

#[cfg(test)]
mod tests;
