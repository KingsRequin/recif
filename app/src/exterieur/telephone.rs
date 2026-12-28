//! Ajouter un Android. Le code à usage unique ne passe ni dans le journal ni dans l'état enregistré.
use std::sync::Arc;
use std::time::Duration;

use recif_core::apercu::Jeton;
use recif_distant::{Annuaire, Appareil, Vrais, installation, jumelage};

use super::{Exterieur, HOTES_D_ESSAI};

pub enum Demande {
    Installer,
    Verifier,
    Associer(String, String),
    Connecter(String),
}

pub enum Suite {
    Pret,
    Associe,
    Ouvrir(Appareil),
    Echec(&'static str),
}

impl Exterieur {
    pub fn ajout_reel(&self) -> bool {
        matches!(self, Self::Reel) && HOTES_D_ESSAI.with_borrow(Option::is_none)
    }
}

impl Demande {
    pub fn executer(self) -> Suite {
        let (identifiant, association) = match self {
            Self::Installer => {
                return match installation::installer() {
                    Ok(()) => Suite::Pret,
                    Err(e) => Suite::Echec(e.en_clair()),
                };
            }
            Self::Verifier => {
                return if jumelage::disponible() {
                    Suite::Pret
                } else {
                    Suite::Echec("Les outils Android sont toujours introuvables sur ce PC.")
                };
            }
            Self::Associer(adresse, code) => match jumelage::jumeler(&adresse, &code) {
                Ok(Some(id)) => (format!("{id}._adb-tls-connect._tcp"), true),
                Ok(None) => return Suite::Associe,
                Err(e) => return Suite::Echec(e.message()),
            },
            Self::Connecter(adresse) => {
                if let Err(e) = jumelage::connecter(&adresse) {
                    return Suite::Echec(e.message());
                }
                (adresse.trim().to_owned(), false)
            }
        };
        // L'annonce Wi-Fi peut arriver après la confirmation. Ne jamais ouvrir à sa place
        // un autre appareil déjà branché, même si c'est le seul à répondre.
        let jeton = Jeton::new(Arc::default(), 0);
        for passage in 0..=12 {
            if passage != 0 {
                std::thread::sleep(Duration::from_millis(350));
            }
            let Ok(appareils) = Vrais.telephones(false, &jeton) else {
                break;
            };
            if let Some(appareil) = appareils
                .into_iter()
                .find(|a| a.serie.texte().trim_end_matches('.') == identifiant && a.panne.is_none())
            {
                return Suite::Ouvrir(appareil);
            }
        }
        if association {
            Suite::Associe
        } else {
            Suite::Echec(
                "Téléphone indisponible. Vérifie le port du débogage sans fil et accepte la connexion sur le téléphone.",
            )
        }
    }
}
