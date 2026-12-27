//! Qui est servi, quand, et ce qu'une demande plus récente annule.

use super::*;

#[test]
fn six_lettres_a_12_ms_ne_font_qu_une_recherche() {
    let banc = Banc::nouveau(vide);
    let mut derniere = demande(1, "");
    for fin in 1..=6 {
        derniere = demande(1, &"photos"[..fin]);
        banc.chercher(&derniere);
        assert!(banc.apres_un_regard(), "prise à la frappe {fin}");
        banc.avancer(12);
        assert!(banc.apres_un_regard(), "prise 12 ms après la frappe {fin}");
    }
    banc.avancer(37);
    assert!(banc.apres_un_regard(), "prise après 49 ms");
    banc.avancer(1);
    assert!(!banc.apres_un_regard(), "elle attend encore après 50 ms");
    banc.servie(&derniere);
    // Une requête par étage, du dernier texte.
    for _ in 0..2 {
        assert!(banc.requete().texte.starts_with(r#""photos""#));
    }
    banc.rien_d_autre();
}

#[test]
fn les_onglets_sont_servis_tour_a_tour() {
    let (donner, feu_vert) = mpsc::channel();
    let mut feu_vert = Some(feu_vert);
    let banc = Banc::nouveau(move |demande| Suite {
        feu_vert: feu_vert.take(),
        ..vide(demande)
    });
    // Lâché avant la fausse fenêtre, qui l'attend, même si l'essai échoue.
    let donner = donner;
    let (un, deux) = (demande(1, "un"), demande(2, "deux"));
    banc.chercher_aussitot(&un);
    banc.requete();
    // Pendant celle du premier onglet, une demande du second, qui se précise, puis une du troisième.
    banc.chercher(&demande(2, "de"));
    banc.chercher(&deux);
    let trois = demande(3, "trois");
    banc.chercher_aussitot(&trois);
    assert!(
        banc.ouvrier.0.a_jour(&un),
        "celle d'un autre onglet l'annule"
    );
    donner.send(()).unwrap();
    for servie in [&un, &deux, &trois] {
        banc.servie(servie);
    }
    let textes: Vec<_> = (0..5).map(|_| banc.requete().texte).collect();
    let mots = [
        r#""un""#,
        r#""deux""#,
        r#""deux""#,
        r#""trois""#,
        r#""trois""#,
    ];
    for (texte, mot) in textes.iter().zip(mots) {
        assert!(texte.starts_with(mot), "{texte} au lieu de {mot}");
    }
    banc.rien_d_autre();
}

#[test]
fn celui_qui_tape_sans_cesse_ne_fait_pas_attendre_les_autres() {
    let mut file = File::default();
    let retour: Retour<Trouvailles> = Arc::new(|_| ());
    let depart = Instant::now();
    let a = |ms| depart + Duration::from_millis(ms);
    for (ms, onglet) in [(0, 1), (10, 2), (20, 1), (40, 1)] {
        file.poser(demande(onglet, "a"), retour.clone(), a(ms));
    }
    assert_eq!(file.reste(a(59)), Some(Duration::from_millis(1)));
    assert_eq!(file.reste(a(60)), Some(Duration::ZERO));
    assert_eq!(file.prendre().unwrap().demande.onglet, 2);
    assert_eq!(file.reste(a(60)), Some(Duration::from_millis(30)));
    assert_eq!(file.prendre().unwrap().demande.onglet, 1);
    assert_eq!(file.reste(a(60)), None);
}

#[test]
fn une_demande_plus_recente_annule_celle_en_cours() {
    let mut muette = true;
    let banc = Banc::nouveau(move |demande| {
        if std::mem::take(&mut muette) {
            Suite::default()
        } else {
            vide(demande)
        }
    });
    banc.chercher_aussitot(&demande(1, "avant"));
    banc.requete();
    let apres = demande(1, "apres");
    banc.chercher_aussitot(&apres);
    // La première n'a pas de réponse, pas même un échec.
    banc.servie(&apres);
    banc.requete();
    banc.requete();
    // La même fenêtre, sans quoi Everything finirait l'ancienne d'abord (R1027).
    assert_eq!(banc.clients.load(Ordering::SeqCst), 1);
    banc.rien_d_autre();
}

#[test]
fn un_onglet_ferme_ne_recoit_plus_rien() {
    let mut muette = true;
    let banc = Banc::nouveau(move |demande| {
        if std::mem::take(&mut muette) {
            Suite::default()
        } else {
            vide(demande)
        }
    });
    let (en_route, en_file, ouvert) = (demande(1, "un"), demande(2, "deux"), demande(3, "trois"));
    banc.chercher_aussitot(&en_route);
    banc.requete();
    banc.chercher(&en_file);
    banc.chercher_aussitot(&ouvert);
    en_file.courante.store(0, Ordering::Relaxed);
    en_route.courante.store(0, Ordering::Relaxed);
    banc.servie(&ouvert);
    // Celle qui attendait n'est même pas partie.
    for _ in 0..2 {
        assert!(banc.requete().texte.starts_with(r#""trois""#));
    }
    banc.rien_d_autre();
}
