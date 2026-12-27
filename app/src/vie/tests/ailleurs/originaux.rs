//! Les originaux d'un F8 vers ce PC : un bouton les propose, jamais une boîte ; et une fois partis, Ctrl+Z ne jette pas la seule
//! copie qui reste.

use recif_core::distant::Panne;
use recif_distant::Efface;

use super::apercu::telephone;
use super::rapporter::{Copie, contient, tout};
use super::*;
use crate::liaison::essais::relire;

const SUPPRIMER: &str = "Supprimer définitivement";

/// R2212 : l'avis dit où sont encore les originaux ; rien ne s'ouvre en plein travail.
#[test]
fn aucune_boite_ne_s_ouvre_seule() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.tout_choisir();
    c.touche(Key::F8, false);
    assert_eq!(c.arrives(), tout());
    assert_eq!(c.question(), None);
    assert!(c.garde().contains("encore sur « alpha »"), "{}", c.dits());
    assert_eq!(c.chez(), avant);
}

/// Copiés par F7, puis effacés par Suppr : la copie est la seule, Ctrl+Z ne la jette pas.
#[test]
fn ctrl_z_ne_jette_pas_la_seule_copie() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.f7();
    c.e.geste(|p| p.invoke_prendre(UN));
    c.tout_choisir();
    c.touche(Key::Delete, false);
    c.repondre(SUPPRIMER);
    assert!(!c.a("/srv/app/Cargo.toml") && !c.a("/srv/app/src"));
    for _ in 0..2 {
        c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
        c.ctrl_z();
        assert_eq!(c.arrives(), tout());
        assert!(c.e.fictif.corbeille.lock().unwrap().is_empty());
    }
    let dits = c.dits();
    assert!(dits.contains("ce sont les seules copies"), "{dits}");
}

/// F8 depuis un téléphone, puis les originaux : effacés, mais le téléphone s'en va avant la relecture. Rien ne dit qu'ils y sont
/// encore : Ctrl+Z ne touche pas aux copies de ce PC.
#[test]
fn ctrl_z_garde_les_copies_d_originaux_en_doute() {
    let c = Copie::depuis(telephone());
    let (lieux, hote) = (&c.e.fictif.lieux, telephone().hote);
    for nom in ["a.txt", "b.txt"] {
        lieux.fichier(&hote, format!("/sdcard/DCIM/{nom}"), "abc");
    }
    relire(c.e.numero, Cote::Premier);
    c.e.tourner();
    c.e.texte("a", true, false);
    c.touche(Key::F8, false);
    let copies = contient([("a.txt", "abc"), ("b.txt", "abc")]);
    assert_eq!(c.arrives(), copies);
    c.proposer_les_originaux("Supprimer les 2 originaux…");
    lieux.mener_la_suppression(&hote, |faux, chemins| {
        let hote = telephone().hote;
        for chemin in chemins {
            faux.oter(&hote, chemin.octets());
        }
        faux.fermer(&hote, Some(Panne::AucunAppareil));
        // Ce que rend une session du téléphone : voir `partis_sans_relecture_ils_sont_tous_en_doute`.
        let sorts = vec![Efface::Incertain; chemins.len()];
        (sorts, Err(Panne::Incertaine))
    });
    c.repondre(SUPPRIMER);
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    c.ctrl_z();
    assert_eq!(c.arrives(), copies, "{}", c.dits());
    assert!(c.e.fictif.corbeille.lock().unwrap().is_empty());
    let dits = c.dits();
    assert!(dits.contains("ne sont peut-être plus tous sur"), "{dits}");
    assert!(!dits.contains("ne sont plus sur"), "{dits}");
}

/// Le dossier copié par F8 est effacé là-bas par un autre avant le clic : sa copie est la seule, et Ctrl+Z ne la jette pas.
#[test]
fn ctrl_z_garde_la_copie_d_un_dossier_parti_sans_nous() {
    let c = Copie::nouvelle();
    c.e.choisir(DOSSIER);
    c.touche(Key::F8, false);
    let copies = c.arrives();
    assert!(!copies.is_empty());
    c.e.fictif.lieux.oter(&app().hote, "/srv/app/src");
    let geste = c.e.ui.global::<Panneaux>().get_avis_garde().geste;
    assert!(geste.starts_with("Supprimer"), "{geste}");
    c.proposer_les_originaux(&geste);
    c.repondre(SUPPRIMER);
    assert!(!c.dits().contains("il reste"), "{}", c.dits());
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    c.ctrl_z();
    assert_eq!(c.arrives(), copies, "{}", c.dits());
}

/// Son dossier est remplacé là-bas par un lien qui ne mène nulle part : la copie est peut-être la seule.
#[test]
fn ctrl_z_garde_la_copie_d_un_dossier_remplace() {
    let c = Copie::nouvelle();
    c.e.choisir(DOSSIER);
    c.touche(Key::F8, false);
    let copies = c.arrives();
    let (lieux, hote) = (&c.e.fictif.lieux, app().hote);
    lieux.oter(&hote, "/srv/app/src");
    lieux.lien(&hote, "/srv/app/src", "/srv/parti");
    let geste = c.e.ui.global::<Panneaux>().get_avis_garde().geste;
    c.proposer_les_originaux(&geste);
    c.repondre(SUPPRIMER);
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    c.ctrl_z();
    assert_eq!(c.arrives(), copies, "{}", c.dits());
    assert!(c.dits().contains("n'est peut-être plus"), "{}", c.dits());
}

/// Copié par F7, puis parti sans nous, avant Suppr ou pendant sa question : de même.
fn parti_sans_nous(pendant_la_question: bool) {
    let c = Copie::nouvelle();
    let (rang, chemin) = match pendant_la_question {
        true => (FICHIER, "/srv/app/Cargo.toml"),
        // Un dossier se compte avant la question : elle ne s'ouvre pas.
        false => (DOSSIER, "/srv/app/src"),
    };
    let oter = || c.e.fictif.lieux.oter(&app().hote, chemin);
    c.e.choisir(rang);
    c.f7();
    let copies = c.arrives();
    if !pendant_la_question {
        oter();
    }
    c.touche(Key::Delete, false);
    if pendant_la_question {
        oter();
        c.repondre(SUPPRIMER);
    }
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    c.ctrl_z();
    assert_eq!(c.arrives(), copies, "{}", c.dits());
    assert!(
        c.dits().contains("l'original n'est plus sur"),
        "{}",
        c.dits()
    );
}

#[test]
fn ctrl_z_garde_la_copie_d_un_original_parti_avant_suppr() {
    parti_sans_nous(false);
}

#[test]
fn ctrl_z_garde_la_copie_d_un_original_parti_pendant_la_question() {
    parti_sans_nous(true);
}

/// Le compte voit que l'un n'y est plus, et l'autre si ; puis « Annuler » : ce qu'il a vu reste vrai, et Ctrl+Z ne reprend que l'autre.
#[test]
fn ce_que_le_compte_a_vu_survit_a_annuler() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.f7();
    c.e.geste(|p| p.invoke_prendre(UN));
    c.tout_choisir();
    c.e.fictif.lieux.oter(&app().hote, "/srv/app/Cargo.toml");
    c.touche(Key::Delete, false);
    c.repondre("Annuler");
    assert!(c.a("/srv/app/src"));
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    c.ctrl_z();
    assert_eq!(
        c.arrives(),
        contient([("Cargo.toml", "abc")]),
        "{}",
        c.dits()
    );
}

/// Un seul des deux est parti : Ctrl+Z ne reprend que l'autre.
#[test]
fn ctrl_z_reprend_ce_qui_est_encore_la_bas() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.f7();
    c.e.choisir(FICHIER);
    c.touche(Key::Delete, false);
    c.repondre(SUPPRIMER);
    c.e.geste(|p| p.invoke_prendre(CoteUi::Second));
    c.ctrl_z();
    assert_eq!(c.arrives(), contient([("Cargo.toml", "abc")]));
    assert!(c.dits().contains("seule copie"), "{}", c.dits());
}

/// Un dossier a perdu un fichier que l'autre a gagné, derrière la boîte : le nombre est le même, pas les éléments. Rien ne part.
#[test]
fn ce_qui_part_est_ce_qui_a_ete_compte() {
    let c = Copie::nouvelle();
    let lieux = &c.e.fictif.lieux;
    lieux.fichier(&app().hote, "/srv/app/cache/x", "x");
    c.touche(Key::F5, false);
    c.tout_choisir_ailleurs();
    c.touche(Key::Delete, false);
    lieux.oter(&app().hote, "/srv/app/cache/x");
    lieux.fichier(&app().hote, "/srv/app/src/jamais-annonce.txt", "x");
    let avant = c.chez();
    c.repondre(SUPPRIMER);
    assert_eq!(c.chez(), avant, "{}", c.dits());
    assert!(c.garde().contains("rien n'a été supprimé"), "{}", c.dits());
}

/// Un envoi a remplacé l'original par un autre fichier : ce que la copie contient n'est plus que là.
#[test]
fn ctrl_z_garde_la_copie_d_un_original_remplace() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "un autre");
    c.e.choisir(FICHIER);
    c.f7();
    c.repondre("Garder les deux");
    let arrives = c.arrives();
    assert_eq!(arrives.len(), 2);
    let rang =
        c.e.noms(Cote::Second)
            .iter()
            .position(|n| n == "Cargo.toml");
    c.choisir_en_face(rang.unwrap());
    c.f7();
    c.repondre("Remplacer");
    assert_eq!(c.contenu("/srv/app/Cargo.toml"), "un autre");
    c.ctrl_z();
    assert_eq!(c.arrives(), arrives, "{}", c.dits());
}

/// Renvoyée avec lui, la copie n'est pas arrivée : elle reste la seule.
#[test]
fn ctrl_z_garde_une_copie_dont_le_renvoi_a_rate() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "un autre");
    c.e.choisir(FICHIER);
    c.f7();
    c.repondre("Garder les deux");
    let arrives = c.arrives();
    // Pour que `b` montre aussi la copie.
    c.poser("Cargo.toml", "un autre");
    c.choisir_en_face(0);
    c.e.texte("a", true, false);
    // Les deux, ensemble ; puis la copie, seule.
    for _ in 0..3 {
        c.e.fictif
            .lieux
            .rater(&app().hote, Geste::MettreEnPlace, Panne::DroitRefuse);
    }
    c.f7();
    c.repondre("Remplacer");
    assert_eq!(c.contenu("/srv/app/Cargo.toml"), "un autre");
    assert!(c.dits().contains("Cargo - Copie.toml"), "{}", c.dits());
    c.ctrl_z();
    assert_eq!(c.arrives(), arrives, "{}", c.dits());
}

/// Renvoyée telle quelle, la copie n'est pas seule : l'hôte a le même contenu.
#[test]
fn ctrl_z_reprend_une_copie_renvoyee() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.f7();
    c.poser("autre.txt", "x");
    let rang =
        c.e.noms(Cote::Second)
            .iter()
            .position(|n| n == "Cargo.toml");
    c.choisir_en_face(rang.unwrap());
    c.f7();
    c.repondre("Remplacer");
    c.ctrl_z();
    let reste = contient([("autre.txt", "x")]);
    assert_eq!(c.arrives(), reste, "{}", c.dits());
}

impl Copie {
    fn tout_choisir_ailleurs(&self) {
        self.e.texte("a", true, false);
        assert_eq!(
            noms_choisis(self.e.numero).len(),
            self.e.noms(Cote::Premier).len()
        );
    }
}
