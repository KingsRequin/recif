//! Un hôte peut se joindre sous plusieurs noms : ce qui protège un fichier chez l'un vaut aussi sous l'autre (R685).
//!
//! Rien ne se joint pour le savoir. Deux alias de `~/.ssh/config` qui mènent au même compte de la même adresse, ou d'adresses dont
//! `known_hosts` donne la même clé, ne font qu'un, et un
//! téléphone joint en Wi-Fi porte dans son numéro celui qu'il a par le câble. Joint par une adresse tapée (`adb connect`), il ne le
//! dit pas : [`parente`] rend alors [`Parente::Inconnue`], et il compte pour un autre.

use std::cell::RefCell;

use recif_core::distant::connus::Parente;
use recif_core::distant::noms::sans_casse;
use recif_core::distant::{Alias, CheminDistant, Hote, LieuDistant, Serie};
use recif_distant::Serveur;

thread_local! {
    /// Les serveurs de la configuration ; `None` : elle n'est pas encore lue.
    static SERVEURS: RefCell<Option<Vec<Serveur>>> = const { RefCell::new(None) };
}

/// Les serveurs de la configuration, qui vient d'être lue.
pub fn retenir_les_serveurs(serveurs: &[Serveur]) {
    SERVEURS.set(Some(serveurs.to_vec()));
}

/// Comme avant la première lecture de la configuration.
#[cfg(test)]
pub fn oublier_les_serveurs() {
    SERVEURS.set(None);
}

/// Vrai si cet hôte est un de ceux de l'utilisateur : un serveur que sa configuration nomme encore, ou un téléphone, qu'adb seul
/// connaît. Ce qu'écrit un autre programme n'en fait pas un : `ssh` chercherait n'importe quel nom sur le réseau. `None` tant
/// que la configuration n'est pas lue.
pub fn est_connu(hote: &Hote) -> Option<bool> {
    let Hote::Serveur(alias) = hote else {
        return Some(true);
    };
    SERVEURS.with_borrow(|serveurs| {
        let serveurs = serveurs.as_ref()?;
        Some(serveurs.iter().any(|serveur| porte(serveur, alias)))
    })
}

fn porte(serveur: &Serveur, alias: &Alias) -> bool {
    serveur.alias == *alias || serveur.autres.contains(alias)
}

/// Ce qu'on sait de `a` et de `b` : le même hôte, deux hôtes, ou rien qui le dise.
pub fn parente(a: &Hote, b: &Hote) -> Parente {
    if a == b {
        return Parente::Meme;
    }
    match (a, b) {
        (Hote::Serveur(a), Hote::Serveur(b)) => SERVEURS.with_borrow(|serveurs| {
            let de = |alias| serveurs.iter().flatten().find(|s| porte(s, alias));
            match (de(a), de(b)) {
                (Some(un), Some(deux)) if un.alias == deux.alias => Parente::Meme,
                (Some(un), Some(deux)) => un.identite.parente(&deux.identite),
                _ => Parente::Inconnue,
            }
        }),
        (Hote::Telephone(a), Hote::Telephone(b)) if numero(a) == numero(b) => Parente::Meme,
        (Hote::Telephone(a), Hote::Telephone(b)) => {
            match est_une_adresse(a) || est_une_adresse(b) {
                true => Parente::Inconnue,
                false => Parente::Autre,
            }
        }
        _ => Parente::Autre,
    }
}

/// Vrai si `a` et `b` sont, à ce qu'on en sait, le même hôte.
pub fn est_le_meme(a: &Hote, b: &Hote) -> bool {
    parente(a, b) == Parente::Meme
}

/// Vrai si ces deux chemins de `hote` n'en font qu'un : un téléphone ne distingue ni la casse, ni l'écriture d'un accent.
pub fn est_le_meme_chemin(hote: &Hote, a: &CheminDistant, b: &CheminDistant) -> bool {
    a == b || hote.est_un_telephone() && sans_casse(a.octets()) == sans_casse(b.octets())
}

/// Où est `chemin` de `hote`, une fois `ancien` devenu `nouveau` ; `None` s'il n'est ni lui, ni dedans.
pub fn rebaser(
    hote: &Hote,
    chemin: &CheminDistant,
    ancien: &CheminDistant,
    nouveau: &CheminDistant,
) -> Option<CheminDistant> {
    let mut segments = chemin.segments();
    for segment in ancien.segments() {
        let sien = segments.next()?;
        let (a, b) = (sien.octets(), segment.octets());
        if a != b && !(hote.est_un_telephone() && sans_casse(a) == sans_casse(b)) {
            return None;
        }
    }
    Some(segments.fold(nouveau.clone(), |la, nom| la.joindre(&nom)))
}

/// Vrai si `a` et `b` sont, à ce qu'on en sait, le même dossier du même hôte.
pub fn est_le_meme_lieu(a: &LieuDistant, b: &LieuDistant) -> bool {
    est_le_meme(&a.hote, &b.hote) && est_le_meme_chemin(&a.hote, &a.chemin, &b.chemin)
}

/// Joint par `adb connect` : ce numéro est celui de la prise, pas de l'appareil.
fn est_une_adresse(serie: &Serie) -> bool {
    let port = serie.texte().rsplit_once(':').map(|(_, port)| port);
    port.is_some_and(|port| !port.is_empty() && port.bytes().all(|o| o.is_ascii_digit()))
}

/// Celui de l'appareil : en Wi-Fi, adb l'annonce sous `adb-<numéro>-<tirage>._adb-tls-connect._tcp`.
fn numero(serie: &Serie) -> &str {
    let texte = serie.texte();
    let annonce = texte.split_once("._adb-tls-connect._tcp");
    let annonce = annonce.and_then(|(nom, _)| nom.strip_prefix("adb-")?.rsplit_once('-'));
    annonce.map_or(texte, |(numero, _)| numero)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alias(texte: &str) -> Alias {
        Alias::new(texte).unwrap()
    }

    fn telephone(serie: &str) -> Hote {
        Hote::Telephone(Serie::new(serie).unwrap())
    }

    #[test]
    fn deux_alias_d_un_meme_compte_ne_font_qu_un() {
        let [alpha, bis, beta] = ["alpha", "alpha-bis", "beta"].map(|a| Hote::Serveur(alias(a)));
        assert!(est_le_meme(&alpha, &alpha) && !est_le_meme(&alpha, &bis));
        assert_eq!(est_connu(&alpha), None);
        let serveur = |nom, autres: &[&str]| Serveur {
            alias: alias(nom),
            autres: autres.iter().map(|a| alias(a)).collect(),
            identite: Default::default(),
        };
        retenir_les_serveurs(&[serveur("alpha", &["alpha-bis"]), serveur("beta", &[])]);
        assert!(est_le_meme(&alpha, &bis) && est_le_meme(&bis, &alpha));
        assert!(!est_le_meme(&alpha, &beta) && !est_le_meme(&bis, &beta));
        for connu in [&alpha, &bis, &beta] {
            assert_eq!(est_connu(connu), Some(true));
        }
        assert_eq!(est_connu(&Hote::Serveur(alias("gamma"))), Some(false));
        // La configuration a changé.
        retenir_les_serveurs(&[serveur("alpha", &[]), serveur("alpha-bis", &[])]);
        assert!(!est_le_meme(&alpha, &bis));
    }

    /// Un téléphone confond la casse, et un « é » avec un « e » suivi de son accent ; un serveur, rien.
    #[test]
    fn le_meme_chemin_comme_le_compare_son_hote() {
        let [compose, decompose] = ["/sdcard/ÉTÉ", "/sdcard/e\u{301}te\u{301}"];
        let [a, b] = [compose, decompose].map(|c| CheminDistant::new(c).unwrap());
        assert!(est_le_meme_chemin(&telephone("SERIE-1"), &a, &b));
        assert!(!est_le_meme_chemin(&Hote::Serveur(alias("alpha")), &a, &b));
    }

    /// Le dossier renommé, ce qu'il porte, et rien d'autre ; comme l'hôte compare les noms.
    #[test]
    fn un_renommage_ne_deplace_que_ce_qu_il_porte() {
        let serveur = Hote::Serveur(alias("alpha"));
        let telephone = telephone("SERIE-1");
        let suivre = |hote: &Hote, chemin: &str, ancien: &str| {
            let [chemin, ancien, nouveau] =
                [chemin, ancien, "/n"].map(|c| CheminDistant::new(c).unwrap());
            rebaser(hote, &chemin, &ancien, &nouveau).map(|c| c.affiche().to_string())
        };
        for (chemin, attendu) in [
            ("/srv/a", Some("/n")),
            ("/srv/a/b/c", Some("/n/b/c")),
            ("/srv/ab", None),
            ("/srv", None),
            ("/srv/A/b", None),
        ] {
            let suivi = suivre(&serveur, chemin, "/srv/a");
            assert_eq!(suivi.as_deref(), attendu, "{chemin}");
        }
        let suivi = suivre(&telephone, "/sdcard/ÉTÉ/a.jpg", "/sdcard/e\u{301}té");
        assert_eq!(suivi.as_deref(), Some("/n/a.jpg"));
    }

    #[test]
    fn un_telephone_est_le_meme_par_le_cable_et_en_wi_fi() {
        let cable = telephone("ESSAI-01");
        for wifi in [
            "adb-ESSAI-01-a1B2c3._adb-tls-connect._tcp",
            "adb-ESSAI-01-a1B2c3 (2)._adb-tls-connect._tcp",
            "adb-ESSAI-01-a1B2c3._adb-tls-connect._tcp.",
        ] {
            assert!(est_le_meme(&cable, &telephone(wifi)), "{wifi}");
            assert!(est_le_meme(&telephone(wifi), &cable), "{wifi}");
        }
        for autre in [
            "ESSAI-02",
            "adb-ESSAI-02-a1B2c3._adb-tls-connect._tcp",
            "adb-ESSAI-01",
            "192.0.2.7:5555",
        ] {
            let attendue = match autre.contains(':') {
                true => Parente::Inconnue,
                false => Parente::Autre,
            };
            assert_eq!(parente(&cable, &telephone(autre)), attendue, "{autre}");
        }
        let serveur = Hote::Serveur(alias("ESSAI-01"));
        assert!(!est_le_meme(&cable, &serveur));
    }
}
