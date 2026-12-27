//! « Lecture… » (R820), à l'horloge arrêtée du test.

use std::rc::Rc;

use recif_ui::GenreVue;

use super::*;
use crate::apercu::modele::{self, LECTURE};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// L'horloge passe à `n` ms ; ce que dit alors le média, et le délai du prochain tir.
fn a(b: &mut Banc, n: u64) -> (String, Option<Duration>) {
    horloge::poser(Rc::new(move || ms(n)));
    let delai = b.apercu.avancer_la_lecture(horloge::maintenant());
    let vue = modele::vue(b.apercu.etat());
    assert!(vue.message.is_empty() || vue.genre == GenreVue::Rien);
    (vue.message, delai)
}

fn rien(delai: Option<u64>) -> (String, Option<Duration>) {
    (String::new(), delai.map(ms))
}

fn repondre(b: &mut Banc, lecture: &Debut) {
    lecture.lacher();
    let reponse = b.reponse();
    b.apercu.recevoir(reponse);
}

#[test]
fn la_lecture_longue_se_dit_apres_400_ms() {
    let mut b = Banc::retenu();
    b.montrer(&photo("a.jpg"));
    let lecture = b.debut();
    assert_eq!(a(&mut b, 1000), rien(Some(400)));
    assert_eq!(a(&mut b, 1399), rien(Some(1)));
    // Dite, plus aucun tir : elle ne bouge plus.
    assert_eq!(a(&mut b, 1400), (LECTURE.to_owned(), None));
    assert_eq!(a(&mut b, 9000), (LECTURE.to_owned(), None));
    // Caché, puis revenu : la lecture repart, et son attente aussi.
    b.apercu.voir(Visibilite::Ferme);
    assert_eq!(a(&mut b, 9100), rien(None));
    b.apercu.voir(Visibilite::Vu);
    assert_eq!(a(&mut b, 9200), rien(Some(400)));
    lecture.lacher();
    b.apercu.recevoir(b.reponse());
    let reprise = b.debut();
    assert_eq!(a(&mut b, 9600).0, LECTURE);
    repondre(&mut b, &reprise);
    assert_eq!(a(&mut b, 9700), rien(None));
}

#[test]
fn une_lecture_courte_ne_dit_rien() {
    let mut b = Banc::retenu();
    b.montrer(&photo("a.jpg"));
    let lecture = b.debut();
    assert_eq!(a(&mut b, 0), rien(Some(400)));
    repondre(&mut b, &lecture);
    assert_eq!(a(&mut b, 300), rien(None));
    assert_eq!(a(&mut b, 5000), rien(None));
    // Un autre sujet a sa propre attente, même quand la précédente durait encore.
    b.montrer(&photo("b.jpg"));
    let abandonnee = b.debut();
    assert_eq!(a(&mut b, 5000), rien(Some(400)));
    b.montrer(&photo("c.jpg"));
    assert_eq!(a(&mut b, 5300), rien(Some(400)));
    abandonnee.lacher();
    // Rien de choisi : rien ne se lit.
    b.montrer(&Sujet::Rien);
    let (message, delai) = a(&mut b, 9000);
    assert_eq!((message.as_str(), delai), (modele::RIEN_DE_CHOISI, None));
}
