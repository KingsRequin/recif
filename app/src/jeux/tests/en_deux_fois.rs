//! Une recherche qui dure répond deux fois, ou échoue.

use super::*;

/// Les jeux `1` et `2` sont sur `D:`, qui tarde : `9`, sur `E:`, se montre sans attendre.
#[test]
fn un_disque_qui_tarde_ne_retient_pas_la_page() {
    let b = Banc::nouveau();
    b.poser(&["1", "2"]);
    b.demander(Toujours).unwrap();
    b.tourner();
    let premier_releve = avec(Releve::clone);
    b.recus.take();
    b.fictif.jeux.retenir.set(true);
    b.heure.set(Duration::from_secs(90));
    let numero = b.demander(SiVieux).unwrap();
    assert_eq!(*b.fictif.jeux.avant.borrow(), premier_releve);
    b.tarder(&["9"]);
    let avis = |change, fini| Avis {
        numero,
        change,
        fini,
    };
    assert_eq!(b.recus.take(), [avis(true, false)]);
    let (vus, retenue) = (Presence::Presente, Presence::Retenue);
    let attendus = [("1", retenue), ("2", retenue), ("9", vus)];
    assert_eq!(presences(), attendus.map(|(id, p)| (id.to_owned(), p)));
    // La recherche continue : qui demande attend sa fin, et rien ne part de plus.
    assert!(est_vieux());
    assert_eq!(b.demander(SiVieux), Some(numero));
    assert_eq!(b.demandes(), 2);
    b.poser(&["2", "9"]);
    b.finir(true);
    assert_eq!(b.recus.take(), [avis(true, true); 2]);
    assert_eq!(ids(), ["2", "9"]);
    assert!(!est_vieux());
}

/// Ce que la première réponse ne savait pas ne s'oublie pas : la dernière suit le relevé d'avant les deux.
#[test]
fn la_derniere_reponse_suit_le_releve_d_avant() {
    let b = Banc::nouveau();
    charger(Some(b.fichier()), true);
    let image = PathBuf::from(r"C:\Steam\1.jpg");
    let poser = |jaquette: Jaquette| {
        b.poser(&["1"]);
        let mut resultat = b.fictif.jeux.resultat.borrow_mut();
        resultat.trouvaille.jeux[0].jaquette = jaquette;
    };
    poser(Jaquette::Connue(Some(image.clone())));
    b.demander(Toujours).unwrap();
    b.tourner();
    b.fictif.jeux.retenir.set(true);
    b.demander(Toujours).unwrap();
    // Un jeu et une jaquette que cette réponse dit partis, à tort.
    b.poser(&[]);
    b.fictif.jeux.tarder();
    b.tourner();
    assert!(ids().is_empty());
    poser(Jaquette::PasSue);
    b.finir(true);
    let jaquette = || avec(|releve| releve.jeux[0].jaquette.clone());
    assert_eq!(jaquette(), Some(image));
}

#[test]
fn une_recherche_coupee_garde_sa_premiere_reponse_et_se_retente() {
    let b = Banc::nouveau();
    b.fictif.jeux.retenir.set(true);
    let numero = b.demander(SiVieux).unwrap();
    b.tarder(&["9"]);
    b.finir(false);
    assert_eq!(b.finis(), [(numero, false)]);
    assert_eq!(ids(), ["9"]);
    assert!(b.demander(SiVieux).is_some());
    assert_eq!(b.demandes(), 2);
}

#[test]
fn une_recherche_en_echec_garde_le_releve_et_se_retente() {
    let b = Banc::nouveau();
    b.poser(&["1"]);
    b.demander(SiVieux).unwrap();
    b.tourner();
    b.finis();
    b.heure.set(Duration::from_secs(90));
    b.fictif.jeux.retenir.set(true);
    let numero = b.demander(SiVieux).unwrap();
    b.finir(false);
    assert_eq!(b.finis(), [(numero, false)]);
    assert_eq!(ids(), ["1"]);
    assert!(b.demander(SiVieux).is_some());
}
