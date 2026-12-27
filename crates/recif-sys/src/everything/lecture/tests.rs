use super::*;
use crate::everything::fausse::{Resultat, composer};

use essais_par_regles::prelude::*;

/// Le 1er janvier 2026 à 0 h UTC.
const DATE: u64 = 134_116_992_000_000_000;
const DATE_MS: i64 = 1_767_225_600_000;

fn resultat(chemin: &str) -> Resultat {
    Resultat {
        drapeaux: 0,
        chemin: chemin.encode_utf16().collect(),
        taille: 12,
        date: DATE,
        attributs: 0x20,
    }
}

fn dossier(chemin: &str) -> Resultat {
    Resultat {
        drapeaux: 1,
        attributs: attr::DOSSIER,
        ..resultat(chemin)
    }
}

/// `tampon`, le nombre de 32 bits à `place` remplacé.
fn avec(tampon: &[u8], place: usize, valeur: u32) -> Vec<u8> {
    let mut tampon = tampon.to_vec();
    tampon[place..place + 4].copy_from_slice(&valeur.to_le_bytes());
    tampon
}

#[test]
fn une_reponse_composee_a_la_main() {
    // Sans `composer`, pour que tous deux ne se trompent pas ensemble.
    let mut tampon = Vec::new();
    for nombre in [7_u32, 1, 0, 0x154, 14, 1, 28, 4] {
        tampon.extend(nombre.to_le_bytes());
    }
    tampon.extend([b'D', 0, b':', 0, b'\\', 0, 0xE9, 0, 0, 0]);
    tampon.extend(4096_i64.to_le_bytes());
    tampon.extend(DATE.to_le_bytes());
    tampon.extend(0x10_u32.to_le_bytes());
    let attendu = Trouve {
        chemin: r"D:\é".into(),
        est_dossier: true,
        taille: Some(4096),
        modifie_ms: DATE_MS,
        modifie: date_locale(DATE).1,
        attributs: 0x10,
    };
    let trouves = vec![attendu];
    assert_eq!(lire(&tampon), Ok(Reponse { total: 7, trouves }));
    let meme = Resultat {
        taille: 4096,
        ..dossier(r"D:\é")
    };
    assert_eq!(avec(&composer(7, &[meme]), 16, 14), tampon);
}

#[test]
fn une_reponse_vide() {
    assert_eq!(lire(&composer(0, &[])), Ok(Reponse::default()));
    // Aucun résultat demandé : le total reste.
    assert_eq!(lire(&composer(9, &[])).unwrap().total, 9);
}

#[test]
fn ce_que_l_index_ne_connait_pas() {
    let inconnu = |drapeaux| Resultat {
        drapeaux,
        taille: -1,
        date: u64::MAX,
        attributs: u32::MAX,
        ..resultat(r"D:\a")
    };
    let lu = lire(&composer(2, &[inconnu(0), inconnu(1)]))
        .unwrap()
        .trouves;
    assert_eq!((lu[0].taille, lu[0].attributs), (None, 0));
    assert_eq!((lu[1].taille, lu[1].attributs), (None, attr::DOSSIER));
    assert_eq!((lu[0].modifie_ms, lu[0].modifie), date_locale(0));
}

#[test]
fn une_reponse_tronquee_a_chaque_octet_est_abimee() {
    let entiere = composer(2, &[resultat(r"D:\un.txt"), dossier(r"D:\deux")]);
    assert_eq!(lire(&entiere).unwrap().trouves.len(), 2);
    for fin in 0..entiere.len() {
        assert_eq!(lire(&entiere[..fin]), Err(Erreur::Abime), "{fin} octets");
    }
}

#[test]
fn un_nombre_faux_abime_la_reponse() {
    let juste = composer(2, &[resultat(r"D:\un"), resultat(r"D:\deux")]);
    let longueur = juste.len() as u32;
    // Le nombre de résultats : plus que le total, plus que la place, démesuré.
    for nombre in [3, 1000, u32::MAX] {
        assert_eq!(
            lire(&avec(&juste, 4, nombre)),
            Err(Erreur::Abime),
            "{nombre}"
        );
        let total_aussi = avec(&avec(&juste, 4, nombre), 0, nombre);
        assert_eq!(lire(&total_aussi), Err(Erreur::Abime), "{nombre}");
    }
    // La place d'un résultat, hors du tampon ou à sa fin.
    for place in [longueur, longueur - 3, u32::MAX, u32::MAX - 3] {
        assert_eq!(
            lire(&avec(&juste, 24, place)),
            Err(Erreur::Abime),
            "{place}"
        );
    }
    // La longueur du chemin du premier (les données suivent l'en-tête et deux fiches de 8 octets).
    for longueur in [6, 1 << 20, 1 << 31, u32::MAX] {
        assert_eq!(
            lire(&avec(&juste, 36, longueur)),
            Err(Erreur::Abime),
            "{longueur}"
        );
    }
}

#[test]
fn un_champ_absent_ou_de_trop_abime_la_reponse() {
    let juste = composer(1, &[resultat(r"D:\un")]);
    for champs in [0, 0x4, 0x54, 0x114, 0x155, 0x1154] {
        assert_eq!(
            lire(&avec(&juste, 12, champs)),
            Err(Erreur::Abime),
            "{champs:x}"
        );
    }
}

#[test]
fn des_resultats_qui_partagent_leurs_donnees_abiment_la_reponse() {
    // Sinon, un petit message ferait réserver le carré de sa taille.
    let mut tampon = composer(
        3,
        &[resultat(r"D:\un"), resultat(r"D:\un"), resultat(r"D:\un")],
    );
    let premiere = 20 + 3 * 8;
    tampon = avec(&avec(&tampon, 32, premiere), 40, premiere);
    tampon.truncate(tampon.len() - 40);
    assert_eq!(lire(&tampon), Err(Erreur::Abime));
}

#[test]
fn une_unite_isolee_est_gardee() {
    let mut casse = resultat(r"D:\a");
    casse.chemin.push(0xD800);
    let attendu = PathBuf::from(OsString::from_wide(&casse.chemin));
    let lu = lire(&composer(1, &[casse])).unwrap();
    assert_eq!(lu.trouves[0].chemin, attendu);
}

#[test]
fn une_racine_de_disque_n_est_jamais_rendue() {
    let racine = |chemin| Resultat {
        drapeaux: 3,
        ..dossier(chemin)
    };
    // Sans le drapeau non plus, ni ce qui n'est pas un chemin entier : joint au dossier montré, il en
    // désignerait un autre.
    let tous = [
        racine("C:"),
        resultat("C:"),
        resultat(r"C:\"),
        resultat("C:a"),
        resultat("a.txt"),
        resultat(""),
        resultat(r"C:\a"),
    ];
    let lu = lire(&composer(9, &tous)).unwrap();
    assert_eq!(lu.total, 9);
    assert_eq!(lu.trouves.len(), 1);
    assert_eq!(lu.trouves[0].chemin, PathBuf::from(r"C:\a"));
}

#[test]
fn un_zero_dans_un_chemin_abime_la_reponse() {
    assert_eq!(
        lire(&composer(1, &[resultat("D:\\a\0b")])),
        Err(Erreur::Abime)
    );
}

proptest! {
    #![proptest_config(reglages(4096))]

    #[test]
    fn des_octets_quelconques_ne_font_jamais_paniquer(octets in vec(any::<u8>(), 0..200)) {
        let _ = lire(&octets);
    }

    /// Une réponse juste dont quelques octets changent : l'en-tête reste souvent bon.
    #[test]
    fn une_reponse_alteree_ne_fait_jamais_paniquer(
        chemins in vec("[a-c\\\\]{0,6}", 0..4),
        alteres in vec((any::<prop::sample::Index>(), any::<u8>()), 0..4),
    ) {
        let resultats: Vec<_> = chemins.iter().map(|c| resultat(&format!(r"D:\{c}"))).collect();
        let mut tampon = composer(chemins.len() as u32, &resultats);
        for (place, octet) in alteres {
            let place = place.index(tampon.len());
            tampon[place] = octet;
        }
        if let Ok(reponse) = lire(&tampon) {
            prop_assert!(reponse.trouves.iter().all(|t| t.chemin.is_absolute()));
        }
    }

    #[test]
    fn une_reponse_juste_se_relit(chemins in vec("[a-cé😀 ]{1,6}", 0..6)) {
        let resultats: Vec<_> = chemins.iter().map(|c| resultat(&format!(r"D:\{c}"))).collect();
        let lu = lire(&composer(chemins.len() as u32, &resultats)).unwrap();
        let attendus = chemins.iter().map(|c| PathBuf::from(format!(r"D:\{c}")));
        prop_assert!(lu.trouves.iter().map(|t| t.chemin.clone()).eq(attendus));
    }
}
