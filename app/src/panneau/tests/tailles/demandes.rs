//! Quand les tailles se demandent, et quand elles attendent.

use super::*;

#[test]
fn un_onglet_cache_ne_demande_rien_avant_de_se_montrer() {
    let mut b = banc(&["a"], &[]);
    let en_route = b.demande();
    b.p.se_montrer(false);
    assert_ne!(
        en_route.demande.courante.load(Ordering::Relaxed),
        en_route.demande.generation
    );
    assert!(!b.rendre(&en_route, &[("a", 10)]));
    b.p.actualiser();
    b.lire();
    b.operer();
    b.avancer(1000);
    b.sonner();
    b.avancer(20_000);
    b.p.mesurer_au_retour();
    assert!(b.demandes().is_empty());
    b.p.se_montrer(true);
    let a = b.demande();
    assert!(b.rendre(&a, &[("a", 10)]));
    // Rien n'a bougé depuis : le montrer à nouveau ne redemande rien.
    b.p.se_montrer(false);
    b.p.se_montrer(true);
    assert!(b.demandes().is_empty());
}

#[test]
fn endormi_ou_suspendu_il_ne_demande_rien_et_redemande_a_son_reveil() {
    let mut b = banc(&["a"], &[]);
    let a = b.demande();
    b.rendre(&a, &[("a", 10)]);
    b.p.endormir();
    b.operer();
    b.avancer(20_000);
    b.sonner();
    b.p.mesurer_au_retour();
    assert!(b.demandes().is_empty());
    b.p.reveiller();
    b.lire();
    b.demande();
}

/// Une seconde après la dernière, une fois.
#[test]
fn une_operation_fait_redemander_une_fois() {
    let mut b = banc(&["a"], &[]);
    b.demande();
    b.operer();
    b.avancer(600);
    b.operer();
    b.avancer(400);
    b.sonner();
    assert!(b.demandes().is_empty(), "la seconde a repoussé l'heure");
    b.avancer(600);
    b.sonner();
    b.demande();
    b.avancer(5_000);
    b.sonner();
    assert!(b.demandes().is_empty(), "jamais en boucle");
}

/// Everything n'a pas encore vu l'opération : une demande partie avant l'heure ne la remplace pas.
#[test]
fn une_demande_plus_precoce_ne_remplace_pas_celle_de_l_operation() {
    type Geste = fn(&mut Banc);
    let cas: [(&str, Geste); 5] = [
        ("F5", |b| b.p.actualiser()),
        ("un autre dossier", |b| {
            let dossier = b.p.emplacement().join("a");
            b.p.aller(&texte(&dossier));
        }),
        ("un onglet neuf", |b| {
            let dossier = texte(&b.p.emplacement());
            (b.p, b.rx) = panneau();
            b.p.aller(&dossier);
        }),
        ("un réveil", |b| {
            b.p.endormir();
            b.p.reveiller();
        }),
        ("un disque relu, longtemps après", |b| b.p.relire()),
    ];
    for (nom, geste) in cas {
        let mut b = banc(&["a", "a/b"], &[]);
        b.demande();
        b.avancer(20_000);
        b.operer();
        geste(&mut b);
        b.avancer(300);
        b.lire();
        assert_eq!(b.demandes().len(), 1, "{nom} : la lecture finie");
        b.avancer(699);
        b.sonner();
        assert_eq!(b.demandes().len(), 0, "{nom} : pas avant l'heure");
        b.avancer(1);
        b.sonner();
        assert_eq!(
            b.demandes().len(),
            1,
            "{nom} : une seconde après l'opération"
        );
        b.avancer(20_000);
        b.sonner();
        assert_eq!(b.demandes().len(), 0, "{nom} : jamais en boucle");
    }
}

/// Montré dans la seconde, un onglet qui devait des tailles les demande, puis les redemande à l'heure.
#[test]
fn un_onglet_montre_avant_l_heure_redemande_a_l_heure() {
    let mut b = banc(&["a"], &[]);
    b.p.se_montrer(false);
    b.demande();
    b.operer();
    b.avancer(300);
    b.p.se_montrer(true);
    b.demande();
    b.avancer(700);
    b.sonner();
    b.demande();
}

/// F5 et « Lancer Everything » passent outre le silence retenu, jusqu'à une réponse.
#[test]
fn f5_et_everything_lance_insistent() {
    let mut b = banc(&["a"], &[]);
    assert!(!b.demande().demande.insister);
    b.p.actualiser();
    b.lire();
    assert!(b.demande().demande.insister);
    b.p.mesurer_everything_lance();
    let a = b.demande();
    assert!(a.demande.insister);
    b.rendre(&a, &[]);
    b.avancer(10_001);
    b.p.mesurer_au_retour();
    assert!(!b.demande().demande.insister);
}

#[test]
fn le_retour_de_la_fenetre_redemande_apres_dix_secondes() {
    let mut b = banc(&["a"], &[]);
    b.demande();
    b.avancer(10_000);
    b.p.mesurer_au_retour();
    assert!(b.demandes().is_empty());
    b.avancer(1);
    b.p.mesurer_au_retour();
    b.demande();
}

/// Un dossier où tout bouge se relit sans arrêt : ses tailles, elles, attendent.
#[test]
fn les_relectures_automatiques_ne_redemandent_pas_plus_d_une_fois_par_dix_secondes() {
    let mut b = banc(&["a"], &[]);
    b.demande();
    for _ in 0..3 {
        b.avancer(2_000);
        b.p.relire();
        b.lire();
        b.sonner();
    }
    assert!(b.demandes().is_empty());
    b.avancer(4_000);
    b.sonner();
    b.demande();
    // F5 n'attend pas.
    b.p.actualiser();
    b.lire();
    b.demande();
}

/// Pendant une lecture, la fin d'une opération ne se perd pas : la lecture finie la sert.
#[test]
fn une_heure_venue_pendant_une_lecture_se_rattrape_a_sa_fin() {
    let mut b = banc(&["a"], &[]);
    b.demande();
    b.operer();
    b.avancer(1_000);
    b.p.relire();
    b.sonner();
    assert!(b.demandes().is_empty());
    b.lire();
    b.demande();
}

/// F5, puis le dossier change ou se relit avant la réponse : la demande qui remplace la sienne insiste aussi.
#[test]
fn l_insistance_tient_jusqu_a_une_reponse() {
    let mut b = banc(&["a"], &[]);
    b.demande();
    b.p.actualiser();
    b.lire();
    assert!(b.demande().demande.insister);
    b.p.mesurer_everything_lance();
    b.operer();
    b.avancer(1_000);
    b.sonner();
    let demandes = b.demandes();
    assert_eq!(demandes.len(), 2);
    assert!(
        demandes[1].demande.insister,
        "remplacée après une opération"
    );
    let sous = b.p.emplacement().join("a");
    b.p.aller(&sous);
    b.lire();
    let a = b.demande();
    assert!(a.demande.insister, "remplacée dans un autre dossier");
    b.rendre(&a, &[]);
    b.p.parent();
    b.lire();
    assert!(!b.demande().demande.insister, "une réponse est venue");
}
