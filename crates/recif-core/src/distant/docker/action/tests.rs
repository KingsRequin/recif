use super::super::{Reglage, Vu};
use super::*;

/// Numéro, projet, état, statut, et lancé à part ou non.
type Decrit = (u32, &'static str, &'static str, &'static str, bool);

fn id(numero: u32) -> IdConteneur {
    IdConteneur::new(&format!("{numero:064x}")).unwrap()
}

fn parc(conteneurs: &[Decrit], sudo: bool) -> Parc {
    let vus = conteneurs
        .iter()
        .map(|(numero, projet, etat, statut, ponctuel)| {
            let id = id(*numero);
            let nom = format!("c{numero}");
            let ponctuel = if *ponctuel { "True" } else { "False" };
            // « c2 » dépend de « c1 ».
            let depend_de = if *numero == 2 {
                "c1:service_started:false"
            } else {
                ""
            };
            let champs = [
                id.texte(),
                &nom,
                "i",
                etat,
                statut,
                projet,
                "/srv/a",
                &nom,
                ponctuel,
                depend_de,
            ];
            Vu::new(champs.map(str::to_owned)).unwrap()
        });
    Parc::ranger(vus.collect(), sudo)
}

const UP: &str = "Up 2 days";
const FINI: &str = "Exited (0) 2 seconds ago";
const TOMBE: &str = "Exited (1) 2 seconds ago";

const PROJET: [Decrit; 4] = [
    (1, "boutique", "running", UP, false),
    (2, "boutique", "exited", FINI, false),
    (3, "boutique", "running", UP, true),
    (4, "autre", "running", UP, false),
];

fn numeros(conteneurs: &[Conteneur]) -> Vec<u32> {
    let numero = |c: &Conteneur| u32::from_str_radix(c.id.texte(), 16).unwrap();
    conteneurs.iter().map(numero).collect()
}

/// La demande porte ce que la question a montré, `sudo` compris ; rien de relu ensuite n'y change.
#[test]
fn une_action_fige_ce_que_la_question_a_montre() {
    for sudo in [false, true] {
        let montre = parc(&PROJET, sudo);
        let action = montre.viser_le_projet(GesteDocker::Arreter, "boutique");
        let action = action.unwrap();
        assert_eq!(numeros(action.vises()), [1, 2]);
        assert_eq!(action.vises()[0].nom, "c1");
        assert_eq!((action.projet(), action.entier()), (Some("boutique"), true));
        assert_eq!(action.avec_sudo(), sudo);
        assert!(action.ordre_sur() && !action.plusieurs_dossiers());

        let seul = montre.viser(GesteDocker::Demarrer, &id(3)).unwrap();
        assert_eq!(numeros(seul.vises()), [3]);
        assert_eq!((seul.projet(), seul.entier()), (Some("boutique"), false));
        assert_eq!(seul.avec_sudo(), sudo);
        assert!(!format!("{action:?} {seul:?}").contains("boutique"));
    }
    let montre = parc(&PROJET, false);
    assert_eq!(montre.viser(GesteDocker::Arreter, &id(9)), None);
    let aucun = |nom| montre.viser_le_projet(GesteDocker::Arreter, nom);
    assert_eq!((aucun("absent"), aucun("")), (None, None));
    // Rien que des conteneurs lancés à part : personne à viser.
    let parc = parc(&[(1, "p", "running", UP, true)], false);
    assert_eq!(parc.viser_le_projet(GesteDocker::Arreter, "p"), None);
}

/// Démarrer et redémarrer suivent l'ordre des dépendances, arrêter le remonte.
#[test]
fn l_ordre_des_dependances_se_garde() {
    let montre = parc(&PROJET, false);
    for (geste, attendue) in [
        (
            GesteDocker::Demarrer,
            CommandeDocker::Demarrer as fn(Cibles) -> CommandeDocker,
        ),
        (GesteDocker::Redemarrer, CommandeDocker::Redemarrer),
        (GesteDocker::Arreter, CommandeDocker::Arreter),
    ] {
        let action = montre.viser_le_projet(geste, "boutique").unwrap();
        let cibles = Cibles::par_niveaux(vec![vec![id(1)], vec![id(2)]]);
        let commande = action.commande(Some(&Reglages::new()));
        assert_eq!(commande, (attendue(cibles), true));
        // Sans les réseaux, il part quand même, et le dit.
        assert!(!action.commande(None).1);
        let ids = Cibles::new(vec![id(1), id(2)]).unwrap();
        assert_eq!(action.a_lire_avant(), Some(CommandeDocker::Reglages(ids)));
    }
    let seul = montre.viser(GesteDocker::Arreter, &id(2)).unwrap();
    assert_eq!(seul.a_lire_avant(), None);
}

#[test]
fn un_projet_qui_a_change_ne_part_pas() {
    let montre = parc(&PROJET, false);
    let projet = montre.viser_le_projet(GesteDocker::Arreter, "boutique");
    let projet = projet.unwrap();
    assert_eq!(projet.verifier(&montre), Ok(()));
    let mut autrement = PROJET.to_vec();
    autrement[0].2 = "paused";
    autrement.remove(2);
    assert_eq!(projet.verifier(&parc(&autrement, false)), Ok(()));
    let nouveau = (5, "boutique", "running", UP, false);
    let ajoute = [&PROJET[..], &[nouveau]].concat();
    let recree = [&PROJET[1..], &[nouveau]].concat();
    for change in [&ajoute[..], &recree, &PROJET[1..], &PROJET[3..], &[]] {
        let lu = parc(change, false);
        assert_eq!(projet.verifier(&lu), Err(PanneDocker::AChange));
    }

    // Seul, il ne dépend que de lui.
    let seul = montre.viser(GesteDocker::Arreter, &id(1)).unwrap();
    assert_eq!(seul.verifier(&parc(&ajoute, false)), Ok(()));
    let disparu = seul.verifier(&parc(&recree, false));
    assert_eq!(disparu, Err(PanneDocker::Disparu));
}

/// La question a dit « c2 » déjà arrêté : relancé depuis, il ne s'arrête pas sans qu'elle le dise.
#[test]
fn un_conteneur_dit_deja_arrete_et_relance_change_le_projet() {
    let montre = parc(&PROJET, false);
    for (etat, change) in [
        ("running", true),
        ("paused", true),
        ("restarting", true),
        ("created", false),
        ("dead", false),
    ] {
        let mut relance = PROJET.to_vec();
        relance[1].2 = etat;
        let relu = parc(&relance, false);
        let verifier = |geste| {
            let action = montre.viser_le_projet(geste, "boutique").unwrap();
            action.verifier(&relu)
        };
        let attendu = if change {
            Err(PanneDocker::AChange)
        } else {
            Ok(())
        };
        assert_eq!(verifier(GesteDocker::Arreter), attendu, "{etat}");
        // La question annonce qu'il redémarrera aussi, et « Démarrer tout » ne lui fait plus rien.
        assert_eq!(verifier(GesteDocker::Redemarrer), Ok(()));
        assert_eq!(verifier(GesteDocker::Demarrer), Ok(()));
    }
}

/// Ce que dit une relecture où « c1 » et « c2 » sont dans ces états : fait, ceux qui restent, ceux qui ont fini.
fn constat(
    geste: GesteDocker,
    [un, deux]: [(&'static str, &'static str); 2],
    cause: Option<PanneDocker>,
) -> (bool, Vec<u32>, Vec<u32>) {
    let montre = parc(
        &[
            (1, "p", "running", UP, false),
            (2, "p", "running", UP, false),
        ],
        false,
    );
    let apres = parc(
        &[(1, "p", un.0, un.1, false), (2, "p", deux.0, deux.1, false)],
        false,
    );
    let action = montre.viser_le_projet(geste, "p").unwrap();
    let constat = action.constater(apres, cause, true);
    let (restent, finis) = (numeros(&constat.restent), numeros(&constat.finis));
    (constat.fait, restent, finis)
}

const MARCHE: (&str, &str) = ("running", UP);
const ARRETE: (&str, &str) = ("exited", FINI);

#[test]
fn seule_la_relecture_dit_ce_qui_est_fait() {
    let arreter = |etats| constat(GesteDocker::Arreter, etats, None);
    assert_eq!(arreter([ARRETE, ("dead", "Dead")]), (true, vec![], vec![]));
    assert_eq!(arreter([ARRETE, MARCHE]), (false, vec![2], vec![]));
    let pause = ("paused", "Up 2 days (Paused)");
    let boucle = ("restarting", "Restarting (1) 1 second ago");
    assert_eq!(arreter([pause, boucle]), (false, vec![1, 2], vec![]));
    let mystere = arreter([("mystere", ""), ("created", "Created")]);
    assert_eq!(mystere, (false, vec![1], vec![]));
    for geste in [GesteDocker::Demarrer, GesteDocker::Redemarrer] {
        let faire = |etats| constat(geste, etats, None);
        assert_eq!(faire([MARCHE, MARCHE]), (true, vec![], vec![]));
        let tombe = faire([MARCHE, ("exited", TOMBE)]);
        assert_eq!(tombe, (false, vec![2], vec![]));
        assert_eq!(faire([boucle, MARCHE]), (false, vec![1], vec![]));
    }
}

/// Une préparation, une migration : démarrée, elle finit aussitôt, et ce n'est pas un échec.
#[test]
fn un_conteneur_fait_pour_finir_n_est_pas_un_echec() {
    let demarrer = |cause| constat(GesteDocker::Demarrer, [ARRETE, MARCHE], cause);
    assert_eq!(demarrer(None), (true, vec![], vec![1]));
    // Docker en a refusé un : rien ne dit que celui-ci a démarré.
    let refuse = demarrer(Some(PanneDocker::PortPris));
    assert_eq!(refuse, (false, vec![1], vec![]));
}

/// Une fin inconnue, mais l'état voulu est là, relu. Redémarrer ne laisse pas de trace qui se relise.
#[test]
fn une_fin_inconnue_se_juge_a_ce_qui_est_relu() {
    for cause in [PanneDocker::Incertaine, PanneDocker::TropLong] {
        let arretes = constat(GesteDocker::Arreter, [ARRETE, ARRETE], Some(cause));
        assert!(arretes.0);
        let en_marche = [MARCHE, MARCHE];
        assert!(constat(GesteDocker::Demarrer, en_marche, Some(cause)).0);
        assert!(!constat(GesteDocker::Redemarrer, en_marche, Some(cause)).0);
        assert!(!constat(GesteDocker::Arreter, [ARRETE, MARCHE], Some(cause)).0);
    }
    let refuse = Some(PanneDocker::Autre);
    assert!(!constat(GesteDocker::Arreter, [ARRETE, ARRETE], refuse).0);
}

/// Un outil a recréé un conteneur pendant l'arrêt : l'ancien n'est plus là, son remplaçant tourne.
#[test]
fn un_projet_recree_pendant_l_action_n_est_pas_dit_arrete() {
    let montre = parc(&PROJET, false);
    let action = montre.viser_le_projet(GesteDocker::Arreter, "boutique");
    let mut apres = PROJET;
    apres[0] = (9, "boutique", "running", UP, false);
    let constat = action.unwrap().constater(parc(&apres, false), None, true);
    assert!(constat.change && !constat.fait && constat.restent.is_empty());

    // Un conteneur jetable (`--rm`) s'efface en s'arrêtant, et c'est bien fait.
    let seul = montre.viser(GesteDocker::Arreter, &id(1)).unwrap();
    assert!(seul.constater(Parc::default(), None, true).fait);
    let seul = montre.viser(GesteDocker::Redemarrer, &id(1)).unwrap();
    assert!(!seul.constater(Parc::default(), None, true).fait);
}

fn reglages(jetables: &[u32], emprunts: &[(u32, u32)]) -> Reglages {
    let reglage = |numero| {
        let preteur = emprunts.iter().find(|(lui, _)| *lui == numero);
        let reglage = Reglage {
            reseau: match preteur {
                Some((_, preteur)) => format!("container:{}", id(*preteur).texte()),
                None => "bridge".to_owned(),
            },
            jetable: jetables.contains(&numero),
        };
        (id(numero), reglage)
    };
    (1..=9).map(reglage).collect()
}

/// « 2 » est du même projet que « 1 » dont il emprunte le réseau, « 4 » d'un autre, « 5 » arrêté ; « 6 » passe par « 4 ».
#[test]
fn une_action_eclairee_sait_qui_perd_son_reseau() {
    let montre = parc(
        &[
            (1, "boutique", "running", UP, false),
            (2, "boutique", "running", UP, false),
            (3, "boutique", "running", UP, false),
            (4, "autre", "paused", "Up 2 days (Paused)", false),
            (5, "autre", "exited", FINI, false),
            (6, "", "running", UP, false),
        ],
        false,
    );
    let lus = reglages(&[], &[(2, 1), (4, 1), (5, 1), (6, 4)]);
    for geste in [GesteDocker::Arreter, GesteDocker::Redemarrer] {
        for (numero, attendus) in [(1, vec![4, 2, 6]), (2, vec![]), (3, vec![]), (4, vec![6])] {
            let action = montre.viser(geste, &id(numero)).unwrap();
            assert_eq!(numeros(action.coupes()), Vec::<u32>::new());
            let action = action.eclairer(&montre, lus.clone());
            assert_eq!(numeros(action.coupes()), attendus, "{numero}");
        }
        let projet = montre.viser_le_projet(geste, "boutique").unwrap();
        let projet = projet.eclairer(&montre, lus.clone());
        assert_eq!(numeros(projet.coupes()), [4, 6], "les siens sont visés");
    }
}

/// Lancé avec `--rm`, il s'efface en s'arrêtant : la question et la fin le disent.
#[test]
fn une_action_eclairee_sait_qui_s_efface() {
    let montre = parc(&PROJET, false);
    let lus = reglages(&[1, 2], &[]);
    let viser = |geste, numero| {
        let action = montre.viser(geste, &id(numero)).unwrap();
        action.eclairer(&montre, lus.clone())
    };
    let jetables = |action: &ActionDocker| action.jetables().count();
    let arreter = viser(GesteDocker::Arreter, 1);
    assert_eq!(jetables(&arreter), 1);
    assert_eq!(jetables(&viser(GesteDocker::Arreter, 4)), 0);
    let projet = montre.viser_le_projet(GesteDocker::Arreter, "boutique");
    let projet = projet.unwrap().eclairer(&montre, lus.clone());
    assert_eq!(jetables(&projet), 1, "« c2 », arrêté, n'a rien à perdre");

    let parti = arreter.constater(parc(&PROJET[1..], false), None, true);
    assert!(parti.fait);
    assert_eq!(parti.effaces, 1);
    assert_eq!(arreter.constater(montre.clone(), None, true).effaces, 0);
    let autre = viser(GesteDocker::Arreter, 4);
    let parti = autre.constater(Parc::default(), None, true);
    assert_eq!(parti.effaces, 0, "quelqu'un l'a supprimé");
}

/// L'ordre de la question est celui qui partira : rien ne se relit, et un cercle fait par un réseau se dit tout de suite.
#[test]
fn une_action_eclairee_sait_son_ordre() {
    let montre = parc(&PROJET, false);
    let viser = |emprunts| {
        let action = montre.viser_le_projet(GesteDocker::Redemarrer, "boutique");
        action.unwrap().eclairer(&montre, reglages(&[], emprunts))
    };
    let sure = viser(&[]);
    assert!(sure.ordre_sur() && sure.commande(None).1);
    assert_eq!(sure.a_lire_avant(), None);
    // « c2 » dépend de « c1 », qui passe par son réseau.
    let cercle = viser(&[(1, 2)]);
    assert!(!cercle.ordre_sur() && !cercle.commande(None).1);
}
