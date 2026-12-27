//! Les onglets décrits (fermés puis rouverts, à leur rang et avec leur historique), et les fenêtres
//! décrites en entier.

use recif_core::disposition::Arrangement;
use recif_core::historique::Lieu;
use recif_core::noms_suivis::Deplacements;
use recif_core::reglages::Reglages;
use recif_core::requete::Recherche;
use recif_core::session::RangeeRetenue;

use super::*;
use crate::navigation::decrit::{FenetreDecrite, OngletDecrit, RangeeDecrite};
use crate::panneau::lieu::REPRIS;

/// Un onglet qui est allé dans `a`, `b` puis `c`, et revenu à `b` : `2.txt` choisi, défilé.
fn banc_revenu_a_b() -> Banc {
    let mut b = banc(&[
        ("a", &["a.txt"]),
        ("b", &["1.txt", "2.txt"]),
        ("c", &["c.txt"]),
    ]);
    for dossier in ["b", "c"] {
        b.nav.aller(&b.racine.join(dossier));
    }
    b.nav.precedent();
    b.finir();
    b.nav.panneau_mut().trier_par(Colonne::Nom);
    b.nav.cliquer(0, Modificateurs::default());
    b.panneau(Cote::Premier).partage().borrow_mut().defilement = DEFILE;
    b
}

fn decrire(b: &Banc, cote: Cote, i: usize) -> OngletDecrit {
    let rangee = b.nav.rangee(cote).unwrap();
    rangee.decrire_l_onglet(i).unwrap()
}

#[test]
fn un_onglet_ferme_revient_a_son_rang_tel_qu_il_etait() {
    let mut b = banc_revenu_a_b();
    let decrit = decrire(&b, Cote::Premier, 0);
    let mut pas = ["a", "b", "c"].map(|d| Lieu::sur(b.t(d)));
    // Trié à l'envers.
    pas[1].choix = vec!["2.txt".into()];
    assert_eq!(decrit.pas, pas);
    assert_eq!(decrit.position, 1);
    assert_eq!(decrit.defilement, DEFILE);
    b.nav.nouvel_onglet_sur(&b.racine.join("a"));
    b.nav.fermer_onglet_de(Cote::Premier, 0);
    b.finir();

    b.nav.inserer(Cote::Premier, 0, &decrit);
    assert_eq!(b.nav.onglet_actif(), 0);
    assert_eq!(b.nav.segments().last().unwrap().lieu.chemin, b.t("b"));
    b.finir();
    assert_eq!(b.noms(Cote::Premier), ["2.txt", "1.txt"], "son tri");
    assert!(b.est_choisi(Cote::Premier, "2.txt"));
    assert_eq!(b.panneau(Cote::Premier).contenu().defilement, DEFILE);
    assert_eq!(
        decrire(&b, Cote::Premier, 0),
        decrit,
        "décrit à l'identique"
    );
    b.nav.suivant();
    assert_eq!(b.nav.panneau().emplacement(), b.t("c"));
    b.nav.precedent();
    b.nav.precedent();
    assert_eq!(b.nav.panneau().emplacement(), b.t("a"));
}

#[test]
fn un_onglet_decrit_garde_ses_lieux_et_la_session_leur_seul_chemin() {
    let mut b = banc_revenu_a_b();
    let mut decrit = decrire(&b, Cote::Premier, 0);
    let sans_reste = FenetreDecrite {
        rangees: vec![RangeeDecrite::seul(decrit.clone())],
        ..FenetreDecrite::default()
    };
    for lieu in &mut decrit.pas {
        lieu.recherche = Some(Recherche {
            texte: "rapport".into(),
            ..Recherche::default()
        });
        lieu.choix = vec!["2.txt".into()];
    }
    b.nav.inserer(Cote::Premier, 1, &decrit);
    b.finir();
    assert_eq!(decrire(&b, Cote::Premier, 1), decrit);

    let cherche = FenetreDecrite {
        rangees: vec![RangeeDecrite::seul(decrit.clone())],
        ..FenetreDecrite::default()
    };
    assert_eq!(cherche.retenue(), sans_reste.retenue());
    let son_dossier = RangeeRetenue {
        onglets: vec![b.t("b").as_path().into()],
        actif: 0,
    };
    assert_eq!(cherche.retenue().rangees, [son_dossier]);

    // Un dossier déplacé pendant que l'onglet est fermé : seul le chemin suit.
    let mut attendu = decrit.clone();
    attendu.pas[1].chemin = b.t("a").join("b");
    assert!(decrit.chemins_deplaces(&Deplacements::de(&[(b.t("b"), b.t("a").join("b"))])));
    assert_eq!(decrit, attendu);
}

/// Mille fichiers partis d'un dossier : chaque pas se reprend une fois pour tous, pas une fois par fichier.
#[test]
fn chaque_pas_suit_un_lot_en_une_fois() {
    let mut b = banc_revenu_a_b();
    let mut decrit = decrire(&b, Cote::Premier, 0);
    let deplacements: Vec<_> = (0..1000)
        .map(|i| {
            let nom = format!("{i}.txt");
            (b.t("b").join(&nom), b.t("a").join(&nom))
        })
        .collect();
    assert_eq!(decrit.pas.len(), 3);
    REPRIS.set(0);
    b.nav.chemins_deplaces(&Deplacements::de(&deplacements));
    assert_eq!(REPRIS.get(), 3);
    decrit.chemins_deplaces(&Deplacements::de(&deplacements));
    assert_eq!(REPRIS.get(), 6);
    // Le choix du pas quitté est parti avec son fichier.
    assert!(decrit.pas[1].choix.is_empty(), "{:?}", decrit.pas[1]);
}

#[test]
fn un_onglet_se_decrit_avant_la_fin_de_sa_lecture() {
    let mut b = banc_revenu_a_b();
    let decrit = decrire(&b, Cote::Premier, 0);
    // Rouvert, puis refermé avant d'avoir relu son dossier : il garde son choix et sa place.
    b.nav.inserer(Cote::Premier, 1, &decrit);
    assert!(b.nav.panneau().lit_encore());
    assert_eq!(decrire(&b, Cote::Premier, 1), decrit);
    b.finir();
}

#[test]
fn un_onglet_rouvert_va_dans_son_panneau_ou_l_actif() {
    let mut b = banc_revenu_a_b();
    let decrit = decrire(&b, Cote::Premier, 0);
    // Son panneau n'est plus là : dans l'actif, au bout si son rang n'existe plus.
    b.nav.inserer(Cote::Second, 7, &decrit);
    assert_eq!(b.nav.actif(), Cote::Premier);
    assert_eq!(b.nav.onglet_actif(), 1);
    // Son panneau est là : il devient l'actif.
    b.en_double_sur("c");
    b.nav.activer_cote(Cote::Premier);
    b.nav.inserer(Cote::Second, 0, &decrit);
    assert_eq!(b.nav.actif(), Cote::Second);
    assert_eq!(b.nav.onglet_actif(), 0);
    b.finir();
    assert_eq!(b.noms(Cote::Second), ["2.txt", "1.txt"]);
    // Une description sans aucun dossier n'ouvre rien.
    b.nav.inserer(Cote::Second, 0, &OngletDecrit::default());
    assert_eq!(b.nav.rangee(Cote::Second).unwrap().panneaux().count(), 2);
}

/// Une autre navigation, sur `depart`, et ce que rapportent ses ouvriers.
fn autre_fenetre(depart: &Path) -> (Navigation, mpsc::Receiver<(u64, Evenement)>) {
    let (envoi, reception) = mpsc::channel();
    let nav = Navigation::new(depart, poste(2, &envoi));
    (nav, reception)
}

/// Les onglets endormis de chaque côté, dans l'ordre.
fn dorment(nav: &Navigation) -> Vec<bool> {
    let rangees = Cote::TOUS.into_iter().filter_map(|cote| nav.rangee(cote));
    rangees
        .flat_map(|rangee| rangee.panneaux().map(Panneau::dort))
        .collect()
}

/// La fenêtre entière, telle qu'elle se refait.
pub(in crate::navigation::tests) fn decrite(nav: &Navigation) -> FenetreDecrite {
    let rangee = |rangee: &Rangee| RangeeDecrite {
        onglets: rangee.panneaux().map(Panneau::decrire).collect(),
        actif: rangee.onglet_actif(),
    };
    FenetreDecrite {
        rangees: nav.rangees().map(rangee).collect(),
        double: nav.double(),
        actif: nav.actif(),
        ..FenetreDecrite::default()
    }
}

#[test]
fn decrire_puis_reprendre_rend_la_meme_fenetre() {
    let mut b = banc_revenu_a_b();
    b.nav.nouvel_onglet_sur(&b.racine.join("a"));
    b.nav.activer_onglet(0);
    b.en_double_sur("c");
    b.nav.cliquer(0, Modificateurs::default());
    let voulue = decrite(&b.nav);
    assert!(voulue.double);
    assert_eq!(voulue.actif, Cote::Second);
    let combien: Vec<usize> = voulue.rangees.iter().map(|r| r.onglets.len()).collect();
    assert_eq!(combien, [2, 1]);
    // Ce que la session en retient est la même, montrée ou décrite.
    assert_eq!(b.nav.retenue(None), voulue.retenue());

    // Une fenêtre cachée la reprend, une neuve naît avec : la même, avant comme après sa lecture.
    let (mut cachee, reception) = autre_fenetre(&b.t("a"));
    cachee.suspendre();
    cachee.reprendre(&voulue);
    let (envoi, de_la_neuve) = mpsc::channel();
    let neuve = Navigation::decrite(&voulue, poste(3, &envoi));
    for (mut nav, reception) in [(cachee, reception), (neuve, de_la_neuve)] {
        assert_eq!(decrite(&nav), voulue);
        finir(&mut nav, &reception);
        assert_eq!(decrite(&nav), voulue);
        assert!(nav.double());
        assert_eq!(nav.actif(), Cote::Second);
        assert_eq!(noms(&nav), ["c.txt"]);
        assert_eq!(nav.segments().last().unwrap().lieu.chemin, b.t("c"));
        // Elle vit : un disque parti fait relire ce qui se montre.
        assert!(nav.volumes_changes(|_| false, &[]));
        finir(&mut nav, &reception);
    }
}

#[test]
fn une_fenetre_double_resservie_replie_ses_deux_chemins() {
    // Slint n'annonce la place d'un chemin que quand elle change : la fenêtre cachée resservie à
    // deux panneaux garde les siennes, et seuls ses segments, recréés, se mesurent de nouveau.
    let mut b = banc(&[("a", &[]), ("b", &[])]);
    b.en_double_sur("b");
    let places = [(Cote::Premier, 200.0), (Cote::Second, 180.0)];
    for (cote, place) in places {
        assert!(b.nav.mesure_chemin(cote, place));
    }
    let voulue = decrite(&b.nav);
    b.nav.suspendre();
    b.nav.reprendre(&voulue);
    for (cote, place) in places {
        for i in 0..b.nav.rangee(cote).unwrap().segments().len() {
            assert!(b.nav.mesure_segment(cote, i, 100.0));
        }
        assert!(b.nav.replier_chemin(cote), "{cote:?}");
        assert!(
            !b.nav.mesure_chemin(cote, place),
            "{cote:?} : la même place"
        );
    }
}

#[test]
fn un_second_panneau_referme_se_reprend_referme() {
    let mut b = banc(&[("a", &[]), ("b", &["b.txt"])]);
    b.en_double_sur("b");
    b.nav.fermer_le_second();
    let refermee = decrite(&b.nav);
    assert!(!refermee.double);
    let (mut nav, reception) = autre_fenetre(&b.t("b"));
    nav.reprendre(&refermee);
    assert!(!nav.double());
    finir(&mut nav, &reception);
    // F10 le rouvre sur ses onglets.
    nav.ouvrir_le_second();
    finir(&mut nav, &reception);
    let second = nav.rangee(Cote::Second).unwrap().panneau();
    assert_eq!(second.emplacement(), b.t("b"));
    assert_eq!(second.contenu().entrees().len(), 1);
}

#[test]
fn la_session_suit_aussi_le_second_panneau_referme() {
    let mut b = banc(&[("a", &["a.txt"]), ("b", &[]), ("c", &[])]);
    b.en_double_sur("b");
    b.finir();
    let ouverte = b.nav.empreinte(None);
    b.nav.fermer_le_second();
    let refermee = b.nav.empreinte(None);
    assert_ne!(refermee, ouverte);
    // Un onglet du panneau refermé change de dossier : ce que la session en retient aussi.
    let c = b.t("c");
    let seconde = b.nav.seconde.as_mut().unwrap();
    let historique = &mut seconde.panneau_mut().historique;
    historique.remplacer_actuel(Lieu::sur(c));
    let changee = b.nav.empreinte(None);
    assert_ne!(changee, refermee);
    b.nav.cliquer(0, Modificateurs::default());
    b.nav.panneau_mut().trier_par(Colonne::Taille);
    assert_eq!(b.nav.empreinte(None), changee);
    assert_ne!(b.nav.empreinte(Some(Arrangement::Empiles)), changee);
}

#[test]
fn un_onglet_endormi_ne_lit_rien_avant_d_etre_montre() {
    let b = banc(&[("a", &["a.txt"]), ("b", &["b.txt"])]);
    let sur = |dossiers: &[&str]| RangeeDecrite {
        onglets: (dossiers.iter())
            .map(|d| OngletDecrit {
                pas: vec![Lieu::sur(b.t(d))],
                ..OngletDecrit::default()
            })
            .collect(),
        actif: 1,
    };
    let decrite = FenetreDecrite {
        rangees: vec![sur(&["a", "b"]), sur(&["b", "a", "a"])],
        double: true,
        ..FenetreDecrite::default()
    };
    let (mut nav, reception) = autre_fenetre(&b.t("a"));
    nav.reprendre(&decrite);
    let montres = [true, false, true, false, true];
    assert_eq!(dorment(&nav), montres);
    finir(&mut nav, &reception);
    assert_eq!(dorment(&nav), montres, "les autres dorment toujours");
    let endormi = nav
        .rangee(Cote::Premier)
        .unwrap()
        .panneaux()
        .next()
        .unwrap();
    assert!(endormi.contenu().entrees().is_empty() && !endormi.surveille());
    nav.activer_onglet(0);
    finir(&mut nav, &reception);
    assert_eq!(noms(&nav), ["a.txt"]);
}

#[test]
fn une_description_vide_ouvre_le_dossier_de_demarrage() {
    let b = banc(&[("a", &["a.txt"]), ("b", &["b.txt"])]);
    reglages::poser(Reglages {
        dossier_demarrage: b.t("a").to_str().unwrap().to_owned(),
        ..Reglages::default()
    });
    let vide = || RangeeDecrite {
        onglets: vec![OngletDecrit::default()],
        actif: 0,
    };
    let sur_b = OngletDecrit {
        pas: vec![Lieu::sur(b.t("b"))],
        ..OngletDecrit::default()
    };
    for (seconde, dossier) in [(vide(), "a"), (RangeeDecrite::seul(sur_b), "b")] {
        let decrite = FenetreDecrite {
            rangees: vec![vide(), seconde],
            double: true,
            actif: Cote::Second,
            ..FenetreDecrite::default()
        };
        let (envoi, reception) = mpsc::channel();
        let mut nav = Navigation::decrite(&decrite, poste(2, &envoi));
        finir(&mut nav, &reception);
        // Un panneau sans onglet n'est pas là : l'autre reste, seul.
        assert!(!nav.double());
        assert_eq!(nav.actif(), Cote::Premier);
        assert_eq!(nav.panneau().emplacement(), b.t(dossier));
    }
}
