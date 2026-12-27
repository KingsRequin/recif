//! Un nom de fichier s'écrit dans toutes les langues : aucun caractère courant ne sort vide
//! quand une police de Windows l'a, celle de Récif ne portant que l'alphabet latin.

use super::*;
use slint::fontique_012::fontique;

/// Des caractères courants par écriture, séparés par des espaces.
const ECRITURES: &[(&str, &str)] = &[
    (
        "chinois simplifié",
        "会 议 记 录 预 这 长 检 查 间 缩 称 时 仍 显 们 么 个 说 发 图 鸡 龙",
    ),
    (
        "chinois traditionnel",
        "體 灣 廣 這 麼 個 們 縣 龍 嘅 冇 咗 喺 𠝹 㗎",
    ),
    ("japonais", "桜 駅 働 込 円 々 あ ア ー 。 「 ｶ 𠮷 髙"),
    ("coréen", "한 글 뷁 ㄱ 漢"),
    ("arabe", "ع ر ب ة پ گ ٹ ۴"),
    ("thaï", "ก ฮ ที่ ๙ ฿"),
    ("emoji", "😀 🎉 ❤️ 👨‍👩‍👧 🇫🇷 👍🏽 🥹 ☀️ 1️⃣"),
    ("autres alphabets", "Ω Ж ế א अ த ক ქ Ա አ ខ ລ"),
    (
        "signes",
        "→ ⇒ ★ ☆ ✓ ✗ ✔ ✖ ⚠ ⚡ ▶ ☎ ① ♥ ♪ № ™ ∞ ≠ ■ ◆ 〒 ※ ♀ ⌘ ⠿",
    ),
];

/// Le nom des lignes de la liste, à l'échelle 1 : la première, leur pas, et les colonnes où se
/// dessine ce qui suit « a100 » (la lettre garde un nom arabe ou hébreu de gauche à droite).
const PREMIERE_LIGNE: u32 = 123;
const PAS: u32 = 30;
const APRES_LE_NUMERO: std::ops::Range<u32> = 139..200;
/// Les lignes d'une image.
const PAR_IMAGE: usize = 40;

/// Ceux de `caracteres` qui sortent vides dans la liste, un fichier chacun.
fn vides<'a>(essai: &Essai, caracteres: &[&'a str]) -> Vec<&'a str> {
    let mut vides = Vec::new();
    for (n, page) in caracteres.chunks(PAR_IMAGE).enumerate() {
        let noms: Vec<String> = page
            .iter()
            .enumerate()
            .map(|(i, c)| format!("\"a{} {c}\"", i + 100))
            .collect();
        let nom = format!("ecritures-{n}");
        let hauteur = PREMIERE_LIGNE + PAS * (PAR_IMAGE as u32 + 3);
        let contenu = format!("fichiers = [{}]\n", noms.join(", "));
        let image = essai.image(
            &essai.scenario_de(&nom, (900, hauteur), &contenu),
            &format!("{nom}.png"),
        );
        for (i, c) in page.iter().enumerate() {
            let haut = PREMIERE_LIGNE + PAS * i as u32;
            let fond = image.pixel(APRES_LE_NUMERO.end, haut + PAS / 2);
            let encre = (haut + 3..haut + PAS - 3)
                .any(|y| APRES_LE_NUMERO.clone().any(|x| image.pixel(x, y) != fond));
            if !encre {
                vides.push(*c);
            }
        }
    }
    vides
}

/// Les polices de Windows qui portent tous les caractères de `texte`.
fn polices_de_windows(texte: &str) -> Vec<String> {
    let mut polices = fontique::Collection::new(fontique::CollectionOptions::default());
    let mut sources = fontique::SourceCache::default();
    let familles: Vec<String> = polices.family_names().map(str::to_owned).collect();
    familles
        .into_iter()
        .filter(|famille| {
            let mut a_tout = false;
            let mut requete = polices.query(&mut sources);
            requete.set_families([famille.as_str()]);
            requete.matches_with(|police| {
                a_tout = police.charmap().is_some_and(|table| {
                    texte.chars().all(|c| table.map(c).is_some_and(|g| g != 0))
                });
                fontique::QueryStatus::Stop
            });
            a_tout
        })
        .collect()
}

#[test]
fn aucun_caractere_courant_ne_sort_vide() {
    let essai = Essai::nouveau();
    let caracteres: Vec<&str> = ECRITURES
        .iter()
        .flat_map(|(_, liste)| liste.split(' '))
        .collect();
    let trous: Vec<String> = vides(&essai, &caracteres)
        .into_iter()
        .filter_map(|c| {
            let polices = polices_de_windows(c);
            let (ecriture, _) = ECRITURES
                .iter()
                .find(|(_, l)| l.split(' ').any(|x| x == c))?;
            (!polices.is_empty()).then(|| format!("{c} ({ecriture}) : {}", polices.join(", ")))
        })
        .collect();
    assert!(trous.is_empty(), "sortis vides :\n{}", trous.join("\n"));
}

#[test]
fn un_caractere_sans_police_sort_vide() {
    // Le témoin de l'essai précédent : U+0378 n'est attribué à rien, aucune police ne l'a.
    let essai = Essai::nouveau();
    assert_eq!(vides(&essai, &["a", "\u{378}", "b"]), ["\u{378}"]);
}
