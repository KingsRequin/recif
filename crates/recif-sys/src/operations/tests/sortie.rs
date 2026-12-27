//! Ce qui sort de la corbeille vers un autre programme garde son nom : les éléments d'une fausse corbeille, au
//! fond du dossier de l'essai, déposés sur la cible de dépôt que le shell donne au dossier d'arrivée, celle de
//! l'Explorateur. Ni souris, ni presse-papiers, et aucune fenêtre à l'écran (`bureau.rs`).

use recif_core::corbeille::fiche_de;
use recif_core::depot::EffetsDepot;
use recif_core::noms::noms_distincts;
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{IBindCtx, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT, IDropTarget};
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::UI::Shell::{BHID_SFObject, IShellFolder};

use super::bureau::sur_un_bureau_a_part;
use super::jetes::jeter;
use super::*;
use crate::com::OleSta;
use crate::corbeille::effacer_la_fiche_du_parti;
use crate::donnees::{donnees_a_glisser, donnees_de_fichiers, lire_fichiers, nommees};
use crate::essais::pomper;

/// Dépose `donnees` dans `dossier` comme l'Explorateur, et attend que `fini` : le shell travaille sur un fil à
/// lui, dont rien n'annonce la fin.
fn deposer(donnees: &IDataObject, dossier: &Path, effet: EffetsDepot, fini: impl Fn() -> bool) {
    let element = element_du_shell(dossier).expect("le dossier d'arrivée");
    let effets = || DROPEFFECT(effet.0);
    // SAFETY: OLE est initialisé sur ce fil ; objets valides, effets vivants pendant les appels.
    unsafe {
        let dossier: IShellFolder =
            (element.BindToHandler(None::<&IBindCtx>, &BHID_SFObject)).unwrap();
        let cible: IDropTarget = dossier.CreateViewObject(HWND::default()).unwrap();
        let point = POINTL::default();
        (cible.DragEnter(donnees, MK_LBUTTON, point, &mut effets())).unwrap();
        (cible.DragOver(MK_LBUTTON, point, &mut effets())).unwrap();
        (cible.Drop(donnees, MK_LBUTTON, point, &mut effets())).unwrap();
    }
    let limite = Instant::now() + GARDE_FOU;
    while !fini() {
        assert!(Instant::now() < limite, "le dépôt ne finit pas en 30 s");
        pomper();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Dépose `relatifs`, jetés, par le glisser et par le presse-papiers, copiés et déplacés ; ils arrivent sous
/// les noms `attendus`. Un dossier finit par `\\` ; un contenu dit son propre chemin.
fn sortent_sous(relatifs: &[&str], attendus: &[&str]) {
    let _ole = OleSta::initialiser().unwrap();
    let origine = |relatif: &&str| {
        let nom = Path::new(relatif).file_name().unwrap().to_owned();
        (nom, relatif.ends_with('\\'))
    };
    let origines = noms_distincts(&relatifs.iter().map(origine).collect::<Vec<_>>());
    // Avant tout dépôt : deux noms égaux ouvriraient une question de Windows.
    assert_eq!(origines, attendus);
    for effet in [EffetsDepot::COPIE, EffetsDepot::DEPLACEMENT] {
        for glisse in [true, false] {
            let t = essai();
            let jete = |(rang, relatif): (usize, &&str)| {
                let extension = Path::new(relatif).extension().unwrap_or_default();
                let code = Path::new(&format!("ABCDE{rang}")).with_extension(extension);
                let code = code.to_str().unwrap();
                jeter_la_ligne(&t, code, relatif)
            };
            let contenus: Vec<PathBuf> = relatifs.iter().enumerate().map(jete).collect();
            let donnees = match glisse {
                true => donnees_a_glisser(&contenus, &origines).unwrap(),
                false => nommees(donnees_de_fichiers(&contenus, effet), &origines).unwrap(),
            };
            // Récif, lui, y relit ses propres éléments jetés ; les autres programmes aussi.
            let lus = lire_fichiers(&donnees).unwrap().unwrap();
            assert_eq!(lus.chemins, contenus);
            assert!(!lus.d_ailleurs);

            let arrivee = t.dossier("arrivée");
            let copie = effet == EffetsDepot::COPIE;
            deposer(&donnees, &arrivee, effet, || {
                let partis = copie || contenus.iter().all(|c| !c.exists());
                partis && noms(&arrivee).len() == relatifs.len()
            });
            let quoi = format!("{effet:?}, glissé : {glisse}");
            assert_eq!(
                noms(&arrivee),
                attendus.iter().map(OsString::from).collect(),
                "{quoi}"
            );
            for ((contenu, attendu), relatif) in contenus.iter().zip(attendus).zip(relatifs) {
                let arrive = arrivee.join(attendu);
                let lu = match relatif.ends_with('\\') {
                    true => arrive.join("dedans.txt"),
                    false => arrive,
                };
                assert_eq!(fs::read_to_string(lu).unwrap(), *relatif, "{quoi}");
                // Le shell ne touche pas à la fiche d'un contenu qu'il emporte : Récif l'efface.
                let fiche = fiche_de(contenu).unwrap();
                assert!(fiche.exists(), "{quoi}");
                assert_eq!(effacer_la_fiche_du_parti(contenu), !copie, "{quoi}");
                assert_eq!(fiche.exists(), copie, "{quoi}");
            }
        }
    }
}

/// Le contenu `$R<code>` de `relatif`, dans la fausse corbeille de l'essai.
fn jeter_la_ligne(t: &Essai, code: &str, relatif: &str) -> PathBuf {
    let origine = t.chemin(relatif.trim_end_matches('\\'));
    let jete = jeter(t, code, &origine, relatif);
    if relatif.ends_with('\\') {
        fs::remove_file(&jete).unwrap();
        fs::create_dir(&jete).unwrap();
        fs::write(jete.join("dedans.txt"), relatif).unwrap();
    }
    jete
}

const ICI: &str = "operations::tests::sortie";

/// Un nom qui n'est plus celui d'un essai ne passe pas pour un essai réussi.
#[test]
#[should_panic(expected = "aucun_essai_de_ce_nom, code 0")]
fn un_essai_introuvable_ne_passe_pas() {
    sur_un_bureau_a_part("aucun_essai_de_ce_nom", || {});
}

#[test]
fn des_fichiers_et_un_dossier_gardent_leur_nom_dans_l_explorateur() {
    let essai = "des_fichiers_et_un_dossier_gardent_leur_nom_dans_l_explorateur";
    sur_un_bureau_a_part(&format!("{ICI}::{essai}"), || {
        let relatifs = [
            r"a\essai-récif é;2.txt",
            r"a\sans extension",
            "a\\un dossier\\",
        ];
        let attendus = ["essai-récif é;2.txt", "sans extension", "un dossier"];
        sortent_sous(&relatifs, &attendus);
    });
}

#[test]
fn deux_elements_de_meme_nom_arrivent_tous_les_deux() {
    let essai = "deux_elements_de_meme_nom_arrivent_tous_les_deux";
    sur_un_bureau_a_part(&format!("{ICI}::{essai}"), || {
        let relatifs = [r"a\x.txt", r"b\X.TXT", r"c\x (2).txt", "a\\d\\", "b\\d\\"];
        let attendus = ["x.txt", "X (3).TXT", "x (2).txt", "d", "d (2)"];
        sortent_sous(&relatifs, &attendus);
    });
}
