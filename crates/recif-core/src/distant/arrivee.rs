//! Le nom que prend sous Windows un élément venu d'ailleurs (R2219).

use std::ffi::OsString;

use super::NomDistant;
use crate::extraction::corriger;
use crate::noms::noms_distincts;

/// Le nom d'une arrivée.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrivant {
    pub nom: OsString,
    /// Ce n'est pas celui que l'hôte lui donne.
    pub corrige: bool,
}

/// Les noms sous lesquels ces éléments d'un même dossier distant (nom, est un dossier) arrivent ensemble dans un dossier de
/// ce PC, dans le même ordre : ce que Windows refuse y devient `_`, et deux noms qu'il confondrait, casse comprise, se
/// départagent. Un nom qu'il accepte garde le sien plutôt qu'un autre qu'on y corrige, quel que soit l'ordre de l'hôte.
pub fn noms_d_arrivee(elements: &[(NomDistant, bool)]) -> Vec<Arrivant> {
    let textes: Vec<Option<&str>> = elements
        .iter()
        .map(|(nom, _)| str::from_utf8(nom.octets()).ok())
        .collect();
    let acceptes: Vec<(OsString, bool)> = elements
        .iter()
        .map(|(nom, est_dossier)| (corriger(&en_texte(nom), *est_dossier).into(), *est_dossier))
        .collect();
    let est_corrige = |rang: usize, nom: &OsString| textes[rang].is_none_or(|texte| nom != texte);
    let mut ordre: Vec<usize> = (0..elements.len()).collect();
    ordre.sort_by_key(|&rang| (est_corrige(rang, &acceptes[rang].0), &elements[rang].0));
    let ranges: Vec<_> = ordre.iter().map(|&rang| acceptes[rang].clone()).collect();
    let mut arrivants: Vec<_> = ordre
        .into_iter()
        .zip(noms_distincts(&ranges))
        .map(|(rang, nom)| {
            let corrige = est_corrige(rang, &nom);
            (rang, Arrivant { nom, corrige })
        })
        .collect();
    arrivants.sort_by_key(|(rang, _)| *rang);
    arrivants
        .into_iter()
        .map(|(_, arrivant)| arrivant)
        .collect()
}

/// Chaque octet hors de l'UTF-8 y devient `_`.
fn en_texte(nom: &NomDistant) -> String {
    let mut texte = String::with_capacity(nom.octets().len());
    for morceau in nom.octets().utf8_chunks() {
        texte.push_str(morceau.valid());
        texte.extend(morceau.invalid().iter().map(|_| '_'));
    }
    texte
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::Path;

    use essais_par_regles::prelude::*;

    use super::*;
    use crate::chemin::CleDeChemin;
    use crate::extraction::{est_un_nom, est_un_provisoire};

    fn arrives(noms: &[&[u8]]) -> Vec<(String, bool)> {
        let elements: Vec<_> = (noms.iter())
            .map(|nom| (NomDistant::new(*nom).unwrap(), false))
            .collect();
        let arrivants = noms_d_arrivee(&elements).into_iter();
        arrivants
            .map(|a| (a.nom.into_string().unwrap(), a.corrige))
            .collect()
    }

    #[test]
    fn ce_que_windows_refuse_se_corrige_et_se_dit() {
        let attendus: [(&[u8], &str); 9] = [
            ("été.txt".as_bytes(), "été.txt"),
            (b"a:b", "a_b"),
            (b"CON", "_CON"),
            (b"nul.txt", "_nul.txt"),
            (b"fin.", "fin_"),
            (b"...", ".._"),
            (br"a\..\b", "a_.._b"),
            (b"C:", "C_"),
            (b"caf\xE9", "caf_"),
        ];
        for (nom, attendu) in attendus {
            let corrige = nom != attendu.as_bytes();
            assert_eq!(arrives(&[nom]), [(attendu.to_owned(), corrige)]);
        }
    }

    #[test]
    fn deux_noms_que_windows_confond_se_departagent() {
        // Le vrai « a_b » garde son nom, où que l'hôte le mette.
        let dits = arrives(&[b"a:b", b"a_b", b"a", b"A"]);
        let dits: Vec<_> = dits.iter().map(|(nom, c)| (nom.as_str(), *c)).collect();
        assert_eq!(
            dits,
            [
                ("a_b (2)", true),
                ("a_b", false),
                ("a (2)", true),
                ("A", false)
            ]
        );
    }

    /// Des noms hostiles : séparateurs de Windows, disques, flux, appareils, provisoires, octets quelconques.
    fn nom_hostile() -> impl Strategy<Value = NomDistant> {
        let morceau = prop_oneof![
            any::<u8>().prop_map(|octet| vec![octet]),
            any::<char>().prop_map(|c| c.to_string().into_bytes()),
            prop::sample::select(vec![
                "\\",
                "..",
                ".",
                " ",
                ":",
                "C:",
                "\\\\?\\",
                "::$DATA",
                "CON",
                "nul",
                "COM¹",
                "a",
                "A",
                "~recif-",
                "0123456789abcdef0123456789abcdef",
                "\u{202E}",
            ])
            .prop_map(|s| s.as_bytes().to_vec()),
            (200..400_usize).prop_map(|n| vec![b'x'; n]),
        ];
        vec(morceau, 1..5).prop_filter_map("pas un nom", |morceaux| {
            let mut octets = morceaux.concat();
            octets.retain(|octet| !matches!(octet, b'/' | 0));
            NomDistant::new(octets)
        })
    }

    proptest! {
        #![proptest_config(reglages(2000))]

        /// Chaque arrivée est un enfant direct du dossier, sous un nom que Windows prend à la lettre, et qui n'est qu'à elle.
        #[test]
        fn aucun_nom_ne_sort_du_dossier(noms in vec((nom_hostile(), any::<bool>()), 1..12)) {
            let dossier = Path::new(r"D:\arrivée");
            let arrivants = noms_d_arrivee(&noms);
            prop_assert_eq!(arrivants.len(), noms.len());
            let mut vus = HashSet::new();
            for (arrivant, (nom, _)) in arrivants.iter().zip(&noms) {
                prop_assert!(est_un_nom(&arrivant.nom), "{:?}", arrivant);
                prop_assert!(!est_un_provisoire(&arrivant.nom));
                let chemin = dossier.join(&arrivant.nom);
                prop_assert_eq!(chemin.parent(), Some(dossier));
                prop_assert_eq!(&std::path::absolute(&chemin).unwrap(), &chemin);
                prop_assert!(vus.insert(CleDeChemin::de(&arrivant.nom)), "{:?}", arrivants);
                let meme = arrivant.nom.to_str().unwrap().as_bytes() == nom.octets();
                prop_assert_eq!(arrivant.corrige, !meme);
            }
        }
    }
}
