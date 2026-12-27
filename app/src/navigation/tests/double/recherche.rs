//! Les recherches de plusieurs onglets et des deux panneaux : chacune a ses réponses, et un onglet caché
//! n'en demande pas.

use std::rc::Rc;

use recif_core::entree::Entree;
use recif_core::requete::Endroit;
use recif_core::selection::Modificateurs;

use super::*;
use crate::exterieur::{self, Exterieur, Fictif, RechercheRetenue};

/// `a` montré, derrière lui rien ; les recherches attendent l'essai.
fn banc_qui_cherche() -> (Banc, Rc<Fictif>) {
    let fictif = Rc::new(Fictif::default());
    fictif.retenir_les_recherches.set(true);
    exterieur::poser(Exterieur::Fictif(fictif.clone()));
    let b = banc(&[("a", &["note.txt"]), ("b", &["note.txt"])]);
    (b, fictif)
}

fn demande(fictif: &Fictif) -> RechercheRetenue {
    let mut demandes = fictif.recherches.take();
    assert_eq!(demandes.len(), 1, "une demande : {demandes:?}");
    demandes.remove(0)
}

/// `nom` est trouvé, et rien d'autre ne viendra.
fn repondre(b: &mut Banc, a: &RechercheRetenue, nom: &str) {
    let trouve = Entree {
        nom: nom.into(),
        ..Entree::default()
    };
    a.rendre(Endroit::SousDossiers, 1, vec![trouve], true);
    while let Ok((_, evenement)) = b.reception.try_recv() {
        b.nav.recevoir(evenement);
    }
}

#[test]
fn deux_panneaux_ont_chacun_leurs_resultats() {
    let (mut b, fictif) = banc_qui_cherche();
    b.nav.filtrer("note");
    let premier = demande(&fictif);
    b.en_double_sur("b");
    b.nav.filtrer("not");
    let second = demande(&fictif);
    assert_ne!(premier.demande.onglet, second.demande.onglet);
    repondre(&mut b, &second, r"y\note.txt");
    assert_eq!(b.noms(Cote::Premier), ["note.txt"]);
    assert_eq!(b.noms(Cote::Second), ["note.txt", r"y\note.txt"]);
    repondre(&mut b, &premier, r"x\note.txt");
    assert_eq!(b.noms(Cote::Premier), ["note.txt", r"x\note.txt"]);
}

#[test]
fn un_onglet_cache_attend_son_retour() {
    let (mut b, fictif) = banc_qui_cherche();
    b.nav.filtrer("note");
    let premiere = demande(&fictif);
    b.nav.nouvel_onglet_sur(&b.racine.join("b"));
    b.finir();
    repondre(&mut b, &premiere, r"x\note.txt");
    b.nav.filtrer("no");
    let autre = demande(&fictif);
    b.nav.activer_onglet(0);
    assert_eq!(
        b.noms(Cote::Premier),
        ["note.txt"],
        "caché, il n'a rien reçu"
    );
    let seconde = demande(&fictif);
    assert_eq!(seconde.demande.recherche, premiere.demande.recherche);
    assert_eq!(seconde.demande.dossier, Some(b.t("a")));
    repondre(&mut b, &autre, r"y\note.txt");
    repondre(&mut b, &seconde, r"x\note.txt");
    assert_eq!(b.noms(Cote::Premier), ["note.txt", r"x\note.txt"]);
}

#[test]
fn deplace_en_face_l_onglet_garde_sa_recherche_en_cours() {
    let (mut b, fictif) = banc_qui_cherche();
    b.nav.nouvel_onglet_sur(&b.racine.join("b"));
    b.en_double_sur("a");
    b.nav.activer_cote(Cote::Premier);
    b.nav.filtrer("note");
    let a = demande(&fictif);
    b.nav.deplacer_onglet((Cote::Premier, 1), (Cote::Second, 0));
    assert!(fictif.recherches.take().is_empty(), "la même se poursuit");
    repondre(&mut b, &a, r"x\note.txt");
    assert_eq!(b.noms(Cote::Second), ["note.txt", r"x\note.txt"]);
}

#[test]
fn referme_puis_rouvert_le_second_cherche_de_nouveau() {
    let (mut b, fictif) = banc_qui_cherche();
    b.en_double_sur("b");
    b.nav.filtrer("note");
    let a = demande(&fictif);
    repondre(&mut b, &a, r"x\note.txt");
    b.nav.fermer_le_second();
    assert!(fictif.recherches.take().is_empty());
    b.nav.ouvrir_le_second();
    let a = demande(&fictif);
    b.finir();
    repondre(&mut b, &a, r"x\note.txt");
    assert_eq!(b.noms(Cote::Second), ["note.txt", r"x\note.txt"]);
}

/// Les résultats de « Partout » d'un panneau que rien d'autre ne lie au dossier renommé en face.
#[test]
fn un_dossier_renomme_rebase_les_resultats_de_partout_des_deux_cotes() {
    let mut b = banc(&[("a", &[]), ("b", &[]), (r"c\sous", &["rapport.txt"])]);
    let fictif = Rc::new(Fictif::default());
    fictif.indexes.replace(vec![Entree {
        nom: b.t(r"c\sous\rapport.txt").into(),
        ..Entree::default()
    }]);
    exterieur::poser(Exterieur::Fictif(fictif));
    b.en_double_sur("b");
    for cote in Cote::TOUS {
        b.nav.activer_cote(cote);
        b.nav.chercher(true);
        b.nav.filtrer("rapport");
    }
    let nom = |b: &Banc, chemin: &str| b.t(chemin).display().to_string();
    let montre = |b: &Banc, chemin: &str| {
        let attendu = [nom(b, chemin)];
        Cote::TOUS.into_iter().all(|cote| b.noms(cote) == attendu)
    };
    finir_que(&mut b.nav, &b.reception, |nav| {
        let rangee = |cote| nav.rangee(cote).unwrap().panneau();
        (Cote::TOUS.into_iter()).all(|cote| rangee(cote).contenu().entrees().len() == 1)
    });
    assert!(montre(&b, r"c\sous\rapport.txt"));
    assert!(
        b.nav
            .chemins_deplaces(&Deplacements::de(&[(b.t("c"), b.t("neuf"))]))
    );
    assert!(montre(&b, r"neuf\sous\rapport.txt"));
}

#[test]
fn la_fenetre_qui_revient_relance_ses_recherches_sans_toucher_au_choix() {
    let (mut b, fictif) = banc_qui_cherche();
    b.nav.filtrer("note");
    let cachee = demande(&fictif);
    b.nav.nouvel_onglet_sur(&b.racine.join("b"));
    b.finir();
    b.nav.filtrer("not");
    let montree = demande(&fictif);
    repondre(&mut b, &montree, r"x\note.txt");
    b.en_double_sur("a");
    b.nav.activer_cote(Cote::Premier);
    let rang = b
        .noms(Cote::Premier)
        .iter()
        .position(|n| n == r"x\note.txt");
    b.nav.panneau_mut().choisir(|selection, entrees| {
        selection.cliquer(entrees, rang.unwrap(), Modificateurs::default());
    });
    b.nav.relancer_les_recherches();
    // Ni l'onglet caché, ni le panneau d'en face, qui ne cherche rien.
    let relancee = demande(&fictif);
    assert_eq!(relancee.demande.recherche, montree.demande.recherche);
    assert_ne!(relancee.demande.onglet, cachee.demande.onglet);
    assert!(b.est_choisi(Cote::Premier, r"x\note.txt"), "en attendant");
    repondre(&mut b, &relancee, r"x\note.txt");
    assert!(b.est_choisi(Cote::Premier, r"x\note.txt"));
    // F5 aussi.
    b.nav.panneau_mut().actualiser();
    let relancee = demande(&fictif);
    b.finir();
    repondre(&mut b, &relancee, r"x\note.txt");
    assert!(b.est_choisi(Cote::Premier, r"x\note.txt"));
}
