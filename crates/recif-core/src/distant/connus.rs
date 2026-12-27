//! Ce qui dit que deux alias mènent au même serveur : sa clé d'hôte, publique, que `ssh` range dans `known_hosts` quand
//! l'utilisateur l'accepte, et le compte. Rien ne se joint pour le savoir.

use std::fmt;

use super::hotes::suit;

/// Une clé d'hôte, et son genre (`ssh-ed25519`) : un serveur en a souvent plusieurs, une de chaque.
#[derive(Clone, PartialEq, Eq)]
pub struct CleDHote {
    genre: String,
    cle: String,
}

/// Sans rien d'elle.
impl fmt::Debug for CleDHote {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("…")
    }
}

/// Ce que ce PC sait d'un serveur sans le joindre.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Identite {
    /// Celui que dit la configuration ; `None` : elle le tait.
    pub compte: Option<String>,
    pub cles: Vec<CleDHote>,
}

impl fmt::Debug for Identite {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Identite({} clés)", self.cles.len())
    }
}

/// Deux hôtes n'en font-ils qu'un ?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parente {
    Meme,
    Autre,
    /// Rien ne le dit.
    Inconnue,
}

impl Identite {
    /// La même clé et le même compte : le même. Une autre clé du même genre : un autre. Un autre compte du même serveur peut
    /// voir les mêmes dossiers, ou être enfermé dans le sien.
    pub fn parente(&self, autre: &Self) -> Parente {
        let paires = self.cles.iter().flat_map(|cle| {
            let du_genre = autre.cles.iter().filter(move |c| c.genre == cle.genre);
            du_genre.map(move |c| c == cle)
        });
        let pareilles: Vec<bool> = paires.collect();
        match (pareilles.is_empty(), pareilles.contains(&true)) {
            (false, false) => Parente::Autre,
            (false, true) if self.compte == autre.compte => Parente::Meme,
            _ => Parente::Inconnue,
        }
    }
}

/// Les clés que `known_hosts` donne à `nom`. Un nom qu'il cache (`|1|…`) ne s'y reconnaît pas, et une clé révoquée ou une
/// autorité n'est celle de personne.
pub fn cles_d_hote(known_hosts: &str, nom: &str) -> Vec<CleDHote> {
    let lignes = known_hosts.lines().filter_map(|ligne| {
        let mut mots = ligne.split_whitespace();
        let (noms, genre, cle) = (mots.next()?, mots.next()?, mots.next()?);
        let refuse = |motif: &str| motif.strip_prefix('!').is_some_and(|m| suit(m, nom));
        let sien = !noms.starts_with(['#', '@', '|'])
            && !noms.split(',').any(refuse)
            && noms
                .split(',')
                .any(|motif| suit(&motif.to_lowercase(), nom));
        sien.then(|| CleDHote {
            genre: genre.to_owned(),
            cle: cle.to_owned(),
        })
    });
    lignes.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONNUS: &str = "# une note\n192.0.2.7,alpha.lan ssh-ed25519 UN essai\n192.0.2.7 ssh-rsa GRAND\n\
                          [alpha.lan]:2222 ssh-ed25519 DEUX\n|1|sel=|hache= ssh-ed25519 TROIS\n\
                          @revoked 192.0.2.8 ssh-ed25519 QUATRE\n*.loin,!pas.loin ssh-ed25519 CINQ\ncoupee ssh-rsa\n";

    fn de(nom: &str, compte: Option<&str>) -> Identite {
        Identite {
            compte: compte.map(str::to_owned),
            cles: cles_d_hote(CONNUS, nom),
        }
    }

    #[test]
    fn known_hosts_se_lit_comme_ssh_le_lit() {
        let combien = |nom| cles_d_hote(CONNUS, nom).len();
        assert_eq!(combien("192.0.2.7"), 2);
        assert_eq!(combien("alpha.lan"), 1);
        assert_eq!(combien("[alpha.lan]:2222"), 1);
        assert_eq!(combien("a.loin"), 1);
        for aucun in ["192.0.2.8", "pas.loin", "coupee", "|1|sel=|hache=", "alpha"] {
            assert_eq!(combien(aucun), 0, "{aucun}");
        }
    }

    #[test]
    fn la_cle_et_le_compte_disent_qui_est_le_meme() {
        let alpha = de("192.0.2.7", Some("u"));
        assert_eq!(alpha.parente(&de("alpha.lan", Some("u"))), Parente::Meme);
        assert_eq!(
            alpha.parente(&de("alpha.lan", Some("v"))),
            Parente::Inconnue
        );
        assert_eq!(alpha.parente(&de("alpha.lan", None)), Parente::Inconnue);
        assert_eq!(alpha.parente(&de("a.loin", Some("u"))), Parente::Autre);
        assert_eq!(alpha.parente(&de("personne", Some("u"))), Parente::Inconnue);
    }
}
