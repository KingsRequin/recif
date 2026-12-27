//! L'offre d'effacer les originaux d'un F8 : ce que dit sa question, tant qu'elle dure, et comment elle se prend au clavier. Et ce
//! qui se demande pendant qu'un nom se tape.

use recif_core::distant::Panne;

use super::rapporter::{Copie, contient, tout};
use super::*;

const SUPPRIMER: &str = "Supprimer définitivement";
const UN_SEUL: &str = "Supprimer l'original…";
const LES_DEUX: &str = "Supprimer les 2 originaux…";

impl Copie {
    fn geste_offert(&self) -> String {
        let garde = self.e.ui.global::<Panneaux>().get_avis_garde();
        garde.geste.into()
    }

    /// Ferme l'avis gardé qui se montre.
    fn fermer_l_avis(&self) {
        let rang = self.e.ui.global::<Panneaux>().get_avis_garde().rang;
        assert_ne!(rang, 0);
        self.e.geste(|p| p.invoke_fermer_l_avis(rang));
    }

    /// F2 sur `rang`, puis ce début de nom, sans Entrée ni rien attendre.
    pub(super) fn commencer_un_nom(&self, rang: usize, debut: &str) {
        let panneaux = self.e.ui.global::<Panneaux>();
        panneaux.invoke_cliquer_ligne(UN, rang as i32, false, false);
        self.frapper(Key::F2);
        self.e.ui.set_texte_edite(debut.into());
    }
}

/// F8 sur un fichier : la question le nomme, et le dossier d'où il vient.
#[test]
fn la_question_nomme_le_seul_fichier() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.touche(Key::F8, false);
    c.proposer_les_originaux(UN_SEUL);
    let (titre, _) = c.question().expect("la question");
    assert_eq!(
        titre,
        "Supprimer définitivement l'original de « Cargo.toml », dans « app » sur « alpha » ?"
    );
}

/// L'effacement se refuse, ou s'abandonne : les originaux sont encore là, l'offre aussi. Partis, elle s'en va.
#[test]
fn l_offre_reste_tant_que_des_originaux_restent() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.touche(Key::F8, false);
    let avant = c.chez();
    (c.e.fictif.lieux).fermer(&app().hote, Some(Panne::Injoignable));
    c.proposer_les_originaux(LES_DEUX);
    c.repondre(SUPPRIMER);
    assert_eq!(c.chez(), avant);
    c.fermer_l_avis();
    assert_eq!(c.geste_offert(), LES_DEUX, "{}", c.dits());

    (c.e.fictif.lieux).fermer(&app().hote, None);
    // L'un refuse : il reste seul à proposer.
    (c.e.fictif.lieux).proteger(&app().hote, "/srv/app/src");
    c.proposer_les_originaux(LES_DEUX);
    c.repondre(SUPPRIMER);
    assert!(!c.a("/srv/app/Cargo.toml") && c.a("/srv/app/src/a.txt"));
    c.fermer_l_avis();
    assert_eq!(c.geste_offert(), UN_SEUL);
    let garde = c.garde();
    assert!(
        garde.contains("L'original est encore sur « alpha »"),
        "{garde}"
    );
}

/// Partis tous, par la question ou par Suppr, il n'y a plus rien à proposer.
#[test]
fn l_offre_s_en_va_avec_les_originaux() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.touche(Key::F8, false);
    c.e.geste(|p| p.invoke_prendre(UN));
    c.e.choisir(FICHIER);
    c.touche(Key::Delete, false);
    c.repondre(SUPPRIMER);
    assert_eq!(c.geste_offert(), UN_SEUL, "{}", c.dits());
    c.proposer_les_originaux(UN_SEUL);
    c.repondre(SUPPRIMER);
    assert_eq!(
        (c.garde(), c.geste_offert()),
        (String::new(), String::new())
    );
    assert_eq!(c.arrives(), tout());
}

/// Une question que l'hôte a fait attendre ne valide pas un nom à moitié tapé : elle vient une fois la saisie finie.
fn une_question_pendant_la_saisie(finir: impl FnOnce(&Copie)) -> Copie {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "le mien");
    c.e.choisir(FICHIER);
    c.frapper(Key::F7);
    c.commencer_un_nom(DOSSIER, "sr");
    c.e.tourner();
    assert_eq!(c.question(), None);
    assert_eq!(c.e.ui.get_texte_edite(), "sr");
    assert!(c.a("/srv/app/src"), "{:?}", c.chez());
    finir(&c);
    let (titre, _) = c.question().expect("celle des noms pris");
    assert!(titre.contains("déjà"), "{titre}");
    c.repondre("Annuler");
    assert_eq!(c.arrives(), contient([("Cargo.toml", "le mien")]));
    c
}

#[test]
fn une_question_attend_qu_un_nom_s_abandonne() {
    let c = une_question_pendant_la_saisie(|c| c.e.geste(|p| p.invoke_abandonner_nom(UN)));
    assert!(c.a("/srv/app/src"));
}

#[test]
fn une_question_attend_qu_un_nom_se_valide() {
    // Le nom validé attend derrière la question, chez le même hôte.
    let c = une_question_pendant_la_saisie(|c| {
        c.e.geste(|p| p.invoke_valider_nom(UN, "sources".into()));
    });
    assert!(c.a("/srv/app/sources"), "{:?}", c.chez());
}

/// Une autre saisie la fait attendre aussi.
fn une_question_pendant(commencer: impl FnOnce(&Copie), finir: impl FnOnce(&Copie)) {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "le mien");
    c.e.choisir(FICHIER);
    c.frapper(Key::F7);
    commencer(&c);
    c.e.tourner();
    assert_eq!(c.question(), None);
    finir(&c);
    c.e.tourner();
    let (titre, _) = c.question().expect("celle des noms pris");
    assert!(titre.contains("déjà"), "{titre}");
    c.repondre("Annuler");
}

#[test]
fn une_question_attend_la_fin_d_une_adresse() {
    une_question_pendant(
        |c| c.e.geste(|p| p.invoke_saisir(UN)),
        |c| c.e.geste(|p| p.invoke_annuler_saisie(UN)),
    );
}

#[test]
fn une_question_attend_la_fin_d_une_recherche() {
    une_question_pendant(
        |c| {
            c.e.ui.global::<Panneaux>().invoke_chercher(UN, false);
            // Son champ naît, et prend le clavier, à l'image suivante.
            c.e.ui.window().take_snapshot().unwrap();
            assert!(c.e.ui.get_occupee());
        },
        |c| c.e.geste(|p| p.invoke_fermer_recherche(UN)),
    );
}

/// Le bouton où est le clavier s'en va : Entrée ne presse plus rien, la liste reprend le clavier.
#[test]
fn un_bouton_qui_s_en_va_rend_le_clavier() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.touche(Key::F8, false);
    c.presser(Key::Backtab);
    assert!(c.e.ui.get_focus_ailleurs());
    let panneaux = c.e.ui.global::<Panneaux>();
    let mut garde = panneaux.get_avis_garde();
    garde.geste = "".into();
    garde.second = "Détails".into();
    panneaux.set_avis_garde(garde);
    c.e.tourner();
    assert!(!c.e.ui.get_focus_ailleurs());
}

/// « Arrêter » pendant cette attente : la question ne vient plus.
#[test]
fn une_question_arretee_pendant_la_saisie_ne_vient_pas() {
    let c = Copie::nouvelle();
    c.poser("Cargo.toml", "le mien");
    c.e.choisir(FICHIER);
    c.frapper(Key::F7);
    c.commencer_un_nom(DOSSIER, "sr");
    c.e.tourner();
    c.arreter();
    c.e.geste(|p| p.invoke_abandonner_nom(UN));
    assert_eq!(c.question(), None);
    assert!(!c.occupe());
}

/// Maj+Tab mène à l'avis, Entrée presse son bouton ; Échap rend le clavier à la liste.
#[test]
fn l_offre_se_prend_au_clavier() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.touche(Key::F8, false);
    c.presser(Key::Backtab);
    c.presser(Key::Escape);
    c.presser(Key::Return);
    assert_eq!(c.question(), None);
    c.presser(Key::Backtab);
    c.presser(Key::Return);
    let (titre, _) = c.question().expect("la question");
    assert!(titre.contains("« Cargo.toml »"), "{titre}");
}
