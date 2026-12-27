use super::super::tests::{des_projets, liste, projets};
use super::*;
use crate::noms_suivis::Deplacements;
use crate::pages::{Couleur, Picto};

fn lettres(pages: &Pages) -> String {
    des_projets(pages).iter().map(|c| &c[3..]).collect()
}

fn id() -> IdPage {
    IdPage::projets()
}

fn nom_de(pages: &Pages, chemin: &str) -> Option<String> {
    let page = pages.page(&id()).unwrap();
    let element = page.elements.iter().find(|e| e.chemin == Path::new(chemin));
    element.expect("la fiche").nom.clone()
}

#[test]
fn un_retrait_revient_apres_ses_voisins_dans_une_page_qui_a_change() {
    let depart = projets(&[r"D:\a", r"D:\b", r"D:\c", r"D:\d", r"D:\e"]);
    let retirer = |pages: &mut Pages| {
        pages
            .retirer(&id(), &liste(&[r"D:\b", r"D:\d"]))
            .expect("un retrait")
    };
    // La page est devenue « e a c » : b revient après a, d après c.
    let mut pages = depart.clone();
    let retrait = retirer(&mut pages);
    assert!(pages.deplacer(&id(), &liste(&[r"D:\e"]), 0).is_some());
    assert_eq!(pages.defaire(GesteDePage::Retrait(retrait)), Defait::Fait);
    assert_eq!(lettres(&pages), "eabcd");
    // Le voisin de devant est parti lui aussi : b revient devant c.
    let mut pages = depart;
    let retrait = retirer(&mut pages);
    pages.retirer(&id(), &liste(&[r"D:\a"]));
    assert_eq!(pages.defaire(GesteDePage::Retrait(retrait)), Defait::Fait);
    assert_eq!(lettres(&pages), "bcde");
}

#[test]
fn une_fiche_revenue_seule_ne_se_double_pas() {
    let mut pages = projets(&[r"D:\a", r"D:\b"]);
    let retrait = pages.retirer(&id(), &liste(&[r"D:\a"])).unwrap();
    pages.ajouter(&id(), [Element::nouveau(r"d:\A", true)]);
    let defait = pages.defaire(GesteDePage::Retrait(retrait));
    assert_eq!(defait, Defait::DejaFait);
    assert_eq!(des_projets(&pages), [r"D:\b", r"d:\A"]);
}

#[test]
fn un_ordre_se_defait_et_ce_qui_est_arrive_depuis_garde_son_rang() {
    let mut pages = projets(&[r"D:\a", r"D:\b", r"D:\c"]);
    let ordre = pages.deplacer(&id(), &liste(&[r"D:\c"]), 0).unwrap();
    assert_eq!(lettres(&pages), "cab");
    pages.ajouter(&id(), [Element::nouveau(r"D:\n", true)]);
    pages.retirer(&id(), &liste(&[r"D:\b"]));
    assert_eq!(lettres(&pages), "can");
    let ordre = GesteDePage::Ordre(ordre);
    assert_eq!(pages.defaire(ordre.clone()), Defait::Fait);
    assert_eq!(lettres(&pages), "acn");
    assert_eq!(pages.defaire(ordre), Defait::DejaFait);
    assert_eq!(pages.deplacer(&id(), &liste(&[r"D:\a"]), 1), None);
}

#[test]
fn un_nom_affiche_accepte_ce_que_windows_refuse_et_se_defait() {
    let mut pages = projets(&[r"D:\a"]);
    let a = Path::new(r"d:\A");
    let nom = pages
        .nommer(&id(), a, "  Le jeu : 1/2 ? \u{7}\r\n")
        .unwrap();
    assert_eq!(nom_de(&pages, r"D:\a").as_deref(), Some("Le jeu : 1/2 ?"));
    assert_eq!(pages.nommer(&id(), a, "Le jeu : 1/2 ?"), None);
    let second = pages.nommer(&id(), a, "CON").unwrap();
    assert_eq!(pages.defaire(GesteDePage::Nom(second)), Defait::Fait);
    assert_eq!(nom_de(&pages, r"D:\a").as_deref(), Some("Le jeu : 1/2 ?"));
    assert_eq!(pages.defaire(GesteDePage::Nom(nom)), Defait::Fait);
    assert_eq!(nom_de(&pages, r"D:\a"), None);
}

#[test]
fn un_nom_sans_sa_fiche_ne_se_defait_pas_et_le_dit() {
    let mut pages = projets(&[r"D:\a", r"D:\b"]);
    let nom = pages.nommer(&id(), Path::new(r"D:\a"), "Neuf").unwrap();
    let nom = GesteDePage::Nom(nom);
    let mut suivies = pages.clone();
    assert!(suivies.suivre(&Deplacements::de(&[(r"D:\a".into(), r"D:\c".into())])));
    assert_eq!(suivies.defaire(nom.clone()), Defait::FichePartie);
    assert_eq!(nom_de(&suivies, r"D:\c").as_deref(), Some("Neuf"));
    pages.retirer(&id(), &liste(&[r"D:\a"]));
    assert_eq!(pages.defaire(nom), Defait::FichePartie);
}

#[test]
fn un_nom_affiche_vide_ou_egal_au_vrai_rend_le_vrai() {
    for saisie in ["", "  \t ", "a"] {
        let mut pages = projets(&[r"D:\a"]);
        assert_eq!(pages.nommer(&id(), Path::new(r"D:\a"), saisie), None);
        pages.nommer(&id(), Path::new(r"D:\a"), "Autre").unwrap();
        assert!(pages.nommer(&id(), Path::new(r"D:\a"), saisie).is_some());
        assert_eq!(nom_de(&pages, r"D:\a"), None, "{saisie:?}");
    }
    let mut pages = projets(&[r"D:\a"]);
    assert_eq!(pages.nommer(&id(), Path::new(r"D:\z"), "x"), None);
}

#[test]
fn defaire_sur_une_page_supprimee_le_dit_sans_rien_changer() {
    let mut pages = projets(&[r"D:\a"]);
    let page = pages.creer("x", Picto::Photo, Couleur::Ciel).unwrap();
    pages.ajouter(&page, [Element::nouveau(r"D:\a", true)]);
    let retrait = pages.retirer(&page, &liste(&[r"D:\a"])).unwrap();
    pages.supprimer(&page);
    let avant = pages.clone();
    let defait = pages.defaire(GesteDePage::Retrait(retrait));
    assert_eq!(defait, Defait::PagePartie);
    assert_eq!(pages, avant);
}

#[test]
fn chaque_geste_se_dit() {
    let mut pages = projets(&[r"D:\a", r"D:\b"]);
    let nom = pages.nommer(&id(), Path::new(r"D:\a"), "Neuf").unwrap();
    let ordre = pages.deplacer(&id(), &liste(&[r"D:\a"]), 2).unwrap();
    let retrait = (pages.retirer(&id(), &liste(&[r"D:\a", r"D:\b"]))).unwrap();
    let dit = |geste: GesteDePage| {
        let libelle = geste.libelle();
        let sans = crate::citation::sans_delimiteurs;
        (sans(&libelle.defini()), sans(&libelle.apres_de()))
    };
    assert_eq!(
        dit(GesteDePage::Nom(nom)),
        (
            "le nouveau nom de « a » sur la page".into(),
            "du nouveau nom de « a » sur la page".into()
        )
    );
    assert_eq!(
        dit(GesteDePage::Ordre(ordre)),
        (
            "le nouvel ordre de la page".into(),
            "du nouvel ordre de la page".into()
        )
    );
    assert_eq!(
        dit(GesteDePage::Retrait(retrait)),
        (
            "le retrait de 2 éléments de la page".into(),
            "du retrait de 2 éléments de la page".into()
        )
    );
}
