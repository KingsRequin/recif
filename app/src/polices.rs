//! Les polices de repli : KingsRequin ne porte que l'alphabet latin, Windows a les autres.
//!
//! Slint (fontique 0.12) ne retient qu'une famille par écriture, celle que Windows donne à un
//! caractère témoin sans langue. Une seule sert donc à tous les idéogrammes, la japonaise ici, et
//! un caractère du chinois simplifié qu'elle n'a pas sort vide. Windows connaît pourtant une
//! police par langue : elles s'ajoutent derrière la première, qui garde ses caractères. Aucune
//! n'est ouverte tant qu'un texte n'en a pas besoin.

use std::cell::Cell;

use slint::fontique_012::{
    fontique::{Collection, FallbackKey, FamilyId, Script},
    shared_collection,
};

/// Les langues à idéogrammes dont Windows donne la police : chinois simplifié (`zh-SG`, `zh-CN`
/// étant pour fontique la langue par défaut), traditionnel, puis japonais et coréen.
const LANGUES: [&str; 5] = ["zh-SG", "zh-TW", "zh-HK", "ja", "ko"];

/// Des polices de Windows sans langue : les idéogrammes rares et les signes. fontique essaie le
/// repli des idéogrammes pour toute écriture, signes compris.
const SANS_LANGUE: [&str; 2] = ["SimSun-ExtB", "Segoe UI Symbol"];

/// Complète les polices de repli de Slint, une fois par fil comme elles. La plateforme est posée.
pub fn completer_le_repli() {
    thread_local! {
        static FAIT: Cell<bool> = const { Cell::new(false) };
    }
    if !FAIT.replace(true) {
        completer(&mut shared_collection());
    }
}

fn completer(polices: &mut Collection) {
    let ideogrammes = Script::from_bytes(*b"Hani");
    let sans_langue = FallbackKey::new(ideogrammes, None);
    let mut familles: Vec<FamilyId> = polices.fallback_families(sans_langue).collect();
    let mut ajouter = |famille| {
        if !familles.contains(&famille) {
            familles.push(famille);
        }
    };
    for langue in LANGUES {
        polices
            .fallback_families((ideogrammes, langue))
            .for_each(&mut ajouter);
    }
    for nom in SANS_LANGUE {
        polices.family_id(nom).into_iter().for_each(&mut ajouter);
    }
    polices.set_fallbacks(sans_langue, familles.into_iter());
}

#[cfg(test)]
mod tests {
    use slint::fontique_012::fontique::CollectionOptions;

    use super::*;

    fn repli(polices: &mut Collection, cle: impl Into<FallbackKey>) -> Vec<FamilyId> {
        polices.fallback_families(cle).collect()
    }

    #[test]
    fn la_police_de_slint_reste_la_premiere_et_celles_des_langues_la_suivent() {
        let ideogrammes = Script::from_bytes(*b"Hani");
        let mut polices = Collection::new(CollectionOptions::default());
        let avant = repli(&mut polices, ideogrammes);
        completer(&mut polices);
        let apres = repli(&mut polices, ideogrammes);
        assert!(apres.starts_with(&avant), "{avant:?} puis {apres:?}");
        for langue in LANGUES {
            for famille in repli(&mut polices, (ideogrammes, langue)) {
                let fois = apres.iter().filter(|f| **f == famille).count();
                assert_eq!(fois, 1, "{langue} : {famille:?} dans {apres:?}");
            }
        }
    }
}
