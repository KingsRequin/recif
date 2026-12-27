//! Ce qui manque à une copie se dit : avant, si la liste n'est pas entière ; après, tant que l'utilisateur ne l'a pas lu.

use std::sync::Arc;

use recif_core::distant::{Defaut, Manquant, Panne};
use recif_ui::Details;
use slint::Model;

use crate::actions::chantier::AvisDeManque;

use super::rapporter::{Copie, contient, tout};
use super::*;

impl Copie {
    /// Ce que nomme la liste de l'avis gardé, qui se referme.
    pub(super) fn manquants(&self) -> Vec<String> {
        self.e.geste(|p| p.invoke_montrer_les_details());
        let lignes = self.e.ui.global::<Details>().get_lignes();
        let noms = lignes.iter().map(|l| format!("{}{}", l.debut, l.fin));
        let noms = noms.collect();
        self.presser(Key::Escape);
        noms
    }

    /// La liste de `/srv/app` se coupe après son premier élément.
    fn a_la_liste_coupee() -> Self {
        let c = Self::nouvelle();
        c.recouper();
        c
    }

    fn recouper(&self) {
        (self.e.fictif.lieux).couper_la_liste_apres(&app().hote, 1, Panne::Coupee);
        // D'ailleurs, puis de retour : ce qui se montre vient de cette lecture.
        aller(
            self.e.numero,
            Lieu::ailleurs(lieu(app().hote, "/srv/app/src")),
        );
        self.e.tourner();
        (self.e.fictif.lieux).couper_la_liste_apres(&app().hote, 1, Panne::Coupee);
        aller(self.e.numero, Lieu::ailleurs(app()));
        self.e.tourner();
        assert_eq!(self.e.noms(Cote::Premier).len(), 1);
    }
}

/// Tout choisir d'une liste coupée n'est pas tout prendre : cela se demande, « Annuler » d'office, et se redit à la fin.
#[test]
fn une_liste_incomplete_se_demande_avant() {
    let c = Copie::a_la_liste_coupee();
    c.e.texte("a", true, false);
    c.f7();
    let (titre, boutons) = c.question().expect("une question");
    assert!(titre.contains("incomplète"), "{titre}");
    assert_eq!(boutons, ["Annuler", "Copier quand même"]);
    c.rien_n_est_parti();
    c.e.banc.laisser_lire(&c.e.ui);
    c.presser(Key::Return);
    assert_eq!(c.question(), None);
    c.rien_n_est_parti();

    c.f7();
    c.repondre("Copier quand même");
    assert_eq!(c.arrives().len(), 1);
    assert!(c.garde().contains("incomplète"), "{}", c.garde());
}

/// Quelques éléments d'une liste coupée partent sans question ; tous ceux d'une liste entière aussi.
#[test]
fn un_choix_de_quelques_elements_part_sans_question() {
    let c = Copie::nouvelle();
    // Trois éléments là-bas, deux montrés, un choisi.
    (c.e.fictif.lieux).fichier(&app().hote, "/srv/app/z.txt", "abc");
    (c.e.fictif.lieux).couper_la_liste_apres(&app().hote, 2, Panne::Coupee);
    aller(c.e.numero, Lieu::ailleurs(lieu(app().hote, "/srv/app/src")));
    c.e.tourner();
    (c.e.fictif.lieux).couper_la_liste_apres(&app().hote, 2, Panne::Coupee);
    aller(c.e.numero, Lieu::ailleurs(app()));
    c.e.tourner();
    assert_eq!(c.e.noms(Cote::Premier).len(), 2);
    c.e.choisir(0);
    c.f7();
    assert_eq!(c.question(), None);
    assert_eq!(c.arrives().len(), 1);
    assert_eq!(c.garde(), "");
}

/// Un avis qui dit un manque ne part ni avec le choix, ni avec le dossier, et ne prend pas leur place.
#[test]
fn l_avis_d_un_manque_reste() {
    let c = Copie::nouvelle();
    (c.e.fictif.lieux).rater(&app().hote, Geste::Lire, Panne::DroitRefuse);
    c.tout_choisir();
    c.f7();
    let garde = c.garde();
    assert!(garde.contains("1 élément n'a pas pu être copié"), "{garde}");
    assert!(garde.contains("« b »"), "il se lit de partout : {garde}");
    assert_eq!(c.passager(), "");
    c.e.choisir(FICHIER);
    assert_eq!(c.garde(), garde);
    aller(c.e.numero, Lieu::sur(c.e.banc.chemin("a")));
    c.tourner();
    assert_eq!((c.garde(), c.passager()), (garde, String::new()));
}

/// Sans manque, il est passager, comme les autres.
#[test]
fn l_avis_d_une_copie_entiere_passe() {
    let c = Copie::nouvelle();
    c.tout_choisir();
    c.f7();
    assert_eq!(c.arrives(), tout());
    assert_eq!(c.garde(), "");
    assert_ne!(c.passager(), "");
    c.e.choisir(FICHIER);
    assert_eq!(c.passager(), "");
    assert_ne!(c.arrives(), contient([]));
}

/// Un avis passager se montre à côté de lui ; sa croix seule l'ôte, partout, et celui d'avant revient alors.
#[test]
fn seule_sa_croix_ote_un_avis_garde() {
    let c = Copie::nouvelle();
    let garder = |texte: &str| {
        let manquants = [Manquant {
            chemin: "d/a.txt".into(),
            defaut: Defaut::Rate,
            raison: "Ce lieu en refuse l'accès.".into(),
        }];
        let manque = AvisDeManque {
            laisses: None,
            copie: None,
            dossier: None,
            texte: texte.into(),
            manquants: Arc::new(manquants),
            tus: 0,
        };
        liaison::garder(c.e.numero, manque);
        c.tourner();
    };
    let montre = || c.e.ui.global::<Panneaux>().get_avis_garde();
    assert_eq!(montre().rang, 0);
    garder("Un.");
    garder("Deux.");
    assert_eq!(c.garde(), "Deux.");
    assert!(montre().second == "Détails");

    liaison::dire(c.e.numero, "Texte copié.".into());
    liaison::dire_a_la_suite(c.e.numero, "Et puis.".into());
    assert_eq!(c.passager(), "Texte copié. Et puis.");
    assert_eq!(c.garde(), "Deux.");
    c.e.choisir(FICHIER);
    assert_eq!(c.passager(), "");

    // Une fenêtre qui s'ouvre le montre aussi, et la croix l'y ôte.
    c.e.banc.ouvrir(Some("a"));
    c.e.banc.naitre();
    assert_eq!(c.e.banc.montrees().len(), 2);
    c.tourner();
    let autre = c.e.banc.derniere_fenetre();
    let la_bas = || autre.global::<Panneaux>().get_avis_garde().avis.texte;
    assert_eq!(la_bas(), "Deux.");
    // Un autre arrive entre l'appui et le clic : c'est celui qu'on voyait qui s'en va.
    let vu = montre().rang;
    garder("Trois.");
    c.e.geste(|p| p.invoke_fermer_l_avis(vu));
    assert_eq!((la_bas(), c.garde()), ("Trois.".into(), "Trois.".into()));
    c.e.geste(|p| p.invoke_fermer_l_avis(montre().rang));
    assert_eq!(la_bas(), "Un.");
    c.e.geste(|p| p.invoke_fermer_l_avis(montre().rang));
    assert_eq!((la_bas(), c.garde()), ("".into(), String::new()));
}

/// « Détails » nomme chaque élément qui manque, avec sa raison, et la liste se copie.
#[test]
fn les_details_nomment_tout_ce_qui_manque() {
    let c = Copie::nouvelle();
    (c.e.fictif.lieux).rater(&app().hote, Geste::Lire, Panne::DroitRefuse);
    c.tout_choisir();
    c.f7();
    let boite = || c.e.ui.global::<Boites>().get_genre();
    c.e.geste(|p| p.invoke_montrer_les_details());
    assert_eq!(boite(), GenreBoite::Details);
    let details = c.e.ui.global::<Details>();
    let garde = c.garde();
    assert_eq!(details.get_avis(), garde);
    let lignes: Vec<_> = (details.get_lignes().iter())
        .map(|l| (format!("{}{}", l.debut, l.fin), l.raison.to_string()))
        .collect();
    let refus = Panne::DroitRefuse.phrase();
    assert_eq!(lignes, [("Cargo.toml".to_owned(), refus.to_owned())]);

    details.invoke_copier();
    let copie = c.e.fictif.texte.borrow().clone().expect("un texte");
    let attendu = format!("{}\r\n\r\nCargo.toml : {refus}", garde);
    assert_eq!(copie.to_str(), Some(&*attendu));
    assert_eq!(details.get_message(), "Liste copiée.");
    c.presser(Key::Escape);
    assert_eq!(boite(), GenreBoite::Aucune);
    assert_eq!(c.garde(), garde, "il reste");
}
