//! L'affichage de chaque onglet, et ce que son dossier en retient (R807 à R810).

use recif_core::groupes::{Groupement, Jour};
use recif_core::session::{FenetreRetenue, OngletRetenu, RangeeRetenue};
use recif_core::tri::Tri;
use recif_core::vues::{Affichage, GenreVue, Vue};

use super::*;
use crate::navigation::decrit::{Depart, FenetreDecrite};
use crate::vues;

fn affichage(genre: GenreVue, colonne: Colonne, croissant: bool) -> Affichage {
    Affichage {
        vue: Vue {
            genre,
            ..Vue::default()
        },
        tri: Tri {
            colonne,
            croissant,
            ..Tri::default()
        },
    }
}

/// La liste compacte, par nom à l'envers.
fn regle() -> Affichage {
    affichage(GenreVue::Compacte, Colonne::Nom, false)
}

fn retenu(dossier: &Path) -> Affichage {
    vues::avec_retenues(|vues| vues.de(dossier))
}

/// Livre ce que rapportent les ouvriers jusqu'à ce que `fini` soit vrai.
fn finir_que(b: &mut Banc, fini: impl Fn(&Navigation) -> bool) {
    super::super::finir_que(&mut b.nav, &b.reception, fini);
}

#[test]
fn le_retour_au_dossier_reprend_son_tri() {
    let mut b = banc(&[("a", &["1.txt", "2.txt"]), ("b", &["1.txt", "2.txt"])]);
    b.nav.panneau_mut().poser_affichage(regle());
    assert_eq!(b.noms(Cote::Premier), ["2.txt", "1.txt"]);
    // Le tri ne suit plus l'onglet d'un dossier à l'autre.
    b.nav.aller(&b.racine.join("b"));
    assert_eq!(b.nav.panneau().affichage(), Affichage::default());
    b.finir();
    assert_eq!(b.noms(Cote::Premier), ["1.txt", "2.txt"]);
    // Dès le retour, avant la moindre lecture.
    b.nav.precedent();
    assert_eq!(b.nav.panneau().affichage(), regle());
    b.finir();
    assert_eq!(b.noms(Cote::Premier), ["2.txt", "1.txt"]);
    // Relu, il garde ce que l'onglet montre.
    vues::avec_retenues(|vues| vues.retenir(&b.racine.join("a"), &Affichage::default()));
    b.nav.active_mut().actualiser();
    b.finir();
    assert_eq!(b.nav.panneau().affichage(), regle());
}

#[test]
fn deux_onglets_du_meme_dossier_gardent_chacun_leur_vue() {
    let mut b = banc(&[("a", &["1.txt"])]);
    b.nav.panneau_mut().poser_affichage(regle());
    b.nav.nouvel_onglet_sur(&b.racine.join("a"));
    b.finir();
    assert_eq!(b.nav.panneau().affichage(), regle(), "celui du dossier");
    b.nav.panneau_mut().poser_affichage(Affichage::default());
    // Le dernier réglage est celui qu'on retient ; l'autre onglet garde le sien.
    assert_eq!(retenu(&b.t("a")), Affichage::default());
    b.nav.activer_onglet(0);
    assert_eq!(b.nav.panneau().affichage(), regle());
    b.nav.activer_onglet(1);
    assert_eq!(b.nav.panneau().affichage(), Affichage::default());
}

#[test]
fn rouvrir_un_onglet_rend_sa_vue() {
    let mut b = banc(&[("a", &["1.txt"]), ("b", &[])]);
    b.nav.panneau_mut().poser_affichage(regle());
    b.nav.nouvel_onglet_sur(&b.racine.join("b"));
    let rangee = b.nav.rangee(Cote::Premier).unwrap();
    let ferme = rangee.decrire_l_onglet(0).unwrap();
    b.nav.fermer_onglet_de(Cote::Premier, 0);
    // Le dossier a été réglé autrement entre-temps, d'un autre onglet.
    vues::retenir(&b.t("a"), &Affichage::default());
    b.nav.inserer(Cote::Premier, 0, &ferme);
    b.finir();
    assert_eq!(b.nav.panneau().affichage(), regle());
}

#[test]
fn un_second_panneau_referme_garde_ses_vues() {
    let mut b = banc(&[("a", &[]), ("b", &["1.txt", "2.txt"])]);
    b.en_double_sur("b");
    b.nav.panneau_mut().poser_affichage(regle());
    b.nav.fermer_le_second();
    vues::retenir(&b.t("b"), &Affichage::default());
    b.nav.ouvrir_le_second();
    b.finir();
    assert_eq!(b.panneau(Cote::Second).affichage(), regle());
    assert_eq!(b.noms(Cote::Second), ["2.txt", "1.txt"]);
}

#[test]
fn un_onglet_de_la_session_prend_l_affichage_de_son_dossier() {
    let b = banc(&[("a", &[]), ("b", &["1.txt", "2.txt"])]);
    vues::retenir(&b.t("b"), &regle());
    let onglet = |nom: &str| OngletRetenu::from(b.t(nom).as_path());
    let retenue = FenetreRetenue {
        rangees: vec![RangeeRetenue {
            onglets: vec![onglet("a"), onglet("b")],
            actif: 1,
        }],
        ..FenetreRetenue::default()
    };
    let decrite = FenetreDecrite::depuis(&retenue, None);
    let affichages = |decrite: &FenetreDecrite| {
        let onglets = decrite.rangees.iter().flat_map(|r| &r.onglets);
        onglets.map(|o| o.affichage).collect::<Vec<_>>()
    };
    let (en_b, defaut) = (regle(), Affichage::default());
    assert_eq!(affichages(&decrite), [defaut, en_b]);
    // Les deux dossiers d'un lancement à deux panneaux aussi.
    let Depart::Fenetre(double) = Depart::sur(b.t("a"), Some(b.t("b"))) else {
        panic!("deux panneaux");
    };
    assert_eq!(affichages(&double), [defaut, en_b]);
}

#[test]
fn les_vues_suivent_ce_que_voit_une_surveillance() {
    let mut b = banc(&[(r"a\dedans", &[]), ("b", &[])]);
    b.nav.panneau_mut().poser_affichage(regle());
    let compacte = affichage(GenreVue::Compacte, Colonne::Nom, true);
    vues::retenir(&b.t("b"), &compacte);
    // Un sous-dossier renommé par un autre programme, dans le dossier montré.
    b.nav.aller(&b.racine.clone());
    b.finir();
    fs::rename(b.t("b"), b.t("c")).unwrap();
    finir_que(&mut b, |nav| {
        let contenu = nav.panneau().contenu();
        contenu.entrees().iter().any(|e| e.nom == "c")
    });
    assert_eq!(retenu(&b.t("c")), compacte);
    assert_eq!(retenu(&b.t("b")), Affichage::default());
    // Le dossier montré lui-même.
    b.nav.aller(&b.racine.join(r"a\dedans"));
    b.finir();
    let (avant, apres) = (b.t(r"a\dedans"), b.t(r"a\ailleurs"));
    assert_eq!(retenu(&avant), regle());
    fs::rename(&avant, &apres).unwrap();
    b.nav.verifier_chemins();
    finir_que(&mut b, |nav| nav.panneau().emplacement() == apres);
    assert_eq!(retenu(&apres), regle());
    assert_eq!(retenu(&avant), Affichage::default());
    assert_eq!(
        b.nav.panneau().affichage(),
        regle(),
        "l'onglet garde le sien"
    );
}

#[test]
fn le_jour_change_quand_la_fenetre_revient() {
    let (mercredi, jeudi) = [23, 24]
        .map(|jour| Jour {
            annee: 2026,
            mois: 12,
            jour,
        })
        .into();
    crate::jour::fixer(mercredi);
    let mut b = banc(&[("a", &["1.txt"]), ("b", &["2.txt"])]);
    let mut par_date = Affichage::default();
    par_date.tri.groupe = Groupement::Date(Jour::default());
    b.nav.panneau_mut().poser_affichage(par_date);
    // Un onglet caché, un second panneau qui ne regroupe rien.
    b.nav.nouvel_onglet_sur(&b.racine.join("a"));
    b.en_double_sur("b");
    let vus = |b: &Banc| -> Vec<Groupement> {
        (b.nav.tous_les_panneaux())
            .map(|p| p.affichage().tri.groupe)
            .collect()
    };
    let attendus = |jour| {
        [
            Groupement::Date(jour),
            Groupement::Date(jour),
            Groupement::Aucun,
        ]
    };
    assert_eq!(vus(&b), attendus(mercredi));

    assert!(b.nav.poser_le_jour(mercredi).is_empty(), "le même jour");
    assert_eq!(b.nav.poser_le_jour(jeudi), [Cote::Premier]);
    assert_eq!(vus(&b), attendus(jeudi));
    assert_eq!(retenu(&b.t("a")), par_date, "le jour ne se retient pas");
}
