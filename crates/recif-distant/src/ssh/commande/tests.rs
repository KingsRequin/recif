//! Comme pour `ssh` : le processus est ce binaire de tests, qui joue l'un de ses essais ignorés. Ce que `libtest` écrit devant fait
//! partie de la réponse.

use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::super::tests::{CONNECTE, MARQUE, REFUS_DE_CLE};
use super::*;

/// Un garde-fou : aucun essai qui passe ne l'attend.
const LONG: Duration = Duration::from_secs(60);

fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn jouer(essai: &str, au_plus: usize, attente: Attente) -> Result<String, Echec> {
    let essai = format!("ssh::commande::tests::{essai}");
    let arguments = ["--exact", &essai, "--ignored", "--nocapture", MARQUE].map(OsString::from);
    let programme = std::env::current_exe().unwrap();
    let ecrit = executer(&programme, &arguments, au_plus, attente)?;
    Ok(String::from_utf8(ecrit).unwrap())
}

fn joue_par_un_autre() -> bool {
    std::env::args().any(|a| a == MARQUE)
}

/// Répond, et bavarde sur sa sortie d'erreur alors que tout va bien.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_bon() {
    if joue_par_un_autre() {
        eprintln!("{CONNECTE}\nCannot connect to the Docker daemon");
        println!("la réponse");
        std::process::exit(0);
    }
}

/// Se plaint avant d'être reconnu, puis après, puis `ssh.exe` ajoute ses lignes.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_refus() {
    if joue_par_un_autre() {
        println!("la moitié de la réponse");
        eprintln!("accueil du serveur\n{CONNECTE}\nla cause\nTransferred: sent 1, received 2");
        std::process::exit(3);
    }
}

#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn une_coupure() {
    if joue_par_un_autre() {
        println!("la moitié de la rép");
        eprintln!("{CONNECTE}\nclient_loop: send disconnect: Connection reset");
        std::process::exit(255);
    }
}

#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_inconnu() {
    if joue_par_un_autre() {
        eprintln!("{REFUS_DE_CLE}");
        std::process::exit(255);
    }
}

/// Écrit `prêt`, puis se tait pour toujours.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_muet() {
    if joue_par_un_autre() {
        println!("prêt");
        io::stdout().flush().unwrap();
        loop {
            thread::park();
        }
    }
}

/// Attend que son entrée se ferme pour finir.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_curieux() {
    if joue_par_un_autre() {
        let _ = io::stdin().read_to_end(&mut Vec::new());
        println!("rien reçu");
        std::process::exit(0);
    }
}

#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_intarissable() {
    if joue_par_un_autre() {
        let ligne = [b'x'; 4096];
        while io::stdout().write_all(&ligne).is_ok() {}
    }
}

#[test]
fn la_ligne_part_en_un_seul_argument_apres_l_alias() {
    let alias = Alias::new("exemple").unwrap();
    let arguments = arguments(&alias, "'docker' 'ps'");
    let texte: Vec<_> = arguments.iter().map(|a| a.to_str().unwrap()).collect();
    let (options, suite) = texte.split_at(2 * OPTIONS.len());
    assert!(options.iter().step_by(2).all(|o| *o == "-o"));
    // Sans quoi un `RemoteCommand` de la configuration ferait refuser la nôtre.
    assert!(options.contains(&"RemoteCommand=none") && options.contains(&"RequestTTY=no"));
    assert_eq!(suite, ["--", "exemple", "'docker' 'ps'"]);
}

#[test]
fn une_commande_qui_finit_bien_rend_sa_reponse() {
    let jeton = jeton();
    for attente in [Attente::Lecture(&jeton, LONG), Attente::Changement(LONG)] {
        let ecrit = jouer("un_bon", 1 << 20, attente).unwrap();
        assert!(ecrit.ends_with("la réponse\n"), "{ecrit}");
    }
}

/// Le code est le sien, ses plaintes, celles d'après la connexion seulement, et ce qu'elle a répondu avant reste.
#[test]
fn une_commande_qui_refuse_rend_son_code_et_ses_plaintes() {
    let echec = jouer("un_refus", 1 << 20, Attente::Changement(LONG)).unwrap_err();
    assert_eq!(format!("{echec:?}"), "Commande(3)");
    let Echec::Commande {
        plaintes, ecrit, ..
    } = echec
    else {
        unreachable!()
    };
    assert!(ecrit.ends_with("la moitié de la réponse\n".as_bytes()));
    assert!(plaintes.starts_with(CONNECTE));
    assert!(plaintes.lines().any(|ligne| ligne == "la cause"));
}

/// Coupée, une lecture se dit coupée ; un changement, lui, est peut-être fait.
#[test]
fn une_connexion_ratee_ou_coupee_ne_s_impute_pas_a_la_commande() {
    let jeton = jeton();
    let (lecture, change) = (Attente::Lecture(&jeton, LONG), Attente::Changement(LONG));
    let coupee = jouer("une_coupure", 1 << 20, lecture);
    assert_eq!(coupee, Err(Echec::Lieu(Panne::Coupee)));
    assert_eq!(jouer("une_coupure", 1 << 20, change), Err(Echec::Incertain));
    for attente in [lecture, change] {
        let refusee = jouer("un_inconnu", 1 << 20, attente);
        assert_eq!(refusee, Err(Echec::Lieu(Panne::Refuse)));
    }
}

/// Un rebond tient le tube des erreurs : tout n'est pas lu. Un changement parti ne se dit jamais raté, et un refus reste celui
/// de la commande.
#[test]
fn des_plaintes_incompletes_ne_font_pas_dire_que_la_connexion_a_echoue() {
    let dites = |texte: &str| {
        let mut plaintes = Plaintes::default();
        plaintes.ajouter(texte.as_bytes());
        plaintes
    };
    let (rien, reconnu, refuse) = (dites(""), dites(CONNECTE), dites(REFUS_DE_CLE));
    for code in [None, Some(255), Some(0xC000_0005)] {
        for (plaintes, entieres) in [(&rien, false), (&reconnu, false), (&reconnu, true)] {
            assert_eq!(
                echec(code, plaintes, entieres, true, Vec::new()),
                Echec::Incertain
            );
        }
        // Tout est lu, et personne n'a été reconnu : rien n'est parti.
        let ratee = Echec::Lieu(Panne::ConnexionEchouee);
        assert_eq!(echec(code, &rien, true, true, Vec::new()), ratee);
        assert_eq!(echec(code, &rien, false, false, Vec::new()), ratee);
        let coupee = Echec::Lieu(Panne::Coupee);
        assert_eq!(echec(code, &reconnu, false, false, Vec::new()), coupee);
    }
    let cle = Echec::Lieu(Panne::Refuse);
    assert_eq!(echec(Some(255), &refuse, false, true, Vec::new()), cle);
    for (plaintes, entieres) in [(&rien, false), (&reconnu, false), (&reconnu, true)] {
        for change in [false, true] {
            let refus = echec(Some(1), plaintes, entieres, change, Vec::new());
            assert!(matches!(refus, Echec::Commande { code: 1, .. }));
        }
    }
}

#[test]
fn son_entree_est_deja_fermee() {
    let ecrit = jouer("un_curieux", 1 << 20, Attente::Changement(LONG)).unwrap();
    assert!(ecrit.ends_with("rien reçu\n"));
}

#[test]
fn une_reponse_sans_fin_s_arrete_a_sa_borne() {
    let jeton = jeton();
    let echec = jouer("un_intarissable", 1 << 20, Attente::Lecture(&jeton, LONG));
    assert_eq!(echec, Err(Echec::TropGrand));
}

/// Un silence, un délai passé : chacun finit, et tue le processus.
#[test]
fn un_serveur_muet_ne_retient_personne() {
    let (jeton, court) = (jeton(), Duration::from_millis(1));
    let muet = |attente| jouer("un_muet", 1 << 20, attente);
    let silence = muet(Attente::Lecture(&jeton, court));
    assert_eq!(silence, Err(Echec::Lieu(Panne::Muet)));
    assert_eq!(muet(Attente::Changement(court)), Err(Echec::TropLong));
}

#[test]
fn une_lecture_arretee_rend_la_main() {
    let courante = Arc::<AtomicU64>::default();
    let jeton = Jeton::new(courante.clone(), 0);
    let (vers, morceaux) = sync_channel(1);
    vers.send(b"debut".to_vec()).unwrap();
    courante.store(1, Ordering::Release);
    // `vers` vit encore : sans le jeton, l'attente durerait.
    let lu = recevoir(&morceaux, 100, Attente::Lecture(&jeton, LONG));
    assert_eq!(lu, Err(Echec::Lieu(Panne::Arretee)));
}
