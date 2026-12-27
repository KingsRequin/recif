use essais_par_regles::prelude::*;

use super::super::tests::mots;
use super::*;

const PIEGES: [&str; 16] = [
    "l'été",
    "a;b",
    "a; reboot",
    "$(reboot)",
    "`reboot`",
    "a\"b",
    "a\" & calc & \"",
    "%USERNAME%",
    "a\nreboot\n",
    "a\\",
    "a\\;b",
    "-l",
    "~",
    "*",
    "  deux  espaces  ",
    "a\u{202E}b\u{1b}]0;x\u{7}",
];

fn chemin(octets: impl AsRef<[u8]>) -> CheminDistant {
    CheminDistant::new(octets).unwrap()
}

fn de_base64(texte: &str) -> Vec<u8> {
    const SIGNES: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let texte = texte.trim_end_matches('=');
    let bits: Vec<u8> = texte
        .chars()
        .flat_map(|c| {
            let rang = SIGNES.find(c).expect("un signe de la base 64");
            (0..6).rev().map(move |bit| (rang >> bit & 1) as u8)
        })
        .collect();
    let (octets, _) = bits.as_chunks::<8>();
    octets
        .iter()
        .map(|huit| huit.iter().fold(0, |octet, bit| octet << 1 | bit))
        .collect()
}

/// Le script qu'exécute le shell de là-bas.
#[track_caller]
fn ouvrir_l_enveloppe(ligne: &str) -> Vec<u8> {
    let dedans = ligne.strip_prefix("exec sh -c 'set -f && IFS= && s=$(echo ");
    let fin = concat!(
        " | base64 -d) || (echo La commande base64 manque sur ce serveur.",
        " Sans elle, pas de terminal. && false) && eval $s'"
    );
    let dedans = dedans.and_then(|l| l.strip_suffix(fin));
    de_base64(dedans.expect("une enveloppe"))
}

/// Le script d'un terminal, ou d'un assistant, que son shell de connexion reçoit en un seul mot.
#[track_caller]
fn script(commande: &CommandeDeTerminal) -> Vec<u8> {
    let ligne = commande.ligne().unwrap();
    match ligne.strip_prefix("exec $SHELL -l -c ") {
        None => ouvrir_l_enveloppe(&ligne),
        Some(cite) => {
            let dedans = mots(cite.as_bytes()).expect("un mot sûr");
            assert_eq!(dedans.len(), 1);
            ouvrir_l_enveloppe(str::from_utf8(&dedans[0]).unwrap())
        }
    }
}

type Sorte = fn(CheminDistant) -> CommandeDeTerminal;
const SORTES: [Sorte; 3] = [
    CommandeDeTerminal::Shell,
    CommandeDeTerminal::Claude,
    CommandeDeTerminal::Codex,
];

/// Le script est celui d'un dossier sans piège, où seul change le mot du dossier ; et ce mot en est un, au même octet.
fn le_dossier_arrive_intact(dossier: &CheminDistant) {
    for sorte in SORTES {
        let modele = script(&sorte(chemin("/MODELE")));
        let place = b"'/MODELE'";
        let ou = modele.windows(place.len()).position(|m| m == place);
        let (avant, apres) = modele.split_at(ou.expect("le dossier est cité"));
        let recu = script(&sorte(dossier.clone()));
        let mot = (recu.strip_prefix(avant))
            .and_then(|reste| reste.strip_suffix(&apres[place.len()..]))
            .expect("rien d'autre ne change");
        assert_eq!(mots(mot), Some(vec![dossier.octets().to_vec()]));
    }
}

/// Ce que ni Windows Terminal, ni Windows ne lisent autrement que tel quel.
fn traverse_tel_quel(ligne: &str) -> bool {
    ligne
        .bytes()
        .all(|o| matches!(o, b' '..=b'~') && !b"\"%;".contains(&o))
}

#[test]
fn un_nom_piege_reste_un_dossier() {
    for piege in PIEGES {
        let dossier = chemin(format!("/srv/{piege}"));
        le_dossier_arrive_intact(&dossier);
        for sorte in SORTES {
            let commande = sorte(dossier.clone());
            assert!(traverse_tel_quel(&commande.ligne().unwrap()), "{piege:?}");
            assert!(!format!("{commande:?}").contains(piege), "{piege:?}");
        }
    }
    le_dossier_arrive_intact(&CheminDistant::racine());
}

/// Sur un serveur, un assistant demande ses permissions (R2225), et se cherche avant d'entrer dans le dossier : un
/// programme de ce nom qui y serait posé ne part pas.
#[test]
fn un_assistant_part_sans_option_et_par_son_chemin() {
    for (sorte, programme) in [
        (CommandeDeTerminal::Claude as Sorte, "claude"),
        (CommandeDeTerminal::Codex, "codex"),
    ] {
        let script = String::from_utf8(script(&sorte(chemin("/srv")))).unwrap();
        let cherche = script.find(&format!("p=$(command -v {programme} 2>/dev/null)"));
        assert!(
            cherche.unwrap() < script.find("cd -- ").unwrap(),
            "{script}"
        );
        let sinon = format!("case $p in /*) ;; *) p=$HOME/.local/bin/{programme} ;; esac\n");
        assert!(script.contains(&sinon), "{script}");
        assert!(script.contains("[ -f \"$p\" ] && [ -x \"$p\" ] || p=\n"));
        assert!(script.contains("exec \"$p\"\n"), "{script}");
        assert!(!script.contains("dangerously"), "{script}");
        assert_eq!(script.matches(programme).count(), 2, "{script}");
    }
}

#[test]
fn la_base_64_est_celle_de_tous() {
    for (texte, ecrit) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foobar", "Zm9vYmFy"),
        ("a>>?~", "YT4+P34="),
    ] {
        assert_eq!(en_base64(texte.as_bytes()), ecrit);
        assert_eq!(de_base64(ecrit), texte.as_bytes());
    }
}

/// L'enveloppe dans un vrai shell, celui que dit `RECIF_SH` (« C:/Program Files/Git/usr/bin/bash.exe »). À lancer avant une
/// publication : les autres essais ne lisent que son texte.
#[test]
#[ignore = "lance un vrai shell"]
fn l_enveloppe_dans_un_vrai_shell() {
    let sh = std::env::var("RECIF_SH").expect("RECIF_SH");
    let lancer = |ligne: &str| {
        let mut commande = std::process::Command::new(&sh);
        let commande = commande.args(["-c", ligne]).env("SHELL", &sh);
        commande.env("CHERE_INVOKING", "1").output().unwrap()
    };
    let racine = format!("/tmp/recif-{}", std::process::id());
    let dossier = chemin(format!("{racine}/l'a;b\" %USERNAME% $(date) `id` é\nfin"));
    let demander = [aller_dans(&dossier), b"pwd\n".to_vec()].concat();
    let absent = lancer(&enveloppe(&demander));
    assert_eq!(absent.status.code(), Some(1));
    assert_eq!(absent.stdout, format!("{DOSSIER_FERME}\n").as_bytes());

    let cite = String::from_utf8(citer(dossier.octets())).unwrap();
    assert!(lancer(&format!("mkdir -p {cite}")).status.success());
    let ouvert = lancer(&enveloppe(&demander));
    assert_eq!(ouvert.stdout, [dossier.octets(), b"\n"].concat());

    // Hors du PATH, l'assistant se trouve dans `~/.local/bin`, et nulle part ailleurs.
    let faux = format!("{racine}/.local/bin");
    let ligne = CommandeDeTerminal::Codex(dossier).ligne().unwrap();
    let chez_lui = format!("export HOME={racine} PATH=/usr/bin; {ligne}");
    let sans = lancer(&chez_lui);
    assert!(String::from_utf8_lossy(&sans.stdout).contains("Codex n'est pas"));
    let poser = "printf '#!/bin/sh\\necho parti; pwd\\n'";
    let pose = lancer(&format!(
        "mkdir -p {faux}; {poser} > {faux}/codex; chmod +x {faux}/codex"
    ));
    assert!(pose.status.success());
    let parti = String::from_utf8(lancer(&chez_lui).stdout).unwrap();
    assert!(
        parti.starts_with(&format!("parti\n{racine}/l'a;b")),
        "{parti}"
    );
    assert!(lancer(&format!("rm -r {racine}")).status.success());
}

/// L'identifiant est tout ce que la commande porte du serveur.
#[test]
fn un_conteneur_s_ouvre_par_son_identifiant() {
    let id = IdConteneur::new(&"0a".repeat(32)).unwrap();
    let nu = id.texte().to_owned();
    for (sudo, docker) in [(false, "docker"), (true, "sudo -n docker")] {
        let shell = "command -v bash >/dev/null 2>&1 && exec bash || exec sh";
        let attendus = [
            (
                CommandeDeTerminal::DansConteneur {
                    id: id.clone(),
                    sudo,
                },
                format!("exec {docker} exec -it {nu} sh -c '{shell}'\n"),
            ),
            (
                CommandeDeTerminal::Journaux {
                    id: id.clone(),
                    sudo,
                },
                format!(
                    "trap : INT\n{docker} logs --tail 200 -f {nu}\n\
                     printf '%s\\n' 'Fin des journaux. Entrée pour fermer.'\nread -r _\n"
                ),
            ),
        ];
        for (commande, attendu) in attendus {
            assert_eq!(String::from_utf8(script(&commande)).unwrap(), attendu);
            assert!(traverse_tel_quel(&commande.ligne().unwrap()));
            assert_eq!(commande.assistant(), None);
            assert!(!format!("{commande:?}").contains(&nu));
        }
    }
}

#[test]
fn la_connexion_seule_n_a_pas_de_commande() {
    assert_eq!(CommandeDeTerminal::Connexion.ligne(), None);
}

proptest! {
    #![proptest_config(reglages(1000))]

    /// N'importe quels octets, hors de l'UTF-8 compris.
    #[test]
    fn tout_dossier_arrive_intact(
        nom in prop::collection::vec(
            prop_oneof![
                prop::sample::select(b"'\\\"$`;&|<>*?~#!%(){}[]\n\r\t -=".to_vec()),
                1..=255_u8,
            ],
            1..40,
        ),
    ) {
        if let Some(dossier) = CheminDistant::new([b"/", &nom[..]].concat()) {
            le_dossier_arrive_intact(&dossier);
            for sorte in SORTES {
                prop_assert!(traverse_tel_quel(&sorte(dossier.clone()).ligne().unwrap()));
            }
        }
    }
}
