//! Associer un téléphone par le serveur adb de ce PC.
//! Les mêmes services que les commandes `adb pair` et `adb connect`, sans lancer de
//! client susceptible d'arrêter le serveur en place. Ni code ni adresse au journal.

use std::net::SocketAddrV4;
use std::time::{Duration, Instant};

use recif_core::apercu::Jeton;
use recif_core::distant::Panne;

use super::poste;
use crate::{Annuaire, Vrais, vrais};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Erreur {
    Adresse,
    Code,
    AdbAbsent,
    Serveur,
    Delai,
    Refus,
    Connexion,
}

impl Erreur {
    pub fn message(self) -> &'static str {
        match self {
            Self::Adresse => {
                "Recopie l’adresse IPv4 locale et le port, séparés par un deux-points."
            }
            Self::Code => "Recopie les six chiffres du code d’association.",
            Self::AdbAbsent => "Installe les outils Android sur ce PC.",
            Self::Serveur => "Vérifie les outils Android et le serveur ADB de ce PC.",
            Self::Delai => "Délai dépassé. Vérifie le Wi-Fi et réessaie.",
            Self::Refus => "Vérifie le Wi-Fi, puis redemande un code et recopie le nouveau port.",
            Self::Connexion => {
                "Vérifie le Wi-Fi et le port de l’écran principal de débogage sans fil."
            }
        }
    }
}

impl From<Panne> for Erreur {
    fn from(panne: Panne) -> Self {
        match panne {
            Panne::SansSdk => Self::AdbAbsent,
            Panne::Muet => Self::Delai,
            _ => Self::Serveur,
        }
    }
}

/// Vérifie les outils ou la présence d’un serveur existant. Ne rien démarrer.
pub fn disponible() -> bool {
    Vrais.sait_joindre_un_telephone()
}

/// Après l’association, ADB peut joindre le téléphone automatiquement par mDNS.
/// L’identifiant éventuel sert seulement à retrouver son annonce, sans le journaliser.
pub fn jumeler(adresse: &str, code: &str) -> Result<Option<String>, Erreur> {
    demander(adresse, Some(code), envoyer)
}

/// Repli quand le réseau ne laisse pas passer mDNS. Le téléphone indique un autre port.
pub fn connecter(adresse: &str) -> Result<(), Erreur> {
    demander(adresse, None, envoyer).map(drop)
}

fn envoyer(service: &str) -> Result<String, Erreur> {
    let poste = vrais::poste();
    if poste.ailleurs {
        return Err(Erreur::Serveur);
    }
    let jeton = Jeton::new(Default::default(), 0);
    poste::eveiller(&poste, true, None, &jeton)?;
    let attente = Duration::from_secs(15);
    let mut prise = poste::entrer(&poste)?.jusqu_a(Some(Instant::now() + attente));
    prise.patienter(attente);
    Ok(poste::interroger(prise, service, &jeton)?)
}

fn demander(
    adresse: &str,
    code: Option<&str>,
    envoyer: impl FnOnce(&str) -> Result<String, Erreur>,
) -> Result<Option<String>, Erreur> {
    let cible = adresse
        .trim()
        .parse::<SocketAddrV4>()
        .map_err(|_| Erreur::Adresse)?;
    if !cible.ip().is_private() || cible.port() == 0 {
        return Err(Erreur::Adresse);
    }
    if let Some(code) = code {
        let code = code.trim();
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Erreur::Code);
        }
        let texte = envoyer(&format!("host:pair:{code}:{cible}"))?;
        let suite = texte
            .trim_end()
            .strip_prefix(&format!("Successfully paired to {cible}"))
            .ok_or(Erreur::Refus)?;
        if !suite.is_empty() && !suite.starts_with(' ') {
            return Err(Erreur::Refus);
        }
        Ok(suite
            .strip_prefix(" [guid=")
            .and_then(|id| id.strip_suffix(']'))
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 63
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
            .map(str::to_owned))
    } else {
        let texte = envoyer(&format!("host:connect:{cible}"))?;
        let reponse = texte.trim_end();
        if reponse != format!("connected to {cible}")
            && reponse != format!("already connected to {cible}")
        {
            return Err(Erreur::Connexion);
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::net::Ipv4Addr;

    fn cible(port: u16) -> String {
        SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 23), port).to_string()
    }

    #[test]
    fn deux_services_et_deux_ports_distincts() {
        let ici = cible(38918);
        let id = demander(&ici, Some("012345"), |requete| {
            assert_eq!(requete, format!("host:pair:012345:{ici}"));
            Ok(format!("Successfully paired to {ici} [guid=essai]"))
        })
        .unwrap();
        assert_eq!(id.as_deref(), Some("essai"));
        for etat in ["connected to", "already connected to"] {
            let autre = cible(41212);
            demander(&autre, None, |requete| {
                assert_eq!(requete, format!("host:connect:{autre}"));
                Ok(format!("{etat} {autre}"))
            })
            .unwrap();
        }
    }

    #[test]
    fn seule_l_identite_annoncee_pour_cette_adresse_compte() {
        let ici = cible(38001);
        let associer = |texte| demander(&ici, Some("012345"), |_| Ok(texte));
        for suite in ["", " [guid=]", " [guid=deux mots]"] {
            assert_eq!(
                associer(format!("Successfully paired to {ici}{suite}")),
                Ok(None)
            );
        }
        let ailleurs = cible(38002);
        assert_eq!(
            associer(format!("Successfully paired to {ailleurs} [guid=autre]")),
            Err(Erreur::Refus)
        );
        assert_eq!(
            demander(&ici, None, |_| Ok(format!("connected to {ailleurs}"))),
            Err(Erreur::Connexion)
        );
        assert_eq!(
            demander(&ici, None, |_| Err(Panne::Muet.into())),
            Err(Erreur::Delai)
        );
    }

    #[test]
    fn une_saisie_invalide_ne_joint_personne() {
        for adresse in [
            "",
            "127.0.0.1:8888",
            "localhost:5555",
            "192.0.2.23:5555",
            &Ipv4Addr::new(10, 0, 0, 23).to_string(),
            &cible(0),
            &format!("{}6", cible(6553)),
            &format!("{}\nhost:kill", cible(4)),
        ] {
            assert_eq!(demander(adresse, None, |_| panic!()), Err(Erreur::Adresse));
        }
        for code in ["", "12345", "1234567", "12345:", "1234é", "12\n456"] {
            assert_eq!(
                demander(&cible(38918), Some(code), |_| panic!()),
                Err(Erreur::Code)
            );
        }
    }

    #[test]
    fn le_serveur_peut_dire_oui_et_le_telephone_non() {
        let refus = |_: &str| Ok("failed to authenticate".to_owned());
        let ici = cible(38918);
        assert_eq!(demander(&ici, Some("123456"), refus), Err(Erreur::Refus));
        assert_eq!(demander(&ici, None, refus), Err(Erreur::Connexion));
    }
}
