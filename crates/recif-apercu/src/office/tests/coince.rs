//! Un gestionnaire qui ne rend pas la main, et ce qu'il est permis de faire à son programme.

use super::super::autres::repit_d_un_autre;
use super::super::garde::{EFFORTS, Programme};
use super::super::gestes::{Geste, REPIT, Vue, est_pour_office, permis, reste};
use super::super::serveurs::{Monte, dire_perdus, est_libre, perdre, servis_dans};
use super::*;

fn canal() -> (Dire, Receiver<EvenementOffice>) {
    let (envoi, recus) = mpsc::channel();
    let envoi = Mutex::new(envoi);
    let dire: Dire = Arc::new(move |evenement| {
        let _ = envoi.lock().unwrap().send(evenement);
    });
    (dire, recus)
}

fn montrer(boite: &Boite, nom: &str) {
    boite.poster(Ordre::Montrer {
        chemin: nom.into(),
        hwnd: 0,
        rect: PLACE,
        teintes: TEINTES,
    });
}

#[test]
fn un_gestionnaire_coince_dit_l_echec_a_tous() {
    let (dire, recus) = canal();
    let boite = Arc::new(Boite::avec(dire, Garde::avec(TOUT_DE_SUITE)).unwrap());
    let veille = {
        let boite = Arc::clone(&boite);
        thread::spawn(move || {
            boite.garde.veiller(|appel| {
                if appel.efforts == EFFORTS {
                    boite.abandonner();
                }
            });
        })
    };
    let echec = || assert_eq!(recus.recv_timeout(GARDE_FOU), Ok(EvenementOffice::Echec));
    montrer(&boite, "a.msg");
    assert!(boite.prendre().is_some());
    boite.appeler(|| {
        montrer(&boite, "b.docx");
        // Le sien, et celui qui attendait.
        echec();
        echec();
        montrer(&boite, "c.docx");
        echec();
    });
    // Il rend enfin : son document a déjà sa réponse, le suivant est servi.
    assert!(!boite.repondre(EvenementOffice::Montre));
    montrer(&boite, "d.docx");
    assert!(boite.prendre().is_some());
    assert!(boite.repondre(EvenementOffice::Montre));
    assert_eq!(
        recus.try_iter().collect::<Vec<_>>(),
        [EvenementOffice::Montre]
    );
    boite.garde.finir();
    veille.join().unwrap();
}

#[test]
fn les_autres_documents_d_un_programme_arrete_l_apprennent() {
    let programme = |nom: &str| Programme {
        nom: nom.into(),
        depuis: 0,
        hote_dans: None,
    };
    let ((ici, vus_ici), (la, vus_la)) = (canal(), canal());
    let (word, excel) = (programme("word d'essai"), programme("excel d'essai"));
    let _monte = Monte::nouveau(Some(&word), 1, &ici);
    let parti = Monte::nouveau(Some(&word), 2, &la);
    let _autre = Monte::nouveau(Some(&excel), 2, &la);
    let _dans_recif = Monte::nouveau(None, 2, &la);
    drop(parti);
    dire_perdus(&word.nom);
    assert_eq!(vus_ici.try_iter().count(), 1);
    assert_eq!(vus_la.try_iter().count(), 0);
}

#[test]
fn un_message_montre_ne_retient_pas_la_fenetre_vide_de_word() {
    let programme = |nom: &str| Programme {
        nom: nom.into(),
        depuis: 0,
        hote_dans: None,
    };
    let (dire, _recus) = canal();
    let (word, hote) = (programme("word congédié"), programme("hôte du message"));
    let _message = Monte::nouveau(Some(&hote), 1, &dire);
    assert!(est_libre(&word.nom));
    assert!(!est_libre(&hote.nom));
    let _document = Monte::nouveau(Some(&word), 2, &dire);
    assert!(!est_libre(&word.nom));
}

#[test]
fn seuls_les_documents_de_l_hote_arrete_l_apprennent() {
    let hote = Programme {
        nom: "hôte d'essai".into(),
        depuis: 0,
        hote_dans: Some(1),
    };
    let ((ici, vus_ici), (la, vus_la)) = (canal(), canal());
    let _ici = Monte::nouveau(Some(&hote), 1, &ici);
    // Un autre hôte du même nom sert celui-là.
    let _la = Monte::nouveau(Some(&hote), 2, &la);
    perdre(servis_dans(&hote.nom, |fenetre| fenetre == 1));
    assert_eq!(vus_ici.try_iter().count(), 1);
    assert_eq!(vus_la.try_iter().count(), 0);
}

#[test]
fn rien_ne_se_ferme_quand_l_utilisateur_s_en_sert() {
    let vue = |visible, a_un_maitre| Vue {
        visible,
        a_un_maitre,
        sans_document: false,
        laissee_vide: false,
    };
    let excel_vide = Vue {
        sans_document: true,
        ..vue(true, false)
    };
    let (cachee, principale, boite) = (vue(false, false), vue(true, false), vue(true, true));
    let permis_sur = |fenetres: &[Vue], repit| {
        [Geste::FermerUneBoite, Geste::Arreter, Geste::Congedier]
            .map(|geste| permis(geste, fenetres, repit))
    };
    assert_eq!(permis_sur(&[cachee], false), [true, true, true]);
    // Un mot de passe demandé pour l'aperçu : sa boîte se ferme, le programme reste.
    assert_eq!(permis_sur(&[cachee, boite], false), [true, false, false]);
    assert_eq!(
        permis_sur(&[excel_vide, boite], false),
        [true, false, false]
    );
    // « Enregistrer sous » d'un document de l'utilisateur.
    assert_eq!(permis_sur(&[principale, boite], false), [false; 3]);
    assert_eq!(permis_sur(&[cachee, principale], false), [false; 3]);
    // Il vient d'ouvrir un document : sa fenêtre n'est pas encore là.
    assert_eq!(permis_sur(&[cachee], true), [false; 3]);
    assert_eq!(permis_sur(&[cachee, boite], true), [false; 3]);
}

#[test]
fn un_word_que_l_utilisateur_vient_de_lancer_remet_le_conge() {
    const SECONDE: u64 = 10_000_000;
    let maintenant = 1_000 * SECONDE;
    let repit = |ages: &[u64]| {
        let naissances: Vec<_> = ages.iter().map(|age| maintenant - age * SECONDE).collect();
        repit_d_un_autre(&naissances, maintenant)
    };
    assert_eq!(repit(&[]), None);
    // Ouvert depuis longtemps, il ne passe plus la main à personne.
    assert_eq!(repit(&[30, 900]), None);
    assert_eq!(repit(&[900, 4]), Some(Duration::from_secs(26)));
}

#[test]
fn seuls_les_fichiers_d_office_donnent_un_repit() {
    for nom in [
        "a.docx", "a.DOCM", "a.xlsm", "a.pptx", "a.rtf", "a.csv", "A.CSV",
    ] {
        assert!(est_pour_office(nom.as_ref()), "{nom}");
    }
    for nom in ["a.jpg", "a.pdf", "a.txt", "docx", "csv", "a.docx.zip", ""] {
        assert!(!est_pour_office(nom.as_ref()), "{nom}");
    }
}

#[test]
fn le_repit_dure_30_s_apres_une_ouverture() {
    assert_eq!(
        reste(Duration::from_secs(10)),
        Some(Duration::from_secs(20))
    );
    assert_eq!([reste(REPIT), reste(REPIT * 2)], [None, None]);
}
