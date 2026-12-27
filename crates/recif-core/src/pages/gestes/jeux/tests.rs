use super::super::super::jeux::tests::{montres, releve, trois};
use super::super::super::tests::liste;
use super::super::{Defait, GesteDePage};
use super::*;
use crate::chemin::REPLIS;
use crate::citation::citer;
use crate::noms_suivis::Deplacements;

const AUBE: &str = r"D:\S\Aube";
const BRUME: &str = r"D:\S\Brume";
const CIME: &str = r"D:\S\Cime";

/// Une page avec un jeu ajouté à la main, « Zone », parmi trois trouvés.
fn quatre() -> Pages {
    let mut pages = Pages::default();
    let zone = Element::nouveau(r"E:\Zone", true);
    pages.ajouter_des_jeux(&trois(), [zone]).expect("un ajout");
    pages
}

fn defaire(pages: &mut Pages, geste: GesteDeJeux) -> Defait {
    pages.defaire(GesteDePage::Jeux(geste))
}

#[test]
fn suppr_masque_un_jeu_trouve_et_retire_un_jeu_ajoute() {
    let depart = quatre();
    let mut pages = depart.clone();
    let geste = pages
        .ecarter_des_jeux(&trois(), &liste(&[r"d:\s\aube", r"E:\Zone"]))
        .unwrap();
    assert_eq!(geste.ecartes(), (1, 1));
    assert_eq!(montres(&pages, &trois()), ["(Aube)", "Brume", "Cime"]);
    // Masqué par son magasin et son identifiant, il le reste dans un autre dossier.
    let ailleurs = releve(&[("30", "Aube", r"E:\T\Aube")]);
    assert_eq!(montres(&pages, &ailleurs), ["(Aube)"]);
    let encore = pages.ecarter_des_jeux(&trois(), &liste(&[AUBE]));
    assert_eq!(encore, None, "déjà masqué");
    assert_eq!(defaire(&mut pages, geste.clone()), Defait::Fait);
    assert_eq!(pages, depart);
    assert_eq!(defaire(&mut pages, geste), Defait::DejaFait);
}

#[test]
fn un_jeu_ajoute_que_son_magasin_connait_se_masque_aussi() {
    let mut pages = Pages::default();
    let aube = Element::nouveau(AUBE, true);
    // Déjà là, trouvé : il n'y a rien à ajouter.
    assert_eq!(pages.ajouter_des_jeux(&trois(), [aube.clone()]), None);
    pages.ajouter_des_jeux(&Releve::default(), [aube]).unwrap();
    let depart = pages.clone();
    let geste = pages.ecarter_des_jeux(&trois(), &liste(&[AUBE])).unwrap();
    assert_eq!(geste.ecartes(), (1, 0));
    assert_eq!(montres(&pages, &trois()), ["(Aube)", "Brume", "Cime"]);
    assert_eq!(defaire(&mut pages, geste), Defait::Fait);
    assert_eq!(pages, depart);
}

#[test]
fn un_jeu_masque_se_remontre_ou_s_ajoute_de_nouveau() {
    let mut pages = Pages::default();
    pages
        .ecarter_des_jeux(&trois(), &liste(&[AUBE, CIME]))
        .unwrap();
    let masques = pages.clone();
    let retour = pages
        .remontrer_des_jeux(&trois(), &liste(&[AUBE, BRUME]))
        .unwrap();
    assert_eq!(montres(&pages, &trois()), ["Aube", "Brume", "(Cime)"]);
    let retour = GesteDePage::Jeux(retour);
    assert_eq!(retour.libelle().defini(), "le retour de 1 jeu masqué");
    assert_eq!(pages.defaire(retour), Defait::Fait);
    assert_eq!(pages, masques);
    let ajout = pages
        .ajouter_des_jeux(&trois(), [Element::nouveau(CIME, true)])
        .unwrap();
    assert_eq!(ajout.arrives(), 1);
    assert_eq!(montres(&pages, &trois()), ["(Aube)", "Brume", "Cime"]);
    assert_eq!(defaire(&mut pages, ajout), Defait::Fait);
    assert_eq!(pages, masques);
}

#[test]
fn un_jeu_se_nomme_et_se_regle_et_chaque_reglage_se_defait_seul() {
    let mut pages = Pages::default();
    let aube = Path::new(AUBE);
    let nom = pages.nommer_un_jeu(&trois(), aube, " Mon aube ").unwrap();
    assert_eq!(montres(&pages, &trois()), ["Brume", "Cime", "Mon aube"]);
    let sauvegardes = Reglage::Sauvegardes(Some(r"C:\Parties".into()));
    let choix = pages
        .regler_un_jeu(&trois(), aube, sauvegardes.clone())
        .unwrap();
    assert_eq!(pages.regler_un_jeu(&trois(), aube, sauvegardes), None);
    let image = Reglage::Image(Some(r"C:\Images\a.png".into()));
    let image = pages.regler_un_jeu(&trois(), aube, image).unwrap();
    assert_eq!(
        choix.libelle().defini(),
        format!(
            "le choix du dossier des sauvegardes de {}",
            citer("Mon aube")
        )
    );
    // Dans un autre ordre que celui des gestes.
    assert_eq!(defaire(&mut pages, nom), Defait::Fait);
    let reglages = pages.jeux(&trois())[0].reglages.clone();
    assert_eq!(
        reglages.sauvegardes.as_deref(),
        Some(Path::new(r"C:\Parties"))
    );
    assert_eq!(montres(&pages, &trois())[0], "Aube");
    assert_eq!(defaire(&mut pages, image), Defait::Fait);
    assert_eq!(defaire(&mut pages, choix), Defait::Fait);
    assert_eq!(pages.jeux(&trois())[0].reglages.sauvegardes, None);
    // Le nom du magasin, ou rien : rien ne s'écrit.
    let mut neuves = Pages::default();
    for saisie in ["", "  ", "Aube"] {
        assert_eq!(neuves.nommer_un_jeu(&trois(), aube, saisie), None);
    }
    let parti = Path::new(r"D:\S\Parti");
    assert_eq!(neuves.nommer_un_jeu(&trois(), parti, "x"), None);
    assert_eq!(neuves, Pages::default());
}

#[test]
fn ranger_un_jeu_part_de_l_ordre_montre_et_le_retient() {
    let depart = quatre();
    let mut pages = depart.clone();
    let geste = pages
        .ranger_les_jeux(
            &trois(),
            &liste(&[r"E:\Zone"]),
            Some(Path::new(BRUME)),
            None,
        )
        .unwrap();
    assert_eq!(pages.ordre_des_jeux(), OrdreDesFiches::Choisi);
    assert_eq!(montres(&pages, &trois()), ["Aube", "Zone", "Brume", "Cime"]);
    // Un jeu installé depuis va à la fin, même si son nom vient avant.
    let plus = releve(&[
        ("30", "Aube", AUBE),
        ("20", "Brume", BRUME),
        ("10", "Cime", CIME),
        ("5", "Abri", r"D:\S\Abri"),
    ]);
    assert_eq!(
        montres(&pages, &plus),
        ["Aube", "Zone", "Brume", "Cime", "Abri"]
    );
    // Par nom, puis de nouveau dans l'ordre choisi : il n'est pas perdu.
    let tri = pages.trier_les_jeux(OrdreDesFiches::ParNom).unwrap();
    assert_eq!(pages.trier_les_jeux(OrdreDesFiches::ParNom), None);
    assert_eq!(montres(&pages, &trois())[1], "Brume");
    assert_eq!(defaire(&mut pages, tri), Defait::Fait);
    assert_eq!(montres(&pages, &trois())[1], "Zone");
    assert_eq!(defaire(&mut pages, geste), Defait::Fait);
    assert_eq!(pages, depart);
}

#[test]
fn ranger_au_meme_endroit_ne_change_rien() {
    let mut pages = Pages::default();
    let ranger = |pages: &mut Pages, devant: Option<&str>, jeu: &str, tenue| {
        let devant = devant.map(Path::new);
        pages.ranger_les_jeux(&trois(), &liste(&[jeu]), devant, Some(tenue))
    };
    assert_eq!(ranger(&mut pages, Some(BRUME), AUBE, false), None);
    assert_eq!(ranger(&mut pages, None, CIME, false), None);
    assert_eq!(pages, Pages::default());
    // Deux pas du même jeu n'en font qu'un pour Ctrl+Z si la touche est restée tenue.
    let un = ranger(&mut pages, Some(CIME), AUBE, false).unwrap();
    let mut a_part = pages.clone();
    let second = ranger(&mut a_part, None, AUBE, false).unwrap();
    let deux = ranger(&mut pages, None, AUBE, true).unwrap();
    assert_eq!(montres(&pages, &trois()), ["Brume", "Cime", "Aube"]);
    let [un, deux, second] = [un, deux, second].map(GesteDePage::Jeux);
    assert!(!second.prolonge(&un), "un second appui se défait seul");
    assert!(deux.prolonge(&un));
    assert_eq!(pages.defaire(un), Defait::Fait);
    assert_eq!(pages, Pages::default());
}

/// Un jeu nommé alors que d'autres, jamais rangés, suivent par nom : il garde sa place.
#[test]
fn regler_un_jeu_pas_encore_range_ne_le_deplace_pas() {
    let mut pages = Pages::default();
    pages
        .ranger_les_jeux(&trois(), &liste(&[CIME]), Some(Path::new(AUBE)), None)
        .unwrap();
    let plus = releve(&[
        ("30", "Aube", AUBE),
        ("20", "Brume", BRUME),
        ("10", "Cime", CIME),
        ("5", "Vague", r"D:\S\Vague"),
        ("6", "Wagon", r"D:\S\Wagon"),
    ]);
    let wagon = Path::new(r"D:\S\Wagon");
    pages.nommer_un_jeu(&plus, wagon, "Train").unwrap();
    assert_eq!(
        montres(&pages, &plus),
        ["Cime", "Aube", "Brume", "Vague", "Train"]
    );
}

fn regler_tout(pages: &mut Pages, releve: &Releve, jeu: &str) {
    let jeu = Path::new(jeu);
    pages.nommer_un_jeu(releve, jeu, "Mon jeu").unwrap();
    let programme = ProgrammeChoisi::lire(Path::new(r"D:\S\lanceur.exe"));
    for reglage in [
        Reglage::Programme(programme),
        Reglage::Sauvegardes(Some(r"C:\Parties".into())),
        Reglage::Image(Some(r"C:\Images\a.png".into())),
    ] {
        pages.regler_un_jeu(releve, jeu, reglage).unwrap();
    }
}

/// Aube, ajouté à la main puis connu d'un magasin, avec tous ses réglages, rangé entre les deux autres.
fn aube_reglee() -> Pages {
    let mut pages = Pages::default();
    let sans = releve(&[("20", "Brume", BRUME), ("10", "Cime", CIME)]);
    let aube = Element::nouveau(AUBE, true);
    pages.ajouter_des_jeux(&sans, [aube]).unwrap();
    regler_tout(&mut pages, &sans, AUBE);
    pages
        .ranger_les_jeux(&sans, &liste(&[AUBE]), Some(Path::new(CIME)), None)
        .unwrap();
    pages
}

/// Masqué, il change d'identité : il devient celui du magasin.
#[test]
fn annuler_un_masquage_rend_ses_reglages_au_jeu_ajoute() {
    let depart = aube_reglee();
    assert_eq!(montres(&depart, &trois()), ["Brume", "Mon jeu", "Cime"]);
    let mut pages = depart.clone();
    let geste = pages.ecarter_des_jeux(&trois(), &liste(&[AUBE])).unwrap();
    assert_eq!(montres(&pages, &trois()), ["Brume", "(Mon jeu)", "Cime"]);
    assert_eq!(defaire(&mut pages, geste.clone()), Defait::Fait);
    assert_eq!(pages, depart);
    assert_eq!(defaire(&mut pages, geste), Defait::DejaFait);
    assert_eq!(pages, depart);
}

/// Ce que d'autres gestes ont changé depuis reste.
#[test]
fn annuler_un_masquage_garde_ce_qui_a_change_depuis() {
    let mut pages = aube_reglee();
    let geste = pages.ecarter_des_jeux(&trois(), &liste(&[AUBE])).unwrap();
    pages
        .nommer_un_jeu(&trois(), Path::new(AUBE), "Autre nom")
        .unwrap();
    pages.suivre(&Deplacements::de(vec![(AUBE.into(), r"D:\T\Aube".into())]));
    assert_eq!(defaire(&mut pages, geste), Defait::Fait);
    let ailleurs = releve(&[("30", "Aube", r"D:\T\Aube")]);
    assert_eq!(montres(&pages, &ailleurs), ["Autre nom"]);
    assert_eq!(montres(&pages, &Releve::default()), ["Autre nom"]);
}

/// Des réglages d'un jeu désinstallé, puis revenu et ajouté à la main : masqué, il n'a plus qu'un élément.
#[test]
fn masquer_un_jeu_fond_ses_deux_elements() {
    let mut pages = Pages::default();
    regler_tout(&mut pages, &trois(), AUBE);
    let aube = Element::nouveau(AUBE, true);
    (pages.ajouter_des_jeux(&Releve::default(), [aube])).unwrap();
    pages
        .nommer_un_jeu(&Releve::default(), Path::new(AUBE), "Le mien")
        .unwrap();
    let depart = pages.clone();
    let geste = pages.ecarter_des_jeux(&trois(), &liste(&[AUBE])).unwrap();
    let page = pages.page(&IdPage::jeux()).unwrap();
    let [element] = &page.elements[..] else {
        panic!("{:?}", page.elements);
    };
    assert_eq!(element.nom.as_deref(), Some("Le mien"));
    let jeu = &element.jeu;
    assert!(jeu.masque && jeu.programme.is_some() && jeu.image.is_some());
    assert_eq!(defaire(&mut pages, geste), Defait::Fait);
    assert_eq!(pages, depart);
}

/// Trois cents jeux ajoutés d'un coup : les défaire ne parcourt pas la page pour chacun.
#[test]
fn annuler_un_gros_ajout_ne_parcourt_pas_la_page_pour_chaque_jeu() {
    let mut pages = Pages::default();
    let ajoutes = (0..300).map(|n| Element::nouveau(format!(r"D:\S\{n}"), true));
    let geste = pages.ajouter_des_jeux(&Releve::default(), ajoutes).unwrap();
    REPLIS.set(0);
    assert_eq!(defaire(&mut pages, geste), Defait::Fait);
    let replis = REPLIS.get();
    assert_eq!(pages, Pages::default());
    assert!(replis <= 300 * 10, "{replis} pour 300 jeux");
}

#[test]
fn defaire_un_reglage_d_un_jeu_retire_depuis_le_dit() {
    let mut pages = quatre();
    let zone = Path::new(r"E:\Zone");
    let nom = pages.nommer_un_jeu(&trois(), zone, "Ma zone").unwrap();
    pages
        .ecarter_des_jeux(&trois(), &[zone.to_path_buf()])
        .unwrap();
    assert_eq!(defaire(&mut pages, nom), Defait::FichePartie);
}
