//! L'avis gardé d'une copie où il manque quelque chose : il a sa ligne, au-dessus de la barre, qui dit tout le reste comme sans lui.

use super::*;

/// L'écart au bas de la fenêtre, et le trait de la carte.
const SOUS_LA_BARRE: u32 = 9;
const MANQUE: &str = r#"{ manque = "4 éléments copiés ici. 2 éléments n'ont pas pu être copiés : « serveur.toml », ce lieu en refuse l'accès. 1 dossier est incomplet.", manquants = [["serveur.toml", "Ce lieu en refuse l'accès."]] }"#;

/// Large, étroite, au plus étroit : la sélection, un avis passager et une opération se montrent au même pixel, avec lui ou sans.
#[test]
fn un_avis_garde_ne_cache_rien_de_la_barre() {
    let essai = Essai::nouveau();
    for (largeur, hauteur_de_la_barre) in [(1280, 40), (1000, 40), (640, 77)] {
        for (nom, geste) in [
            ("choix", r#"{ choisir = "notes.txt" }"#),
            ("avis", r#"{ avis = "Texte copié." }"#),
            (
                "operation",
                r#"{ operation = "Copie de 12 éléments", genre = "copie", part = 0.4, autres = 0 }"#,
            ),
        ] {
            let gestes = format!("{}, {geste}", taille(largeur, 400));
            let sans = essai.apres(&format!("{nom}-{largeur}"), &gestes);
            let gestes = format!("{}, {MANQUE}, {geste}", taille(largeur, 400));
            let avec = essai.apres(&format!("{nom}-{largeur}-garde"), &gestes);
            let barre = |image: &Image| {
                let bas = image.hauteur - SOUS_LA_BARRE;
                image.bande(bas - hauteur_de_la_barre, bas).to_vec()
            };
            assert!(barre(&avec) == barre(&sans), "{nom} à {largeur} px");
            assert!(
                avec.pixels != sans.pixels,
                "{nom} à {largeur} px : aucun avis"
            );
        }
    }
}
