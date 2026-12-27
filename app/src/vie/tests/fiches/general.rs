//! Ce que règle la rubrique « Général », dans chaque fenêtre : la vue des dossiers jamais réglés, les fichiers cachés, le
//! dossier au démarrage.

use std::os::windows::fs::OpenOptionsExt;

use recif_core::chemin::lettre_du_chemin;
use recif_core::entree::attr;
use recif_core::historique::Lieu;
use recif_core::reglages::{ChampDeVue, Changement, Reglages};
use recif_core::tri::Colonne;
use recif_core::vues::{Affichage, GenreVue};
use recif_sys::liste::ErreurListe;
use recif_ui::VueListe;

use super::*;
use crate::exterieur::Muet;
use crate::liaison::essais::{
    affichage_montre, aller, choisir_la_vue, dossier_montre, erreur_montree, noms_montres,
    peut_reculer, relire, relire_les_disques,
};
use crate::reglages;
use crate::vues;

/// Quand Windows ne trouve rien au dossier de démarrage, ou n'en reçoit aucune réponse.
const CHEZ_SOI: &str = r"C:\Users\Essai";

impl Essai {
    fn affichage(&self, cote: Cote) -> Affichage {
        affichage_montre(self.numero, cote)
    }

    fn changer(&self, changement: Changement) {
        reglages::changer(changement);
        self.tourner();
    }

    fn trier_par(&self, colonne: Colonne, croissant: bool) {
        self.changer(Changement::Vue(ChampDeVue::Colonne(colonne)));
        self.changer(Changement::Vue(ChampDeVue::Croissant(croissant)));
    }
}

/// `e` au premier plan, avec trois fichiers ; en face, `c`.
fn dans_e() -> Essai {
    let e = Essai::neuf();
    for (nom, taille) in [("a.txt", 3), ("b.txt", 1), ("c.txt", 2)] {
        fs::write(e.banc.chemin("e").join(nom), vec![b'x'; taille]).unwrap();
    }
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    e
}

/// Le dossier montré et celui d'en face changent tout de suite ; ce qui est choisi, et le défilement, restent.
#[test]
fn jamais_regle_suit_le_defaut() {
    let e = dans_e();
    e.choisir(&[1]);
    e.changer(Changement::Vue(ChampDeVue::Genre(GenreVue::Miniatures)));
    e.changer(Changement::Vue(ChampDeVue::Mini(200)));
    for cote in Cote::TOUS {
        let vue = e.affichage(cote).vue;
        assert_eq!((vue.genre, vue.mini), (GenreVue::Miniatures, 200));
    }
    let montree = e.ui.global::<Panneaux>().get_liste_1().vue;
    assert_eq!(montree, VueListe::Miniatures);
    e.trier_par(Colonne::Taille, false);
    assert_eq!(noms_montres(e.numero), ["a.txt", "c.txt", "b.txt"]);
    assert_eq!(chemins_choisis(e.numero), [e.reel("e").join("b.txt")]);
    // L'onglet de derrière dormait : il suit en se montrant, comme celui qu'on rouvre.
    let c = e.banc.chemin("c");
    vues::avec_retenues(|vues| assert!(!vues.est_regle(&c)));
}

/// Un onglet endormi ou une fenêtre cachée ne montrent pas l'ancienne vue en revenant.
#[test]
fn un_onglet_de_derriere_suit_aussi() {
    let e = dans_e();
    e.geste(|p| p.invoke_activer_onglet(UN, 0));
    e.changer(Changement::Vue(ChampDeVue::Genre(GenreVue::Compacte)));
    e.geste(|p| p.invoke_activer_onglet(UN, 1));
    assert_eq!(e.affichage(Cote::Premier).vue.genre, GenreVue::Compacte);
}

#[test]
fn un_dossier_regle_garde_sa_vue() {
    let e = dans_e();
    let dossier = e.reel("e");
    let regler = |genre| {
        choisir_la_vue(e.numero, genre);
        e.tourner();
    };
    regler(GenreVue::Compacte);
    regler(GenreVue::Details);
    e.changer(Changement::Vue(ChampDeVue::Genre(GenreVue::Miniatures)));
    assert_eq!(e.affichage(Cote::Premier).vue.genre, GenreVue::Details);
    assert_eq!(e.affichage(Cote::Second).vue.genre, GenreVue::Miniatures);
    aller(e.numero, Lieu::sur(e.banc.chemin("a")));
    e.tourner();
    aller(e.numero, Lieu::sur(dossier));
    e.tourner();
    assert_eq!(e.affichage(Cote::Premier).vue.genre, GenreVue::Details);
}

#[test]
fn corbeille_et_recents_ne_changent_pas() {
    let e = Essai::neuf();
    let voir = |page: &IdPage| {
        aller(e.numero, Lieu::page(page.clone()));
        e.tourner();
        e.affichage(Cote::Premier)
    };
    let lieux = [IdPage::corbeille(), IdPage::recents(), IdPage::projets()];
    let avant = lieux.each_ref().map(voir);
    e.changer(Changement::Vue(ChampDeVue::Genre(GenreVue::Miniatures)));
    e.trier_par(Colonne::Taille, false);
    // Celui qui est montré, puis chacun, rouvert.
    assert_eq!(e.affichage(Cote::Premier), avant[2]);
    assert_eq!(lieux.each_ref().map(voir), avant);
}

/// Le vrai Récif lit sur un ouvrier : la fenêtre s'ouvre sans attendre, puis se replie.
#[test]
fn un_dossier_de_depart_disparu() {
    let e = Essai::neuf();
    let parti = e.banc.chemin("parti");
    reglages::poser(Reglages {
        dossier_demarrage: parti.to_str().unwrap().into(),
        ..Reglages::default()
    });
    e.banc.ouvrir(None);
    e.banc.naitre();
    let neuve = *e.banc.montrees().last().unwrap();
    assert_eq!(
        dossier_montre(neuve),
        Some(parti.clone()),
        "elle s'ouvre avant la réponse"
    );
    super::tourner(&e.boucle, neuve);
    assert_eq!(dossier_montre(neuve), Some(CHEZ_SOI.into()));
    assert!(
        !peut_reculer(neuve),
        "« Précédent » ne mène pas au dossier disparu"
    );
    // Le même, demandé en navigant : il dit ce qu'il en est.
    aller(e.numero, Lieu::sur(parti.clone()));
    e.tourner();
    assert_eq!(dossier_montre(e.numero), Some(parti));
}

#[test]
fn un_dossier_de_depart_muet() {
    let e = Essai::neuf();
    let muet = e.reel("f");
    e.fictif
        .muet
        .replace(Some(Muet::sans_reponse(muet.clone())));
    reglages::poser(Reglages {
        dossier_demarrage: muet.to_str().unwrap().into(),
        ..Reglages::default()
    });
    e.banc.ouvrir(None);
    e.banc.naitre();
    let neuve = *e.banc.montrees().last().unwrap();
    super::tourner(&e.boucle, neuve);
    assert_eq!(dossier_montre(neuve), Some(CHEZ_SOI.into()));
}

/// `recif.exe <dossier>` : celui qu'on demande dit ce qu'il en est, même si c'est celui du démarrage.
#[test]
fn un_dossier_demande_se_dit_meme_si_c_est_celui_du_demarrage() {
    let e = Essai::neuf();
    let muet = e.reel("f");
    e.fictif
        .muet
        .replace(Some(Muet::sans_reponse(muet.clone())));
    let demandes = [
        ("parti", e.banc.chemin("parti"), ErreurListe::Introuvable),
        ("f", muet, ErreurListe::NeRepondPas),
    ];
    for (nom, dossier, erreur) in demandes {
        reglages::poser(Reglages {
            dossier_demarrage: dossier.to_str().unwrap().into(),
            ..Reglages::default()
        });
        e.banc.ouvrir(Some(nom));
        e.banc.naitre();
        let neuve = *e.banc.montrees().last().unwrap();
        super::tourner(&e.boucle, neuve);
        assert_eq!(dossier_montre(neuve), Some(dossier));
        assert_eq!(erreur_montree(neuve), Some(erreur));
    }
}

/// Win+E, dans un onglet : il se replie comme une fenêtre.
#[test]
fn un_onglet_au_demarrage_se_replie_aussi() {
    let e = Essai::neuf();
    let parti = e.banc.chemin("parti");
    reglages::poser(Reglages {
        dossier_demarrage: parti.to_str().unwrap().into(),
        ..Reglages::default()
    });
    assert!(liaison::ouvrir_d_ailleurs(e.numero, None));
    e.tourner();
    assert_eq!(dossier_montre(e.numero), Some(CHEZ_SOI.into()));
    // Demandé par une autre appli, il se dit.
    assert!(liaison::ouvrir_d_ailleurs(
        e.numero,
        Some(Lieu::sur(parti.clone()))
    ));
    e.tourner();
    assert_eq!(dossier_montre(e.numero), Some(parti));
}

/// Les listes de chaque fenêtre, pas seulement l'interrupteur.
#[test]
fn les_fichiers_caches_se_montrent_dans_deux_fenetres() {
    let e = dans_e();
    let mut cache = fs::OpenOptions::new();
    cache.write(true).create_new(true).attributes(attr::CACHE);
    drop(cache.open(e.banc.chemin("e").join("cache.txt")).unwrap());
    e.banc.ouvrir(Some("e"));
    e.banc.naitre();
    let fenetres = e.banc.montrees();
    let listes = || {
        fenetres.iter().for_each(|f| super::tourner(&e.boucle, *f));
        let vues = fenetres.iter().map(|f| noms_montres(*f).len());
        vues.collect::<Vec<_>>()
    };
    relire(e.numero, Cote::Premier);
    assert_eq!(listes(), [3, 3]);
    reglages::changer(Changement::Caches(true));
    assert_eq!(listes(), [4, 4]);
    reglages::changer(Changement::Caches(false));
    assert_eq!(listes(), [3, 3]);
}

/// Une fenêtre neuve, ouverte sur `depart`, et déjà lue.
fn ouverte_sur(e: &Essai, depart: &Path) -> u64 {
    reglages::poser(Reglages {
        dossier_demarrage: depart.to_str().unwrap().into(),
        ..Reglages::default()
    });
    e.banc.ouvrir(None);
    e.banc.naitre();
    let neuve = *e.banc.montrees().last().unwrap();
    super::tourner(&e.boucle, neuve);
    neuve
}

/// Déjà lu, il garde sa liste (R2224).
#[test]
fn un_depart_deja_lu_garde_sa_liste_quand_il_se_tait() {
    let e = Essai::neuf();
    let depart = e.reel("f");
    fs::write(depart.join("a.txt"), "a").unwrap();
    let neuve = ouverte_sur(&e, &depart);
    let lus = noms_montres(neuve);
    assert_eq!(lus, ["a.txt"]);
    let muet = Muet::sans_reponse(depart.clone());
    e.fictif.muet.replace(Some(muet));
    relire(neuve, Cote::Premier);
    super::tourner(&e.boucle, neuve);
    assert_eq!(dossier_montre(neuve), Some(depart));
    assert_eq!(noms_montres(neuve), lus);
    assert_eq!(erreur_montree(neuve), None);
}

/// Il dit que son dossier n'est plus là, et y revient dès que le disque revient.
#[test]
fn un_depart_deja_lu_revient_avec_son_disque() {
    let e = Essai::neuf();
    let depart = e.reel("f");
    fs::write(depart.join("a.txt"), "a").unwrap();
    let neuve = ouverte_sur(&e, &depart);
    let lettre = lettre_du_chemin(&depart).unwrap();
    let suivre_les_disques = || {
        relire_les_disques(neuve);
        super::tourner(&e.boucle, neuve);
    };
    let disque = recif_sys::disques::Disque {
        lettre,
        ..e.fictif.disques.borrow()[0].clone()
    };
    e.fictif.disques.borrow_mut().retain(|d| d.lettre != lettre);
    e.fictif.disques.borrow_mut().push(disque.clone());
    suivre_les_disques();

    e.fictif.disques.borrow_mut().pop();
    fs::remove_dir_all(&depart).unwrap();
    suivre_les_disques();
    assert_eq!(dossier_montre(neuve), Some(depart.clone()));
    assert_eq!(erreur_montree(neuve), Some(ErreurListe::Introuvable));

    fs::create_dir(&depart).unwrap();
    fs::write(depart.join("a.txt"), "a").unwrap();
    e.fictif.disques.borrow_mut().push(disque);
    suivre_les_disques();
    assert_eq!(dossier_montre(neuve), Some(depart));
    assert_eq!(erreur_montree(neuve), None);
    assert_eq!(noms_montres(neuve), ["a.txt"]);
}

/// Supprimé sous les yeux, il se dit comme tout autre dossier ; la fenêtre suivante, elle, se replie.
#[test]
fn un_depart_deja_lu_puis_supprime_se_dit() {
    let e = Essai::neuf();
    let depart = e.reel("f");
    let neuve = ouverte_sur(&e, &depart);
    fs::remove_dir_all(&depart).unwrap();
    relire(neuve, Cote::Premier);
    super::tourner(&e.boucle, neuve);
    assert_eq!(dossier_montre(neuve), Some(depart.clone()));
    assert_eq!(erreur_montree(neuve), Some(ErreurListe::Introuvable));
    let suivante = ouverte_sur(&e, &depart);
    assert_eq!(dossier_montre(suivante), Some(CHEZ_SOI.into()));
}
