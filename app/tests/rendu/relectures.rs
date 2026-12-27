//! Ce qui se passe entre un geste sur un résultat et la fin de sa relecture : le bouton lâché, un autre
//! choix, un autre onglet, un disque qui se tait.

use super::*;

/// « tri » trouve partout ces deux fichiers, dans cet ordre ; le premier est choisi.
const DEBUT: &str = r#"everything = true
relectures_retenues = true
fichiers = ["tri.png:40", "tri.txt:12"]
gestes = [{ touche = "F", ctrl = true, maj = true }, { saisie = "tri" }, { touche = "Bas" }"#;
const PREMIERE: &str = "[120.0, 178.0]";
const SECONDE: &str = "[120.0, 208.0]";
const RELUS: &str = "{ relus = true }";
const TROP_TARD: &str = "{ relus = false }";
const MAJ_SUPPR: &str = r#"{ touche = "Suppr", maj = true }"#;
/// « Supprimer », dans la boîte.
const CONFIRMER: &str = r#"{ attendre = 500 }, { touche = "Tab" }, { touche = "Entree" }"#;

fn rendre(gestes: &[&str]) -> (Image, String) {
    rendre_dans(&Essai::nouveau(), gestes)
}

/// Dans un même essai, le chemin affiché est le même : deux images se comparent.
fn rendre_dans(essai: &Essai, gestes: &[&str]) -> (Image, String) {
    let contenu = format!("{DEBUT}, {}]", gestes.join(", "));
    let scenario = essai.scenario_de("relectures", (900, 400), &contenu);
    let rendu = essai.rendre(&scenario, "relectures.png", &[]);
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

/// Appuyer là, puis s'éloigner au-delà du seuil.
fn glisser(ligne: &str) -> String {
    format!("{{ appui = {ligne} }}, {{ survol = [160.0, 193.0] }}")
}

#[test]
fn un_glisser_ne_part_que_du_meme_appui() {
    let lacher = "{ relache = [160.0, 193.0] }";
    let (premiere, seconde) = (glisser(PREMIERE), glisser(SECONDE));
    let appuyer = format!("{{ appui = {SECONDE} }}");
    let partis = |gestes: &[&str]| -> Vec<String> {
        let journal = rendre(gestes).1;
        let partis = (journal.lines()).filter(|l| l.contains("Glisser fictif"));
        partis.map(str::to_owned).collect()
    };
    let tenu = partis(&[&premiere, RELUS]);
    assert!(tenu.len() == 1 && tenu[0].contains("tri.png"), "{tenu:?}");
    let lache = partis(&[&premiere, lacher, RELUS]);
    assert!(lache.is_empty(), "lâché : {lache:?}");
    let ailleurs = partis(&[&premiere, lacher, &appuyer, RELUS]);
    assert!(
        ailleurs.is_empty(),
        "lâché, puis un autre appui : {ailleurs:?}"
    );
    let autre_onglet = partis(&[&premiere, r#"{ touche = "t", ctrl = true }"#, RELUS]);
    assert!(
        autre_onglet.is_empty(),
        "tenu, mais un autre onglet : {autre_onglet:?}"
    );
    // Le second appui glisse le sien, et lui seul.
    let second = partis(&[&premiere, lacher, &seconde, RELUS]);
    assert!(
        second.len() == 1 && second[0].contains("tri.txt"),
        "{second:?}"
    );
}

/// La seule opération qui ne s'annule pas : le moindre changement sous les yeux, et la boîte ne s'ouvre pas.
#[test]
fn maj_suppr_abandonne_si_le_regard_a_change() {
    let supprimes = |change: &[&str]| {
        let gestes = [&[MAJ_SUPPR], change, &[RELUS, CONFIRMER]].concat();
        operations(&rendre(&gestes).1).len()
    };
    assert_eq!(supprimes(&[]), 1);
    // Un élément y est choisi chaque fois : sans la garde, la boîte s'ouvrirait sur lui.
    let changes = [
        r#"{ touche = "Bas" }"#,
        r#"{ touche = "t", ctrl = true }, { choisir = "tri.txt" }"#,
        r#"{ touche = "F10" }, { touche = "Tab" }, { choisir = "tri.txt" }"#,
    ];
    assert_eq!(changes.map(|change| supprimes(&[change])), [0, 0, 0]);
    for change in changes {
        let essai = Essai::nouveau();
        let sans = rendre_dans(&essai, &[change]).0;
        let avec = rendre_dans(&essai, &[MAJ_SUPPR, change, RELUS]).0;
        assert!(
            avec.pixels == sans.pixels,
            "{change} : la boîte s'est ouverte"
        );
    }
}

/// Sans réponse du disque, rien ne s'efface pour de bon ; la corbeille, elle, s'en remet à Windows.
#[test]
fn un_disque_muet_retient_maj_suppr_seulement() {
    let essai = Essai::nouveau();
    let (image, journal) = rendre_dans(&essai, &[MAJ_SUPPR, TROP_TARD, CONFIRMER]);
    assert!(operations(&journal).is_empty());
    assert!(
        image.pixels != rendre_dans(&essai, &[CONFIRMER]).0.pixels,
        "un avis le dit"
    );
    let journal = rendre(&[r#"{ touche = "Suppr" }"#, TROP_TARD]).1;
    assert_eq!(operations(&journal).len(), 1);
}
