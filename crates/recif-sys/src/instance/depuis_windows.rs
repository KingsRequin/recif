//! Ce que la porte demande à l'instance : montrer ce que Windows ouvre. Elle attend « montré » ([`crate::signal`]), et
//! passe sinon à l'Explorateur : l'instance jette ce qu'elle lirait trop tard.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};

use super::{
    Demande, REESSAI, chemin_des_unites, envoyer_avant, nom_du_mutex, trouver_fenetre,
    unites_du_chemin,
};
use crate::signal::{Attendu, Signal, horloge};

/// Le temps qu'il faut encore pour montrer : la demande lue plus tard serait montrée après le départ de la porte.
pub const POUR_MONTRER: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepuisWindows {
    pub quoi: Quoi,
    /// Le nom du signal que la porte attend.
    montre: String,
    /// L'heure ([`horloge`]) après laquelle la porte n'attend plus.
    avant: u64,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quoi {
    /// Un dossier, en unités UTF-16 comme [`Demande::Ouvrir`].
    Dossier(Vec<u16>),
    Corbeille,
    /// « Ce PC » : le dossier de démarrage.
    Depart,
}

/// Le journal écrit les demandes : aucun chemin.
impl fmt::Debug for Quoi {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Dossier(_) => "Dossier(…)",
            Self::Corbeille => "Corbeille",
            Self::Depart => "Depart",
        })
    }
}

impl DepuisWindows {
    /// La porte attendra `montre` pendant `patience`.
    pub fn nouvelle(quoi: Quoi, montre: &str, patience: Duration) -> Self {
        Self {
            quoi,
            montre: montre.into(),
            avant: limite(patience),
        }
    }

    /// Ce qu'il reste pour montrer.
    pub fn reste(&self) -> Duration {
        Duration::from_millis(self.avant.saturating_sub(horloge()))
    }

    /// Le signal à lever une fois la fenêtre montrée ; `None` si la porte n'attend plus.
    pub fn attendue(&self) -> Option<Attendu> {
        (!self.reste().is_zero())
            .then(|| Attendu::ouvrir(&self.montre))
            .flatten()
    }
}

/// L'heure après laquelle l'instance ne fait plus rien d'une demande que la porte attend pendant `patience`.
fn limite(patience: Duration) -> u64 {
    horloge() + patience.saturating_sub(POUR_MONTRER).as_millis() as u64
}

/// Un élément à choisir dans un dossier, nommé par une autre appli.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choix {
    dossier: Vec<u16>,
    nom: Vec<u16>,
    /// Le nom du signal qui dit la réponse là, et de celui qui la dit bonne.
    lu: String,
    pris: String,
    /// L'heure ([`horloge`]) après laquelle la porte n'attend plus.
    avant: u64,
}

/// Ce que la porte attend d'un [`Choix`].
pub struct Verdict {
    lu: Signal,
    pris: Signal,
}

impl Verdict {
    /// Vrai si l'élément se choisit ; `None` si rien ne le dit avant `delai`.
    pub fn attendre(&self, delai: Duration) -> Option<bool> {
        let lu = self.lu.attendre(delai);
        lu.then(|| self.pris.attendre(Duration::ZERO))
    }
}

/// Un [`Verdict`], vu de l'instance.
pub struct VerdictAttendu {
    lu: Attendu,
    pris: Attendu,
}

impl VerdictAttendu {
    pub fn rendre(self, pris: bool) {
        if pris {
            self.pris.lever();
        }
        self.lu.lever();
    }
}

impl Choix {
    /// La porte attendra le verdict pendant `patience`. `None` si ce n'est pas le nom d'un élément.
    pub fn nouveau(dossier: &Path, nom: &OsStr, patience: Duration) -> Option<(Self, Verdict)> {
        let verdict = Verdict {
            lu: Signal::nouveau().ok()?,
            pris: Signal::nouveau().ok()?,
        };
        let choix = Self {
            dossier: unites_du_chemin(dossier),
            nom: unites_du_chemin(nom.as_ref()),
            lu: verdict.lu.nom().into(),
            pris: verdict.pris.nom().into(),
            avant: limite(patience),
        };
        choix.lire().is_some().then_some((choix, verdict))
    }

    /// `None` si la porte n'attend plus : elle a rouvert le dossier.
    pub fn attendu(&self) -> Option<VerdictAttendu> {
        if horloge() >= self.avant {
            return None;
        }
        Some(VerdictAttendu {
            lu: Attendu::ouvrir(&self.lu)?,
            pris: Attendu::ouvrir(&self.pris)?,
        })
    }

    /// Le dossier et le nom, vérifié aussi à l'arrivée : la demande peut venir d'un autre programme.
    pub fn lire(&self) -> Option<(PathBuf, OsString)> {
        let interdit = |unite: &u16| {
            *unite < 32 || r#"\/:*?"<>|"#.encode_utf16().any(|interdite| interdite == *unite)
        };
        let points = self.nom.iter().all(|unite| *unite == u16::from(b'.'));
        let bon = !points && self.nom.len() <= 255 && !self.nom.iter().any(interdit);
        bon.then(|| {
            let nom = chemin_des_unites(&self.nom).into_os_string();
            (chemin_des_unites(&self.dossier), nom)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reponse {
    Acceptee,
    /// Aucune instance ne tourne.
    Absente,
    /// Celle qui tourne est d'une autre version.
    Incomprise,
    /// Rien avant la fin du délai : elle est figée, démarre, s'arrête, ou tourne en administrateur.
    Muette,
}

/// Passe `demande` à l'instance `nom`, sans jamais prendre sa place, en `delai` au plus.
pub fn demander(nom: &str, demande: &Demande, delai: Duration) -> io::Result<Reponse> {
    let json = serde_json::to_vec(demande).map_err(io::Error::other)?;
    let fin = Instant::now() + delai;
    loop {
        let reste = fin.saturating_duration_since(Instant::now());
        match trouver_fenetre(nom) {
            Some(fenetre) => match envoyer_avant(fenetre, &json, reste) {
                Ok(Some(_)) => return Ok(Reponse::Acceptee),
                Ok(None) => {}
                Err(e) if e.kind() == io::ErrorKind::InvalidData => return Ok(Reponse::Incomprise),
                Err(e) => return Err(e),
            },
            None if !tourne(nom) => return Ok(Reponse::Absente),
            None => {}
        }
        if Instant::now() >= fin {
            return Ok(Reponse::Muette);
        }
        thread::sleep(REESSAI);
    }
}

/// Vrai si une instance tient son mutex, même avant sa fenêtre, même hors d'atteinte.
fn tourne(nom: &str) -> bool {
    // SAFETY: nom valide pendant l'appel ; la poignée rendue est fermée aussitôt.
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &nom_du_mutex(nom)) } {
        Ok(mutex) => {
            // SAFETY: la poignée ouverte à l'instant.
            let _ = unsafe { CloseHandle(mutex) };
            true
        }
        Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::super::tests::nom;
    use super::super::{creer_mutex, prendre};
    use super::*;

    /// Assez pour une machine chargée : aucun essai n'attend jusque-là.
    const LONGTEMPS: Duration = Duration::from_secs(60);

    fn demande(quoi: Quoi, patience: Duration) -> (DepuisWindows, Signal) {
        let signal = Signal::nouveau().unwrap();
        (
            DepuisWindows::nouvelle(quoi, signal.nom(), patience),
            signal,
        )
    }

    #[test]
    fn la_demande_arrive_entiere_et_son_signal_revient() {
        let nom = nom("depuis-windows");
        let recepteur = prendre(&nom).unwrap().unwrap();
        let (envoi, recues) = mpsc::channel();
        recepteur.recevoir(Box::new(move |demande, _| envoi.send(demande).unwrap()));
        // Une unité isolée, un accent, un « % », et plus de 260 caractères.
        let mut chemin = unites_du_chemin(r"\\?\D:\100 % à moi & co\".as_ref());
        chemin.push(0xD800);
        chemin.extend([u16::from(b'x'); 400]);
        let (demande, signal) = demande(Quoi::Dossier(chemin), LONGTEMPS);
        let rendue = demander(&nom, &Demande::DepuisWindows(demande.clone()), LONGTEMPS);
        assert_eq!(rendue.unwrap(), Reponse::Acceptee);
        let Demande::DepuisWindows(recue) = recues.recv_timeout(LONGTEMPS).unwrap() else {
            panic!("une autre demande");
        };
        assert_eq!(recue, demande);
        assert!(!signal.attendre(Duration::ZERO));
        recue.attendue().unwrap().lever();
        assert!(signal.attendre(LONGTEMPS));
    }

    #[test]
    fn une_demande_perimee_n_est_plus_attendue() {
        // Le temps de montrer dépasse ce que la porte attend encore.
        for patience in [Duration::ZERO, POUR_MONTRER] {
            let (perimee, _signal) = demande(Quoi::Corbeille, patience);
            assert!(perimee.attendue().is_none());
            assert_eq!(perimee.reste(), Duration::ZERO);
        }
        let (a_temps, _signal) = demande(Quoi::Corbeille, LONGTEMPS);
        assert!(a_temps.attendue().is_some());
        assert!(a_temps.reste() <= LONGTEMPS - POUR_MONTRER);
        // La porte est partie.
        let (partie, signal) = demande(Quoi::Corbeille, LONGTEMPS);
        drop(signal);
        assert!(partie.attendue().is_none());
    }

    #[test]
    fn sans_instance_personne_ne_repond() {
        let (demande, _signal) = demande(Quoi::Depart, LONGTEMPS);
        let demande = Demande::DepuisWindows(demande);
        let nom = nom("absente");
        let rendue = demander(&nom, &demande, LONGTEMPS).unwrap();
        assert_eq!(rendue, Reponse::Absente);
        // Elle tient son mutex, sans fenêtre : elle démarre.
        let mutex = creer_mutex(&nom).unwrap().unwrap();
        let rendue = demander(&nom, &demande, Duration::ZERO).unwrap();
        assert_eq!(rendue, Reponse::Muette);
        // SAFETY: le mutex ouvert à l'instant.
        let _ = unsafe { CloseHandle(mutex) };
    }

    #[test]
    fn une_instance_qui_s_arrete_ne_repond_pas() {
        let nom = nom("s-arrete");
        let recepteur = prendre(&nom).unwrap().unwrap();
        recepteur.porte().fermer();
        let (demande, _signal) = demande(Quoi::Depart, LONGTEMPS);
        let rendue = demander(&nom, &Demande::DepuisWindows(demande), Duration::ZERO);
        assert_eq!(rendue.unwrap(), Reponse::Muette);
    }

    #[test]
    fn une_autre_version_dit_ne_pas_comprendre() {
        // Ce que lirait un Récif d'avant : un nom de demande inconnu.
        let (demande, _signal) = demande(Quoi::Depart, LONGTEMPS);
        let json = serde_json::to_string(&Demande::DepuisWindows(demande)).unwrap();
        let inconnue = json.replace("DepuisWindows", "DemandeDeDemain");
        let nom = nom("autre-version");
        let _recepteur = prendre(&nom).unwrap().unwrap();
        let fenetre = trouver_fenetre(&nom).unwrap();
        let rendue = envoyer_avant(fenetre, inconnue.as_bytes(), LONGTEMPS);
        assert_eq!(rendue.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn un_choix_est_le_nom_d_un_element() {
        let choix = |nom: &str| Choix::nouveau(r"C:\a".as_ref(), nom.as_ref(), LONGTEMPS);
        let long = "é".repeat(255);
        for nom in ["à moi & co 100 %.txt", ".gitignore", "a..b", &long] {
            let (dossier, lu) = choix(nom).unwrap().0.lire().unwrap();
            assert_eq!((dossier.to_str(), lu.to_str()), (Some(r"C:\a"), Some(nom)));
        }
        let trop_long = "é".repeat(256);
        for nom in [
            "", ".", "..", r"a\b", "a/b", "a:b", "a\nb", "a*", &trop_long,
        ] {
            assert!(choix(nom).is_none(), "{nom:?}");
        }
        // Un autre programme l'écrit sans passer par ici.
        let (mut force, _verdict) = choix("x").unwrap();
        force.nom = unites_du_chemin(r"..\x".as_ref());
        assert!(force.lire().is_none());
    }

    #[test]
    fn un_choix_a_sa_reponse_tant_que_la_porte_attend() {
        let choix = |patience| Choix::nouveau(r"C:\a".as_ref(), "x".as_ref(), patience).unwrap();
        for pris in [true, false] {
            let (choix, verdict) = choix(LONGTEMPS);
            assert_eq!(verdict.attendre(Duration::ZERO), None);
            choix.attendu().unwrap().rendre(pris);
            assert_eq!(verdict.attendre(LONGTEMPS), Some(pris));
        }
        let (tardif, _verdict) = choix(POUR_MONTRER);
        assert!(tardif.attendu().is_none());
        let (orphelin, verdict) = choix(LONGTEMPS);
        drop(verdict);
        assert!(orphelin.attendu().is_none());
    }

    #[test]
    fn le_journal_ne_dit_aucun_chemin() {
        let secret = unites_du_chemin(r"C:\secret".as_ref());
        let premiere = format!("{}", secret[0]);
        // Sans chiffres de l'horloge, qui diraient par hasard ceux du chemin.
        let d = DepuisWindows {
            quoi: Quoi::Dossier(secret.clone()),
            montre: String::new(),
            avant: 0,
        };
        let ouvrir = Demande::Ouvrir {
            chemin: Some(secret),
        };
        let choix = Choix::nouveau(r"C:\secret".as_ref(), "secret".as_ref(), LONGTEMPS);
        let (choix, _verdict) = choix.unwrap();
        for demande in [Demande::DepuisWindows(d), ouvrir, Demande::Choisir(choix)] {
            let dite = format!("{demande:?}");
            assert!(!dite.contains(&premiere), "{dite}");
            assert!(!dite.contains("secret"), "{dite}");
        }
    }
}
