//! Le processus enfant. Ceux des essais sont ce binaire de tests, qui n'y lance que
//! ses essais ignorés ; `libtest` écrit sur la même sortie, d'où la marque.

use std::io::{BufRead, BufReader, Read, Write};
use std::mem::ManuallyDrop;

use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

use super::tube::TUBE;
use super::*;

/// Contre un blocage seulement.
const GARDE_FOU_MS: u32 = 20_000;
/// L'argument (un filtre de plus pour `libtest`) qui dit que c'est bien un essai qui lance.
const MARQUE: &str = "processus-d-essai";
/// La taille du fichier témoin, que nul autre fichier ouvert n'a.
const TAILLE_TEMOIN: u64 = 12_347;
const FESTIN: usize = 64 << 20;
const VARIABLE: (&str, &str) = ("RECIF_ESSAI_ENFANT", "été=1");

fn arguments(essai: &str) -> [OsString; 5] {
    let essai = format!("enfant::tests::{essai}");
    ["--exact", &essai, "--ignored", "--nocapture", MARQUE].map(OsString::from)
}

fn lance_par_un_essai() -> bool {
    std::env::args().any(|a| a == MARQUE)
}

/// Rend chaque ligne reçue, avec la marque ; finit quand son entrée se ferme.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_echo() {
    if !lance_par_un_essai() {
        return;
    }
    for ligne in std::io::stdin().lock().lines() {
        println!("{MARQUE} {}", ligne.unwrap());
    }
}

/// Écrit une ligne sur chacune de ses deux sorties, bien plus longue qu'un tube sur celle des erreurs.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_plaintif() {
    if lance_par_un_essai() {
        println!("{MARQUE} réponse");
        eprintln!("{}\n{MARQUE} plainte", "x".repeat(2 * TUBE as usize));
    }
}

/// Lit toute son entrée sans jamais l'attendre, comme `ssh.exe` ; dit combien d'octets, et ce que vaut [`VARIABLE`].
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_lecteur_sans_attente() {
    use windows::Win32::Storage::FileSystem::ReadFileEx;
    use windows::Win32::System::IO::OVERLAPPED;
    use windows::Win32::System::Threading::SleepEx;

    /// `hEvent` ne sert pas à `ReadFileEx` : elle mène au compte.
    unsafe extern "system" fn lu(_: u32, octets: u32, ordre: *mut OVERLAPPED) {
        // SAFETY: l'ordre de la boucle ci-dessous, et son compte, vivants tant qu'elle attend.
        unsafe { *(*ordre).hEvent.0.cast::<u32>() = octets };
    }

    if !lance_par_un_essai() {
        return;
    }
    let entree = HANDLE(std::io::stdin().as_raw_handle());
    let (mut place, mut tout) = (vec![0; 100 << 10], 0_u64);
    loop {
        let mut octets = 0_u32;
        let mut ordre = OVERLAPPED {
            hEvent: HANDLE((&raw mut octets).cast()),
            ..Default::default()
        };
        // SAFETY: la place, l'ordre et le compte vivent jusqu'à la fin de la lecture, que `SleepEx` attend.
        let partie = unsafe { ReadFileEx(entree, Some(&mut place), &mut ordre, Some(lu)) };
        match partie {
            Err(e) if e.code() == windows::Win32::Foundation::ERROR_BROKEN_PIPE.to_hresult() => {
                break;
            }
            Err(e) => {
                println!("{MARQUE} {e}");
                return;
            }
            // SAFETY: aucune poignée ni mémoire en jeu.
            Ok(()) if unsafe { SleepEx(GARDE_FOU_MS / 4, true) } == 0 => {
                println!("{MARQUE} une lecture qui ne finit pas");
                // La lecture tient encore `place` : rien ne se lâche avant la fin.
                std::process::exit(0);
            }
            Ok(()) => {}
        }
        if octets == 0 {
            break;
        }
        tout += u64::from(octets);
    }
    println!("{MARQUE} {tout} {:?}", std::env::var(VARIABLE.0));
}

/// Lit le numéro d'une poignée de son lanceur, et dit s'il a hérité du fichier témoin.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_curieux() {
    if !lance_par_un_essai() {
        return;
    }
    let mut numero = String::new();
    std::io::stdin().read_line(&mut numero).unwrap();
    let numero: usize = numero.trim().parse().unwrap();
    // SAFETY: jamais fermée ici ; une valeur sans poignée derrière ne donne qu'une erreur.
    let fichier = ManuallyDrop::new(unsafe { File::from_raw_handle(numero as *mut c_void) });
    let heritee = fichier.metadata().is_ok_and(|m| m.len() == TAILLE_TEMOIN);
    println!("{MARQUE} héritée : {heritee}");
}

/// Dit qu'il est là, puis dort, sourd à son entrée, comme un enfant coincé.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_sourd() {
    if lance_par_un_essai() {
        println!("{MARQUE} endormi");
        std::thread::sleep(Duration::from_millis(2 * u64::from(GARDE_FOU_MS)));
    }
}

/// Lance un sourd, dit son numéro une fois qu'il dort (plus tôt, il finirait de lui-même en
/// écrivant dans un tube rompu), puis attend d'être tué.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_lanceur() {
    if !lance_par_un_essai() {
        return;
    }
    let lance = lancer_l_essai("un_sourd");
    assert_eq!(ligne_marquee(&lance.sortie), "endormi");
    println!("{MARQUE} {}", lance.enfant.numero());
    std::thread::sleep(Duration::from_millis(GARDE_FOU_MS.into()));
}

/// Prend [`FESTIN`] octets à la première ligne reçue, le dit, et les garde jusqu'à la suivante.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_glouton() {
    if !lance_par_un_essai() {
        return;
    }
    let mut lignes = std::io::stdin().lock().lines();
    lignes.next();
    let pris = vec![1_u8; FESTIN];
    println!("{MARQUE} {}", std::hint::black_box(&pris).len());
    lignes.next();
}

/// Le même, sans assez de mémoire pour son festin : il ne le reçoit pas, et le dit s'il vit encore.
#[test]
fn la_memoire_d_un_enfant_se_borne() {
    let borne = |memoire| {
        let exe = std::env::current_exe().unwrap();
        let mut lance = lancer_borne(&exe, &arguments("un_glouton"), Some(memoire)).unwrap();
        writeln!(lance.entree).unwrap();
        let mut dit = String::new();
        // Entrée fermée : il finit de toute façon.
        drop(lance.entree);
        let _ = BufReader::new(lance.sortie).read_to_string(&mut dit);
        dit.contains(&format!("{MARQUE} {FESTIN}"))
    };
    assert!(borne(4 * FESTIN), "assez");
    assert!(!borne(FESTIN / 2), "trop peu");
}

fn lancer_l_essai(essai: &str) -> Lance {
    lancer(&std::env::current_exe().unwrap(), &arguments(essai)).unwrap()
}

/// La première ligne marquée, sans sa marque.
fn ligne_marquee(sortie: impl Read) -> String {
    BufReader::new(sortie)
        .lines()
        .map_while(Result::ok)
        .find_map(|l| Some(l.split_once(MARQUE)?.1.trim().to_owned()))
        .expect("une réponse")
}

fn attendre_la_fin(processus: HANDLE) -> bool {
    // SAFETY: poignée vivante pendant l'attente.
    unsafe { WaitForSingleObject(processus, GARDE_FOU_MS) == WAIT_OBJECT_0 }
}

#[test]
fn un_enfant_recoit_repond_et_finit_avec_son_entree() {
    let Lance {
        enfant,
        mut entree,
        sortie,
    } = lancer_l_essai("un_echo");
    entree.write_all("été\n".as_bytes()).unwrap();
    assert_eq!(ligne_marquee(&sortie), "été");
    assert!(!enfant.fini());
    assert_eq!(enfant.code_de_fin(Duration::ZERO), None);
    drop(entree);
    assert!(attendre_la_fin(poignee(&enfant.processus)));
    assert!(enfant.fini());
    assert_eq!(enfant.code_de_fin(Duration::ZERO), Some(0));
}

#[test]
fn les_erreurs_ont_leur_propre_tube() {
    let exe = std::env::current_exe().unwrap();
    let (mut lance, mut erreurs) =
        lancer_avec_erreurs(&exe, &arguments("un_plaintif"), Some(VARIABLE)).unwrap();
    let plaintes = std::thread::spawn(move || {
        let mut dit = String::new();
        // Finit avec lui : aucun autre bout ne reste ouvert chez nous.
        erreurs.read_to_string(&mut dit).unwrap();
        dit
    });
    let mut dit = String::new();
    lance.sortie.read_to_string(&mut dit).unwrap();
    assert!(dit.contains(&format!("{MARQUE} réponse")), "{dit}");
    assert!(!dit.contains("plainte"), "rien ne se mélange");
    let plaintes = plaintes.join().unwrap();
    assert!(
        plaintes.contains(&format!("{MARQUE} plainte")),
        "{} octets",
        plaintes.len()
    );
    assert!(!plaintes.contains("réponse"));
}

/// Ce que `ssh.exe` demande pour lire vite, et la variable par laquelle il l'apprend.
#[test]
fn une_entree_se_lit_sans_attendre() {
    let exe = std::env::current_exe().unwrap();
    let arguments = arguments("un_lecteur_sans_attente");
    let (mut lance, _erreurs) = lancer_avec_erreurs(&exe, &arguments, Some(VARIABLE)).unwrap();
    let octets = vec![7; 3 * TUBE as usize + 1];
    // Il a pu renoncer, et le dire.
    let _ = lance.entree.write_all(&octets);
    drop(lance.entree);
    let attendu = format!("{} {:?}", octets.len(), Ok::<_, ()>(VARIABLE.1));
    assert_eq!(ligne_marquee(&lance.sortie), attendu);
}

#[test]
fn un_enfant_tue_ferme_ses_tubes() {
    let mut lance = lancer_l_essai("un_echo");
    lance.enfant.tuer();
    let mut reste = Vec::new();
    // Les nôtres sont les seuls bouts qui restent : la lecture finit au lieu d'attendre.
    let _ = lance.sortie.read_to_end(&mut reste);
    let garde_fou = Duration::from_millis(GARDE_FOU_MS.into());
    assert_eq!(lance.enfant.code_de_fin(garde_fou), Some(1));
}

#[test]
fn la_memoire_d_un_enfant_se_suit() {
    let mut lance = lancer_l_essai("un_glouton");
    let avant = lance.enfant.memoire().expect("il vit");
    writeln!(lance.entree).unwrap();
    assert_eq!(ligne_marquee(&lance.sortie), FESTIN.to_string());
    let apres = lance.enfant.memoire().expect("il vit");
    let pris = apres.saturating_sub(avant);
    assert!(pris >= FESTIN as u64, "{avant}, puis {apres} octets");
}

/// L'enfant regarde lui-même : un fichier encore tenu ne prouverait rien, un autre essai qui
/// lance un programme au même moment (`std` lègue toutes les poignées héritables) le tiendrait.
#[test]
fn un_enfant_n_herite_que_de_ses_tubes() {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.txt");
    std::fs::write(&chemin, vec![0; TAILLE_TEMOIN as usize]).unwrap();
    let fichier = OwnedHandle::from(File::open(&chemin).unwrap());
    // SAFETY: poignée à nous, vivante.
    unsafe {
        SetHandleInformation(
            poignee(&fichier),
            HANDLE_FLAG_INHERIT.0,
            HANDLE_FLAG_INHERIT,
        )
    }
    .unwrap();
    let mut lance = lancer_l_essai("un_curieux");
    writeln!(lance.entree, "{}", fichier.as_raw_handle() as usize).unwrap();
    assert_eq!(ligne_marquee(&lance.sortie), "héritée : false");
}

#[test]
fn un_enfant_ne_survit_pas_a_son_lanceur_tue_net() {
    let lanceur = lancer_l_essai("un_lanceur");
    let numero = ligne_marquee(&lanceur.sortie).parse().unwrap();
    // SAFETY: le processus vit, son lanceur aussi ; la poignée rendue est à nous.
    let petit_enfant = unsafe {
        OwnedHandle::from_raw_handle(
            OpenProcess(PROCESS_SYNCHRONIZE, false, numero)
                .expect("il vit")
                .0,
        )
    };
    // Tué, pas lâché : notre propre objet travail, qui tient aussi le petit-enfant, reste ouvert.
    lanceur.enfant.tuer();
    assert!(attendre_la_fin(poignee(&petit_enfant)));
}

/// Écrit dans le dossier où il a été lancé, une fois que ce fichier a reçu le feu vert de son lanceur.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_autonome() {
    if !lance_par_un_essai() {
        return;
    }
    let debut = std::time::Instant::now();
    while !Path::new("feu-vert").exists() {
        assert!(debut.elapsed().as_millis() < u128::from(GARDE_FOU_MS));
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::write("fini", MARQUE).unwrap();
    std::process::exit(7);
}

/// Lâché avant d'avoir rien fait, il va quand même au bout.
#[test]
fn un_autonome_survit_a_sa_poignee() {
    let garde_fou = Duration::from_millis(GARDE_FOU_MS.into());
    let dossier = tempfile::tempdir().unwrap();
    let ici = dossier.path();
    let moi = std::env::current_exe().unwrap();
    let lancer = || Autonome::lancer(&moi, &arguments("un_autonome"), ici).unwrap();
    let (lache, garde) = (lancer(), lancer());
    assert_eq!(garde.code_de_fin(Duration::ZERO), None);
    let numero = {
        // SAFETY: poignée à nous, vivante.
        unsafe { windows::Win32::System::Threading::GetProcessId(HANDLE(lache.0.as_raw_handle())) }
    };
    // SAFETY: seul le droit d'attendre ; la poignée rendue est à nous.
    let temoin = unsafe {
        let poignee = OpenProcess(PROCESS_SYNCHRONIZE, false, numero).unwrap();
        OwnedHandle::from_raw_handle(poignee.0)
    };
    drop(lache);
    // SAFETY: poignée à nous.
    let fini = |attente| unsafe { WaitForSingleObject(poignee(&temoin), attente) == WAIT_OBJECT_0 };
    assert!(!fini(0), "arrêté avec sa poignée");
    std::fs::write(ici.join("feu-vert"), "").unwrap();
    assert!(fini(GARDE_FOU_MS));
    assert_eq!(garde.code_de_fin(garde_fou), Some(7));
    assert!(ici.join("fini").exists());
}

/// Se met dans un objet travail qui tue à sa fermeture, comme en posent un terminal ou un outil, y lance un autonome, et
/// finit : l'objet se ferme avec lui.
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_lanceur_d_autonome() {
    if !lance_par_un_essai() {
        return;
    }
    windows::core::link!("kernel32.dll" "system" fn AssignProcessToJobObject(travail: *mut c_void, processus: *mut c_void) -> BOOL);
    windows::core::link!("kernel32.dll" "system" fn SetInformationJobObject(travail: *mut c_void, classe: i32, valeur: *const c_void, taille: u32) -> BOOL);
    const TUER_A_LA_FERMETURE: u32 = 0x2000;
    const LAISSER_SORTIR: u32 = 0x800;
    let limites = Limites {
        drapeaux: TUER_A_LA_FERMETURE | LAISSER_SORTIR,
        ..Default::default()
    };
    let travail = objet_travail(None).unwrap();
    // SAFETY: poignées à nous (`-1` est ce processus) ; `limites` a la forme et la taille de sa classe.
    unsafe {
        let limites = (&raw const limites).cast();
        let taille = size_of::<Limites>() as u32;
        SetInformationJobObject(travail.as_raw_handle(), 9, limites, taille).unwrap();
        AssignProcessToJobObject(travail.as_raw_handle(), -1_isize as *mut c_void).unwrap();
    }
    let moi = std::env::current_exe().unwrap();
    let ici = std::env::current_dir().unwrap();
    Autonome::lancer(&moi, &arguments("un_autonome"), &ici).unwrap();
    std::process::exit(5);
}

#[test]
fn un_autonome_sort_de_l_objet_travail_de_recif() {
    let garde_fou = Duration::from_millis(GARDE_FOU_MS.into());
    let dossier = tempfile::tempdir().unwrap();
    let ici = dossier.path();
    let moi = std::env::current_exe().unwrap();
    let lanceur = Autonome::lancer(&moi, &arguments("un_lanceur_d_autonome"), ici).unwrap();
    assert_eq!(lanceur.code_de_fin(garde_fou), Some(5));
    std::fs::write(ici.join("feu-vert"), "").unwrap();
    let debut = std::time::Instant::now();
    while !ici.join("fini").exists() {
        assert!(debut.elapsed() < garde_fou, "tué avec son lanceur");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Lance un autonome là où rien ne peut sortir de l'objet travail (celui de [`lancer`]).
#[test]
#[ignore = "processus d'essai, lancé par les autres"]
fn un_lanceur_enferme() {
    if lance_par_un_essai() {
        let moi = std::env::current_exe().unwrap();
        let ici = std::env::current_dir().unwrap();
        // Un essai qui n'existe pas : il finit aussitôt, sans rien faire.
        let autonome = Autonome::lancer(&moi, &arguments("aucun"), &ici).unwrap();
        let code = autonome.code_de_fin(Duration::from_millis(GARDE_FOU_MS.into()));
        println!("{MARQUE} {code:?}");
    }
}

#[test]
fn un_autonome_se_lance_meme_sans_pouvoir_sortir() {
    let lanceur = lancer_l_essai("un_lanceur_enferme");
    assert_eq!(ligne_marquee(&lanceur.sortie), "Some(0)");
}
