//! Le chantier devant une page (R1201) : ce qu'une page demande ne change jamais un vrai élément, même si un
//! appelant a oublié la règle ; et Ctrl+Z défait ses gestes à leur place parmi les opérations.

use recif_core::citation::sans_delimiteurs;
use recif_core::pages::{Element, GesteDePage, IdPage, Pages};

use super::*;
use crate::actions::Montre;
use crate::actions::chantier::{ARenommer, Origine};

/// Les listes d'éléments rangés ailleurs, et ce que la garde y dit.
const SANS_RIEN_CHANGER: [(Montre, &str); 2] = [
    (Montre::Page, "Une page ne change rien aux vrais dossiers."),
    (
        Montre::Recents,
        "Les Récents ne changent rien aux vrais fichiers : « Ouvrir l'emplacement » d'abord.",
    ),
];

fn de_la_page() -> Origine {
    Origine::de(FENETRE, Montre::Page)
}

/// Un retrait fait sur Projets.
fn un_retrait() -> GesteDePage {
    let mut pages = Pages::default();
    let id = IdPage::projets();
    pages.ajouter(&id, [Element::nouveau(r"D:\a", true)]);
    GesteDePage::Retrait(pages.retirer(&id, &[r"D:\a".into()]).unwrap())
}

#[test]
fn rien_de_destructeur_ne_part_d_une_page_ni_des_recents() {
    for (montre, refus) in SANS_RIEN_CHANGER {
        rien_de_destructeur_ne_part(Origine::de(FENETRE, montre), refus);
    }
}

fn rien_de_destructeur_ne_part(origine: Origine, refus: &str) {
    let x = PathBuf::from(r"C:\a\x");
    let d = PathBuf::from(r"C:\d");
    let renommer = |resultat| ARenommer {
        origine,
        chemin: x.clone(),
        nom: "z".into(),
        resultat,
    };
    let deplacer = Depot {
        origine,
        ..depot(vec![x.clone()], d.clone(), EffetsDepot::DEPLACEMENT)
    };
    let sur_des_resultats =
        |demande| move |c: &mut Chantier| c.agir_sur_des_resultats(origine, demande);
    type Geste<'a> = Box<dyn FnOnce(&mut Chantier) -> Vec<Suite> + 'a>;
    let gestes: Vec<(&str, Geste)> = vec![
        (
            "la corbeille",
            Box::new(|c| c.supprimer(origine, vec![x.clone()], false)),
        ),
        (
            "pour de bon",
            Box::new(|c| c.supprimer(origine, vec![x.clone()], true)),
        ),
        (
            "la boîte",
            Box::new(|c| {
                let reserve = c.reserver_la_suppression(origine, vec![x.clone()]);
                c.confirmer_la_reserve(reserve)
            }),
        ),
        (
            "renommer",
            Box::new(|c| c.renommer_l_element(renommer(false))),
        ),
        (
            "renommer un résultat",
            Box::new(|c| c.renommer_l_element(renommer(true))),
        ),
        ("déplacer", Box::new(|c| c.deposer(deplacer))),
        (
            "la corbeille, relue",
            Box::new(sur_des_resultats(Demande::Corbeille {
                cibles: vec![x.clone()],
            })),
        ),
        (
            "déplacer, relu",
            Box::new(sur_des_resultats(Demande::Deplacer {
                sources: vec![x.clone()],
                dossier: d.clone(),
            })),
        ),
    ];
    for (nom, geste) in gestes {
        let mut b = simule();
        let mut suites = geste(&mut b.chantier);
        suites.extend(b.au_repos());
        assert!(b.fictif.demandes.borrow().is_empty(), "{nom} est parti");
        assert_eq!(avis(&suites), [refus], "{nom}");
        assert_eq!(b.chantier.annulable(), None, "{nom}");
    }
}

#[test]
fn rien_ne_se_coupe_depuis_une_page_ni_les_recents_mais_tout_s_y_copie() {
    for (montre, refus) in SANS_RIEN_CHANGER {
        rien_ne_se_coupe_mais_tout_se_copie(Origine::de(FENETRE, montre), refus);
    }
}

fn rien_ne_se_coupe_mais_tout_se_copie(origine: Origine, refus: &str) {
    let mut b = simule();
    let x = PathBuf::from(r"C:\a\x");
    for resultats in [false, true] {
        let suites = if resultats {
            b.chantier
                .poser_des_resultats(origine, vec![x.clone()], true)
        } else {
            b.chantier.couper(origine, vec![x.clone()])
        };
        assert_eq!(avis(&suites), [refus]);
        assert!(b.fictif.presse_papiers.borrow().is_none());
        assert!(!b.chantier.est_coupe(&x));
    }
    let _ = b.chantier.copier(origine, vec![x.clone()]);
    let pose = b.fictif.presse_papiers.borrow().clone().unwrap();
    assert!(!pose.coupes, "une copie, jamais une coupe");
    let copie = Depot {
        origine,
        ..depot(vec![x], r"C:\d".into(), EffetsDepot::COPIE)
    };
    let _ = b.chantier.deposer(copie);
    let _ = b.au_repos();
    assert!(matches!(
        b.fictif.demandes.borrow()[..],
        [Demande::Copier { .. }]
    ));
}

/// La garde regarde d'où part le geste, pas si l'élément a une fiche quelque part.
#[test]
fn le_meme_element_se_supprime_depuis_son_vrai_dossier() {
    let mut b = simule();
    let x = PathBuf::from(r"C:\a\x");
    let _ = b.chantier.supprimer(de_la_page(), vec![x.clone()], false);
    let _ = b.au_repos();
    let dossier = Origine::de(FENETRE, Montre::Dossier);
    let _ = b.chantier.supprimer(dossier, vec![x.clone()], false);
    let _ = b.au_repos();
    let demandes = b.fictif.demandes.borrow().clone();
    assert_eq!(demandes, [Demande::Corbeille { cibles: vec![x] }]);
}

const RETRAIT: &str = "le retrait de 1 élément de la page";

/// Ctrl+Z défait les gestes de l'utilisateur dans l'ordre où il les a faits, pas dans celui où ils finissent.
#[test]
fn ctrl_z_defait_d_abord_le_geste_fait_pendant_une_operation() {
    for (effet, libelle) in [
        (EffetsDepot::COPIE, "la copie de 1 élément"),
        (EffetsDepot::DEPLACEMENT, "le déplacement de 1 élément"),
    ] {
        let mut b = simule();
        let _ = (b.chantier).deposer(depot(vec![r"C:\a\x".into()], r"C:\d".into(), effet));
        b.chantier.noter_sur_la_page(un_retrait());
        let _ = b.au_repos();
        assert_eq!(b.chantier.annulable().as_deref(), Some(RETRAIT));
        let suites = b.chantier.annuler(FENETRE);
        assert!(matches!(suites[..], [Suite::DefaireSurLaPage { .. }]));
        assert_eq!(b.chantier.annulable().as_deref(), Some(libelle));
    }
}

/// Un Ctrl+Z qui ne ramène rien rend l'opération à sa place, sous le geste fait pendant qu'il courait.
#[test]
fn un_ctrl_z_rate_revient_sous_le_geste_fait_entre_temps() {
    let mut b = simule();
    let copie = depot(vec![r"C:\a\x".into()], r"C:\d".into(), EffetsDepot::COPIE);
    let _ = b.chantier.deposer(copie);
    let _ = b.au_repos();
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        restes: vec![r"C:\d\x".into()],
        erreurs: vec!["Accès refusé.".to_owned()],
        ..Bilan::default()
    });
    let _ = b.chantier.annuler(FENETRE);
    b.chantier.noter_sur_la_page(un_retrait());
    let _ = b.au_repos();
    assert_eq!(b.chantier.annulable().as_deref(), Some(RETRAIT));
    let _ = b.chantier.annuler(FENETRE);
    let reste = b.chantier.annulable();
    assert_eq!(reste.as_deref(), Some("la copie de 1 élément"));
}

/// Un geste demandé pendant une opération, et ce que Ctrl+Z défera d'abord quand tout est fini.
type GesteEntreTemps = (&'static str, fn(&mut Banc));

/// Fini avant l'opération, ou encore en cours à sa fin.
const GESTES_ENTRE_TEMPS: [GesteEntreTemps; 4] = [
    (RETRAIT, |b| b.chantier.noter_sur_la_page(un_retrait())),
    ("le renommage de « v »", |b| {
        b.fictif.retenir.set(false);
        let _ = (b.chantier).renommer(FENETRE, r"C:\e\v".into(), "w".into());
    }),
    ("le renommage de « v »", |b| {
        let _ = (b.chantier).renommer(FENETRE, r"C:\e\v".into(), "w".into());
    }),
    ("la création de « n »", |b| {
        b.fictif.retenir.set(false);
        let dossier = PathBuf::from(r"C:\e");
        let _ = (b.chantier).creer(FENETRE, dossier, Genre::Dossier, "n".into());
    }),
];

/// Fait `lancer`, retenu, puis `geste`, et laisse tout finir : les avis.
fn avec_un_geste_entre_temps(
    b: &mut Banc,
    lancer: fn(&mut Chantier) -> Vec<Suite>,
    geste: fn(&mut Banc),
) -> Vec<String> {
    b.fictif.retenir.set(true);
    let mut suites = lancer(&mut b.chantier);
    geste(b);
    suites.extend(b.deja_la());
    b.fictif.finir();
    suites.extend(b.au_repos());
    avis(&suites)
}

/// Ctrl+Z déferait le geste fait depuis : l'avis ne le promet plus pour la corbeille.
#[test]
fn l_avis_de_la_corbeille_ne_promet_ctrl_z_que_pour_elle() {
    let supprimer = |c: &mut Chantier| c.supprimer(FENETRE, vec![r"C:\a\x".into()], false);
    for (libelle, geste) in GESTES_ENTRE_TEMPS {
        let mut b = simule();
        let dits = avec_un_geste_entre_temps(&mut b, supprimer, geste);
        let premier = b.chantier.annulable().unwrap();
        assert_eq!(sans_delimiteurs(&premier), libelle);
        assert_eq!(dits, ["1 élément mis à la corbeille."], "{libelle}");
    }
}

/// Un collage dont le presse-papiers se lit encore s'inscrira ; une suppression définitive, jamais.
#[test]
fn l_avis_de_la_corbeille_compte_ce_qui_s_inscrira() {
    let mut b = simule();
    let _ = b.chantier.copier(FENETRE, vec![PathBuf::from(r"C:\a\z")]);
    b.fictif.retenir.set(true);
    b.fictif.retenir_les_lectures.set(true);
    let _ = (b.chantier).supprimer(FENETRE, vec![r"C:\a\x".into()], false);
    let _ = b.chantier.coller(FENETRE, r"C:\d".into());
    b.fictif.finir();
    assert_eq!(avis(&b.deja_la()), ["1 élément mis à la corbeille."]);
    b.fictif.retenir.set(false);
    b.fictif.finir_les_lectures();
    let _ = b.au_repos();
    assert_eq!(
        b.chantier.annulable().as_deref(),
        Some("la copie de 1 élément")
    );

    b.fictif.retenir.set(true);
    let _ = (b.chantier).supprimer(FENETRE, vec![r"C:\a\x".into()], false);
    let _ = (b.chantier).supprimer(FENETRE, vec![r"C:\a\y".into()], true);
    b.fictif.finir();
    let dits = avis(&b.au_repos());
    assert_eq!(
        dits[0],
        "1 élément mis à la corbeille. Ctrl+Z pour annuler."
    );
}

/// Le reste d'une annulation revient sous le geste fait depuis : Ctrl+Z ne le reprendrait pas.
#[test]
fn l_avis_d_une_annulation_partielle_ne_promet_ctrl_z_que_pour_elle() {
    for (libelle, geste) in GESTES_ENTRE_TEMPS {
        let mut b = simule();
        let copie = depot(vec![r"C:\a\x".into()], r"C:\d".into(), EffetsDepot::COPIE);
        let _ = b.chantier.deposer(copie);
        let _ = b.au_repos();
        b.fictif.bilans.borrow_mut().push_back(Bilan {
            restes: vec![r"C:\d\x".into()],
            sautes: 1,
            ..Bilan::default()
        });
        let dits = avec_un_geste_entre_temps(&mut b, |c| c.annuler(FENETRE), geste);
        let premier = b.chantier.annulable().unwrap();
        assert_eq!(sans_delimiteurs(&premier), libelle);
        assert_eq!(dits, ["Tout n'est pas annulé."], "{libelle}");
    }
}

#[test]
fn ctrl_z_defait_les_gestes_d_une_page_a_leur_place() {
    let mut b = simule();
    let _ = (b.chantier).renommer(FENETRE, r"C:\a\x".into(), "y".into());
    let _ = b.au_repos();
    let geste = un_retrait();
    b.chantier.noter_sur_la_page(geste.clone());
    assert_eq!(
        b.chantier.annulable().unwrap(),
        "le retrait de 1 élément de la page"
    );
    // Le premier Ctrl+Z ne touche pas au disque : les pages le font.
    let defaire = Suite::DefaireSurLaPage {
        fenetre: FENETRE,
        rang: 2,
        geste: geste.clone(),
    };
    let suites = b.chantier.annuler(FENETRE);
    assert_eq!(suites, std::slice::from_ref(&defaire));
    assert_eq!(b.fictif.demandes.borrow().len(), 1);
    // Les pages n'ont pas pu : il revient à sa place, sous une copie demandée depuis.
    let copie = depot(vec![r"C:\a\z".into()], r"C:\d".into(), EffetsDepot::COPIE);
    let _ = b.chantier.deposer(copie);
    let _ = b.au_repos();
    b.chantier.rendre_a_la_page(2, geste);
    let premier = b.chantier.annulable();
    assert_eq!(premier.as_deref(), Some("la copie de 1 élément"));
    let _ = b.chantier.annuler(FENETRE);
    let _ = b.au_repos();
    assert_eq!(b.chantier.annuler(FENETRE), [defaire]);
    let _ = b.chantier.annuler(FENETRE);
    let _ = b.au_repos();
    let demandes = b.fictif.demandes.borrow();
    assert!(matches!(demandes.last(), Some(Demande::Inverse(_))));
}
