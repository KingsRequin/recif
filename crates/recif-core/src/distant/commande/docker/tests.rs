use essais_par_regles::prelude::*;

use super::super::tests::mots;
use super::*;

fn id(chiffre: &str) -> IdConteneur {
    IdConteneur::new(&chiffre.repeat(64)).unwrap()
}

fn cibles(chiffres: &[&str]) -> Cibles {
    Cibles::new(chiffres.iter().map(|chiffre| id(chiffre)).collect()).unwrap()
}

fn toutes(cibles: &Cibles) -> [CommandeDocker; 5] {
    let toutes = [
        CommandeDocker::Lister,
        CommandeDocker::Reglages(cibles.clone()),
        CommandeDocker::Demarrer(cibles.clone()),
        CommandeDocker::Arreter(cibles.clone()),
        CommandeDocker::Redemarrer(cibles.clone()),
    ];
    // Une commande de plus ne compile pas sans passer par ici, et donc par la liste au-dessus.
    for commande in &toutes {
        match commande {
            CommandeDocker::Lister
            | CommandeDocker::Reglages(_)
            | CommandeDocker::Demarrer(_)
            | CommandeDocker::Arreter(_)
            | CommandeDocker::Redemarrer(_) => {}
        }
    }
    toutes
}

fn textes(octets: &[u8]) -> Vec<String> {
    let mots = mots(octets).expect("une ligne sûre");
    let texte = |mot| String::from_utf8(mot).unwrap();
    mots.into_iter().map(texte).collect()
}

/// Le script que `sh` reçoit, en un seul mot, quel que soit le shell du compte.
fn script(commande: &CommandeDocker, sudo: bool) -> String {
    let mut mots = textes(&commande.ligne(sudo));
    assert_eq!(mots[..3], ["exec", "sh", "-c"]);
    assert_eq!(mots.len(), 4);
    let script = mots.remove(3);
    // csh ne garde pas un retour à la ligne entre apostrophes.
    assert!(!script.contains('\n'));
    script
}

/// Chaque appel de Docker que fait le script, l'essai de `sudo` retiré.
fn appels(commande: &CommandeDocker, sudo: bool) -> Vec<Vec<String>> {
    let script = script(commande, sudo);
    let essai = if sudo { essai_de_sudo() } else { String::new() };
    let reste = script.strip_prefix(&essai).unwrap();
    let docker = if sudo { "sudo -n 'docker'" } else { "'docker'" };
    if let Some(lecture) = reste.strip_prefix(&format!("exec {docker} ")) {
        return vec![textes(lecture.as_bytes())];
    }
    // Une action : le même geste sur chaque groupe, et rien d'autre autour.
    let action = reste
        .strip_prefix(&format!("r=0; f() {{ {docker} "))
        .unwrap();
    let (geste, action) = action
        .split_once(" \"$@\" >/dev/null || r=$?; }; e=$( { ")
        .unwrap();
    let action = action.strip_suffix("; exit $r; } 2>&1 ); r=$?; echo \"$e\" >&2; exit $r");
    let appel = |groupe: &str| {
        let ids = textes(groupe.strip_prefix("f ").unwrap().as_bytes());
        [textes(geste.as_bytes()), ids].concat()
    };
    action.unwrap().split("; ").map(appel).collect()
}

#[test]
fn aucune_commande_ne_supprime() {
    let niveaux = Cibles::par_niveaux(vec![vec![id("a"), id("b")], vec![id("c")]]);
    for sudo in [false, true] {
        for commande in toutes(&niveaux) {
            for appel in appels(&commande, sudo) {
                let mots: Vec<_> = appel.iter().map(String::as_str).collect();
                let permise = match &mots[..] {
                    ["ps", "-a", "--no-trunc", "--format", FORMAT] => true,
                    [
                        "inspect",
                        "--type",
                        "container",
                        "--format",
                        FORMAT_DU_REGLAGE,
                        ids @ ..,
                    ]
                    | ["start" | "stop" | "restart", ids @ ..] => {
                        !ids.is_empty() && ids.iter().all(|id| IdConteneur::new(id).is_some())
                    }
                    _ => false,
                };
                assert!(permise, "{commande:?} : {mots:?}");
            }
        }
    }
    // L'essai de `sudo` ne demande à Docker que sa version.
    assert_eq!(essai_de_sudo().matches("docker").count(), 1);
    assert!(essai_de_sudo().contains("sudo -n docker --version >/dev/null"));
}

#[test]
fn chaque_commande_au_signe_pres() {
    let (a, b) = ("a".repeat(64), "b".repeat(64));
    let action = |geste: &str| {
        format!(
            "r=0; f() {{ 'docker' '{geste}' \"$@\" >/dev/null || r=$?; }}; e=$( {{ f '{a}' '{b}'; exit $r; }} 2>&1 ); \
             r=$?; echo \"$e\" >&2; exit $r"
        )
    };
    let attendues = [
        format!("exec 'docker' 'ps' '-a' '--no-trunc' '--format' '{FORMAT}'"),
        format!(
            "exec 'docker' 'inspect' '--type' 'container' '--format' '{FORMAT_DU_REGLAGE}' '{a}' '{b}'"
        ),
        action("start"),
        action("stop"),
        action("restart"),
    ];
    for (commande, attendue) in toutes(&cibles(&["a", "b"])).iter().zip(attendues) {
        assert_eq!(script(commande, false), attendue);
        let avec_sudo = attendue.replacen("'docker'", "sudo -n 'docker'", 1);
        assert_eq!(script(commande, true), essai_de_sudo() + &avec_sudo);
        // Aucun identifiant n'ira au journal.
        assert!(!format!("{commande:?}").contains("aaa"));
    }
}

/// Des centaines de conteneurs se demandent en plusieurs fois, et aucun ne manque.
#[test]
fn les_lots_prennent_tout_le_monde() {
    let id = |n: usize| IdConteneur::new(&format!("{n:064x}")).unwrap();
    for (nombre, lots) in [
        (0, vec![]),
        (1, vec![1]),
        (300, vec![300]),
        (301, vec![300, 1]),
    ] {
        let tous: Vec<_> = (0..nombre).map(id).collect();
        let faits = Cibles::par_lots(tous.clone());
        let tailles: Vec<_> = faits.iter().map(|lot| lot.ids().count()).collect();
        assert_eq!(tailles, lots);
        let ids: Vec<_> = faits.iter().flat_map(Cibles::ids).cloned().collect();
        assert_eq!(ids, tous);
    }
}

/// Démarrer et redémarrer vont du premier niveau au dernier, d'un seul appel qui les prend l'un après l'autre ; arrêter, qui
/// les prend ensemble, attend chaque niveau avant de passer à celui dont il dépend.
#[test]
fn les_niveaux_se_suivent() {
    let niveaux = Cibles::par_niveaux(vec![vec![id("b")], vec![id("a"), id("c")]]);
    let mots = |geste: &str, chiffres: &[&str]| {
        let ids = chiffres.iter().map(|chiffre| chiffre.repeat(64));
        [vec![geste.to_owned()], ids.collect()].concat()
    };
    for (commande, geste) in [
        (CommandeDocker::Demarrer(niveaux.clone()), "start"),
        (CommandeDocker::Redemarrer(niveaux.clone()), "restart"),
    ] {
        assert_eq!(appels(&commande, false), [mots(geste, &["b", "a", "c"])]);
    }
    let arreter = appels(&CommandeDocker::Arreter(niveaux), true);
    assert_eq!(arreter, [mots("stop", &["a", "c"]), mots("stop", &["b"])]);
}

/// `compose` lit `COMPOSE_FILE` et le `.env` du dossier courant : un projet se conduit donc par ses conteneurs.
#[test]
fn aucune_commande_ne_depend_d_un_fichier_du_serveur() {
    for sudo in [false, true] {
        for commande in toutes(&cibles(&["a"])) {
            let script = script(&commande, sudo).replace("com.docker.compose.", "");
            assert!(!script.contains("compose"), "{script}");
        }
    }
}

#[test]
fn le_format_ne_demande_ni_taille_ni_environnement() {
    let champs = FORMAT.split("{{").skip(1);
    let champs: Vec<_> = champs.map(|c| c.split("}}").next().unwrap()).collect();
    // Tout champ passe par `json` : aucun ne peut finir la ligne.
    assert_eq!(
        champs,
        [
            "json .ID",
            "json .Names",
            "json .Image",
            "json .State",
            "json .Status",
            r#"json (.Label "com.docker.compose.project")"#,
            r#"json (.Label "com.docker.compose.project.working_dir")"#,
            r#"json (.Label "com.docker.compose.service")"#,
            r#"json (.Label "com.docker.compose.oneoff")"#,
            r#"json (.Label "com.docker.compose.depends_on")"#,
        ]
    );
    // `inspect` porte tout le reste, secrets compris : deux champs, et pas un de plus.
    let champs = FORMAT_DU_REGLAGE.split("{{").skip(1);
    let champs: Vec<_> = champs.map(|c| c.split_once("}}").unwrap().0).collect();
    assert_eq!(
        champs,
        [
            "json .Id",
            "json .HostConfig.NetworkMode",
            "json .HostConfig.AutoRemove"
        ]
    );
}

#[test]
fn seul_un_identifiant_entier_en_est_un() {
    let bon = "0123456789abcdef".repeat(4);
    assert!(IdConteneur::new(&bon).is_some());
    for mauvais in [
        String::new(),
        "a".repeat(63),
        "a".repeat(65),
        "g".repeat(64),
        "A".repeat(64),
        format!("{}\n", "a".repeat(63)),
        format!("-{}", "a".repeat(63)),
        "web".into(),
        "é".repeat(32),
    ] {
        assert!(IdConteneur::new(&mauvais).is_none(), "{mauvais:?}");
    }
}

/// La plus longue ligne tient dans ce que Windows accepte, options de `ssh.exe` comprises.
#[test]
fn les_cibles_sont_bornees() {
    let ids = |nombre| vec![id("a"); nombre];
    assert_eq!(Cibles::new(Vec::new()), None);
    assert_eq!(Cibles::new(ids(Cibles::MAX + 1)), None);
    let cibles = Cibles::new(ids(Cibles::MAX)).unwrap();
    for commande in toutes(&cibles) {
        assert!(commande.ligne(true).len() < 30_000);
    }
    // Chacun à son niveau : le plus long de tous.
    let niveaux = Cibles::par_niveaux(vec![vec![id("a")]; Cibles::MAX]);
    assert!(CommandeDocker::Arreter(niveaux).ligne(true).len() < 30_000);
}

/// Un faux `sudo` et un faux `docker` devant un vrai shell, celui que dit `RECIF_SH` (« C:/Program Files/Git/usr/bin/bash.exe ») :
/// le code et nos marques disent qui a refusé, quoi que `sudo` raconte. À lancer avant une publication.
#[test]
#[ignore = "lance un vrai shell"]
fn sudo_se_juge_dans_un_vrai_shell() {
    use crate::distant::docker::PanneDocker;

    let sh = std::env::var("RECIF_SH").expect("RECIF_SH");
    let racine = format!("/tmp/recif-sudo-{}", std::process::id());
    let lancer = |ligne: &str| {
        let ligne = format!("export PATH={racine}:/usr/bin:/bin; {ligne}");
        let mut commande = std::process::Command::new(&sh);
        commande.args(["-c", &ligne]).output().unwrap()
    };
    let poser = |nom: &str, corps: &str| {
        let corps = String::from_utf8(citer(format!("#!/bin/sh\n{corps}\n").as_bytes())).unwrap();
        let fichier = format!("{racine}/{nom}");
        let pose = format!("mkdir -p {racine}; echo {corps} > {fichier}; chmod +x {fichier}");
        assert!(lancer(&pose).status.success());
    };
    let demander = |sudo| {
        let ligne = CommandeDocker::Arreter(cibles(&["a"])).ligne(sudo);
        let fini = lancer(&String::from_utf8(ligne).unwrap());
        assert!(fini.stdout.is_empty());
        match fini.status.code() {
            Some(0) => None,
            code => Some(PanneDocker::d_une_commande(
                code.unwrap().cast_unsigned(),
                &String::from_utf8_lossy(&fini.stderr),
            )),
        }
    };
    let bavard = "echo \"sudo: impossible de résoudre l'hôte exemple\" >&2";
    let passe = format!("{bavard}\nshift\nexec \"$@\"");

    assert_eq!(demander(false), Some(PanneDocker::Absent));
    assert_eq!(demander(true), Some(PanneDocker::Refuse));
    poser("sudo", &passe);
    // Il passe, mais ne trouve pas `docker`.
    assert_eq!(demander(true), Some(PanneDocker::Refuse));
    poser("docker", "echo \"$2\"\nexit 0");
    assert_eq!((demander(false), demander(true)), (None, None));
    // Docker échoue, `sudo` ne fait qu'avertir : ce n'est pas lui.
    poser(
        "docker",
        "[ \"$1\" = --version ] || { echo inattendu >&2; exit 1; }",
    );
    assert_eq!(demander(true), Some(PanneDocker::Autre));
    // Un niveau échoue : l'autre part quand même, et la cause du premier reste dite.
    poser(
        "docker",
        &format!(
            "case $2 in b*) echo 'bind: address already in use' >&2; exit 1 ;; esac; echo \"$1 $2\" >> {racine}/faits"
        ),
    );
    let niveaux = Cibles::par_niveaux(vec![vec![id("a")], vec![id("b")]]);
    let ligne = CommandeDocker::Arreter(niveaux).ligne(true);
    let fini = lancer(&String::from_utf8(ligne).unwrap());
    let plaintes = String::from_utf8_lossy(&fini.stderr).into_owned();
    assert_eq!(fini.status.code(), Some(1));
    assert_eq!(
        PanneDocker::d_une_commande(1, &plaintes),
        PanneDocker::PortPris
    );
    let faits = lancer(&format!("cat {racine}/faits; rm {racine}/faits")).stdout;
    let faits = String::from_utf8(faits).unwrap();
    assert!(
        faits.ends_with(&format!("stop {}\n", "a".repeat(64))),
        "{faits}"
    );
    for refus in [
        "Désolé, l'utilisateur essai ne peut pas utiliser sudo",
        "sudo: 密码",
    ] {
        poser("sudo", &format!("echo \"{refus}\" >&2\nexit 1"));
        assert_eq!(demander(true), Some(PanneDocker::SudoRefuse));
    }
    assert!(
        lancer(&format!(
            "rm {racine}/sudo {racine}/docker && rmdir {racine}"
        ))
        .status
        .success()
    );
}

proptest! {
    #![proptest_config(reglages(500))]

    /// Ce que le petit shell relit est ce qui a été voulu, au mot près.
    #[test]
    fn chaque_ligne_relue_rend_les_memes_mots(
        chiffres in vec("[0-9a-f]{64}", 1..5),
        sudo in any::<bool>(),
    ) {
        let ids = chiffres.iter().map(|c| IdConteneur::new(c).unwrap()).collect();
        for commande in toutes(&Cibles::new(ids).unwrap()) {
            let appels = appels(&commande, sudo);
            let voulus = match &commande {
                CommandeDocker::Lister => &[FORMAT.to_owned()][..],
                _ => &chiffres,
            };
            prop_assert!(appels.len() == 1 && appels[0].ends_with(voulus));
        }
    }

    /// Un texte quelconque qui passe pour un identifiant n'a aucun signe du shell.
    #[test]
    fn rien_de_hostile_ne_passe(texte in "[a-f0-9]{60,64}['\"$;\\- \n]{0,4}") {
        if let Some(id) = IdConteneur::new(&texte) {
            prop_assert!(id.texte().bytes().all(|o| o.is_ascii_hexdigit()));
        }
    }
}
