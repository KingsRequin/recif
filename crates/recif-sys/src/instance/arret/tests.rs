//! Les essais de `--quit`.

use std::sync::mpsc;

use super::*;
use crate::instance::tests::nom;
use crate::instance::{FRAICHEUR_POULS, prendre, trouver_fenetre};

#[test]
fn arreter_attend_une_instance_qui_s_arrete_lentement() {
    let nom = nom("arret-lent");
    let recepteur = RefCell::new(prendre(&nom).expect("instance"));
    let porte = recepteur.borrow().as_ref().expect("libre").porte();
    let attentes = RefCell::new(Vec::new());
    let attendre = |_: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        let rang = attentes.borrow().len();
        match rang {
            // Acceptée : l'instance ferme sa porte et s'arrête, mais lentement.
            1 => {
                porte.fermer();
                Ok(Fin::Delai)
            }
            // Le lanceur est toujours là.
            2 => Ok(Fin::Delai),
            _ => {
                drop(recepteur.borrow_mut().take());
                Ok(Fin::Instance)
            }
        }
    };
    // Refusée jusqu'au délai, elle n'est pas dite « tourne encore » : sa fin est attendue,
    // sans suivre le lanceur (elle s'arrête).
    let arret = arreter_avec(&nom, &attendre, &|| panic!("rien à dire"));
    assert_eq!(arret.expect("arrêt"), Arret::Faite { attendue: false });
    assert_eq!(
        *attentes.borrow(),
        [
            (ATTENTE_ARRET, false),
            (Duration::ZERO, true),
            (ATTENTE_ARRET, false)
        ]
    );
}

#[test]
fn arreter_sans_instance() {
    let attendre = |_: Option<&Processus>, _: Duration, _: bool| panic!("rien à attendre");
    assert_eq!(
        arreter_avec(&nom("arret-sans-instance"), &attendre, &|| panic!(
            "rien à dire"
        ))
        .ok(),
        Some(Arret::AucuneInstance)
    );
}

#[test]
fn arreter_attend_par_tranches_la_fin_des_operations() {
    let nom = nom("arret-apres");
    let recepteur = RefCell::new(prendre(&nom).expect("instance"));
    let porte = recepteur.borrow().as_ref().expect("libre").porte();
    porte.occupee(true);
    let annonces = std::cell::Cell::new(0);
    let attentes = RefCell::new(Vec::new());
    let attendre = |processus: Option<&Processus>, limite: Duration, suivi: bool| {
        assert!(processus.is_some(), "notre propre processus s'ouvre");
        attentes.borrow_mut().push((limite, suivi));
        if attentes.borrow().len() < 3 {
            // Elle travaille encore : la tranche passe, la demande est refaite.
            return Ok(Fin::Delai);
        }
        // La dernière opération finit, l'instance s'arrête.
        drop(recepteur.borrow_mut().take());
        Ok(Fin::Instance)
    };
    let arret = arreter_avec(&nom, &attendre, &|| annonces.set(annonces.get() + 1));
    assert_eq!(arret.expect("arrêt"), Arret::Faite { attendue: true });
    assert_eq!(annonces.get(), 1, "dit une fois");
    // Rien n'est accepté : chaque tranche suit aussi le lanceur.
    assert_eq!(
        *attentes.borrow(),
        [(TRANCHE_ARRET, true); 3],
        "par tranches"
    );
}

#[test]
fn arreter_une_instance_figee_echoue_sans_rien_arreter() {
    let nom = nom("arret-fige");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let porte = recepteur.porte();
    porte.occupee(true);
    let annonces = std::cell::Cell::new(0);
    let attentes = RefCell::new(Vec::new());
    let attendre = |_: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        // L'interface gèle pendant la tranche.
        porte.0.lock().unwrap().pouls = Instant::now().checked_sub(FRAICHEUR_POULS * 2);
        Ok(Fin::Delai)
    };
    let erreur =
        arreter_avec(&nom, &attendre, &|| annonces.set(annonces.get() + 1)).expect_err("figée");
    assert!(erreur.to_string().contains("ne répond plus"), "{erreur}");
    assert_eq!(annonces.get(), 1, "elle travaillait, puis s'est figée");
    assert_eq!(*attentes.borrow(), [(TRANCHE_ARRET, true)]);
    drop(recepteur);
}

/// Le délai d'une acceptation (le lanceur n'y est pas suivi), et le coup d'œil au lanceur
/// avant de redemander.
const ACCEPTATION: [(Duration, bool); 2] = [(ATTENTE_ARRET, false), (Duration::ZERO, true)];

#[test]
fn arreter_echoue_si_l_instance_accepte_encore_apres_le_dernier_delai() {
    let nom = nom("arret-accepte");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let attentes = RefCell::new(Vec::new());
    let attendre = |_: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        Ok(Fin::Delai)
    };
    let erreur =
        arreter_avec(&nom, &attendre, &|| panic!("rien à dire")).expect_err("tourne encore");
    let texte = erreur.to_string();
    assert!(texte.contains("tourne encore"), "{texte}");
    assert!(texte.contains("un menu ou une boîte"), "{texte}");
    // Quatre acceptations, chacune avec son délai, la dernière comprise : l'erreur ne vient
    // qu'une fois la dernière demande trop vieille pour agir.
    let mut attendues = ACCEPTATION.repeat(ESSAIS_ARRET as usize);
    attendues.pop();
    assert_eq!(*attentes.borrow(), attendues);
    drop(recepteur);
}

#[test]
fn une_reponse_apres_ses_operations_remet_les_acceptations_a_zero() {
    let nom = nom("arret-compte");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let porte = recepteur.porte();
    let annonces = std::cell::Cell::new(0);
    let attentes = RefCell::new(Vec::new());
    let attendre = |_: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        let acceptations = attentes
            .borrow()
            .iter()
            .filter(|&&(l, _)| l == ATTENTE_ARRET)
            .count();
        if limite == ATTENTE_ARRET && acceptations == 3 {
            // Après trois acceptations sans fin, une opération commence…
            porte.occupee(true);
        } else if limite == TRANCHE_ARRET {
            // … et finit pendant la tranche : Récif accepte de nouveau, sans s'arrêter.
            porte.occupee(false);
        }
        Ok(Fin::Delai)
    };
    let erreur = arreter_avec(&nom, &attendre, &|| annonces.set(annonces.get() + 1))
        .expect_err("tourne encore");
    assert!(erreur.to_string().contains("tourne encore"), "{erreur}");
    assert_eq!(annonces.get(), 1);
    // Trois acceptations, la tranche, puis quatre acceptations comptées de zéro.
    let mut attendues = ACCEPTATION.repeat(3);
    attendues.push((TRANCHE_ARRET, true));
    attendues.extend(ACCEPTATION.repeat(ESSAIS_ARRET as usize));
    attendues.pop();
    assert_eq!(*attentes.borrow(), attendues);
    drop(recepteur);
}

#[test]
fn apres_une_acceptation_le_depart_du_lanceur_n_ecourte_pas_son_delai() {
    let nom = nom("arret-accepte-parti");
    let recepteur = RefCell::new(prendre(&nom).expect("instance"));
    let attentes = RefCell::new(Vec::new());
    // Le lanceur est parti : une attente qui le suit le dit aussitôt.
    let attendre = |_: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        if suivi {
            return Ok(Fin::Lanceur);
        }
        // La demande acceptée agit : l'instance s'arrête pendant le délai.
        drop(recepteur.borrow_mut().take());
        Ok(Fin::Instance)
    };
    let arret = arreter_avec(&nom, &attendre, &|| panic!("rien à dire"));
    assert_eq!(arret.expect("arrêt dit"), Arret::Faite { attendue: false });
    assert_eq!(*attentes.borrow(), [(ATTENTE_ARRET, false)]);
}

#[test]
fn apres_une_acceptation_sans_arret_le_lanceur_parti_ne_redemande_pas() {
    let nom = nom("arret-accepte-seul");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let (envoi, reception) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let attentes = RefCell::new(Vec::new());
    let attendre = |_: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        Ok(if suivi { Fin::Lanceur } else { Fin::Delai })
    };
    let erreur = arreter_avec(&nom, &attendre, &|| panic!("rien à dire")).expect_err("abandon");
    assert_eq!(erreur.kind(), io::ErrorKind::Interrupted);
    let texte = erreur.to_string();
    assert!(texte.contains("--quit abandonne"), "{texte}");
    assert!(texte.contains("tourne encore au bout du délai"), "{texte}");
    assert_eq!(*attentes.borrow(), ACCEPTATION);
    assert_eq!(
        reception.try_iter().count(),
        1,
        "une seule demande, pas redemandée"
    );
}

#[test]
fn arreter_redemande_une_instance_qui_a_commence_une_operation() {
    let nom = nom("arret-redemande");
    let recepteur = RefCell::new(prendre(&nom).expect("instance"));
    let porte = recepteur.borrow().as_ref().expect("libre").porte();
    let annonces = std::cell::Cell::new(0);
    let attentes = RefCell::new(Vec::new());
    let attendre = |_: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        if limite == ATTENTE_ARRET {
            // Acceptée tout de suite, mais une opération a commencé avant l'arrêt : elle
            // tourne encore au bout du délai.
            porte.occupee(true);
            return Ok(Fin::Delai);
        }
        if limite.is_zero() {
            // Le lanceur est toujours là.
            return Ok(Fin::Delai);
        }
        drop(recepteur.borrow_mut().take());
        Ok(Fin::Instance)
    };
    let arret = arreter_avec(&nom, &attendre, &|| annonces.set(annonces.get() + 1));
    assert_eq!(arret.expect("arrêt"), Arret::Faite { attendue: true });
    assert_eq!(annonces.get(), 1);
    let [delai, coup_d_oeil] = ACCEPTATION;
    assert_eq!(
        *attentes.borrow(),
        [delai, coup_d_oeil, (TRANCHE_ARRET, true)]
    );
}

#[test]
fn attendre_un_processus_vivant_rend_faux_au_delai() {
    let nom = nom("processus");
    let _recepteur = prendre(&nom).expect("instance").expect("libre");
    let fenetre = trouver_fenetre(&nom).expect("fenêtre de messages");
    // Le processus de la fenêtre est le nôtre : il ne finit pas pendant le test.
    let processus = Processus::de_la_fenetre(fenetre).expect("ouvert");
    assert_eq!(
        processus.attendre(Duration::from_millis(20)).ok(),
        Some(false)
    );
    // Sans processus, la main est tenue : elle n'est pas rendue au délai.
    assert_eq!(
        attendre_la_main_rendue(&nom, None, Duration::from_millis(20)).ok(),
        Some(Fin::Delai)
    );
}

#[test]
fn une_attente_n_est_jamais_infinie() {
    assert_eq!(millisecondes(Duration::from_millis(20)), 20);
    let infinie = Duration::from_millis(u64::from(u32::MAX));
    assert_eq!(millisecondes(infinie), u32::MAX - 1);
    assert_eq!(millisecondes(Duration::MAX), u32::MAX - 1);
}

/// La variable qui fait de ce binaire de tests un processus d'essai qui dort.
const ENFANT: &str = "RECIF_ESSAI_ENFANT_QUI_DORT";

/// Le corps d'un processus d'essai (voir [`Enfant`]) : ignoré d'ordinaire, il ne fait rien
/// sans la variable [`ENFANT`].
#[test]
#[ignore = "processus d'essai, lancé par les tests du lanceur de --quit"]
fn enfant_qui_dort() {
    if std::env::var_os(ENFANT).is_some() {
        thread::sleep(Duration::from_secs(60));
    }
}

/// Un processus d'essai à nous : ce binaire de tests, qui n'y lance qu'[`enfant_qui_dort`],
/// sans console ni fenêtre. Tué par son `Drop`.
struct Enfant(std::process::Child);

impl Enfant {
    fn lancer() -> Self {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        let exe = std::env::current_exe().expect("binaire de tests");
        let enfant = Command::new(exe)
            .args([
                "--exact",
                "instance::arret::tests::enfant_qui_dort",
                "--ignored",
            ])
            .env(ENFANT, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .expect("processus d'essai");
        Self(enfant)
    }

    /// Ouvert comme un lanceur l'est.
    fn ouvrir(&self) -> Processus {
        Processus::ouvrir_le_lanceur(self.0.id(), u64::MAX).expect("enfant vivant")
    }

    fn tuer(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Enfant {
    fn drop(&mut self) {
        self.tuer();
    }
}

#[test]
fn le_lanceur_se_reconnait_a_son_heure_de_creation() {
    // SAFETY: pseudo-handle du processus courant.
    let ne_avant = creation(unsafe { GetCurrentProcess() }).expect("heure de création");
    let mut enfant = Enfant::lancer();
    let ne = creation(enfant.ouvrir().0).expect("heure de création");
    assert!(ne_avant <= ne);
    // Un processus né au plus tard à notre naissance : notre lanceur.
    assert!(Processus::ouvrir_le_lanceur(enfant.0.id(), ne).is_some());
    // Né après nous, il a repris le numéro de notre lanceur parti : écarté.
    assert!(Processus::ouvrir_le_lanceur(enfant.0.id(), ne - 1).is_none());
    // Un lanceur déjà fini (lancement détaché) n'est pas surveillé.
    let ouvert = enfant.ouvrir();
    enfant.tuer();
    assert!(ouvert.attendre(Duration::from_secs(5)).expect("attente"));
    let numero = enfant.0.id();
    assert!(Processus::ouvrir_le_lanceur(numero, u64::MAX).is_none());
    drop(ouvert);
    // Le nôtre : le lanceur des tests, vivant et plus vieux que nous.
    assert!(parent_de(std::process::id()).is_some());
    assert!(lanceur().is_some());
}

#[test]
fn arreter_abandonne_quand_son_lanceur_part() {
    let nom = nom("arret-lanceur");
    let recepteur = prendre(&nom).expect("instance").expect("libre");
    let (envoi, reception) = mpsc::channel();
    recepteur.recevoir(Box::new(move |demande, _| {
        let _ = envoi.send(demande);
    }));
    let porte = recepteur.porte();
    porte.occupee(true);
    let lanceur = RefCell::new(Some(Enfant::lancer()));
    let ouvert = lanceur.borrow().as_ref().expect("lancé").ouvrir();
    let reelle = attente_de_la_fin(&nom, Some(&ouvert));
    let attentes = RefCell::new(Vec::new());
    // La vraie attente, la console du script fermée pendant que --quit attend la fin des
    // opérations : à la première attente, avant elle. Une seconde attente voudrait dire que
    // la tranche est allée au bout sans voir le départ : le test échoue sans boucler.
    let attendre = |processus: Option<&Processus>, limite: Duration, suivi: bool| {
        attentes.borrow_mut().push((limite, suivi));
        assert_eq!(attentes.borrow().len(), 1, "une seule attente");
        if let Some(mut parti) = lanceur.borrow_mut().take() {
            parti.tuer();
        }
        reelle(processus, limite, suivi)
    };
    let annonces = std::cell::Cell::new(0);
    let erreur =
        arreter_avec(&nom, &attendre, &|| annonces.set(annonces.get() + 1)).expect_err("abandon");
    assert_eq!(erreur.kind(), io::ErrorKind::Interrupted);
    assert!(erreur.to_string().contains("--quit abandonne"), "{erreur}");
    assert_eq!(*attentes.borrow(), [(TRANCHE_ARRET, true)]);
    assert_eq!(annonces.get(), 1);
    // Rien n'a été noté ni remis : l'instance tourne et répond comme avant.
    assert!(reception.try_recv().is_err(), "rien n'est remis");
    porte.occupee(false);
    let fenetre = trouver_fenetre(&nom).expect("fenêtre de messages");
    assert_eq!(
        transmettre(fenetre, &Demande::Quitter).expect("envoi"),
        Some(Accord::Acceptee)
    );
}

#[test]
fn l_attente_dit_qui_est_parti() {
    let mut instance = Enfant::lancer();
    let mut lanceur = Enfant::lancer();
    let (p_instance, p_lanceur) = (instance.ouvrir(), lanceur.ouvrir());
    let court = Duration::from_millis(50);
    assert_eq!(
        attendre_l_un(&p_instance, Some(&p_lanceur), court).ok(),
        Some(Fin::Delai)
    );
    // Le lanceur part (console fermée) : l'attente le dit aussitôt.
    lanceur.tuer();
    assert_eq!(
        attendre_l_un(&p_instance, Some(&p_lanceur), Duration::from_secs(5)).ok(),
        Some(Fin::Lanceur)
    );
    // Sans lanceur surveillé, seule l'instance compte.
    assert_eq!(
        attendre_l_un(&p_instance, None, court).ok(),
        Some(Fin::Delai)
    );
    instance.tuer();
    assert_eq!(
        attendre_l_un(&p_instance, Some(&p_lanceur), Duration::from_secs(5)).ok(),
        Some(Fin::Instance),
        "l'instance passe avant le lanceur"
    );
    // Sans le processus de l'instance, l'attente de la main rendue suit aussi le lanceur.
    let nom = nom("main-lanceur");
    let _recepteur = prendre(&nom).expect("instance").expect("libre");
    assert_eq!(
        attendre_la_main_rendue(&nom, Some(&p_lanceur), Duration::from_secs(5)).ok(),
        Some(Fin::Lanceur)
    );
}
