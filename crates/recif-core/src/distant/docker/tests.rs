use essais_par_regles::prelude::*;
use serde_json::json;

use super::etat::Details;
use super::*;
use crate::distant::Panne;

fn id(numero: usize) -> String {
    format!("{numero:064x}")
}

/// La ligne d'un conteneur, comme Docker l'écrit ; sans rien dire de `compose run`.
fn ligne(champs: [&str; 8]) -> String {
    let mut champs = champs.to_vec();
    champs.extend(["", ""]);
    format!("recif:{}\n", json!(champs))
}

fn parc(reponse: &str) -> Result<Parc, PanneDocker> {
    Ok(Parc::ranger(lire(reponse.as_bytes())?, false))
}

/// Trois conteneurs, dont deux d'un projet.
fn reponse() -> String {
    [
        ligne([
            &id(1),
            "relais",
            "exemple/relais:2",
            "running",
            "Up 2 days",
            "",
            "",
            "",
        ]),
        ligne([
            &id(2),
            "web,taches/web",
            "nginx:1.29",
            "running",
            "Up 12 hours (healthy)",
            "boutique",
            "/srv/boutique",
            "web",
        ]),
        ligne([
            &id(3),
            "taches",
            "boutique-taches",
            "exited",
            "Exited (0) 3 weeks ago",
            "boutique",
            "/srv/boutique",
            "taches",
        ]),
    ]
    .concat()
}

#[test]
fn les_conteneurs_se_rangent_par_projet() {
    let parc = parc(&reponse()).unwrap();
    assert_eq!((parc.projets.len(), parc.seuls.len()), (1, 1));
    let projet = &parc.projets[0];
    assert_eq!(projet.nom, "boutique");
    let dossier = CheminDistant::new("/srv/boutique").unwrap();
    assert_eq!(projet.dossier, DossierDuProjet::Connu(dossier));
    let noms: Vec<_> = parc.conteneurs().map(|c| c.nom.as_str()).collect();
    assert_eq!(noms, ["taches", "web", "relais"]);
    let taches = &projet.conteneurs[0];
    assert_eq!(taches.id.texte(), id(3));
    assert_eq!(taches.service.as_deref(), Some("taches"));
    assert_eq!(taches.image, "boutique-taches");
    assert_eq!(
        (taches.etat, taches.code),
        (EtatDuConteneur::Arrete, Some(0))
    );
    assert_eq!(projet.conteneurs[1].sante, Some(Sante::Bonne));
    assert_eq!(parc.seuls[0].service, None);
    // Docker répond, et n'a rien.
    assert_eq!(super::tests::parc(""), Ok(Parc::default()));
}

#[test]
fn les_projets_se_suivent_sans_la_casse() {
    let vus = ["zoo", "Bois", "abri", "bois"].iter().enumerate();
    let lignes: String = vus
        .map(|(n, projet)| ligne([&id(n), "c", "i", "running", "", projet, "/srv/x", ""]))
        .collect();
    let parc = parc(&lignes).unwrap();
    let noms: Vec<_> = parc.projets.iter().map(|p| p.nom.as_str()).collect();
    // Deux projets du même dossier restent deux projets.
    assert_eq!(noms, ["abri", "Bois", "bois", "zoo"]);
}

#[test]
fn un_nom_ne_fabrique_pas_de_seconde_ligne() {
    let faux = ligne([&id(9), "faux", "i", "running", "", "", "", ""]);
    let long = "x".repeat(1 << 20);
    for piege in [
        format!("a\n{faux}"),
        format!("a\r\n{faux}"),
        faux.clone(),
        "a,b=c".into(),
        "a\"],[\"b".into(),
        "a\u{2028}b".into(),
        long,
    ] {
        let piegee = ligne([
            &id(1),
            "web",
            &piege,
            "running",
            "",
            &piege,
            "/srv/a",
            &piege,
        ]);
        let parc = parc(&piegee).unwrap();
        assert_eq!(parc.conteneurs().count(), 1);
        assert_eq!(parc.projets[0].nom, piege);
        assert_eq!(parc.projets[0].conteneurs[0].image, piege);
    }
}

#[test]
fn un_bashrc_bavard_se_saute() {
    let propre = parc(&reponse()).unwrap();
    for accueil in [
        "Bienvenue !\n",
        "\n\nrecif: bonjour\n",
        "sans fin de ligne",
        "\u{1b}[0m",
    ] {
        let lu = parc(&format!("{accueil}{}au revoir", reponse()));
        assert_eq!(lu.as_ref(), Ok(&propre), "{accueil:?}");
    }
}

#[test]
fn un_id_qui_n_en_est_pas_un_rejette_la_lecture() {
    for mauvais in ["", "web", "-f", &id(1)[1..], &"A".repeat(64)] {
        let ligne = ligne([mauvais, "web", "i", "running", "", "", "", ""]);
        assert_eq!(parc(&(reponse() + &ligne)), Err(PanneDocker::Illisible));
    }
}

#[test]
fn une_ligne_mal_faite_rejette_tout() {
    let bonne = ligne([&id(7), "a", "i", "running", "", "", "", ""]);
    let brute = |champs: serde_json::Value| format!("recif:{champs}\n");
    let court = brute(json!([id(7), "a", "i", "running", "", "", "", "", ""]));
    let long = brute(json!([
        id(7),
        "a",
        "i",
        "running",
        "",
        "",
        "",
        "",
        "",
        "",
        ""
    ]));
    let nombre = brute(json!([id(7), 1, "i", "running", "", "", "", "", "", ""]));
    for mauvaise in [
        "recif:[]\n",
        "recif:[\n",
        &court,
        &long,
        &nombre,
        &bonne.replace('\n', " x\n"),
        // La fin manque.
        bonne.trim_end(),
        // Deux fois le même.
        &format!("{bonne}{bonne}"),
    ] {
        assert_eq!(
            parc(&(reponse() + mauvaise)),
            Err(PanneDocker::Illisible),
            "{mauvaise}"
        );
    }
    let mut octets = bonne.into_bytes();
    octets[78] = 0xFF;
    assert!(lire(&octets).is_err());
}

#[test]
fn trop_de_conteneurs_ne_se_lisent_pas() {
    let des = |nombre| -> String {
        let lignes = (0..nombre).map(|n| ligne([&id(n), "c", "i", "running", "", "", "", ""]));
        lignes.collect()
    };
    let parc = |nombre| parc(&des(nombre)).map(|parc| parc.seuls.len());
    assert_eq!(parc(CONTENEURS_MAX), Ok(CONTENEURS_MAX));
    assert_eq!(parc(CONTENEURS_MAX + 1), Err(PanneDocker::Illisible));
}

#[test]
fn une_reponse_coupee_a_chaque_octet_ne_panique_jamais() {
    let reponse = reponse().replace("nginx", "l'été");
    let entiers: Vec<_> = lire(reponse.as_bytes()).unwrap();
    for coupe in 0..reponse.len() {
        if let Ok(vus) = lire(&reponse.as_bytes()[..coupe]) {
            // Jamais un conteneur à moitié lu.
            assert!(vus.len() < entiers.len());
            let memes = vus
                .iter()
                .zip(&entiers)
                .all(|(a, b)| a.conteneur == b.conteneur);
            assert!(memes, "{coupe}");
        }
    }
}

#[test]
fn un_dossier_douteux_ne_s_ouvre_pas() {
    let dossier = |dossiers: &[&str]| {
        let vus = dossiers.iter().enumerate();
        let lignes: String = vus
            .map(|(n, dossier)| ligne([&id(n), "c", "i", "running", "", "p", dossier, ""]))
            .collect();
        parc(&lignes).unwrap().projets.remove(0).dossier
    };
    let connu = |d: &str| DossierDuProjet::Connu(CheminDistant::new(d).unwrap());
    assert_eq!(dossier(&["/srv/a"]), connu("/srv/a"));
    assert_eq!(dossier(&["/srv/a", "/srv/a/"]), connu("/srv/a"));
    assert_eq!(dossier(&["/srv/a", "/srv/b"]), DossierDuProjet::Plusieurs);
    for mauvais in [
        "",
        "srv/a",
        "./a",
        "/srv/../etc",
        "/srv/a\0",
        "/srv/a\nb",
        "C:\\projet",
        "~",
    ] {
        assert_eq!(dossier(&[mauvais]), DossierDuProjet::Inconnu, "{mauvais:?}");
        assert_eq!(
            dossier(&["/srv/a", "/srv/b", mauvais]),
            DossierDuProjet::Inconnu
        );
    }
}

#[test]
fn sans_nom_a_lui_un_conteneur_prend_son_identifiant() {
    let nom = |noms: &str| {
        let ligne = ligne([&id(5), noms, "i", "running", "", "", "", ""]);
        parc(&ligne).unwrap().seuls.remove(0).nom
    };
    assert_eq!(nom("web"), "web");
    assert_eq!(nom("autre/alias,web"), "web");
    assert_eq!(nom(""), "000000000000");
}

#[test]
fn chaque_statut_se_lit() {
    use EtatDuConteneur::*;
    let depuis = |nombre, unite| Some(Depuis { nombre, unite });
    for (mot, statut, etat, depuis, code, sante) in [
        (
            "running",
            "Up 12 hours (healthy)",
            EnMarche,
            depuis(12, Unite::Heures),
            None,
            Some(Sante::Bonne),
        ),
        (
            "running",
            "Up About an hour (health: starting)",
            EnMarche,
            depuis(1, Unite::Heures),
            None,
            Some(Sante::Demarre),
        ),
        (
            "running",
            "Up 2 weeks (unhealthy)",
            EnMarche,
            depuis(2, Unite::Semaines),
            None,
            Some(Sante::Mauvaise),
        ),
        (
            "running",
            "Up Less than a second",
            EnMarche,
            depuis(0, Unite::Secondes),
            None,
            None,
        ),
        (
            "running",
            "Up 1 second",
            EnMarche,
            depuis(1, Unite::Secondes),
            None,
            None,
        ),
        (
            "running",
            "Up About a minute",
            EnMarche,
            depuis(1, Unite::Minutes),
            None,
            None,
        ),
        (
            "running",
            "Up 59 minutes",
            EnMarche,
            depuis(59, Unite::Minutes),
            None,
            None,
        ),
        (
            "paused",
            "Up 3 days (Paused)",
            EnPause,
            depuis(3, Unite::Jours),
            None,
            None,
        ),
        (
            "restarting",
            "Restarting (1) 5 seconds ago",
            EnBoucle,
            depuis(5, Unite::Secondes),
            Some(1),
            None,
        ),
        (
            "exited",
            "Exited (137) 3 weeks ago",
            Arrete,
            depuis(3, Unite::Semaines),
            Some(137),
            None,
        ),
        (
            "exited",
            "Exited (-1) 23 months ago",
            Arrete,
            depuis(23, Unite::Mois),
            Some(-1),
            None,
        ),
        (
            "exited",
            "Exited (0) 2 years ago",
            Arrete,
            depuis(2, Unite::Ans),
            Some(0),
            None,
        ),
        ("exited", "", Arrete, None, None, None),
        ("created", "Created", JamaisDemarre, None, None, None),
        ("dead", "Dead", Mort, None, None, None),
        (
            "removing",
            "Removal In Progress",
            EnSuppression,
            None,
            None,
            None,
        ),
        // Une forme inconnue, ou d'un autre état : l'état seul.
        ("running", "Up", EnMarche, None, None, None),
        ("running", "Up 3 lunes", EnMarche, None, None, None),
        ("running", "Up -3 days", EnMarche, None, None, None),
        ("running", "Up +3 days", EnMarche, None, None, None),
        ("running", "Up 99999999999 days", EnMarche, None, None, None),
        ("running", "Up 3 days (Paused)", EnMarche, None, None, None),
        ("running", "Up 3 days (heureux)", EnMarche, None, None, None),
        (
            "running",
            "Exited (1) 3 days ago",
            EnMarche,
            None,
            None,
            None,
        ),
        ("exited", "Exited (x) 3 days ago", Arrete, None, None, None),
        ("exited", "Exited (1) 3 days", Arrete, None, None, None),
        ("hibernating", "Up 3 days", Inconnu, None, None, None),
        ("", "Up 3 days", Inconnu, None, None, None),
    ] {
        assert_eq!(EtatDuConteneur::lire(mot), etat);
        let attendus = Details {
            depuis,
            code,
            sante,
        };
        assert_eq!(Details::lire(etat, statut), attendus, "{mot} {statut:?}");
    }
}

#[test]
fn chaque_refus_de_docker_a_sa_cause() {
    let absent = "bash: line 1: docker: command not found";
    for (code, phrase, attendue) in [
        (127, absent, PanneDocker::Absent),
        // Avant Docker 29, et depuis.
        (
            1,
            "Got permission denied while trying to connect to the Docker daemon socket at unix:///var/run/docker.sock: Get \"http://%2Fvar\": dial unix",
            PanneDocker::Refuse,
        ),
        (
            1,
            "permission denied while trying to connect to the docker API at unix:///var/run/docker.sock",
            PanneDocker::Refuse,
        ),
        (
            1,
            "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
            PanneDocker::Eteint,
        ),
        (
            1,
            "failed to connect to the docker API at unix:///var/run/docker.sock; check if the path is correct and if the daemon is running: dial unix",
            PanneDocker::Eteint,
        ),
        (
            1,
            "Error response from daemon: No such container: 0123",
            PanneDocker::Disparu,
        ),
        (
            1,
            "Error response from daemon: driver failed programming external connectivity on endpoint web (0123): Bind for 0.0.0.0:80 failed: port is already allocated",
            PanneDocker::PortPris,
        ),
        (
            1,
            "Error response from daemon: failed to set up container networking: listen tcp4 0.0.0.0:80: bind: address already in use",
            PanneDocker::PortPris,
        ),
        (
            1,
            "Error response from daemon: failed to set up container networking: driver failed programming external connectivity on endpoint web (0123): failed to bind host port 0.0.0.0:80/tcp: address already in use",
            PanneDocker::PortPris,
        ),
        (
            1,
            "failed to execute template: template: :1:2: executing \"\" at <.Label>",
            PanneDocker::Illisible,
        ),
    ] {
        // `ssh.exe` écrit encore après, `sudo` a pu avertir, et `docker` dit parfois une ligne de plus.
        let plaintes = format!(
            "sudo: impossible de résoudre l'hôte exemple\r\n{phrase}\r\nfailed to start containers: 0123\r\nTransferred: sent 3044\r\n"
        );
        let panne = PanneDocker::d_une_commande(code, &plaintes);
        assert_eq!(panne, attendue, "{phrase}");
    }
}

/// Ce que `sudo` écrit, dans quelque langue que ce soit, ne décide de rien : seules nos marques le font.
#[test]
fn seules_nos_marques_disent_ce_que_sudo_a_repondu() {
    let panne = |plaintes: &str| PanneDocker::d_une_commande(1, plaintes);
    for avertissement in [
        "sudo: unable to resolve host exemple: Name or service not known",
        "sudo: impossible de résoudre l'hôte exemple: Nom ou service inconnu",
        "sudo: a password is required",
        "sudo: il est nécessaire de saisir un mot de passe",
        "Sorry, user essai may not run sudo on exemple.",
    ] {
        assert_eq!(panne(avertissement), PanneDocker::Autre, "{avertissement}");
        let refus = format!("{avertissement}\r\nrecif:sudo-refuse\r\nTransferred: sent 1\r\n");
        assert_eq!(panne(&refus), PanneDocker::SudoRefuse);
        let absent = format!("{avertissement}\nrecif:sans-sudo\n");
        assert_eq!(panne(&absent), PanneDocker::Refuse);
    }
    // Une marque est une ligne entière.
    assert_eq!(panne("Error: recif:sudo-refuse"), PanneDocker::Autre);
}

#[test]
fn une_phrase_inconnue_n_accuse_personne() {
    for plaintes in [
        "",
        "Error response from daemon: quelque chose de neuf",
        "permission denied",
        "Error response from daemon: error while creating mount source path '/srv/a': permission denied",
        "sudo: a password is required",
        "docker: 'compose' is not a docker command.",
        "port",
        "failed to bind host port 0.0.0.0:80/tcp: permission denied",
    ] {
        for code in [1, 2, 126, 137] {
            let panne = PanneDocker::d_une_commande(code, plaintes);
            assert_eq!(panne, PanneDocker::Autre, "{code} {plaintes}");
        }
    }
}

#[test]
fn chaque_panne_a_sa_phrase() {
    use PanneDocker::*;
    let siennes = [
        Absent, Eteint, Refuse, SudoRefuse, Illisible, Disparu, PortPris, TropLong, Incertaine,
        AChange, Autre,
    ];
    let mut phrases: Vec<_> = siennes.iter().map(|p| p.phrase()).collect();
    phrases.push(Lieu(Panne::Coupee).phrase());
    assert_eq!(Lieu(Panne::Coupee).phrase(), Panne::Coupee.phrase());
    assert!(phrases.iter().all(|p| p.ends_with('.')));
    let nombre = phrases.len();
    phrases.sort_unstable();
    phrases.dedup();
    assert_eq!(phrases.len(), nombre);
}

#[test]
fn rien_de_ce_qui_nomme_ne_se_debogue() {
    let parc = parc(&reponse()).unwrap();
    let mut textes = vec![format!("{parc:?}")];
    textes.extend(
        parc.projets
            .iter()
            .map(|p| format!("{p:?} {:?}", p.dossier)),
    );
    textes.extend(parc.conteneurs().map(|c| format!("{c:?}")));
    let texte = textes.join("\n");
    for secret in [
        "boutique", "web", "taches", "relais", "nginx", "srv", "0000",
    ] {
        assert!(!texte.contains(secret), "{secret} : {texte}");
    }
    assert!(texte.contains("3 conteneurs") && texte.contains("EnMarche"));
}

proptest! {
    #![proptest_config(reglages(1000))]

    /// N'importe quels textes, et chacun revient au signe près.
    #[test]
    fn tout_texte_revient_tel_quel(
        image in ".*", projet in ".+", service in ".+", dossier in "/.*", statut in ".*",
    ) {
        let ligne = ligne([&id(1), "web", &image, "running", &statut, &projet, &dossier, &service]);
        let parc = parc(&ligne).unwrap();
        let conteneur = &parc.projets[0].conteneurs[0];
        prop_assert_eq!(&parc.projets[0].nom, &projet);
        prop_assert_eq!(&conteneur.image, &image);
        prop_assert_eq!(conteneur.service.as_ref(), Some(&service));
    }

    /// Des octets quelconques, marqués ou non : une réponse, ou un refus.
    #[test]
    fn des_octets_quelconques_ne_paniquent_pas(
        octets in vec(prop_oneof![any::<u8>(), prop::sample::select(b"recif:[]\",\\\n".to_vec())], 0..200),
        marque in any::<bool>(),
    ) {
        let debut: &[u8] = if marque { b"recif:[" } else { b"" };
        let _ = lire(&[debut, &octets].concat());
        let _ = PanneDocker::d_une_commande(1, &String::from_utf8_lossy(&octets));
    }
}

/// L'état se lit en toutes lettres, et en français.
#[test]
fn l_etat_d_un_conteneur_se_dit_en_francais() {
    for (etat, statut, attendu) in [
        (
            "running",
            "Up 12 hours (healthy)",
            "En marche · en bonne santé · depuis 12 h",
        ),
        (
            "running",
            "Up 2 days (unhealthy)",
            "En marche · en mauvaise santé · depuis 2 jours",
        ),
        (
            "running",
            "Up 5 seconds (health: starting)",
            "En marche · démarre · depuis 5 s",
        ),
        (
            "running",
            "Up Less than a second",
            "En marche depuis moins d'une seconde",
        ),
        ("running", "Up About a minute", "En marche depuis 1 min"),
        ("running", "Up About an hour", "En marche depuis 1 h"),
        ("running", "Up 1 weeks", "En marche depuis 1 semaine"),
        ("running", "autre chose", "En marche"),
        ("paused", "Up 3 hours (Paused)", "En pause"),
        (
            "restarting",
            "Restarting (1) 3 seconds ago",
            "Redémarre en boucle · code 1",
        ),
        (
            "exited",
            "Exited (0) 3 weeks ago",
            "Arrêté depuis 3 semaines · code 0",
        ),
        (
            "exited",
            "Exited (137) 6 months ago",
            "Arrêté depuis 6 mois · code 137",
        ),
        (
            "exited",
            "Exited (0) 2 years ago",
            "Arrêté depuis 2 ans · code 0",
        ),
        ("created", "Created", "Jamais démarré"),
        ("removing", "Removal In Progress", "En cours de suppression"),
        ("dead", "Dead", "Mal supprimé"),
        ("nouveau", "Neuf", "État inconnu"),
    ] {
        let lu = ligne([&id(1), "web", "nginx", etat, statut, "", "", ""]);
        let dit = parc(&lu).unwrap().seuls[0].etat_lisible();
        assert_eq!(dit, attendu, "{statut}");
    }
}

#[test]
fn le_parc_se_compte() {
    assert_eq!(
        parc(&reponse()).unwrap().compte(),
        "3 conteneurs, 2 en marche"
    );
    let arrete = ligne([
        &id(1),
        "a",
        "b",
        "exited",
        "Exited (0) 2 days ago",
        "",
        "",
        "",
    ]);
    assert_eq!(
        parc(&arrete).unwrap().compte(),
        "1 conteneur, aucun en marche"
    );
}
