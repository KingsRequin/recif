//! L'ordre des noms de Récif face à celui de Windows (R954).

use recif_core::tri::comparer_naturel;
use windows::Win32::UI::Shell::StrCmpLogicalW;
use windows::core::HSTRING;

/// Des noms ordinaires, sans « - » ni « ' » (Windows les ignore presque) ni zéro de tête (il range
/// « a01 » avant « a1 »).
const NOMS: &str = "\
#1|$a|$Recycle.Bin|(a)|(1) image.png|.git|.gitignore|.config|[x]|[2026] budget.xlsx|_a|_archives|~x|~$rapport.docx|\
{modele}.txt|@types|!important.txt|%temp%|&co|1a|1.txt|2.txt|10.txt|100 photos|3D|7zip.exe|2026|2026.12.24|\
a b|a.b|a.txt|a+b|a=b|a,b|a;b|a_b|a@b|a#b|a&b|a(b)|a[b]|a{b}|a~b|a!b|a$b|a%b|a^b|a`b|ab|a1b|a2|a10|\
c|c (2).txt|c (10).txt|c 1.txt|c.txt|c_1.txt|c1.txt|c2.txt|C10.txt|ca.txt|c++|c++ 2.txt|c=1|\
IMG_383.jpg|IMG_1608.jpg|img_608 (1).png|IMG 5.png|image.png|image2.png|image10.png|image 3.png|\
été 2026.jpg|été.png|étage.txt|etude.pdf|Écran 2.png|Écran 10.png|ecran.txt|zèbre.gif|Zoo|zoo 2|\
Cargo.toml|Cargo.lock|CLAUDE.md|LISEZMOI|LISEZMOI.txt|main.rs|main_2.rs|mod.rs|\
Nouveau dossier|Nouveau dossier (2)|Nouveau dossier (10)|Nouveau document texte.txt|\
rapport v1.2.docx|rapport v1.10.docx|rapport v2.docx|rapport.docx|rapport_final.docx|rapport+annexes.zip|\
Saison 1|Saison 2|Saison 10|Saison 2 (VF)|S1E2.mkv|S1E10.mkv|S2E1.mkv|x99999999999|x100000000000|\
かき|がき|あかき|あがき";

#[test]
fn les_noms_ordinaires_se_rangent_comme_dans_windows() {
    let noms: Vec<&str> = NOMS.split('|').collect();
    assert!(noms.len() >= 100, "{} noms", noms.len());
    let mut ecarts = Vec::new();
    for (i, a) in noms.iter().enumerate() {
        for b in &noms[i + 1..] {
            // SAFETY: deux chaînes finies par un zéro, vivantes pendant l'appel.
            let windows = unsafe { StrCmpLogicalW(&HSTRING::from(*a), &HSTRING::from(*b)) };
            let ici = comparer_naturel(a, b);
            if ici != windows.cmp(&0) {
                ecarts.push(format!(
                    "{a:?} et {b:?} : {ici:?} ici, {windows} chez Windows"
                ));
            }
        }
    }
    assert!(
        ecarts.is_empty(),
        "{} écarts\n{}",
        ecarts.len(),
        ecarts.join("\n")
    );
}
