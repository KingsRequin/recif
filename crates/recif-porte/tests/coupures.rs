//! Où Récif coupe ses textes, avec les données réduites de `.cargo/icu/mod.rs` : les mêmes paquets et les mêmes
//! constructeurs que ceux par lesquels Slint passe (`parley_engine`).

use icu_segmenter::options::{LineBreakOptions, WordBreakInvariantOptions};
use icu_segmenter::{LineSegmenter, WordSegmenter};

/// Les morceaux de `texte` entre les `coupures`, qui comprennent son début et sa fin.
fn morceaux(texte: &str, coupures: impl Iterator<Item = usize>) -> Vec<&str> {
    let coupures: Vec<usize> = coupures.collect();
    coupures.windows(2).map(|c| &texte[c[0]..c[1]]).collect()
}

/// Ce qui ne se sépare pas quand `texte` passe à la ligne.
fn lignes(texte: &str) -> Vec<&str> {
    let decoupe = LineSegmenter::new_dictionary(LineBreakOptions::default());
    morceaux(texte, decoupe.segment_str(texte))
}

fn mots(texte: &str) -> Vec<&str> {
    let decoupe = WordSegmenter::new_dictionary(WordBreakInvariantOptions::default());
    morceaux(texte, decoupe.segment_str(texte))
}

#[test]
fn le_francais_se_coupe_comme_il_faut() {
    // Ni un deux-points, ni un guillemet fermant ne commence une ligne ; un guillemet ouvrant n'en finit aucune.
    assert_eq!(
        lignes("L’été, aujourd'hui : 12\u{a0}500\u{a0}€ « à\u{a0}l’œil », peut-être…"),
        [
            "L’été, ",
            "aujourd'hui : ",
            "12\u{a0}500\u{a0}€ ",
            "« à\u{a0}l’œil », ",
            "peut-",
            "être…"
        ]
    );
    assert_eq!(
        mots("L’été, aujourd'hui : 1,5 cœur"),
        [
            "L’été",
            ",",
            " ",
            "aujourd'hui",
            " ",
            ":",
            " ",
            "1,5",
            " ",
            "cœur"
        ]
    );
}

#[test]
fn les_lignes_des_autres_ecritures_se_coupent_aussi() {
    // Le thaï n'a pas d'espaces : son dictionnaire reste.
    assert_eq!(lignes("ภาษาไทยภาษาไทย"), ["ภาษา", "ไทย", "ภาษา", "ไทย"]);
    // Le chinois et le japonais passent à la ligne entre deux signes, jamais avant une ponctuation.
    assert_eq!(lignes("中文文本。"), ["中", "文", "文", "本。"]);
    assert_eq!(lignes("ひらがな"), ["ひ", "ら", "が", "な"]);
}

/// Le dictionnaire chinois et japonais, 2 Mo, n'est pas dans l'exe : aucun mot ne s'y trouve.
#[test]
fn le_dictionnaire_chinois_est_ecarte() {
    assert_eq!(mots("中文文本测试"), ["中文文本测试"]);
}
