//! Changer un raccourci dans la page de réglages : la touche attendue prend tout le clavier, dit pourquoi elle ne va pas,
//! et se prend à une autre commande si on le veut.

use recif_core::raccourcis::Commande;
use recif_core::reglages::Changement;
use recif_core::reglages::fichier::Constat;
use recif_ui::{Raccourcis, ReglagesUi};
use slint::{Model, SharedString};

use super::*;
use crate::{raccourcis, reglages};

const PROMPT: &str = "Appuie sur la nouvelle touche";
const AIDE: &str = "Échap : ne rien changer. Suppr : aucun raccourci.";

/// Ce que montre la ligne visée.
#[derive(Debug, PartialEq)]
struct Montree {
    en_saisie: bool,
    touche: String,
    note: String,
}

impl Essai {
    /// La page ouverte sur cette commande, qui attend sa touche.
    fn en_saisie(commande: Commande) -> Self {
        let e = Self::au_clavier_sur(&cle(commande));
        e.presser(Key::Return);
        assert_eq!(e.montree().touche, PROMPT);
        e
    }

    fn montree(&self) -> Montree {
        let ligne = self.ligne_visee();
        Montree {
            en_saisie: ligne.en_saisie,
            touche: ligne.touche.into(),
            note: ligne.note.into(),
        }
    }

    /// Les gestes de la ligne visée.
    fn gestes(&self) -> Vec<String> {
        let gestes = self.ligne_visee().gestes;
        gestes.iter().map(|g| g.libelle.into()).collect()
    }

    /// `touche` avec toutes `tenues`, puis tout se relâche.
    fn frapper(&self, tenues: &[Key], touche: impl Into<SharedString>) {
        let tenues = || tenues.iter().map(|t| SharedString::from(*t));
        for text in tenues() {
            self.evenement(WindowEvent::KeyPressed { text });
        }
        self.presser(touche);
        for text in tenues() {
            self.evenement(WindowEvent::KeyReleased { text });
        }
    }

    /// Les réglages n'ont plus que ces raccourcis.
    fn poser(&self, voulus: &[(Commande, &str)]) {
        for (cle, _) in ecrits() {
            reglages::changer(Changement::Raccourci(cle, None));
        }
        for (commande, touche) in voulus {
            let touche = Some((*touche).to_owned());
            reglages::changer(Changement::Raccourci(commande.cle().into(), touche));
        }
        self.tourner();
    }

    fn evenement(&self, evenement: WindowEvent) {
        self.ui.window().dispatch_event(evenement);
        self.tourner();
    }
}

fn cle(commande: Commande) -> String {
    format!("touche.{}", commande.cle())
}

/// Ce que disent les réglages, dans l'ordre de leurs clés.
fn ecrits() -> Vec<(String, String)> {
    reglages::avec(|r| r.raccourcis.clone())
        .into_iter()
        .collect()
}

fn ecrit(commande: Commande, touche: &str) -> (String, String) {
    (commande.cle().to_owned(), touche.to_owned())
}

#[test]
fn pendant_la_saisie_rien_n_agit() {
    let e = Essai::en_saisie(Commande::Renommer);
    let onglets = e.onglets();
    // Ce que les autres commandes ont se dispute, ce qui est fixe se refuse : aucune n'agit, la page reste.
    for commande in Commande::TOUTES {
        for touche in commande.d_origine() {
            let est_la_sienne = commande == Commande::Renommer;
            let retire = touche.texte() == "Suppr";
            // Avec Maj, la virgule écrit un autre signe sur un vrai clavier.
            let autre_signe = touche.texte() == "Ctrl+Maj+virgule";
            if est_la_sienne || retire || autre_signe {
                continue;
            }
            let tenues = [
                (touche.ctrl, Key::Control),
                (touche.alt, Key::Alt),
                (touche.maj, Key::Shift),
            ];
            let tenues: Vec<_> = tenues.iter().filter(|t| t.0).map(|t| t.1).collect();
            e.frapper(&tenues, texte_de(&touche));
            let montree = e.montree();
            assert!(montree.en_saisie, "{commande:?}");
            let attendue = format!("Déjà prise par « {} »", commande.nom());
            assert!(
                montree.note.starts_with(&attendue),
                "{commande:?} : {montree:?}"
            );
        }
    }
    for touche in [
        Key::Tab,
        Key::Backtab,
        Key::Space,
        Key::DownArrow,
        Key::PageDown,
        Key::Home,
    ] {
        e.presser(touche);
        assert!(e.montree().en_saisie);
        assert!(e.montree().note.starts_with("Cette touche est fixe"));
    }
    assert!(e.boite_ouverte());
    assert_eq!((e.onglets(), ecrits()), (onglets, Vec::new()));
    assert!(e.fictif.lances.take().is_empty());
}

/// Ce que Slint donne d'une touche.
fn texte_de(touche: &recif_core::raccourcis::Touche) -> SharedString {
    use recif_core::raccourcis::{Code, Nommee};
    match touche.code {
        Code::Lettre(c) | Code::Signe(c) => c.into(),
        Code::Chiffre(chiffre) => char::from(b'0' + chiffre).into(),
        Code::F(numero) => {
            let f1 = u32::from(char::from(Key::F1));
            char::from_u32(f1 + u32::from(numero) - 1).unwrap().into()
        }
        Code::Nommee(Nommee::PagePrec) => Key::PageUp.into(),
        Code::Nommee(Nommee::PageSuiv) => Key::PageDown.into(),
        Code::Nommee(Nommee::Suppr) => Key::Delete.into(),
        Code::Nommee(autre) => panic!("{autre:?}"),
    }
}

#[test]
fn une_touche_libre_se_prend_et_se_montre() {
    let e = Essai::en_saisie(Commande::NouvelOnglet);
    e.frapper(&[Key::Control, Key::Shift], "K");
    let montree = e.montree();
    assert!(!montree.en_saisie);
    assert_eq!((&*montree.touche, &*montree.note), ("Ctrl+Maj+K", ""));
    assert_eq!(ecrits(), [ecrit(Commande::NouvelOnglet, "Ctrl+Maj+K")]);
    // Celle d'origine, pressée, ne s'écrit pas (R2922).
    e.presser(Key::Return);
    e.avec(Key::Control, "t");
    assert_eq!(ecrits(), []);
    // La sienne ne change rien.
    e.presser(Key::Return);
    e.avec(Key::Control, "t");
    assert!(!e.montree().en_saisie && ecrits().is_empty());
}

/// Entrée ouvre la saisie : tenue, elle ne se refuse pas aussitôt.
#[test]
fn une_touche_tenue_ne_compte_qu_une_fois() {
    let e = Essai::au_clavier_sur(&cle(Commande::Apercu));
    e.tenir(Key::Return);
    let montree = e.montree();
    assert_eq!((&*montree.touche, &*montree.note), (PROMPT, AIDE));
}

#[test]
fn ce_qui_est_tenu_se_montre_des_deux_cotes_du_clavier() {
    let e = Essai::en_saisie(Commande::Apercu);
    for (touche, tenue) in [
        (Key::Control, "Ctrl+"),
        (Key::ControlR, "Ctrl+"),
        (Key::Shift, "Maj+"),
        (Key::ShiftR, "Maj+"),
        (Key::Alt, "Alt+"),
        (Key::Meta, "Win+"),
    ] {
        let text = SharedString::from(touche);
        e.evenement(WindowEvent::KeyPressed { text: text.clone() });
        assert_eq!(e.montree().touche, tenue, "{touche:?}");
        e.evenement(WindowEvent::KeyReleased { text });
        assert_eq!(e.montree().touche, PROMPT, "{touche:?}");
        assert_eq!(e.montree().note, AIDE);
    }
}

#[test]
fn alt_f4_est_refuse() {
    let e = Essai::en_saisie(Commande::Renommer);
    for (tenues, touche, raison) in [
        (
            &[Key::Alt][..],
            SharedString::from(Key::F4),
            "Windows garde",
        ),
        (&[Key::Alt], " ".into(), "Windows garde"),
        (&[Key::Shift], Key::F10.into(), "Windows garde"),
        (&[Key::Meta], "e".into(), "Windows garde"),
        (
            &[Key::Control, Key::Alt],
            "k".into(),
            "Ctrl et Alt ensemble",
        ),
        (&[], "k".into(), "Il faut Ctrl ou Alt"),
        (&[Key::Shift], "K".into(), "Il faut Ctrl ou Alt"),
        (&[Key::Control], "c".into(), "Cette touche est fixe"),
        (&[Key::Control], "漢".into(), "Récif ne reconnaît pas"),
    ] {
        e.frapper(tenues, touche.clone());
        let montree = e.montree();
        assert!(montree.en_saisie, "{touche:?}");
        assert!(montree.note.starts_with(raison), "{touche:?} : {montree:?}");
    }
    assert!(e.boite_ouverte() && ecrits().is_empty());
}

#[test]
fn prendre_une_touche_l_enleve_a_l_autre() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    // Au clavier par Entrée, à la souris par le bouton.
    for a_la_souris in [false, true] {
        e.poser(&[]);
        e.viser(&cle(Commande::Renommer));
        e.presser(Key::Return);
        e.presser(Key::F7);
        let disputee = e.montree();
        assert_eq!(disputee.touche, "F7");
        assert!(
            disputee
                .note
                .starts_with("Déjà prise par « Copier en face »")
        );
        assert_eq!(e.gestes(), ["La prendre quand même"]);
        assert_eq!(ecrits(), [], "rien ne se vole en silence");
        if a_la_souris {
            let rang = e.sous_le_clavier().0;
            e.page_de_reglages().invoke_faire(rang, 0);
            e.tourner();
        } else {
            e.presser(Key::Return);
        }
        let attendus = [
            ecrit(Commande::CopierEnFace, ""),
            ecrit(Commande::Renommer, "F7"),
        ];
        assert_eq!(ecrits(), attendus);
        assert!(e.boite_ouverte() && e.gestes().is_empty());
        let en_face = e.reglage(&cle(Commande::CopierEnFace));
        assert!(en_face.touche.is_empty() && en_face.change);
        assert_eq!(e.reglage(&cle(Commande::Renommer)).touche, "F7");
        assert_eq!(reglages::constat(), Constat::Absent, "rien de faux");
    }
}

/// Une autre touche, ou Échap, laisse la première à qui elle est.
#[test]
fn une_touche_disputee_se_laisse() {
    let e = Essai::en_saisie(Commande::Renommer);
    e.presser(Key::F7);
    e.presser(Key::F9);
    assert_eq!(ecrits(), [ecrit(Commande::Renommer, "F9")]);
    e.presser(Key::Return);
    e.presser(Key::F7);
    e.presser(Key::Escape);
    assert!(!e.montree().en_saisie && e.boite_ouverte());
    assert_eq!(ecrits(), [ecrit(Commande::Renommer, "F9")]);
}

/// « Rechercher ici » a trois touches : lui prendre F3 ne lui enlève pas Ctrl+F (R2921).
#[test]
fn prendre_une_touche_cachee_laisse_celle_qui_se_montre() {
    let e = Essai::en_saisie(Commande::Renommer);
    e.presser(Key::F3);
    assert!(
        e.montree()
            .note
            .starts_with("Déjà prise par « Rechercher ici »")
    );
    e.presser(Key::Return);
    let attendus = [
        ecrit(Commande::Rechercher, "Ctrl+F"),
        ecrit(Commande::Renommer, "F3"),
    ];
    assert_eq!(ecrits(), attendus);
}

/// Changer la touche montrée ne touche pas à l'autre, que la ligne montre aussi (R2952).
#[test]
fn changer_une_touche_laisse_la_seconde() {
    let e = Essai::au_clavier_sur(&cle(Commande::Rechercher));
    assert_eq!(e.montree().touche, "Ctrl+F, F3");
    let chemin = e.reglage(&cle(Commande::TaperChemin));
    assert_eq!(chemin.touche, "Ctrl+L, Alt+D");
    // Une variante avec Maj n'est pas une autre touche.
    assert_eq!(e.reglage(&cle(Commande::FermerOnglet)).touche, "Ctrl+W");
    e.presser(Key::Return);
    e.avec(Key::Control, "e");
    assert_eq!(e.montree().touche, "Ctrl+E, F3");
    let ecrite = "Ctrl+E, F3, Maj+F3";
    assert_eq!(ecrits(), [ecrit(Commande::Rechercher, ecrite)]);
    // Encore : seule la montrée part. La première d'origine : tout l'est de nouveau.
    e.presser(Key::Return);
    e.avec(Key::Control, "g");
    assert_eq!(e.montree().touche, "Ctrl+G, F3");
    e.presser(Key::Return);
    e.avec(Key::Control, "f");
    assert_eq!(ecrits(), []);
    // La seconde, pressée, devient la seule.
    e.presser(Key::Return);
    e.presser(Key::F3);
    assert_eq!(ecrits(), [ecrit(Commande::Rechercher, "F3, Maj+F3")]);
    assert_eq!(e.montree().touche, "F3");
    // Un fichier qui n'en a qu'une n'en a qu'une.
    e.poser(&[(Commande::Rechercher, "Ctrl+E")]);
    assert_eq!(e.montree().touche, "Ctrl+E");
    e.presser(Key::Return);
    e.avec(Key::Control, "g");
    assert_eq!(ecrits(), [ecrit(Commande::Rechercher, "Ctrl+G")]);
}

/// Une touche ajoutée à la main ne s'en va pas quand on represse celle d'origine ; rien ne s'efface que l'exacte origine.
#[test]
fn represser_l_origine_garde_la_touche_ajoutee() {
    let e = Essai::au_clavier_sur(&cle(Commande::Rechercher));
    let presser = |touche: &str| {
        e.presser(Key::Return);
        e.avec(Key::Control, touche);
    };
    e.poser(&[(Commande::Rechercher, "Ctrl+E, F9")]);
    presser("f");
    assert_eq!(ecrits(), [ecrit(Commande::Rechercher, "Ctrl+F, F9")]);
    // Déjà montrée : rien ne change.
    presser("f");
    assert_eq!(ecrits(), [ecrit(Commande::Rechercher, "Ctrl+F, F9")]);
    assert_eq!(e.montree().touche, "Ctrl+F, F9");
    // Une seule écrite : F3 ne revient pas sans qu'on le demande.
    e.poser(&[(Commande::Rechercher, "Ctrl+E")]);
    presser("f");
    assert_eq!(ecrits(), [ecrit(Commande::Rechercher, "Ctrl+F")]);
    // Avec les autres d'origine, tout l'est.
    e.poser(&[(Commande::Rechercher, "Ctrl+E, F3, Maj+F3")]);
    presser("f");
    assert_eq!(ecrits(), []);
}

/// La variante avec Maj d'une touche d'origine revient avec elle, si personne ne l'a prise.
#[test]
fn une_touche_d_origine_revient_avec_sa_variante() {
    let e = Essai::au_clavier_sur(&cle(Commande::FermerOnglet));
    let presser = |touche: &str| {
        e.presser(Key::Return);
        e.avec(Key::Control, touche);
    };
    presser("q");
    assert_eq!(ecrits(), [ecrit(Commande::FermerOnglet, "Ctrl+Q")]);
    presser("w");
    assert_eq!(ecrits(), []);
    // Represser celle qui se montre n'écrit rien, même si l'autre est prise.
    let prise = ecrit(Commande::Renommer, "Ctrl+Maj+W");
    e.poser(&[(Commande::Renommer, "Ctrl+Maj+W")]);
    presser("w");
    assert_eq!(ecrits(), std::slice::from_ref(&prise));
    presser("q");
    presser("w");
    assert_eq!(ecrits(), [ecrit(Commande::FermerOnglet, "Ctrl+W"), prise]);
    // Écrite exprès sans elle, puis repressée : elle ne revient pas.
    e.poser(&[(Commande::FermerOnglet, "Ctrl+W")]);
    presser("w");
    assert_eq!(ecrits(), [ecrit(Commande::FermerOnglet, "Ctrl+W")]);
}

/// Prendre à une commande la touche qu'elle montre lui laisse l'autre.
#[test]
fn prendre_la_touche_montree_laisse_la_seconde() {
    let e = Essai::en_saisie(Commande::Renommer);
    e.avec(Key::Control, "f");
    assert_eq!(e.montree().touche, "Ctrl+F");
    e.presser(Key::Return);
    let attendus = [
        ecrit(Commande::Rechercher, "F3, Maj+F3"),
        ecrit(Commande::Renommer, "Ctrl+F"),
    ];
    assert_eq!(ecrits(), attendus);
    assert_eq!(e.reglage(&cle(Commande::Rechercher)).touche, "F3");
}

/// Une seule de ses touches est prise : l'avis la nomme, sans dire que la commande n'en a plus.
#[test]
fn l_avis_nomme_la_touche_prise_d_une_commande_qui_en_garde_une() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    e.poser(&[(Commande::Renommer, "Ctrl+E, F7")]);
    let avis = e.page_de_reglages().get_lignes().row_data(0).unwrap();
    assert_eq!(avis.libelle, "Un raccourci de reglages.toml est déjà pris");
    let raison = "F7 est déjà à « Copier en face ».";
    assert_eq!(avis.detail, format!("« Renommer » : {raison}"));
    let montree = e.montree();
    assert_eq!((&*montree.touche, &*montree.note), ("Ctrl+E", raison));
}

#[test]
fn remettre_d_origine_quand_l_origine_est_prise() {
    // Avant et après elle dans la table.
    let e = Essai::au_clavier_sur(&cle(Commande::NouvelOnglet));
    for autre in [Commande::OngletSuivant, Commande::Renommer] {
        e.poser(&[(Commande::NouvelOnglet, "Ctrl+E"), (autre, "Ctrl+T")]);
        let avant = ecrits();
        e.presser(Key::Delete);
        let disputee = e.montree();
        assert!(disputee.en_saisie);
        assert_eq!(disputee.touche, "Ctrl+T");
        let attendue = format!("Déjà prise par « {} »", autre.nom());
        assert!(disputee.note.starts_with(&attendue), "{disputee:?}");
        e.presser(Key::Escape);
        assert_eq!(ecrits(), avant);
        e.presser(Key::Delete);
        e.presser(Key::Return);
        assert_eq!(ecrits(), [ecrit(autre, "")]);
        assert_eq!(e.montree().touche, "Ctrl+T");
    }
}

#[test]
fn suppr_retire_le_raccourci() {
    let e = Essai::en_saisie(Commande::Apercu);
    e.presser(Key::Delete);
    let montree = e.montree();
    assert!(!montree.en_saisie && montree.touche.is_empty());
    assert_eq!(ecrits(), [ecrit(Commande::Apercu, "")]);
    assert_eq!(raccourcis::texte(Commande::Apercu), "");
}

#[test]
fn la_page_se_ferme_toujours_par_echap() {
    let e = Essai::en_saisie(Commande::Reglages);
    // Même avec un modificateur, Échap renonce à la saisie, et ne se prend jamais.
    for tenues in [&[][..], &[Key::Shift], &[Key::Control], &[Key::Alt]] {
        e.frapper(tenues, Key::Escape);
        assert!(e.boite_ouverte());
        assert!(!e.montree().en_saisie, "{tenues:?}");
        e.presser(Key::Return);
        assert!(e.montree().en_saisie);
    }
    // Sans aucune touche pour « Réglages ».
    e.presser(Key::Delete);
    e.presser(Key::Escape);
    assert!(!e.boite_ouverte());
    assert_eq!(ecrits(), [ecrit(Commande::Reglages, "")]);
}

/// La fenêtre quittée pendant la saisie, Ctrl tenue : rien ne change, et Ctrl ne reste pas tenue au retour.
#[test]
fn quitter_la_fenetre_arrete_la_saisie() {
    let e = Essai::en_saisie(Commande::Renommer);
    e.evenement(WindowEvent::WindowActiveChanged(true));
    let ctrl = SharedString::from(Key::Control);
    e.evenement(WindowEvent::KeyPressed { text: ctrl });
    e.evenement(WindowEvent::WindowActiveChanged(false));
    assert!(!e.montree().en_saisie);
    e.evenement(WindowEvent::WindowActiveChanged(true));
    e.presser(Key::Return);
    assert_eq!(e.montree().touche, PROMPT);
    e.presser("k");
    assert!(e.montree().note.starts_with("Il faut Ctrl"));
    // La page fermée par le voile, puis rouverte : plus rien n'attend.
    e.ui.global::<recif_ui::Boites>().invoke_renoncer();
    e.tourner();
    e.ouvrir_les_reglages();
    e.viser(&cle(Commande::Renommer));
    assert!(!e.montree().en_saisie && ecrits().is_empty());
}

#[test]
fn tout_remettre_d_origine_s_annule() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    e.poser(&[(Commande::Renommer, "F9"), (Commande::Apercu, "")]);
    let avant = ecrits();
    e.viser("raccourcis");
    assert_eq!(e.gestes(), ["Tout remettre d'origine"]);
    e.presser(Key::Return);
    assert!(ecrits().is_empty());
    assert_eq!(e.gestes(), ["Annuler"]);
    e.presser(Key::Return);
    assert_eq!(ecrits(), avant);
    e.presser(Key::Return);
    // Un autre changement ferme la porte.
    e.viser(&cle(Commande::Renommer));
    e.presser(Key::Return);
    e.presser(Key::F9);
    e.presser(Key::Delete);
    assert!(ecrits().is_empty());
    assert_eq!(e.rang_de_la_ligne("raccourcis"), None);
}

/// La page ouverte dans une autre fenêtre propose aussi d'annuler, dès que tout est remis.
#[test]
fn annuler_se_propose_dans_toutes_les_fenetres() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    e.tourner();
    let autre = e.banc.derniere_fenetre();
    let page = autre.global::<ReglagesUi>();
    page.invoke_ouvrir();
    e.tourner();
    let raccourcis = page
        .get_rubriques()
        .iter()
        .position(|r| r.libelle == "Raccourcis");
    page.invoke_aller(raccourcis.unwrap() as i32);
    e.tourner();
    let geste = || {
        let lignes = page.get_lignes();
        let tous = lignes.iter().find(|l| l.cle == "raccourcis")?;
        Some(String::from(tous.gestes.row_data(0)?.libelle))
    };
    e.poser(&[(Commande::Renommer, "F9")]);
    assert_eq!(geste().as_deref(), Some("Tout remettre d'origine"));
    e.viser("raccourcis");
    // Aussitôt, sans qu'autre chose ne redessine la page.
    for attendu in ["Annuler", "Tout remettre d'origine"] {
        let text = SharedString::from(Key::Return);
        (e.ui.window()).dispatch_event(WindowEvent::KeyPressed { text });
        assert_eq!(geste().as_deref(), Some(attendu));
        let text = SharedString::from(Key::Return);
        e.evenement(WindowEvent::KeyReleased { text });
    }
}

#[test]
fn changer_se_voit_dans_les_menus_de_toutes_les_fenetres() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    e.tourner();
    let autre = e.banc.derniere_fenetre();
    e.presser(Key::Return);
    e.avec(Key::Control, "e");
    e.viser(&cle(Commande::CopierEnFace));
    e.presser(Key::Return);
    e.frapper(&[Key::Control, Key::Shift], "D");
    for ui in [&e.ui, &autre] {
        let barre = ui.get_actions_barre();
        let renommer = barre.iter().find(|l| l.libelle == "Renommer");
        assert_eq!(renommer.unwrap().raccourci, "Ctrl+E");
        assert_eq!(ui.global::<Raccourcis>().get_copier_en_face(), "Ctrl+Maj+D");
    }
}

/// Une touche déjà prise se comprend très bien : l'avis dit à qui elle est, et que la commande n'en a plus.
#[test]
fn l_avis_dit_qui_a_la_touche() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    let avis = |ecrits: &[(Commande, &str)]| {
        e.poser(ecrits);
        let avis = e.page_de_reglages().get_lignes().row_data(0).unwrap();
        let note = String::from(e.reglage(&cle(Commande::Renommer)).note);
        (String::from(avis.libelle), String::from(avis.detail), note)
    };
    let (titre, detail, note) = avis(&[(Commande::Renommer, "F7")]);
    assert_eq!(titre, "Un raccourci de reglages.toml est déjà pris");
    let raison = "F7 est déjà à « Copier en face ».";
    assert_eq!(detail, format!("« Renommer » n'a plus de touche. {raison}"));
    assert_eq!(note, raison);
    // Une autre faute, elle, garde la touche d'origine.
    let (titre, detail, note) = avis(&[(Commande::Renommer, "F7"), (Commande::Apercu, "k")]);
    assert_eq!(titre, "Des valeurs de reglages.toml ne vont pas");
    assert_eq!(
        detail,
        format!(
            "« raccourcis.apercu » : celle d'origine vaut en attendant. « Renommer » n'a plus de touche. {raison}"
        )
    );
    assert_eq!(note, raison);
    let (titre, detail, note) = avis(&[(Commande::Renommer, "k")]);
    assert_eq!(titre, "Une valeur de reglages.toml ne se comprend pas");
    assert!(detail.contains("« raccourcis.renommer » : celle d'origine vaut"));
    assert_eq!(
        note,
        "La touche écrite dans reglages.toml ne va pas : celle d'origine vaut."
    );
}

/// Ce que « Cette touche est fixe » refuse se retrouve dans la page, avec ce qu'elle fait.
#[test]
fn les_touches_fixes_disent_ce_qu_elles_font() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    let lignes = e.ui.global::<ReglagesUi>().get_lignes();
    let fixes = lignes.iter().filter(|l| l.cle.starts_with("fixe."));
    let fixes: Vec<String> = fixes.map(|l| l.touche.into()).collect();
    let voulues = [
        "Ctrl+Tab, Ctrl+Maj+Tab",
        "Retour arrière",
        "Tab",
        "Ctrl+Entrée",
        "Menu, Maj+F10",
    ];
    for voulue in voulues {
        assert!(fixes.iter().any(|f| f == voulue), "{voulue}");
    }
}

/// Personne n'a rien écrit de faux, mais la touche d'origine est à une autre : la ligne « Aucun » le dit.
#[test]
fn aucun_dit_pourquoi() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    e.poser(&[(Commande::CopierEnFace, "F2")]);
    let montree = e.montree();
    assert_eq!(
        (&*montree.touche, &*montree.note),
        ("", "F2 est déjà à « Copier en face ».")
    );
    // Retirée exprès, il n'y a rien à dire.
    e.presser(Key::Return);
    e.presser(Key::Delete);
    assert_eq!(e.montree().note, "");
}

/// Suppr ou Échap tenue agit une fois : ce qui se répète ne va pas à la page.
#[test]
fn une_touche_tenue_n_agit_pas_sur_la_page_ensuite() {
    let e = Essai::en_saisie(Commande::Renommer);
    e.tenir(Key::Delete);
    assert!(!e.montree().en_saisie);
    assert_eq!(
        ecrits(),
        [ecrit(Commande::Renommer, "")],
        "retiré, pas remis"
    );
    e.presser(Key::Return);
    e.tenir(Key::Escape);
    assert!(e.boite_ouverte() && !e.montree().en_saisie);
    // Hors de la saisie aussi : seules les flèches et les pages se répètent.
    e.tenir(Key::Delete);
    assert_eq!(ecrits(), []);
    let rang = e.sous_le_clavier().0;
    e.tenir(Key::DownArrow);
    assert_eq!(e.sous_le_clavier().0, rang + 3);
}

/// Ctrl relâchée d'abord, Page suiv. se répète seule : rien ne défile avant qu'elle ne soit relâchée et pressée de nouveau.
#[test]
fn la_touche_saisie_ne_defile_pas_la_page() {
    let touche = || SharedString::from(Key::PageDown);
    let saisir = |e: &Essai| {
        e.viser(&cle(Commande::OngletSuivant));
        e.presser(Key::Return);
        let ctrl = SharedString::from(Key::Control);
        e.evenement(WindowEvent::KeyPressed { text: ctrl.clone() });
        e.evenement(WindowEvent::KeyPressed { text: touche() });
        e.evenement(WindowEvent::KeyReleased { text: ctrl });
        assert!(!e.montree().en_saisie);
        e.sous_le_clavier().0
    };
    let repeter = |e: &Essai| e.evenement(WindowEvent::KeyPressRepeated { text: touche() });
    let e = Essai::au_clavier_sur(&cle(Commande::OngletSuivant));
    let rang = saisir(&e);
    repeter(&e);
    assert_eq!(e.sous_le_clavier().0, rang);
    e.evenement(WindowEvent::KeyReleased { text: touche() });
    e.tenir(Key::PageDown);
    assert!(e.sous_le_clavier().0 > rang + 8, "elle défile de nouveau");
    // Relâchée pendant qu'une autre fenêtre avait le clavier.
    let rang = saisir(&e);
    e.evenement(WindowEvent::WindowActiveChanged(true));
    e.evenement(WindowEvent::WindowActiveChanged(false));
    e.evenement(WindowEvent::WindowActiveChanged(true));
    repeter(&e);
    assert!(e.sous_le_clavier().0 > rang);
}

/// AltGr écrit un signe, que Slint donne sans Ctrl ni Alt.
#[test]
fn alt_gr_est_refuse() {
    let e = Essai::en_saisie(Commande::Renommer);
    e.fictif.alt_tenu.set(true);
    for signe in ["€", "k", "@"] {
        e.presser(signe);
        assert!(e.montree().en_saisie);
        assert!(
            e.montree().note.starts_with("Ctrl et Alt ensemble"),
            "{signe}"
        );
    }
    e.fictif.alt_tenu.set(false);
    e.presser(Key::F9);
    assert_eq!(ecrits(), [ecrit(Commande::Renommer, "F9")]);
}

#[test]
fn changer_de_rubrique_arrete_la_saisie() {
    let e = Essai::au_clavier_sur(&cle(Commande::Renommer));
    for question in [false, true] {
        e.presser(Key::Return);
        if question {
            e.presser(Key::F7);
            assert_eq!(e.gestes().len(), 1);
        }
        e.page_de_reglages().invoke_aller(0);
        e.tourner();
        e.presser(Key::F9);
        e.viser(&cle(Commande::Renommer));
        let montree = e.montree();
        assert_eq!((montree.en_saisie, &*montree.touche), (false, "F2"));
        assert!(e.gestes().is_empty() && ecrits().is_empty());
    }
}

/// Le fichier, changé à la main, libère la touche pendant la question : il n'y a plus de question, ni rien à prendre.
#[test]
fn le_fichier_change_pendant_la_question() {
    let e = Essai::en_saisie(Commande::Renommer);
    let fichier = e.banc.chemin("reglages.toml");
    let ecrire = |texte: &str| {
        fs::write(&fichier, texte).unwrap();
        let avant = ecrits();
        reglages::relire();
        let debut = std::time::Instant::now();
        while ecrits() == avant {
            assert!(
                debut.elapsed() < Duration::from_secs(60),
                "rien ne se relit"
            );
            if let Ok(travail) = e.boucle.recv_timeout(Duration::from_millis(100)) {
                travail();
            }
            e.tourner();
        }
    };
    fs::write(&fichier, "version = 1\n").unwrap();
    reglages::charger(Some(fichier.clone()), false);
    e.presser(Key::F7);
    assert!(
        e.montree()
            .note
            .starts_with("Déjà prise par « Copier en face »")
    );
    ecrire("version = 1\n[raccourcis]\ncopier_en_face = \"F9\"\n");
    let montree = e.montree();
    assert!(montree.en_saisie && e.gestes().is_empty());
    assert_eq!((&*montree.touche, &*montree.note), (PROMPT, AIDE));
    e.presser(Key::Return);
    assert!(e.montree().en_saisie, "rien à accepter");
    // Une autre commande la prend à son tour : la question nomme la bonne.
    e.presser(Key::Escape);
    e.presser(Key::Return);
    e.presser(Key::F9);
    ecrire("version = 1\n[raccourcis]\napercu = \"F9\"\n");
    let attendue = format!("Déjà prise par « {} »", Commande::Apercu.nom());
    assert!(e.montree().note.starts_with(&attendue), "{:?}", e.montree());
}

/// « Rechercher ici » n'a perdu que F3 : c'est elle, et non Ctrl+F, que la question nomme.
#[test]
fn remettre_d_origine_nomme_la_touche_prise() {
    let e = Essai::en_saisie(Commande::Renommer);
    e.presser(Key::F3);
    e.presser(Key::Return);
    e.viser(&cle(Commande::Rechercher));
    e.presser(Key::Delete);
    let montree = e.montree();
    assert_eq!(montree.touche, "F3");
    assert!(montree.note.starts_with("Déjà prise par « Renommer »"));
    e.presser(Key::Return);
    assert_eq!(ecrits(), [ecrit(Commande::Renommer, "")]);
}

/// Aucune table à moitié changée ne se lit : elle dirait une touche prise deux fois.
#[test]
fn tout_remettre_d_origine_n_alerte_personne() {
    let alertes = || crate::journal::essai::combien_ici("déjà prise");
    let e = Essai::en_saisie(Commande::Renommer);
    e.presser(Key::F7);
    e.presser(Key::Return);
    assert_eq!(alertes(), 0);
    e.viser("raccourcis");
    for vides in [true, false] {
        e.presser(Key::Return);
        assert_eq!((ecrits().is_empty(), alertes()), (vides, 0));
    }
}

/// Écrite deux fois à la main, une touche est disputée par une commande qui ne l'a pas : la question la nomme quand même.
#[test]
fn la_question_nomme_une_touche_voulue_par_deux_commandes() {
    let e = Essai::au_clavier_sur(&cle(Commande::Rechercher));
    e.poser(&[
        (Commande::Rechercher, "Ctrl+F"),
        (Commande::Renommer, "Ctrl+F"),
    ]);
    e.presser(Key::Delete);
    let montree = e.montree();
    assert!(montree.note.starts_with("Déjà prise par « Renommer »"));
    assert_eq!(montree.touche, "Ctrl+F");
}
