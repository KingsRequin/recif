//! Un onglet caché ne cherche pas ; endormi, il lâche ses étages, et retrouve son choix quand tout est
//! revenu.

use super::*;

#[test]
fn cache_il_ne_cherche_pas_et_repart_a_son_retour() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], false);
    b.p.se_montrer(false);
    assert_ne!(
        a.demande.courante.load(Ordering::Relaxed),
        a.demande.generation
    );
    assert!(!b.etage(&a, Technique, &[], true), "arrivée trop tard");
    b.p.chemin_deplace(&b.dossier(), &b.dossier().with_file_name("ailleurs"));
    b.p.chemin_deplace(&b.dossier().with_file_name("ailleurs"), &b.dossier());
    b.lire();
    assert!(b.demandes().is_empty());
    assert_eq!(noms(&b.p).len(), 2, "ce qu'il montrait reste");
    b.p.se_montrer(true);
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    // Finie, elle n'a pas à repartir.
    b.p.se_montrer(false);
    b.p.se_montrer(true);
    assert!(b.demandes().is_empty());
}

#[test]
fn au_reveil_le_choix_attend_la_fin_de_la_recherche() {
    let sous = [r"sous\rapport 1.txt", r"sous\rapport 2.txt"];
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &sous, true);
    b.choisir(sous[1]);
    b.defiler(12.0);
    b.p.endormir();
    assert_eq!(noms(&b.p), [""; 0]);
    assert!(
        b.p.resultats().unwrap().etages().is_empty(),
        "rien en mémoire"
    );
    let decrit = b.p.decrire();
    assert_eq!(decrit.pas[decrit.position].choix, [sous[1]]);
    b.p.se_montrer(true);
    assert!(b.demandes().is_empty(), "il dort encore");

    b.p.reveiller();
    let a = b.demande();
    b.lire();
    assert_eq!(noms(&b.p), ["rapport.txt"]);
    assert_eq!(choisis(&b.p), [""; 0]);
    b.etage(&a, SousDossiers, &sous, false);
    assert_eq!(choisis(&b.p), [""; 0], "un autre étage peut venir");
    b.etage(&a, Technique, &[], true);
    assert_eq!(choisis(&b.p), [sous[1]]);
    assert_eq!(b.p.contenu().defilement.haut, 12.0);
}

/// L'étage arrive avant le dossier ; un échec finit aussi la recherche.
#[test]
fn au_reveil_le_choix_attend_aussi_le_dossier() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    b.choisir("rapport.txt");
    b.p.endormir();
    b.p.reveiller();
    b.demande().echouer(Echec::Interne);
    let echec = loop {
        match b.rx.recv().unwrap() {
            Lecture::Trouvailles(t) => break Lecture::Trouvailles(t),
            autre => b.p.retour.clone()(autre),
        }
    };
    b.p.recevoir(echec);
    assert_eq!(choisis(&b.p), [""; 0]);
    b.lire();
    assert_eq!(choisis(&b.p), ["rapport.txt"]);
}

#[test]
fn au_reveil_partout_n_attend_que_la_recherche() {
    let mut b = banc(&["rapport.txt"]);
    b.p.chercher(Recherche {
        texte: "rapport".into(),
        portee: Portee::Partout,
        ..Recherche::default()
    });
    let trouve = [r"C:\rapport.txt"];
    let a = b.demande();
    b.etage(&a, Courant, &trouve, true);
    b.choisir(trouve[0]);
    b.p.endormir();
    b.p.reveiller();
    let a = b.demande();
    b.lire();
    assert_eq!(noms(&b.p), [""; 0]);
    b.etage(&a, Courant, &trouve, true);
    assert_eq!(choisis(&b.p), trouve);
    b.p.fermer_recherche();
    assert_eq!(noms(&b.p), ["sous", "rapport.txt"]);
}

/// La recherche fermée ou vidée pendant le réveil, il n'y a plus rien à attendre : ce qu'il gardait se
/// repose aussitôt, et ne revient pas plus tard.
#[test]
fn sans_recherche_a_attendre_le_choix_revient_aussitot() {
    let fermer: fn(&mut Panneau) = Panneau::fermer_recherche;
    let vider: fn(&mut Panneau) = |p| p.filtrer("");
    for (finir, haut) in [(fermer, 12.0), (vider, 0.0)] {
        let mut b = banc(&["rapport.txt", "image.png"]);
        b.p.filtrer("rap");
        b.choisir("rapport.txt");
        b.defiler(12.0);
        b.p.endormir();
        b.p.reveiller();
        b.lire();
        assert_eq!(choisis(&b.p), [""; 0], "un étage peut venir");
        finir(&mut b.p);
        assert_eq!(choisis(&b.p), ["rapport.txt"]);
        assert_eq!(b.p.contenu().defilement.haut, haut);
        b.p.choisir(|s, _| s.vider());
        b.defiler(0.0);
        b.p.actualiser();
        b.lire();
        assert_eq!(choisis(&b.p), [""; 0]);
        assert_eq!(b.p.contenu().defilement.haut, 0.0);
    }
}

/// Le dossier pas encore relu, ou l'onglet endormi, ce qu'il garde attend toujours.
#[test]
fn la_recherche_fermee_trop_tot_ne_perd_pas_le_choix() {
    for reveille in [true, false] {
        let mut b = banc(&["rapport.txt"]);
        b.p.filtrer("rap");
        b.choisir("rapport.txt");
        b.p.endormir();
        if reveille {
            b.p.reveiller();
        }
        b.p.fermer_recherche();
        assert_eq!(choisis(&b.p), [""; 0]);
        b.p.reveiller();
        b.lire();
        assert_eq!(choisis(&b.p), ["rapport.txt"], "{reveille}");
    }
}

#[test]
fn une_frappe_pendant_le_reveil_montre_le_haut() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    b.defiler(40.0);
    b.p.endormir();
    b.p.reveiller();
    b.p.filtrer("rappo");
    b.lire();
    let a = b.demandes().pop().unwrap();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    assert_eq!(b.p.contenu().defilement.haut, 0.0);
}

/// Le défilement des résultats ne vaut rien pour le dossier, qu'un onglet rouvert montre sans recherche.
#[test]
fn un_onglet_decrit_pendant_une_recherche_se_rouvre_en_haut() {
    let mut b = banc(&["rapport.txt"]);
    b.p.ouvrir_recherche();
    b.defiler(12.0);
    assert_eq!(b.p.decrire().defilement.haut, 12.0, "le dossier entier");
    b.p.filtrer("rap");
    b.defiler(40.0);
    assert_eq!(b.p.decrire().defilement.haut, 0.0);
    b.p.endormir();
    assert_eq!(b.p.decrire().defilement.haut, 0.0, "endormi");
}
