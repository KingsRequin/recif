//! Aucun vrai `ssh.exe` ici : le processus est ce binaire de tests, qui joue l'un de ses essais ignorés.

use super::*;

/// L'argument (un filtre de plus pour `libtest`) qui dit que c'est bien un essai qui lance.
pub(super) const MARQUE: &str = "processus-d-essai";

/// Ce que dit `ssh.exe` une fois l'utilisateur reconnu.
pub(super) const CONNECTE: &str = "Authenticated to exemple ([192.0.2.7]:22) using \"publickey\".";

pub(super) const REFUS_DE_CLE: &str = "essai@exemple: Permission denied (publickey,password).";

fn tout_lire(erreurs: &[u8]) -> Plaintes {
    let lues = Mutex::default();
    suivre(erreurs, &lues, sync_channel(1).0);
    lues.into_inner().unwrap()
}

/// La panne de ces lignes, reçues comme de `ssh.exe`, qui sort avec `code`.
fn panne_et_code(lignes: &[&str], code: Option<u32>) -> Panne {
    let texte = lignes.join("\r\n") + "\r\n";
    cause(&tout_lire(texte.as_bytes()), code)
}

fn panne(lignes: &[&str]) -> Panne {
    panne_et_code(lignes, Some(255))
}

#[test]
fn inconnu_change_refuse_injoignable_ont_chacun_leur_phrase() {
    let change = [
        "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@",
        "@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @",
        "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@",
        "IT IS POSSIBLE THAT SOMEONE IS DOING SOMETHING NASTY!",
        "Host key for exemple has changed and you have requested strict checking.",
        "Host key verification failed.",
    ];
    let inconnu = [
        "No ED25519 host key is known for exemple and you have requested strict checking.",
        "Host key verification failed.",
    ];
    let sans_reponse = ["ssh: connect to host exemple port 22: Connection timed out"];
    let sans_chemin = ["ssh: connect to host exemple port 22: No route to host"];
    // La fin vient de Windows, dans sa langue et son encodage.
    let sans_nom = ["ssh: Could not resolve hostname exemple: H\u{FFFD}te inconnu. "];
    let trop = [
        "Received disconnect from 192.0.2.7 port 22:2: Too many authentication failures",
        "Disconnected from 192.0.2.7 port 22",
    ];
    let phrase = [
        "Load key \"C:\\\\Users\\\\essai\\\\.ssh\\\\cle\": incorrect passphrase supplied",
        REFUS_DE_CLE,
    ];
    let sans_sftp = [CONNECTE, "subsystem request failed on channel 0"];
    for (lignes, attendue) in [
        (&change[..], Panne::CleChangee),
        (&inconnu, Panne::HoteInconnu),
        (&[REFUS_DE_CLE], Panne::Refuse),
        (&phrase, Panne::Refuse),
        (&trop, Panne::Refuse),
        (&sans_reponse, Panne::Injoignable),
        (&sans_chemin, Panne::Injoignable),
        (&sans_nom, Panne::Injoignable),
        (&sans_sftp, Panne::SansSftp),
    ] {
        assert_eq!(panne(lignes), attendue, "{lignes:?}");
        assert!(attendue.empeche_la_connexion());
    }
    // Joint, mais sans le programme demandé.
    let introuvable = [
        CONNECTE,
        "bash: line 1: /usr/lib/sftp-server: No such file or directory",
    ];
    assert_eq!(panne_et_code(&introuvable, Some(127)), Panne::SansSftp);
}

#[test]
fn une_phrase_inconnue_n_accuse_personne() {
    // Ce qu'un serveur affiche avant la connexion passe par la même sortie : il ne doit rien faire croire.
    let affiche = [
        "WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!",
        "Permission denied (publickey).",
        "ssh: connect to host exemple port 22: Connection timed out",
        "Connection closed by 192.0.2.7 port 22",
    ];
    for lignes in [
        &[][..],
        &[""],
        &affiche,
        &["Host key verification failed."],
        // Il répond, puisqu'il refuse : ni éteint, ni hors du réseau.
        &["ssh: connect to host exemple port 22: Connection refused"],
        &["banner exchange: Connection to UNKNOWN port -1: Connection refused"],
        &["kex_exchange_identification: Connection closed by remote host"],
        &["Connection reset by 192.0.2.7 port 22"],
        &["C:\\\\Users\\\\essai/.ssh/config: terminating, 1 bad configuration options"],
        &["Permission denied, please try again."],
    ] {
        assert_eq!(panne(lignes), Panne::ConnexionEchouee, "{lignes:?}");
    }
    for code in [None, Some(0), Some(1), Some(0xC000_0005)] {
        assert_eq!(
            panne_et_code(&[], code),
            Panne::ConnexionEchouee,
            "{code:?}"
        );
    }
}

#[test]
fn les_options_passent_avant_l_alias() {
    let alias = Alias::new("exemple").unwrap();
    let arguments = arguments(&alias);
    let texte: Vec<_> = arguments.iter().map(|a| a.to_str().unwrap()).collect();
    let (options, suite) = texte.split_at(2 * OPTIONS.len());
    assert!(options.iter().step_by(2).all(|o| *o == "-o"));
    assert!(options.contains(&"StrictHostKeyChecking=yes") && options.contains(&"BatchMode=yes"));
    // Après `--`, rien ne se lit plus comme une option.
    assert_eq!(suite, ["-s", "--", "exemple", "sftp"]);
}

#[test]
fn sans_ssh_exe_c_est_dit() {
    let dossier = tempfile::tempdir().unwrap();
    let absent = dossier.path().join(r"OpenSSH\ssh.exe");
    assert_eq!(
        Ssh::lancer(&absent, &[], Entree::SansAttendre).err(),
        Some(Panne::SshAbsent)
    );
}

fn arguments_de(essai: &str) -> [OsString; 5] {
    let essai = format!("ssh::tests::{essai}");
    ["--exact", &essai, "--ignored", "--nocapture", MARQUE].map(OsString::from)
}

fn jouer(essai: &str) -> (Ssh, File, File) {
    let programme = std::env::current_exe().unwrap();
    Ssh::lancer(&programme, &arguments_de(essai), Entree::SansAttendre).unwrap()
}

/// Lit la variable de travers, comme le `ssh.exe` de Windows quand elle est mal formée : il plante.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_fragile() {
    if std::env::args().any(|a| a == MARQUE) {
        if std::env::var_os(ENTREE_SANS_ATTENTE.0).is_some() {
            std::process::exit(0xC000_0005_u32 as i32);
        }
        println!("bonjour");
        std::process::exit(0);
    }
}

/// Plante de toute façon.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_condamne() {
    if std::env::args().any(|a| a == MARQUE) {
        std::process::exit(0xC000_0005_u32 as i32);
    }
}

/// Renonce sans rien dire de connu.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_renoncant() {
    if std::env::args().any(|a| a == MARQUE) {
        eprintln!("kex_exchange_identification: Connection closed by remote host");
        std::process::exit(255);
    }
}

/// Ce que rend une connexion à ce programme, et combien il a fallu en lancer.
fn essayer(essai: &str, sans_la_variable: &AtomicBool) -> (Result<(), Panne>, usize) {
    let lances = std::cell::Cell::new(0);
    let programme = std::env::current_exe().unwrap();
    let rendu = Ssh::essayer(
        &programme,
        &arguments_de(essai),
        sans_la_variable,
        |mut bouts| {
            lances.set(lances.get() + 1);
            let mut dit = String::new();
            bouts.sortie.read_to_string(&mut dit).unwrap();
            match dit.contains("bonjour") {
                true => Ok(()),
                false => Err(bouts.flux.cause()),
            }
        },
    );
    (rendu, lances.get())
}

/// Une mise à jour de Windows peut changer la forme de la variable : les serveurs se joignent alors sans elle, dès la première fois.
#[test]
fn un_ssh_qui_plante_avec_la_variable_s_essaie_sans() {
    let sans = AtomicBool::new(false);
    assert_eq!(essayer("un_fragile", &sans), (Ok(()), 2));
    // Retenu.
    assert_eq!(essayer("un_fragile", &sans), (Ok(()), 1));
}

/// Un refus et une panne ne s'essaient pas deux fois : ni attente doublée, ni clé présentée de nouveau.
#[test]
fn un_ssh_qui_renonce_ne_s_essaie_qu_une_fois() {
    let sans = AtomicBool::new(false);
    for (essai, panne) in [
        ("un_plaintif", Panne::Refuse),
        ("un_renoncant", Panne::ConnexionEchouee),
    ] {
        assert_eq!(essayer(essai, &sans), (Err(panne), 1), "{essai}");
    }
    // La variable n'y était pour rien : elle ressert.
    let echouee = Err(Panne::ConnexionEchouee);
    assert_eq!(essayer("un_condamne", &sans), (echouee, 2));
    assert!(!sans.load(Ordering::Relaxed));
}

/// Se plaint longuement, puis renonce comme `ssh.exe`.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_plaintif() {
    if std::env::args().any(|a| a == MARQUE) {
        eprintln!("{}", "x".repeat(4 << 20));
        eprintln!("{REFUS_DE_CLE}");
        std::process::exit(255);
    }
}

/// Se tait jusqu'à ce que son entrée se ferme.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_taiseux() {
    if std::env::args().any(|a| a == MARQUE) {
        let _ = io::stdin().read_to_end(&mut Vec::new());
    }
}

/// Une sortie d'erreur bien plus longue que son tube ne retient pas le processus, et sa fin dit la cause.
#[test]
fn la_sortie_d_erreur_se_vide_et_sa_fin_se_lit() {
    let (mut ssh, _entree, mut sortie) = jouer("un_plaintif");
    sortie.read_to_end(&mut Vec::new()).unwrap();
    assert_eq!(ssh.cause(), Panne::Refuse);
}

#[test]
fn il_ne_se_garde_que_la_fin() {
    let longue = [vec![b'a'; 100_000], vec![b'b'; 10]].concat();
    let gardee = tout_lire(&longue[..]).fin;
    assert_eq!(gardee, longue[longue.len() - ERREURS_GARDEES..]);
    assert_eq!(tout_lire(&b"court"[..]).fin, b"court");
}

/// La ligne se voit où qu'elle tombe, même à cheval sur deux lectures.
#[test]
fn l_utilisateur_reconnu_se_voit_partout() {
    for avant in [0, 1, 4090, 4096, 4100, 3 * ERREURS_GARDEES] {
        let sortie = ["x".repeat(avant), CONNECTE.into(), "y".repeat(50_000)].concat();
        assert!(tout_lire(sortie.as_bytes()).reconnu, "{avant}");
    }
    assert!(!tout_lire(&b"Authenticated, to"[..]).reconnu);
}

/// Lâché, il s'arrête : sa sortie finit, et le fil qui la lit avec elle.
#[test]
fn lacher_ssh_ferme_tout() {
    let (ssh, _entree, mut sortie) = jouer("un_taiseux");
    drop(ssh);
    // Sans l'arrêt, cette lecture ne finirait jamais.
    let _ = sortie.read_to_end(&mut Vec::new());
}

/// Une fois l'utilisateur reconnu, la même sortie est au programme du serveur : un relais y écrit les phrases de son propre
/// `ssh`, et peut sortir avec le même code que lui. Avant, seul le code 255 est de `ssh.exe`.
#[test]
fn ce_que_dit_un_relais_n_accuse_personne() {
    let phrases: [&[&str]; 5] = [
        &["ssh: connect to host interne port 22: Connection timed out"],
        &[
            "No ED25519 host key is known for interne and you have requested strict checking.",
            "Host key verification failed.",
        ],
        &[
            "@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @",
            "Host key verification failed.",
        ],
        &[REFUS_DE_CLE],
        &["ssh: Could not resolve hostname interne: Name or service not known"],
    ];
    for phrase in phrases {
        let longue = "x".repeat(2 * ERREURS_GARDEES);
        for code in [0, 1, 255] {
            let relais = [&[CONNECTE][..], phrase].concat();
            assert_eq!(panne_et_code(&relais, Some(code)), Panne::ConnexionEchouee);
            // La ligne qui le dit est sortie de ce qui se garde.
            let relais = [&[CONNECTE, &longue][..], phrase].concat();
            assert_eq!(panne_et_code(&relais, Some(code)), Panne::ConnexionEchouee);
        }
        assert_eq!(panne_et_code(phrase, Some(1)), Panne::ConnexionEchouee);
        assert_ne!(panne_et_code(phrase, Some(255)), Panne::ConnexionEchouee);
    }
}

/// Un rebond tient encore le tube après `ssh.exe` : ce qui est arrivé se lit quand même, et se dit incomplet.
#[test]
fn ce_qui_est_dit_se_lit_avant_la_fin_du_tube() {
    struct Tenu(Option<Vec<u8>>, Receiver<()>);
    impl Read for Tenu {
        fn read(&mut self, place: &mut [u8]) -> io::Result<usize> {
            let Some(octets) = self.0.take() else {
                let _ = self.1.recv();
                return Ok(0);
            };
            place[..octets.len()].copy_from_slice(&octets);
            Ok(octets.len())
        }
    }
    let (rebond, tenu) = sync_channel(1);
    let ecoute = Ecoute::commencer(Tenu(Some(CONNECTE.into()), tenu)).unwrap();
    let (plaintes, entieres) = ecoute.dites();
    assert!(plaintes.reconnu && !entieres);
    drop(rebond);
    let (plaintes, entieres) = ecoute.dites();
    assert!(plaintes.reconnu && entieres);
}
