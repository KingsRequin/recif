//! Ce qui attend le fichier : une réparation à la main l'emporte sur la clé qu'elle change (R3060), et les renommages sans
//! rapport se groupent (R2956).

use std::cell::Cell;
use std::rc::Rc;

use slint::platform::{Platform, PlatformError, WindowAdapter, update_timers_and_animations};

use super::*;

const CLAIR: Changement = Changement::Theme(ChoixDuTheme::Clair);

/// Combien de fois l'écrivain a rendu compte, jusqu'à ce que rien n'attende.
fn comptes_rendus(b: &Banc) -> usize {
    let mut combien = 0;
    while TENUS.with_borrow(|t| !t.en_attente.is_empty()) {
        let travail = b.boucle.recv_timeout(LONGTEMPS);
        travail.expect("rien ne vient de l'écrivain")();
        combien += 1;
    }
    b.ecrire();
    combien
}

/// Le fichier, réparé, dit autre chose que quand le changement s'est mis à attendre : c'est lui qu'on croit.
#[test]
fn reparee_a_la_main_la_valeur_du_fichier_gagne() {
    // La faute sur la clé même, sur une autre, et au lancement ou ensuite.
    for (avant, casse) in [
        (None, "theme = \n"),
        (None, "theme = 'sombre'\nvoir_caches = oui\n"),
        (Some("theme = 'sombre'\n"), "theme = 'sombre'\n[[[\n"),
    ] {
        for relu in [true, false] {
            let b = Banc::sur(avant.unwrap_or(casse));
            b.a_la_main(casse);
            changer(Changement::Theme(ChoixDuTheme::CommeWindows));
            changer(SOMBRE);
            b.ecrire();
            assert_eq!(theme(), ChoixDuTheme::Sombre, "elle vaut en attendant");
            b.a_la_main("theme = 'clair'\n");
            match relu {
                true => b.relire(),
                false => b.ecrire(),
            }
            assert_eq!(b.contenu(), "theme = 'clair'\n", "{casse} {relu}");
            assert_eq!(theme(), ChoixDuTheme::Clair);
            assert!(TENUS.with_borrow(|t| t.en_attente.is_empty()));
            assert!(!en_panne());
        }
    }
}

/// Une clé que la réparation n'a pas touchée prend le changement, celle d'une table comprise.
#[test]
fn les_autres_changements_en_attente_s_ecrivent() {
    let casse = "theme = 'sombre'\nroles_disques.E = 'a'\nraccourcis = { copier_en_face = 'F9' }\n\
                 vue_par_defaut = \n";
    let b = Banc::sur(casse);
    let raccourci = |cle: &str| Changement::Raccourci(cle.into(), Some("F6".into()));
    changer(CLAIR);
    changer(CACHES);
    changer(Changement::Hote("un".into(), true));
    changer(Changement::Role('E', Some("b".into())));
    changer(raccourci("copier_en_face"));
    changer(raccourci("renommer"));
    b.ecrire();
    assert_eq!(b.contenu(), casse);
    // Un second essai sur le fichier encore mal écrit n'oublie pas ce qu'il valait au premier.
    b.a_la_main(&casse.replace("'a'", "'c'"));
    b.ecrire();
    b.a_la_main(
        "theme = 'sombre'\nhotes_caches = ['deux']\nroles_disques.E = 'c'\n\
         raccourcis = { copier_en_face = 'F9' }\n",
    );
    b.ecrire();
    let ecrits = avec(Clone::clone);
    assert_eq!(ecrits.theme, ChoixDuTheme::Clair);
    assert!(ecrits.voir_caches);
    assert!(ecrits.hotes_caches.contains("un") && ecrits.hotes_caches.contains("deux"));
    assert_eq!(ecrits.roles_disques[&'E'], "c", "changée à la main");
    assert_eq!(ecrits.raccourcis["copier_en_face"], "F6");
    assert_eq!(ecrits.raccourcis["renommer"], "F6");
    let (relus, constat) = fichier::lire(Some(b.contenu().as_bytes()));
    assert_eq!((relus, constat), (ecrits, Constat::Bon));
}

/// Une plateforme sans fenêtre, à l'heure qu'on lui donne.
struct Horloge(Rc<Cell<Duration>>);

impl Platform for Horloge {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Err(PlatformError::NoPlatform)
    }

    fn duration_since_start(&self) -> Duration {
        self.0.get()
    }
}

const FAVORI: &str = "favoris = [{ nom = 'A', chemin = 'Q:\\a', picto = 'x' }]\n";

/// Dix renommages d'affilée, en moins de [`REPIT`] : rien ne part avant qu'il ne finisse, puis tout part ensemble.
#[test]
fn dix_renommages_une_seule_relecture() {
    let heure = Rc::<Cell<Duration>>::default();
    slint::platform::set_platform(Box::new(Horloge(Rc::clone(&heure)))).unwrap();
    let avancer = |de: Duration| {
        heure.set(heure.get() + de);
        update_timers_and_animations();
    };
    let un_rien = Duration::from_millis(1);
    let b = Banc::sur(FAVORI);
    // La seconde fois, le répit repart de zéro.
    for tour in 0..2 {
        // Épinglé à la main depuis : lui seul fait voir que le fichier a été relu.
        b.a_la_main(&FAVORI.replace(r"Q:\a", &format!(r"Q:\{tour}-0")));
        for i in 0..10 {
            suivre_un_dossier(&format!(r"Q:\{tour}-{i}"), &format!(r"Q:\{tour}-{}", i + 1));
            avancer(REPIT / 20);
        }
        avancer(REPIT / 2 - un_rien);
        assert_eq!(
            TENUS.with_borrow(|t| (t.differe, t.en_attente.len())),
            (true, 10)
        );
        avancer(un_rien);
        assert!(!TENUS.with_borrow(|t| t.differe));
        assert_eq!(comptes_rendus(&b), 1);
        assert_eq!(chemins(), [format!(r"Q:\{tour}-10")]);
    }
}

/// L'heure n'avance pas : seul l'arrêt a pu faire partir ce qui attendait.
#[test]
fn l_arret_n_attend_pas_le_repit() {
    for a_l_arret in [true, false] {
        let b = Banc::sur("theme = 'clair'\n");
        b.a_la_main(FAVORI);
        suivre_un_dossier(r"Q:\a", r"Q:\b");
        assert!(TENUS.with_borrow(|t| t.differe));
        match a_l_arret {
            true => lacher(),
            false => assert!(vider(LONGTEMPS)),
        }
        assert!(b.contenu().contains(r"Q:\b"), "{a_l_arret}");
    }
}
