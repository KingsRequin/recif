//! Les vrais hôtes.

mod configuration;
#[cfg(any(test, feature = "garde-essais"))]
mod essai;
mod multimedia;
pub(crate) mod sdk;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, LazyLock, OnceLock};

use recif_core::apercu::Jeton;
use recif_core::distant::docker::{ActionDocker, Constat, PanneDocker, Parc, Reglages};
use recif_core::distant::{Alias, Hote, Panne};
use recif_sys::dossiers;

use crate::adb::{self, SessionAdb};
use crate::carnet::{Carnet, Suivi};
use crate::docker::{self, Docker, Moteur};
use crate::sftp::{PATIENCE, SessionSftp};
use crate::ssh::Ssh;
use crate::{Annuaire, Appareil, Lointain, Serveur};

#[cfg(any(test, feature = "garde-essais"))]
pub use essai::HoteDEssai;

/// Les serveurs SSH, les téléphones et les serveurs multimédias de l'utilisateur.
#[derive(Clone, Copy, Debug, Default)]
pub struct Vrais;

/// Un essai de l'appli ne joint personne ; à la main, il passe par [`HoteDEssai`].
fn garde_des_essais() {
    #[cfg(feature = "garde-essais")]
    panic!("un essai a voulu joindre un vrai hôte");
}

/// Le carnet des provisoires laissés (R2213), un seul pour toutes les sessions. Un essai à la main n'y écrit pas.
fn suivi(hote: &Hote) -> Suivi {
    static CARNET: OnceLock<Option<Arc<Carnet>>> = OnceLock::new();
    let carnet = CARNET.get_or_init(|| {
        let donnees = dossiers::appdata().filter(|_| !cfg!(test))?;
        let fichier = donnees.join("Recif").join("ailleurs.json");
        Some(Arc::new(Carnet::nouveau(fichier)))
    });
    let carnet = carnet.clone();
    carnet.map_or_else(Suivi::default, |carnet| {
        Suivi::nouveau(carnet, hote.clone())
    })
}

fn ouvrir_un_serveur(alias: &Alias, jeton: &Jeton) -> Result<SessionSftp, Panne> {
    Ssh::joindre(alias, |bouts| SessionSftp::ouvrir(bouts, PATIENCE, jeton))
}

/// Le serveur adb de ce PC, à son port habituel.
pub(crate) fn poste() -> adb::Local {
    adb::Local {
        adresse: SocketAddr::from((Ipv4Addr::LOCALHOST, adb::PORT)),
        ailleurs: adb::est_regle_ailleurs(|nom| std::env::var(nom).ok()),
        programme: || sdk::adb(&dossiers::appdata_local()?),
    }
}

/// Ce que Récif sait de `sudo` chez chaque serveur, le même pour toutes ses fenêtres (R2568).
static MOTEUR_DE_DOCKER: LazyLock<Moteur> = LazyLock::new(Moteur::default);

impl Docker for Vrais {
    fn parc(&self, alias: &Alias, jeton: &Jeton) -> Result<Parc, PanneDocker> {
        garde_des_essais();
        MOTEUR_DE_DOCKER.parc(alias, jeton, &|commande, sudo, jeton| {
            docker::chez(alias, commande, sudo, jeton)
        })
    }

    fn parc_et_reglages(
        &self,
        alias: &Alias,
        jeton: &Jeton,
    ) -> Result<(Parc, Reglages), PanneDocker> {
        garde_des_essais();
        MOTEUR_DE_DOCKER.parc_et_reglages(alias, jeton, &|commande, sudo, jeton| {
            docker::chez(alias, commande, sudo, jeton)
        })
    }

    fn reessayer(&self, alias: &Alias) {
        MOTEUR_DE_DOCKER.reessayer(alias);
    }

    fn agir(
        &self,
        alias: &Alias,
        action: &ActionDocker,
        jeton: &Jeton,
    ) -> Result<Constat, PanneDocker> {
        garde_des_essais();
        docker::agir(action, jeton, &|commande, sudo, jeton| {
            docker::chez(alias, commande, sudo, jeton)
        })
    }
}

impl Annuaire for Vrais {
    fn serveurs(&self) -> Vec<Serveur> {
        garde_des_essais();
        dossiers::profil().map_or_else(Vec::new, |profil| configuration::serveurs(&profil))
    }

    fn sait_joindre_un_telephone(&self) -> bool {
        garde_des_essais();
        let poste = poste();
        (poste.programme)().is_some() || poste.repond_deja()
    }

    fn telephones(&self, sur_un_geste: bool, jeton: &Jeton) -> Result<Vec<Appareil>, Panne> {
        garde_des_essais();
        adb::telephones(&poste(), sur_un_geste, jeton)
    }

    fn ouvrir(&self, hote: &Hote, jeton: &Jeton) -> Result<Box<dyn Lointain>, Panne> {
        garde_des_essais();
        match hote {
            Hote::Serveur(alias) => {
                let mut session = ouvrir_un_serveur(alias, jeton)?;
                session.noter_dans(suivi(hote));
                Ok(Box::new(session))
            }
            Hote::Telephone(serie) => {
                let mut session = SessionAdb::ouvrir(Arc::new(poste()), serie, jeton)?;
                session.noter_dans(suivi(hote));
                Ok(Box::new(session))
            }
            Hote::Multimedia(nom) => {
                if jeton.perime() {
                    return Err(Panne::Arretee);
                }
                Ok(Box::new(multimedia::Session(nom.clone())))
            }
        }
    }

    fn docker(&self) -> &dyn Docker {
        self
    }
}

#[cfg(test)]
mod tests;
