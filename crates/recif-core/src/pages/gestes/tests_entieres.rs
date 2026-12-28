//! Créer, retoucher et supprimer une page entière, et les ajouts : chacun se défait.

use super::super::tests::{des_projets, liste, projets};
use super::*;
use crate::magasins::releve::Releve;
use crate::pages::{Couleur, Picto, Presence};

fn dossier(chemin: &str) -> Element {
    Element::nouveau(chemin, true)
}

fn apparence(nom: &str) -> Apparence {
    Apparence {
        nom: nom.to_owned(),
        picto: Picto::Photo,
        couleur: Couleur::Anis,
    }
}

fn noms(pages: &Pages) -> Vec<&str> {
    pages.toutes().iter().map(|p| p.nom.as_str()).collect()
}

#[test]
fn un_ajout_se_defait_et_laisse_ce_qui_y_etait() {
    let mut pages = projets(&[r"D:\a"]);
    let id = IdPage::projets();
    let ajout = pages.ajouter(&id, [r"d:\A", r"D:\b", r"D:\c"].map(dossier));
    let ajout = ajout.expect("deux arrivent");
    assert_eq!(ajout.combien(), 2);
    assert_eq!(pages.ajouter(&id, [dossier(r"D:\b")]), None);
    // L'un est parti depuis : l'autre s'en va quand même.
    pages.retirer(&id, &liste(&[r"D:\b"])).unwrap();
    let geste = GesteDePage::Ajout(ajout);
    assert_eq!(pages.defaire(geste.clone()), Defait::Fait);
    assert_eq!(des_projets(&pages), [r"D:\a"]);
    assert_eq!(pages.defaire(geste), Defait::AjoutsPartis);
}

#[test]
fn chaque_page_dit_si_elle_a_ces_elements() {
    let mut pages = projets(&[r"D:\a", r"D:\b", r"D:\c"]);
    pages.ajouter(&IdPage::jeux(), [dossier(r"D:\b")]);
    let cas = [
        (
            &[r"d:\A", r"D:\b"][..],
            [Presence::Tous, Presence::Certains],
        ),
        (&[r"D:\b", r"\\?\D:\b"], [Presence::Tous, Presence::Tous]),
        (&[r"D:\c", r"D:\z"], [Presence::Certains, Presence::Aucun]),
        (&[], [Presence::Aucun, Presence::Aucun]),
    ];
    for (chemins, attendu) in cas {
        let presences = pages.presences(&liste(chemins), &Releve::default());
        assert_eq!(presences, attendu, "{chemins:?}");
    }
}

#[test]
fn une_page_creee_avec_ses_elements_part_d_un_seul_geste() {
    let mut pages = Pages::default();
    let depart = pages.toutes().to_vec();
    let creation = pages.fonder(&apparence(" Photos \n"), [dossier(r"D:\a")]);
    let creation = creation.unwrap();
    let page = pages.page(creation.page()).unwrap();
    assert_eq!((page.nom.as_str(), page.elements.len()), ("Photos", 1));
    // Un autre élément y est arrivé : la page reste, avec tout ce qu'elle a.
    let mut remplie = pages.clone();
    remplie.ajouter(creation.page(), [dossier(r"D:\b")]);
    let avant = remplie.clone();
    let geste = GesteDePage::Creation(creation);
    assert_eq!(remplie.defaire(geste.clone()), Defait::PageRemplie);
    assert_eq!(remplie, avant);
    assert_eq!(pages.defaire(geste.clone()), Defait::Fait);
    assert_eq!(pages.toutes(), depart);
    assert_eq!(pages.defaire(geste), Defait::PagePartie);
}

#[test]
fn une_page_supprimee_revient_a_son_rang_avec_tout_ce_qu_elle_avait() {
    let mut pages = Pages::default();
    let ids: Vec<IdPage> = ["Un", "Deux", "Trois"]
        .map(|nom| {
            let creation = pages.fonder(&apparence(nom), [dossier(r"D:\a")]).unwrap();
            creation.page().clone()
        })
        .into();
    let avant = pages.clone();
    let suppression = pages.effacer(&ids[1]).unwrap();
    assert_eq!(noms(&pages), ["Projets", "Jeux", "Un", "Trois"]);
    let mut autres = pages.clone();
    let geste = GesteDePage::Suppression(suppression);
    assert_eq!(pages.defaire(geste.clone()), Defait::Fait);
    assert_eq!(pages, avant);
    assert_eq!(pages.defaire(geste.clone()), Defait::DejaFait);
    // Plus de place à son rang : la dernière.
    for id in [&ids[0], &ids[2]] {
        autres.effacer(id).unwrap();
    }
    assert_eq!(autres.defaire(geste), Defait::Fait);
    assert_eq!(noms(&autres), ["Projets", "Jeux", "Deux"]);
}

#[test]
fn les_pages_d_origine_retrouvent_leurs_fiches_et_leur_apparence_apres_annulation() {
    let mut pages = projets(&[r"D:\a"]);
    pages.ajouter(&IdPage::jeux(), [dossier(r"D:\b")]);
    pages
        .retoucher(&IdPage::jeux(), &apparence("Loisirs"))
        .unwrap();
    let avant = pages.clone();
    let jeux = pages.effacer(&IdPage::jeux()).unwrap();
    let projets = pages.effacer(&IdPage::projets()).unwrap();
    assert!(pages.toutes().is_empty());
    for suppression in [projets, jeux] {
        assert_eq!(
            pages.defaire(GesteDePage::Suppression(suppression)),
            Defait::Fait
        );
    }
    assert_eq!(pages, avant);
}

#[test]
fn une_retouche_se_defait_meme_sur_projets() {
    let mut pages = projets(&[r"D:\a"]);
    let avant = pages.clone();
    let id = IdPage::projets();
    let retouche = pages.retoucher(&id, &apparence("Chantiers")).unwrap();
    let page = pages.page(&id).unwrap();
    assert_eq!((page.picto, page.couleur), (Picto::Photo, Couleur::Anis));
    assert_eq!(pages.retoucher(&id, &apparence("Chantiers")), Ok(None));
    let geste = GesteDePage::Modification(retouche.unwrap());
    assert_eq!(pages.defaire(geste.clone()), Defait::Fait);
    assert_eq!(pages, avant);
    assert_eq!(pages.defaire(geste), Defait::DejaFait);
}

/// Le nom rendu a pu être pris entre-temps : la page revient quand même, son nom suivi d'un numéro.
#[test]
fn un_nom_rendu_par_ctrl_z_ne_double_pas_celui_d_une_autre() {
    let mut pages = Pages::default();
    let photos = pages.fonder(&apparence("Photos"), [dossier(r"D:\a")]);
    let photos = photos.unwrap().page().clone();
    let suppression = pages.effacer(&photos).unwrap();
    pages.fonder(&apparence("photos"), []).unwrap();
    pages.fonder(&apparence("Photos (2)"), []).unwrap();
    let geste = GesteDePage::Suppression(suppression);
    assert_eq!(pages.defaire(geste), Defait::Fait);
    let rendue = pages.page(&photos).unwrap();
    assert_eq!(rendue.nom, "Photos (3)");
    assert_eq!(rendue.elements.len(), 1);

    let mut pages = Pages::default();
    let jeux = IdPage::jeux();
    let retouche = pages.retoucher(&jeux, &apparence("À jouer")).unwrap();
    pages.fonder(&apparence("Jeux"), []).unwrap();
    let geste = GesteDePage::Modification(retouche.unwrap());
    assert_eq!(pages.defaire(geste), Defait::Fait);
    let rendue = pages.page(&jeux).unwrap();
    assert_eq!((&*rendue.nom, rendue.picto), ("Jeux (2)", Picto::Jeux));
    // Seule la couleur avait changé : le nom, même en double dans le fichier, ne bouge pas.
    let double = pages.creer("Projets", Picto::Code, Couleur::Ciel).unwrap();
    let retouche = pages.retoucher(&double, &apparence("Projets")).unwrap();
    let geste = GesteDePage::Modification(retouche.unwrap());
    assert_eq!(pages.defaire(geste), Defait::Fait);
    assert_eq!(pages.page(&double).unwrap().nom, "Projets");
}

#[test]
fn un_nom_vide_trop_long_ou_deja_pris_se_refuse() {
    let mut pages = Pages::default();
    let long = "é".repeat(NOM_DE_PAGE_MAX);
    let page = pages.fonder(&apparence(&long), []).unwrap().page().clone();
    pages.fonder(&apparence("Été"), []).unwrap();
    let cas = [
        ("", NomRefuse::Vide),
        (" \u{7}\t ", NomRefuse::Vide),
        (&*format!("{long}é"), NomRefuse::TropLong),
        ("jeux ", NomRefuse::DejaPris("Jeux".into())),
        ("ÉTÉ", NomRefuse::DejaPris("Été".into())),
    ];
    let avant = pages.clone();
    for (nom, refus) in cas {
        let voulue = apparence(nom);
        assert_eq!(pages.fonder(&voulue, []), Err(refus.clone()), "{nom:?}");
        assert_eq!(pages.retoucher(&page, &voulue), Err(refus), "{nom:?}");
        assert_eq!(pages, avant);
    }
    // Le sien n'est pas pris par une autre, même dans une autre casse.
    assert!(pages.retoucher(&page, &apparence(&long)).is_ok());
    assert!(pages.retoucher(&page, &apparence("Ici")).is_ok());
    assert!(pages.retoucher(&page, &apparence("ICI")).unwrap().is_some());
}

/// Un nom venu du fichier, plus long que ce qui se tape ou en double, n'empêche pas de changer la couleur.
#[test]
fn un_nom_qui_ne_change_pas_ne_se_refuse_pas() {
    let mut pages = Pages::default();
    let long = "x".repeat(NOM_DE_PAGE_MAX + 5);
    let longue = pages.creer(&long, Picto::Code, Couleur::Ciel).unwrap();
    let double = pages.creer("Jeux", Picto::Code, Couleur::Ciel).unwrap();
    for (id, nom) in [(longue, long.as_str()), (double, "Jeux")] {
        assert!(matches!(pages.retoucher(&id, &apparence(nom)), Ok(Some(_))));
        assert_eq!(pages.page(&id).unwrap().couleur, Couleur::Anis);
    }
}

#[test]
fn les_gestes_sur_une_page_entiere_se_disent() {
    let mut pages = projets(&[]);
    let id = IdPage::projets();
    let ajout = pages.ajouter(&id, [dossier(r"D:\a")]).unwrap();
    let creation = pages.fonder(&apparence("Photos"), []).unwrap();
    let photos = creation.page().clone();
    let retouche = pages.retoucher(&photos, &apparence("Vacances")).unwrap();
    let suppression = pages.effacer(&photos).unwrap();
    let attendus = [
        (GesteDePage::Ajout(ajout), "l'ajout de 1 élément à une page"),
        (
            GesteDePage::Creation(creation),
            "la création de la page « Photos »",
        ),
        (
            GesteDePage::Modification(retouche.unwrap()),
            "la modification de la page « Photos »",
        ),
        (
            GesteDePage::Suppression(suppression),
            "la suppression de la page « Vacances »",
        ),
    ];
    for (geste, attendu) in attendus {
        let dit = geste.libelle().defini();
        assert_eq!(crate::citation::sans_delimiteurs(&dit), attendu);
    }
}
