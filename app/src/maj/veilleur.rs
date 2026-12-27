//! Récif lancé en veilleur (R3004) : `recif.exe --poser …`, sans fenêtre et hors de l'instance unique. C'est la version
//! d'avant, gardée à côté, que lance Récif ; ou celle qui vient d'être compilée, que lance `scripts/install.ps1`.
//!
//! - `--poser [--attendre <pid> <naissance>] [--ouvrir]` pose la version téléchargée, une fois ce Récif parti ;
//! - `--poser --retour …` remet la version d'avant ;
//! - `--poser --dans <dossier> --fichiers <fichier>…` pose ces fichiers compilés sur ce PC ;
//! - `--poser --dans <dossier> --retour` remet la version d'avant de cette installation.
//!
//! `--sait-poser`, seul, sort aussitôt : le programme démarre et comprend tout cela.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use recif_pose::monde::{APRES_POSE, Comment, Enfant, Processus, Windows, sait_demarrer};
use recif_pose::veilleur::{Chute, Empechement, est_commence, garder_l_ancienne};
use recif_pose::{Issue, Lieux, PUBLIE, Prete, poser, reprendre, revenir};

use super::ici::{Ici, actuelle};
use crate::journal;

pub const POSER: &str = "--poser";

/// Ce que `--poser` demande.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Travail {
    attendre: Option<(u32, u64)>,
    ouvrir: bool,
    retour: bool,
    dans: Option<PathBuf>,
    fichiers: Vec<PathBuf>,
}

impl Travail {
    /// Lit ce qui suit `--poser` ; en erreur, rien ne se fait.
    pub fn lire(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, String> {
        let mut travail = Self::default();
        let mut arguments = arguments.into_iter();
        let mut rang = 0;
        while let Some(argument) = arguments.next() {
            rang += 1;
            match argument.to_str() {
                Some("--attendre") => {
                    let mut nombre = || arguments.next()?.to_str()?.parse::<u64>().ok();
                    let qui = nombre().and_then(|numero| u32::try_from(numero).ok());
                    let ne = nombre();
                    let qui = qui
                        .zip(ne)
                        .ok_or("--attendre <pid> <naissance> est attendu")?;
                    travail.attendre = Some(qui);
                }
                Some("--ouvrir") => travail.ouvrir = true,
                Some("--retour") => travail.retour = true,
                Some("--dans") => {
                    let dossier = arguments.next().map(PathBuf::from);
                    let dossier = dossier.filter(|dossier| dossier.is_absolute());
                    travail.dans = Some(dossier.ok_or("--dans : un dossier entier est attendu")?);
                }
                Some("--fichiers") => travail
                    .fichiers
                    .extend(arguments.by_ref().map(PathBuf::from)),
                // Sans le recopier : ce peut être un chemin, et ceci va au journal.
                _ => return Err(format!("--poser : l'option n° {rang} n'a pas de sens")),
            }
        }
        let des_fichiers = !travail.fichiers.is_empty();
        let sens = match travail.dans {
            Some(_) => des_fichiers != travail.retour,
            None => !des_fichiers,
        };
        if !sens {
            return Err("--poser : --dans va avec --fichiers ou --retour".into());
        }
        Ok(travail)
    }

    /// Ce que ce Récif-ci a le droit de faire. Publié, il ne pose que ce qui est signé ; et seul celui qui cherche des versions
    /// en pose une téléchargée : la clé d'essai, que croit un Récif compilé ici, est publique.
    fn est_permis(&self, publie: bool, cherche: bool) -> Result<(), String> {
        if publie && !self.fichiers.is_empty() {
            return Err(
                "--poser --fichiers : une version publiée ne pose que ce qui est signé".into(),
            );
        }
        if self.dans.is_none() && !self.retour && !cherche {
            return Err("--poser : ce Récif ne cherche pas de version neuve".into());
        }
        Ok(())
    }

    /// Fait ce travail jusqu'au bout ; en erreur, la phrase qui dit pourquoi la version voulue ne tourne pas.
    pub fn faire(self) -> Result<(), String> {
        let ici = match &self.dans {
            Some(dossier) => Ici::donnee(dossier),
            None => std::env::current_exe()
                .ok()
                .and_then(|exe| Ici::donnee(exe.parent()?)),
        };
        let ici = ici.ok_or("le dossier de Récif ne se trouve pas")?;
        self.est_permis(PUBLIE, ici.cherche())?;
        let partant = self.attendre.map(|(numero, ne)| Processus { numero, ne });
        let comment = if self.ouvrir {
            Comment::Ouvert
        } else {
            Comment::EnFond
        };
        let par_script = self.dans.is_some();
        let dire = |texte: &str| {
            journal::info(texte);
            if par_script {
                eprintln!("{texte}");
            }
        };
        let monde = Windows::nouveau(ici.instance.clone(), partant, comment, &dire);
        let issue = if self.retour {
            let pourquoi = if par_script {
                Chute::Demandee
            } else {
                Chute::TropDeChutes
            };
            revenir(&ici.lieux, &monde, pourquoi)
        } else {
            let prete = if self.fichiers.is_empty() {
                Prete::retrouver(&ici.lieux).ok_or("aucune version n'est prête")?
            } else {
                Prete::d_ici(actuelle(), &self.fichiers).map_err(|erreur| erreur.to_string())?
            };
            poser(&prete, &ici.lieux, &monde)
        };
        match issue {
            Issue::Posee
            | Issue::Interrompue
            | Issue::Revenue(Chute::Demandee | Chute::TropDeChutes, true) => Ok(()),
            Issue::PasMaintenant(quoi) => Err(format!("rien n'a changé : {quoi}")),
            Issue::Revenue(chute, tient) => Err(format!(
                "la version n'est pas restée, {chute} ; celle d'avant {}",
                if tient {
                    "tourne"
                } else {
                    "est là, mais ne reste pas lancée"
                }
            )),
            Issue::SansRetour(chute) => Err(format!(
                "{chute}, et il n'y a pas de version d'avant où revenir"
            )),
            Issue::RetourEnAttente(chute) => Err(format!(
                "{chute} ; celle d'avant tourne à côté et reprendra sa place au prochain départ"
            )),
        }
    }
}

/// Ce que le veilleur, une fois lancé, laisse à faire à Récif.
pub enum Suite {
    /// Tout est copié et vérifié : il n'attend plus que notre fin.
    Partir,
    /// Il s'est arrêté sans rien changer.
    Rester,
}

/// Le veilleur prépare l'échange à côté d'un Récif qui tourne encore. Tant qu'on ne l'a pas laissé partir ([`Self::partir`]),
/// il ne sert qu'à nous : lâché, il est renvoyé, et ce qu'il a préparé se défait.
pub struct Veilleur {
    enfant: Arc<Enfant>,
    lieux: Lieux,
}

/// Celui qui attend notre fin : si Récif s'arrête pour autre chose, il ne doit pas la prendre pour un accord.
static EN_ATTENTE: Mutex<Option<Arc<Enfant>>> = Mutex::new(None);

fn en_attente() -> MutexGuard<'static, Option<Arc<Enfant>>> {
    EN_ATTENTE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ce Récif s'arrête pour lui : à partir de maintenant, notre fin est son accord.
pub fn laisser_partir() {
    en_attente().take();
}

/// Récif s'arrête : le veilleur à qui on n'a rien permis s'en va d'abord.
pub fn renvoyer_celui_qui_attend() {
    if let Some(enfant) = en_attente().take() {
        enfant.tuer();
    }
}

impl Drop for Veilleur {
    fn drop(&mut self) {
        if en_attente().take().is_none() {
            return;
        }
        self.enfant.tuer();
        if est_commence(&self.lieux) {
            reprendre(&self.lieux);
        }
    }
}

/// Le temps laissé au veilleur pour tout copier et voir démarrer la neuve.
const PREPARATION: Duration = Duration::from_secs(120);

impl Veilleur {
    /// Pose la version prête. Touche au disque : jamais sur le fil de l'interface.
    pub fn poser(ici: &Ici, ouvrir: bool) -> Result<Self, Empechement> {
        // Ce qu'un veilleur mort a laissé ferait croire que tout est prêt.
        if est_commence(&ici.lieux) {
            reprendre(&ici.lieux);
            if est_commence(&ici.lieux) {
                return Err(Empechement::DejaEnCours);
            }
        }
        garder_l_ancienne(&ici.lieux)
            .map_err(|erreur| Empechement::d_ecriture(&erreur, &ici.lieux.programme))?;
        Self::lancer(ici, "", ouvrir).map_err(|erreur| Empechement::de(&erreur))
    }

    /// Remet la version d'avant, si elle sait le faire. `ouvrir` se demande au dernier moment.
    pub fn revenir(ici: &Ici, ouvrir: impl FnOnce() -> bool) -> io::Result<Self> {
        if !sait_demarrer(&ici.lieux.precedent())? {
            return Err(io::Error::other("elle ne connaît pas la mise à jour"));
        }
        Self::lancer(ici, "--retour ", ouvrir())
    }

    fn lancer(ici: &Ici, quoi: &str, ouvrir: bool) -> io::Result<Self> {
        let Processus { numero, ne } = Processus::courant();
        let ouvrir = if ouvrir { " --ouvrir" } else { "" };
        let arguments = format!("{POSER} {quoi}--attendre {numero} {ne}{ouvrir}");
        let enfant = Enfant::lancer(&ici.lieux.precedent(), &arguments, (APRES_POSE, "1"))?;
        let (enfant, lieux) = (Arc::new(enfant), ici.lieux.clone());
        *en_attente() = Some(enfant.clone());
        Ok(Self { enfant, lieux })
    }

    /// Attend qu'il n'attende plus que nous, ou qu'on `abandonne`.
    pub fn attendre(&self, abandonne: &AtomicBool) -> Suite {
        const PAS: Duration = Duration::from_millis(50);
        let mut attendu = Duration::ZERO;
        while attendu < PREPARATION && !abandonne.load(Ordering::Relaxed) {
            if est_commence(&self.lieux) {
                return Suite::Partir;
            }
            if self.enfant.fini(PAS).is_some() {
                return Suite::Rester;
            }
            attendu += PAS;
        }
        Suite::Rester
    }

    /// Attend sa fin. Récif sort d'abord, et ce fil avec lui ; sinon le veilleur renonce de lui-même, bien plus tard. Le tuer
    /// avant laisserait un Récif qui finit lentement sans personne pour le relancer.
    pub fn attendre_la_fin(&self) {
        while self.enfant.fini(PREPARATION).is_none() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lire(texte: &str) -> Result<Travail, String> {
        Travail::lire(texte.split_whitespace().map(OsString::from))
    }

    #[test]
    fn la_ligne_de_commande_se_lit() {
        assert_eq!(lire(""), Ok(Travail::default()));
        let attendu = Travail {
            attendre: Some((12, 345)),
            ouvrir: true,
            retour: true,
            ..Travail::default()
        };
        assert_eq!(lire("--retour --attendre 12 345 --ouvrir"), Ok(attendu));
        let des_fichiers = lire(r"--dans C:\R --fichiers C:\x\recif.exe C:\x\recif-porte.exe");
        assert_eq!(des_fichiers.unwrap().fichiers.len(), 2);
        assert!(lire(r"--dans C:\R --retour").is_ok());
    }

    #[test]
    fn mal_ecrite_elle_ne_fait_rien() {
        for fausse in [
            "--attendre",
            "--attendre 12",
            "--attendre douze 3",
            "--attendre 99999999999 3",
            "--dans",
            r"--dans R --retour",
            r"--dans C:\R",
            r"--fichiers C:\x\recif.exe",
            "--fermer",
            "chemin",
        ] {
            assert!(lire(fausse).is_err(), "{fausse}");
        }
        let dit = lire(r"--ouvrir C:\Users\quelqu_un\x").unwrap_err();
        assert_eq!(dit, "--poser : l'option n° 2 n'a pas de sens");
    }

    #[test]
    fn chacun_ne_pose_que_ce_qu_il_doit() {
        let permis = |ligne: &str, publie, cherche| {
            let travail = lire(ligne).unwrap();
            travail.est_permis(publie, cherche).is_ok()
        };
        let des_fichiers = r"--dans C:\R --fichiers C:\x\recif.exe";
        assert!(permis(des_fichiers, false, false));
        assert!(!permis(des_fichiers, true, true));
        for publie in [true, false] {
            assert!(permis("", publie, true) && !permis("", publie, false));
            assert!(permis("--retour", publie, false));
            assert!(permis(r"--dans C:\R --retour", publie, false));
        }
    }
}
