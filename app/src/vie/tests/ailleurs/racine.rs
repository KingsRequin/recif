//! À la racine d'un lieu distant (R2357) : aucun dossier n'y naît, et aucun de ceux qui y sont n'en part.

use std::fs;

use recif_core::depot::{EffetsDepot, Touches};
use recif_sys::glisser::Depart;

use super::rapporter::Copie;
use super::*;
use crate::liaison::depot::{self, Lache};
use crate::liaison::essais::vide_de;

const RAISON: &str = "Récif ne pourrait plus renommer ni effacer ce dossier";

fn a_la_racine() -> Copie {
    Copie::depuis(lieu(app().hote, "/"))
}

impl Copie {
    #[track_caller]
    fn refuse_a_la_racine(&self, avant: &[String]) {
        assert_eq!(self.chez(), avant);
        assert!(self.dits().contains(RAISON), "{}", self.dits());
        assert_eq!(self.question(), None);
        for geste in [Geste::CreerDossier, Geste::EcrireProvisoire] {
            assert_eq!(self.e.fictif.lieux.compte(geste), 0);
        }
    }
}

#[test]
fn aucun_dossier_ne_se_cree_a_la_racine() {
    let c = a_la_racine();
    let avant = c.chez();
    c.e.texte("n", true, true);
    c.tourner();
    c.refuse_a_la_racine(&avant);
    // Un fichier s'efface : il passe.
    c.agir(Action::NouveauFichier);
    assert!(c.a("/Nouveau document texte.txt"), "{}", c.dits());
}

#[test]
fn f7_n_envoie_aucun_dossier_a_la_racine() {
    let c = a_la_racine();
    let avant = c.chez();
    fs::create_dir(c.e.banc.chemin(r"b\neuf")).unwrap();
    c.poser("z.txt", "zzz");
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    c.e.texte("a", true, false);
    c.f7();
    c.refuse_a_la_racine(&avant);
    c.choisir_en_face(1);
    c.f7();
    assert_eq!(c.contenu("/z.txt"), "zzz");
}

#[test]
fn glisser_n_y_depose_aucun_dossier() {
    let c = a_la_racine();
    let avant = c.chez();
    fs::create_dir(c.e.banc.chemin(r"b\neuf")).unwrap();
    c.poser("z.txt", "zzz");
    let lacher = |rang| {
        let (x, y) = vide_de(c.e.numero, Cote::Premier);
        let touches = Touches::default();
        c.e.fictif.lache.set(Some(Lache { x, y, touches }));
        c.e.geste(|p| p.invoke_glisser_ligne(CoteUi::Second, rang, false));
        c.tourner();
    };
    lacher(0);
    // Le curseur l'a refusé : rien ne s'est lâché.
    assert_eq!(c.chez(), avant);
    // D'une autre appli, rien ne dit d'avance qu'un dossier en est : l'envoi le voit avant de commencer.
    let neuf = c.e.banc.chemin(r"b\neuf");
    let (x, y) = vide_de(c.e.numero, Cote::Premier);
    let touches = Touches::default();
    let depart = Depart {
        chemins: vec![neuf],
        droit: false,
        noms: Vec::new(),
        image: None,
        permis: EffetsDepot::COPIE,
    };
    depot::lacher(c.e.numero, &depart, Lache { x, y, touches });
    c.tourner();
    c.refuse_a_la_racine(&avant);
    lacher(1);
    assert_eq!(c.contenu("/z.txt"), "zzz");
}

/// Le dossier de départ d'un compte n'est pas la racine : rien n'y change.
#[test]
fn le_dossier_de_depart_n_est_pas_la_racine() {
    let c = Copie::depuis(lieu(app().hote, "/root"));
    c.e.texte("n", true, true);
    c.tourner();
    assert!(c.a("/root/Nouveau dossier"), "{}", c.dits());
}

/// Un dossier de premier niveau ne se renomme, ne se supprime ni ne se déplace : c'est éteint, avec la raison ; il se copie.
#[test]
fn les_gestes_du_premier_niveau_sont_eteints() {
    let c = a_la_racine();
    let rang = c.e.noms(Cote::Premier).iter().position(|n| n == "srv");
    c.e.choisir(rang.unwrap());
    let panneaux = c.e.ui.global::<Panneaux>();
    assert!(panneaux.get_peut_copier());
    assert!(!panneaux.get_peut_deplacer());
    for (action, geste) in [
        (Action::Renommer, "ne se renomme pas"),
        (Action::Supprimer, "ne s'efface pas"),
        (Action::DeplacerEnFace, "ne se déplace pas"),
    ] {
        c.agir(action);
        let dit = c.passager();
        assert!(dit.contains("racine") && dit.contains(geste), "{dit}");
        assert_eq!(c.question(), None);
    }
}
