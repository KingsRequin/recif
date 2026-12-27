//! Le moteur, face à des réponses écrites d'avance : aucun processus, aucun serveur.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use recif_core::distant::docker::{Conteneur, GesteDocker, IdConteneur};

use super::*;

const REFUS: &str = "permission denied while trying to connect to the docker API at unix:///s";
/// Ce que notre script écrit quand `sudo` ne veut pas.
const SUDO_REFUSE: &str = "recif:sudo-refuse";

fn alias(texte: &str) -> Alias {
    Alias::new(texte).unwrap()
}

fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn plainte(code: u32, plaintes: &str) -> Result<Vec<u8>, Echec> {
    Err(Echec::Commande {
        code,
        plaintes: plaintes.into(),
        ecrit: Vec::new(),
    })
}

/// `inspect` a trouvé ceux-là, et pas un autre.
fn partis_sauf(la: &[&str]) -> Result<Vec<u8>, Echec> {
    Err(Echec::Commande {
        code: 1,
        plaintes: "Error response from daemon: No such container: x".into(),
        ecrit: reglages(la),
    })
}

fn id(chiffre: &str) -> IdConteneur {
    IdConteneur::new(&chiffre.repeat(64)).unwrap()
}

/// La réponse d'un serveur qui n'a que ces conteneurs d'un même projet, dans cet état.
fn reponse(chiffres: &[&str], etat: &str) -> Vec<u8> {
    let ligne = |c: &&str| {
        let champs = [
            &c.repeat(64),
            "web",
            "i",
            etat,
            "",
            "boutique",
            "/srv/a",
            "",
            "False",
            "",
        ];
        format!("recif:{}\n", serde_json::json!(champs))
    };
    let lignes: String = chiffres.iter().map(ligne).collect();
    lignes.into_bytes()
}

/// Arrêter le projet, dont la question a montré ces conteneurs.
fn arreter(chiffres: &[&str], sudo: bool) -> ActionDocker {
    let montre = Parc::ranger(lire(&reponse(chiffres, "running")).unwrap(), sudo);
    let action = montre.viser_le_projet(GesteDocker::Arreter, "boutique");
    action.unwrap()
}

/// Un serveur dont `docker` et `sudo docker` répondent toujours ainsi, et ce qui y a été lancé.
struct Serveur {
    docker: Result<Vec<u8>, Echec>,
    sudo: Result<Vec<u8>, Echec>,
    lances: RefCell<Vec<bool>>,
}

impl Serveur {
    fn nouveau(docker: Result<Vec<u8>, Echec>, sudo: Result<Vec<u8>, Echec>) -> Self {
        Self {
            docker,
            sudo,
            lances: RefCell::default(),
        }
    }

    fn lancer(&self, sudo: bool) -> Result<Vec<u8>, Echec> {
        self.lances.borrow_mut().push(sudo);
        if sudo { &self.sudo } else { &self.docker }.clone()
    }

    fn parc(&self, moteur: &Moteur) -> Result<Parc, PanneDocker> {
        moteur.parc(&alias("exemple"), &jeton(), &|_, sudo, _| self.lancer(sudo))
    }

    /// Ce qui a été lancé depuis la dernière fois : par `sudo`, ou non.
    fn lances(&self) -> Vec<bool> {
        self.lances.take()
    }
}

#[test]
fn sudo_s_essaie_une_seule_fois_et_seulement_sur_un_refus() {
    // Tout autre échec ne l'essaie pas.
    for docker in [
        Ok(Vec::new()),
        plainte(127, "docker: command not found"),
        plainte(1, "Cannot connect to the Docker daemon at unix:///s"),
        plainte(1, "permission denied"),
        Err(Echec::Lieu(Panne::Injoignable)),
        Err(Echec::TropGrand),
    ] {
        let (moteur, serveur) = (Moteur::default(), Serveur::nouveau(docker, Ok(Vec::new())));
        let _ = serveur.parc(&moteur);
        assert_eq!(serveur.lances(), [false]);
    }

    // Refusé, il ne se retente pas, et la cause reste dite, tant que personne ne demande à réessayer.
    let moteur = Moteur::default();
    let serveur = Serveur::nouveau(plainte(1, REFUS), plainte(1, SUDO_REFUSE));
    for _ in 0..2 {
        assert_eq!(serveur.parc(&moteur), Err(PanneDocker::SudoRefuse));
        assert_eq!(serveur.lances(), [false, true]);
        for _ in 0..3 {
            assert_eq!(serveur.parc(&moteur), Err(PanneDocker::SudoRefuse));
            assert_eq!(serveur.lances(), [false]);
        }
        moteur.reessayer(&alias("autre"));
        assert_eq!(serveur.parc(&moteur), Err(PanneDocker::SudoRefuse));
        assert_eq!(serveur.lances(), [false]);
        moteur.reessayer(&alias("exemple"));
    }
    // Le compte a reçu le droit entre-temps.
    let serveur = Serveur::nouveau(Ok(Vec::new()), plainte(1, SUDO_REFUSE));
    assert_eq!(serveur.parc(&moteur), Ok(Parc::default()));
}

/// `sudo` a averti et laissé passer, puis Docker a échoué pour une autre raison : ce serveur garde `sudo`.
#[test]
fn un_echec_passager_de_docker_ne_se_retient_pas_contre_sudo() {
    let averti = "sudo: impossible de résoudre l'hôte exemple\nquelque chose de neuf";
    let passager = Serveur::nouveau(plainte(1, REFUS), plainte(1, averti));
    let gueri = Serveur::nouveau(plainte(1, REFUS), Ok(Vec::new()));
    let moteur = Moteur::default();
    for _ in 0..2 {
        assert_eq!(passager.parc(&moteur), Err(PanneDocker::Autre));
        assert!(gueri.parc(&moteur).unwrap().avec_sudo);
        assert_eq!(gueri.lances(), [true]);
        // Un accord ne s'oublie pas.
        moteur.reessayer(&alias("exemple"));
    }
}

#[test]
fn sudo_accepte_tout_y_passe_et_c_est_dit() {
    let moteur = Moteur::default();
    let serveur = Serveur::nouveau(plainte(1, REFUS), Ok(Vec::new()));
    assert!(serveur.parc(&moteur).unwrap().avec_sudo);
    assert_eq!(serveur.lances(), [false, true]);
    assert!(serveur.parc(&moteur).unwrap().avec_sudo);
    assert_eq!(serveur.lances(), [true]);
    // Un autre serveur n'en sait rien.
    let ailleurs = moteur.parc(&alias("autre"), &jeton(), &|_, sudo, _| {
        assert!(!sudo);
        Ok(Vec::new())
    });
    assert!(!ailleurs.unwrap().avec_sudo);
    // Il refuse à son tour : retour au compte, sans nouvel essai.
    let serveur = Serveur::nouveau(plainte(1, REFUS), plainte(1, SUDO_REFUSE));
    assert_eq!(serveur.parc(&moteur), Err(PanneDocker::SudoRefuse));
    assert_eq!(serveur.parc(&moteur), Err(PanneDocker::SudoRefuse));
    assert_eq!(serveur.lances(), [true, false]);
}

#[test]
fn une_coupure_pendant_l_essai_de_sudo_n_apprend_rien() {
    let moteur = Moteur::default();
    let serveur = Serveur::nouveau(plainte(1, REFUS), Err(Echec::Lieu(Panne::Coupee)));
    for _ in 0..2 {
        assert_eq!(serveur.parc(&moteur), Err(Panne::Coupee.into()));
        assert_eq!(serveur.lances(), [false, true]);
    }
}

/// Avant une question : la liste, puis les réglages de tous, arrêtés compris, par le même `sudo`.
#[test]
fn une_question_lit_tout_avant_de_se_poser() {
    let refus = || plainte(1, REFUS);
    let liste = || Ok(reponse(&["a", "b"], "running"));
    let parti = || partis_sauf(&["b"]);
    let bons = || Ok(reglages(&["a", "b"]));
    let (lire, regler) = ("lire", "réglages");
    for (reponses, attendu, lances) in [
        (
            vec![liste(), bons()],
            Ok(2),
            vec![(lire, false), (regler, false)],
        ),
        (
            vec![refus(), liste(), bons()],
            Ok(2),
            vec![(lire, false), (lire, true), (regler, true)],
        ),
        // Aucun conteneur : personne à interroger.
        (vec![Ok(Vec::new())], Ok(0), vec![(lire, false)]),
        // Parti entre les deux lectures : tout se relit, une fois.
        (
            vec![
                liste(),
                parti(),
                Ok(reponse(&["b"], "running")),
                Ok(reglages(&["b"])),
            ],
            Ok(1),
            [(lire, false), (regler, false)].repeat(2),
        ),
        // Un autre encore : la question se pose avec ceux qui sont là.
        (
            vec![liste(), parti(), liste(), parti()],
            Ok(1),
            [(lire, false), (regler, false)].repeat(2),
        ),
        // Sans tous les réglages, rien.
        (
            vec![liste(), Ok(reglages(&["a"]))],
            Err(PanneDocker::Illisible),
            vec![(lire, false), (regler, false)],
        ),
        (
            vec![liste(), Err(Echec::Lieu(Panne::Coupee))],
            Err(Panne::Coupee.into()),
            vec![(lire, false), (regler, false)],
        ),
    ] {
        let (rendu, faits) = suivre(reponses, |lancer| {
            Moteur::default().parc_et_reglages(&alias("exemple"), &jeton(), lancer)
        });
        let rendu = rendu.map(|(parc, reglages)| {
            assert!(parc.conteneurs().all(|c| reglages.contains_key(&c.id)));
            reglages.len()
        });
        assert_eq!((rendu, faits), (attendu, lances));
    }
}

/// Ce que répond `inspect` : tous sur leur propre réseau.
fn reglages(chiffres: &[&str]) -> Vec<u8> {
    let ligne = |c: &&str| {
        format!(
            "recif:{}\n",
            serde_json::json!([c.repeat(64), "bridge", false])
        )
    };
    chiffres.iter().map(ligne).collect::<String>().into_bytes()
}

/// Le genre de chaque commande lancée par `action`, et si c'était par `sudo` ; le serveur répond tour à tour.
fn mener(
    action: &ActionDocker,
    reponses: Vec<Result<Vec<u8>, Echec>>,
) -> (Result<Constat, PanneDocker>, Vec<(&'static str, bool)>) {
    suivre(reponses, |lancer| agir(action, &jeton(), lancer))
}

/// De même pour tout ce que fait `faire`.
fn suivre<T>(
    reponses: Vec<Result<Vec<u8>, Echec>>,
    faire: impl FnOnce(Lanceur) -> T,
) -> (T, Vec<(&'static str, bool)>) {
    let (reponses, lances) = (RefCell::new(reponses), RefCell::new(Vec::new()));
    let rendu = faire(&|commande, sudo, _| {
        let genre = match commande {
            CommandeDocker::Lister => "lire",
            CommandeDocker::Reglages(_) => "réglages",
            _ => "agir",
        };
        lances.borrow_mut().push((genre, sudo));
        reponses.borrow_mut().remove(0)
    });
    assert!(reponses.take().is_empty(), "une commande manque");
    (rendu, lances.take())
}

fn ids(conteneurs: &[Conteneur]) -> Vec<IdConteneur> {
    conteneurs.iter().map(|c| c.id.clone()).collect()
}

/// `sudo` est celui de la question, même si Docker refuse le compte entre-temps : il ne s'essaie pas.
#[test]
fn une_action_ne_passe_par_sudo_que_si_la_question_l_a_dit() {
    for sudo in [false, true] {
        let action = arreter(&["a", "b"], sudo);
        let avant = Ok(reponse(&["a", "b"], "running"));
        let apres = Ok(reponse(&["a", "b"], "exited"));
        let reponses = vec![avant, Ok(reglages(&["a", "b"])), Ok(Vec::new()), apres];
        let (rendu, lances) = mener(&action, reponses);
        let constat = rendu.unwrap();
        assert!(constat.fait && constat.ordre_sur);
        assert_eq!(constat.parc.avec_sudo, sudo);
        let attendues = ["lire", "réglages", "agir", "lire"];
        assert_eq!(lances, attendues.map(|genre| (genre, sudo)));
    }
    let action = arreter(&["a"], false);
    let (rendu, lances) = mener(&action, vec![plainte(1, REFUS)]);
    assert_eq!(rendu, Err(PanneDocker::Refuse));
    assert_eq!(lances, [("lire", false)]);
}

/// La liste qui vient d'être relue se rend avec la raison : la montrer ne redemande rien.
#[test]
fn une_action_ne_part_pas_si_la_liste_a_change() {
    let action = arreter(&["a", "b"], false);
    for relus in [&["a"][..], &["a", "b", "c"], &["a", "c"], &[]] {
        let (rendu, lances) = mener(&action, vec![Ok(reponse(relus, "running"))]);
        let constat = rendu.unwrap();
        assert_eq!(constat.cause, Some(PanneDocker::AChange));
        assert_eq!(constat.parc.conteneurs().count(), relus.len());
        assert!(!constat.fait);
        assert_eq!(lances.len(), 1);
    }
    // Il disparaît juste après.
    let avant = Ok(reponse(&["a", "b"], "running"));
    let parti = plainte(1, "Error: No such container: a");
    let (rendu, lances) = mener(&action, vec![avant, parti]);
    assert_eq!(rendu.unwrap().cause, Some(PanneDocker::AChange));
    assert_eq!(lances.len(), 2);
}

/// Les réglages ne se lisent pas : l'action part quand même, et son ordre se dit incertain. La connexion, elle, l'arrête.
#[test]
fn des_reglages_illisibles_ne_bloquent_rien() {
    let action = arreter(&["a", "b"], false);
    let avant = Ok(reponse(&["a", "b"], "running"));
    for illisible in [
        Ok(b"recif:[1]\n".to_vec()),
        plainte(1, "autre"),
        Err(Echec::TropGrand),
    ] {
        let apres = Ok(reponse(&["a", "b"], "exited"));
        let (rendu, _) = mener(
            &action,
            vec![avant.clone(), illisible, Ok(Vec::new()), apres],
        );
        let constat = rendu.unwrap();
        assert!(constat.fait && !constat.ordre_sur);
    }
    let coupee = Err(Echec::Lieu(Panne::Coupee));
    let (rendu, lances) = mener(&action, vec![avant, coupee]);
    assert_eq!(rendu, Err(Panne::Coupee.into()));
    assert_eq!(lances.len(), 2);
}

/// Docker a dit oui, et l'un d'eux marche encore : le constat le nomme.
#[test]
fn un_code_zero_ne_suffit_pas_a_dire_que_tout_est_arrete() {
    let action = arreter(&["a", "b"], false);
    let encore = [reponse(&["a"], "exited"), reponse(&["b"], "running")].concat();
    let debut = || {
        vec![
            Ok(reponse(&["a", "b"], "running")),
            Ok(reglages(&["a", "b"])),
        ]
    };
    let (rendu, _) = mener(
        &action,
        [debut(), vec![Ok(Vec::new()), Ok(encore)]].concat(),
    );
    let constat = rendu.unwrap();
    assert!(!constat.fait);
    assert_eq!(ids(&constat.restent), [id("b")]);
    // La relecture manque : ni fait, ni raté.
    for ratee in [Err(Echec::Lieu(Panne::Injoignable)), plainte(1, "autre")] {
        let (rendu, _) = mener(&action, [debut(), vec![Ok(Vec::new()), ratee]].concat());
        assert_eq!(rendu, Err(PanneDocker::Incertaine));
    }
}

/// Après un refus, une coupure ou un délai, la liste se relit aussi : le constat dit la raison et ceux qui manquent.
#[test]
fn une_action_ratee_se_relit() {
    let action = arreter(&["a", "b"], false);
    let encore = [reponse(&["a"], "exited"), reponse(&["b"], "running")].concat();
    for (rendu, cause) in [
        (Err(Echec::TropLong), PanneDocker::TropLong),
        (Err(Echec::Incertain), PanneDocker::Incertaine),
        (plainte(1, "autre chose"), PanneDocker::Autre),
        (plainte(1, "No such container: a"), PanneDocker::Disparu),
        (
            plainte(1, "port is already allocated"),
            PanneDocker::PortPris,
        ),
    ] {
        let debut = vec![
            Ok(reponse(&["a", "b"], "running")),
            Ok(reglages(&["a", "b"])),
        ];
        let reponses = [debut.clone(), vec![rendu.clone(), Ok(encore.clone())]].concat();
        let constat = mener(&action, reponses).0.unwrap();
        assert_eq!((constat.cause, constat.fait), (Some(cause), false));
        assert_eq!(ids(&constat.restent), [id("b")]);
        // Sans relecture, une partie du projet a pu se faire.
        let coupee = Err(Echec::Lieu(Panne::Coupee));
        let reponses = [debut, vec![rendu, coupee]].concat();
        assert_eq!(mener(&action, reponses).0, Err(PanneDocker::Incertaine));
    }
}

/// Deux lectures refusées en même temps : une seule essaie `sudo`, l'autre attend ce qu'elle en sait.
#[test]
fn deux_lectures_ensemble_n_essaient_sudo_qu_une_fois() {
    let (moteur, alias) = (Moteur::default(), alias("exemple"));
    let essais = AtomicUsize::new(0);
    let seconde = |_: &CommandeDocker, sudo: bool, _: &Jeton| {
        assert!(sudo, "elle n'a pas attendu");
        Ok(Vec::new())
    };
    std::thread::scope(|fils| {
        let premiere = moteur.parc(&alias, &jeton(), &|_, sudo, _| {
            if !sudo {
                return plainte(1, REFUS);
            }
            essais.fetch_add(1, Ordering::SeqCst);
            // L'essai est pris : une autre lecture commence, qui l'attend avant même de lancer quoi que ce soit.
            fils.spawn(|| {
                let lu = moteur.parc(&alias, &jeton(), &seconde);
                assert!(lu.unwrap().avec_sudo);
            });
            Ok(Vec::new())
        });
        assert!(premiere.unwrap().avec_sudo);
    });
    assert_eq!(essais.load(Ordering::SeqCst), 1);

    // La seconde était déjà partie sans `sudo` quand la première a pris l'essai.
    let moteur = Moteur::default();
    let interne = RefCell::new(None);
    let lu = moteur.parc(&alias, &jeton(), &|_, sudo, _| {
        assert!(!sudo || interne.borrow().is_some());
        if !sudo {
            let autre = moteur.parc(&alias, &jeton(), &|_, sudo, _| match sudo {
                true => plainte(1, SUDO_REFUSE),
                false => plainte(1, REFUS),
            });
            *interne.borrow_mut() = Some(autre);
            return plainte(1, REFUS);
        }
        panic!("sudo s'essaie une seconde fois");
    });
    assert_eq!(lu, Err(PanneDocker::SudoRefuse));
    assert_eq!(interne.take(), Some(Err(PanneDocker::SudoRefuse)));
}

/// Un jeton périmé n'envoie rien ; une action partie va au bout, relecture comprise.
#[test]
fn arretee_avant_de_partir_une_demande_ne_part_pas() {
    let (moteur, alias) = (Moteur::default(), alias("exemple"));
    let action = arreter(&["a"], false);
    // Périmé pendant la commande de ce rang.
    let perimer = |rang: usize| {
        let courante = Arc::<AtomicU64>::default();
        let lances = RefCell::new(0);
        let rendu = agir(
            &action,
            &Jeton::new(courante.clone(), 0),
            &|commande, _, jeton| {
                assert!(!jeton.perime() || *commande != CommandeDocker::Lister);
                if lances.replace_with(|n| *n + 1) == rang {
                    courante.store(1, Ordering::Release);
                }
                Ok(reponse(&["a"], "exited"))
            },
        );
        (rendu.map(|constat| constat.fait), lances.take())
    };
    let arretee: PanneDocker = Panne::Arretee.into();
    assert_eq!(perimer(0), (Err(arretee), 1));
    assert_eq!(perimer(1), (Ok(true), 3));

    let courante = Arc::new(AtomicU64::new(1));
    let jeton = Jeton::new(courante, 0);
    let jamais: Lanceur = &|_, _, _| panic!("rien ne doit partir");
    assert_eq!(agir(&action, &jeton, jamais), Err(arretee));
    assert_eq!(moteur.parc(&alias, &jeton, jamais), Err(arretee));

    // Arrêtée juste après le refus : `sudo` n'est pas essayé, et pourra l'être.
    let courante = Arc::<AtomicU64>::default();
    let jeton = Jeton::new(courante.clone(), 0);
    let lu = moteur.parc(&alias, &jeton, &|_, sudo, _| {
        assert!(!sudo);
        courante.store(1, Ordering::Release);
        plainte(1, REFUS)
    });
    assert_eq!(lu, Err(arretee));
    assert!(moteur.droits().is_empty());
}

/// Une action qui n'a pas pu partir : rien d'autre ne se demande.
#[test]
fn une_action_sans_connexion_ne_se_relit_pas() {
    let action = arreter(&["a"], false);
    let avant = Ok(reponse(&["a"], "running"));
    let (rendu, lances) = mener(&action, vec![avant, Err(Echec::Lieu(Panne::HoteInconnu))]);
    assert_eq!(rendu, Err(Panne::HoteInconnu.into()));
    assert_eq!(lances, [("lire", false), ("agir", false)]);
    let illisible = Serveur::nouveau(Ok(b"recif:[1]\n".to_vec()), Ok(Vec::new()));
    let lu = illisible.parc(&Moteur::default());
    assert_eq!(lu, Err(PanneDocker::Illisible));
}
