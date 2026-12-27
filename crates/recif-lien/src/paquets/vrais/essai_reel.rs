//! L'inscription réelle d'un paquet, à la main : le même chemin que l'installation, avec un nom de paquet, une classe et un
//! dossier à lui. Ni les paquets de Récif, ni sa porte, ni ses clés ne sont touchés. Le mode développeur doit être actif.
//!
//! Dans PowerShell, à la racine du dépôt, la première ligne une fois :
//!
//! ```text
//! cargo build -j 1 -p recif-porte -p recif-menu
//! $env:RECIF_ESSAI_PAQUET = 'oui'
//! cargo test -j 1 -p recif-lien --lib -- --ignored --nocapture --exact paquets::vrais::essai_reel::un_paquet_s_inscrit_et_repart
//! ```
//!
//! Le ménage se fait seul, même si l'essai échoue. S'il a été tué, ou pour s'en assurer, la même ligne avec
//! `paquets::vrais::essai_reel::menage`.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::env;
use std::path::PathBuf;

use recif_core::assistants::Assistant;
use recif_core::empreinte;

use super::*;
use crate::cles::{Brut, Valeur};
use crate::essais::RacineDEssai;
use crate::paquets::{COMPAGNONS, MenuCourt};
use crate::registre::{ESSAIS, RegistreDeWindows, RegistreEcrit};

const PERMIS: &str = "RECIF_ESSAI_PAQUET";
const SUFFIXE: &str = ".Essai";
const LUI: Assistant = Assistant::ClaudeCode;
const CLASSE: &str = "f3b79308-5179-43dc-b775-8147ac4f8cc0";
/// La DLL ne la connaît pas : un clic droit pendant l'essai ne montre rien de plus.
const SA_CLASSE: &str = "6f1c7a52-9d3e-4b86-a1f4-2e8b5c90d7e3";
const VRAIS: [&str; 2] = ["Recif.MenuDeWindows", "Recif.MenuDeWindows.Codex"];

/// Toujours le même, pour que le ménage le retrouve ; une espace, un accent et un « # », comme un nom d'utilisateur peut en avoir.
fn dossier() -> PathBuf {
    let ici = fs::canonicalize(env::temp_dir()).unwrap();
    let ici = ici.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
    Path::new(&ici).join("Récif essai #1 paquet")
}

/// Fait passer le menu court par les vrais paquets, dans ce dossier. Refait à chaque DLL : il la garde lue.
fn avec<T>(geste: impl FnOnce(&MenuCourt) -> T) -> T {
    geste(&MenuCourt {
        paquets: &PaquetsDeWindows,
        compagnons: &dossier().join("compagnons"),
        porte: &dossier().join("porte"),
        permis: true,
        suffixe: SUFFIXE,
        venue: OnceCell::new(),
    })
}

fn exiger_la_permission() {
    let permis = env::var(PERMIS).is_ok_and(|mot| mot == "oui");
    assert!(
        permis,
        "cet essai inscrit un vrai paquet : poser {PERMIS}=oui"
    );
}

/// Un programme compilé, dans un dossier au-dessus de celui de cet essai.
fn compile(nom: &str) -> Vec<u8> {
    let moi = env::current_exe().unwrap();
    let mut places = moi.ancestors().map(|dossier| dossier.join(nom));
    let place = places.find(|place| place.is_file());
    let place =
        place.unwrap_or_else(|| panic!("{nom} manque : compiler recif-porte et recif-menu"));
    fs::read(place).unwrap()
}

/// Une clé de l'utilisateur et tout ce qu'elle porte, une ligne chacun.
fn detail(cle: &str) -> Vec<String> {
    let mut reg = std::process::Command::new("reg.exe");
    let lu = reg.args(["query", &format!(r"HKCU\{cle}"), "/s"]);
    let lu = lu.output().unwrap();
    assert!(lu.status.success(), "{cle} ne se lit pas");
    // Une valeur ne nomme pas sa clé : la sienne la précède.
    let mut la = String::new();
    let lignes = String::from_utf8_lossy(&lu.stdout).into_owned();
    let lignes = lignes.lines().filter(|ligne| !ligne.trim().is_empty());
    let lignes = lignes.map(|ligne| {
        if ligne.starts_with("HKEY_") {
            la = ligne.into();
            la.clone()
        } else {
            format!("{la} :: {}", ligne.trim())
        }
    });
    lignes.collect()
}

/// Ce qui vient de cet essai.
fn traces(releve: &BTreeSet<String>) -> Vec<&String> {
    let ses_traces = |trace: &&String| {
        let trace = trace.to_lowercase();
        trace.contains(&ESSAI.to_lowercase()) || trace.contains(SA_CLASSE)
    };
    releve.iter().filter(ses_traces).collect()
}

/// Ce que Windows garde des paquets de Récif et de celui-ci : leurs clés et les dossiers de leurs données ; et les fichiers
/// installés des vrais.
fn releve() -> BTreeSet<String> {
    let classes = RegistreDeWindows::des_classes();
    let lieux = [
        r"PackagedCom\Package",
        r"PackagedCom\ClassIndex",
        r"Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
        r"Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Families",
        r"Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData",
        r"Local Settings\Software\Microsoft\Windows\CurrentVersion\AppContainer\Storage",
    ];
    let a_voir = |nom: &str| {
        let nom = nom.to_lowercase();
        nom.contains("recif.") || nom.contains(SA_CLASSE) || nom.contains(CLASSE)
    };
    let mut tout = BTreeSet::new();
    for lieu in lieux {
        let noms = classes.sous_cles(lieu).unwrap().unwrap_or_default();
        let noms = noms.iter().filter(|nom| a_voir(nom));
        tout.extend(noms.flat_map(|nom| detail(&format!(r"Software\Classes\{lieu}\{nom}"))));
    }
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap());
    for dossier in ["porte", "paquet", "paquet-codex"] {
        let ici = local.join("Recif").join(dossier);
        for nom in crate::fichiers::noms(&ici) {
            let lu = fs::read(ici.join(&nom));
            let lu = lu.map_or_else(|e| e.to_string(), |lu| empreinte::courte(&lu));
            tout.insert(format!(r"{dossier}\{nom} = {lu}"));
        }
    }
    for entree in fs::read_dir(local.join("Packages")).unwrap().flatten() {
        let nom = entree.file_name().to_string_lossy().into_owned();
        if a_voir(&nom) {
            tout.insert(format!(r"Packages\{nom}"));
        }
    }
    tout
}

/// Windows finit son ménage après avoir répondu : le relevé voulu s'attend, au plus une minute.
fn attendre_le_releve(voulu: impl Fn(&BTreeSet<String>) -> bool) -> BTreeSet<String> {
    let fin = Instant::now() + Duration::from_secs(60);
    loop {
        let lu = releve();
        if voulu(&lu) || Instant::now() >= fin {
            return lu;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn nettoyer() -> io::Result<()> {
    avec(|menu| menu.desinscrire(LUI))?;
    let ici = dossier();
    // La DLL peut être tenue un moment par l'Explorateur.
    let fin = Instant::now() + Duration::from_secs(30);
    loop {
        match crate::fichiers::retirer_le_dossier(&ici) {
            Err(_) if Instant::now() < fin => thread::sleep(Duration::from_millis(500)),
            issue => return issue,
        }
    }
}

/// Fait le ménage quand l'essai finit, réussi ou non.
struct Menage;

impl Drop for Menage {
    fn drop(&mut self) {
        if let Err(e) = nettoyer() {
            eprintln!("LE MÉNAGE A ÉCHOUÉ ({e}) : lancer l'essai « menage »");
        }
    }
}

/// Chaque étape se dit, avec le temps qu'elle a pris.
fn etape<T>(quoi: &str, geste: impl FnOnce() -> io::Result<T>) -> T {
    let debut = Instant::now();
    let issue = geste();
    let temps = debut.elapsed().as_millis();
    match issue {
        Ok(rendu) => {
            println!("{quoi} : fait en {temps} ms");
            rendu
        }
        Err(e) => panic!("{quoi} : {e} (après {temps} ms)"),
    }
}

#[test]
#[ignore = "inscrit un vrai paquet dans Windows : à lancer seul, avec RECIF_ESSAI_PAQUET=oui"]
fn un_paquet_s_inscrit_et_repart() {
    exiger_la_permission();
    assert!(
        PaquetsDeWindows.mode_developpeur().unwrap(),
        "mode développeur coupé"
    );
    let ici = dossier();
    let deja = etape("lire les paquets", || avec(|menu| menu.inscrits(LUI)));
    assert!(
        deja.is_empty(),
        "un paquet d'essai est déjà inscrit : lancer « menage »"
    );
    assert!(
        !ici.exists(),
        "le dossier d'essai existe déjà : lancer « menage »"
    );
    let avant = releve();
    println!("avant :\n{avant:#?}");

    let _menage = Menage;
    let compagnons = ici.join("compagnons");
    fs::create_dir_all(&compagnons).unwrap();
    fs::create_dir_all(ici.join("porte")).unwrap();
    let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\packaging");
    let venu = |nom: &str, contenu: &[u8]| fs::write(compagnons.join(nom), contenu).unwrap();
    let mut dll = compile("recif_menu.dll");
    venu("recif_menu.dll", &dll);
    fs::write(
        ici.join("porte").join("recif-porte.exe"),
        compile("recif-porte.exe"),
    )
    .unwrap();
    venu("recif.png", &fs::read(packaging.join("recif.png")).unwrap());
    let manifeste = fs::read_to_string(packaging.join(COMPAGNONS[2])).unwrap();
    let nom = format!("<Identity Name=\"{ESSAI}\"");
    let manifeste = manifeste.replace("<Identity Name=\"Recif.MenuDeWindows\"", &nom);
    let manifeste = manifeste.replace(CLASSE, SA_CLASSE);
    assert!(manifeste.contains(&nom) && !manifeste.contains(CLASSE));
    venu(COMPAGNONS[2], manifeste.as_bytes());

    // Chaque inscription se relit comme l'installation la relit (`a_jour`), d'où l'échec si le dossier que dit Windows n'est pas
    // celui du manifeste.
    let inscrire = |quoi: &str| {
        avec(|menu| {
            menu.preparer(LUI).unwrap();
            etape(quoi, || {
                PaquetsDeWindows.inscrire(
                    &menu.dossier(LUI).join("AppxManifest.xml"),
                    &dossier().join("porte"),
                )
            });
            let inscrits = etape("relire", || menu.inscrits(LUI));
            println!("{inscrits:#?}\nvoulu : {:?}", menu.dossier(LUI));
            assert_eq!(inscrits.len(), 1);
            assert!(
                menu.a_jour(&inscrits, LUI).unwrap(),
                "il ne se relit pas comme voulu"
            );
            assert!(menu.sert(LUI));
        });
    };
    inscrire("inscrire");
    println!("inscrit :\n{:#?}", releve());

    // Une DLL neuve, à version égale : l'ancien paquet part d'abord.
    dll.push(0);
    venu("recif_menu.dll", &dll);
    avec(|menu| {
        let inscrits = menu.inscrits(LUI).unwrap();
        assert!(
            !menu.a_jour(&inscrits, LUI).unwrap(),
            "la DLL neuve ne se voit pas"
        );
        etape("désinscrire l'ancien", || menu.desinscrire(LUI));
    });
    inscrire("réinscrire avec la DLL neuve");
    etape("désinscrire", || avec(|menu| menu.desinscrire(LUI)));
    etape("effacer le dossier", nettoyer);

    let apres = attendre_le_releve(|lu| *lu == avant);
    println!("après :\n{apres:#?}");
    let ecarts: Vec<_> = avant.symmetric_difference(&apres).collect();
    assert!(
        ecarts.is_empty(),
        "Windows n'est pas comme avant : {ecarts:#?}"
    );
}

#[test]
#[ignore = "retire le paquet d'essai de Windows, s'il y est : avec RECIF_ESSAI_PAQUET=oui"]
fn menage() {
    exiger_la_permission();
    nettoyer().unwrap();
    let releve = attendre_le_releve(|lu| traces(lu).is_empty());
    let restes = traces(&releve);
    assert!(restes.is_empty(), "il reste : {restes:#?}");
    assert!(!dossier().exists());
}

#[test]
fn une_trace_se_voit_quelle_que_soit_la_casse() {
    let nom = ESSAI.to_lowercase();
    let lignes = [
        nom.clone(),
        SA_CLASSE.to_uppercase(),
        VRAIS[1].into(),
        CLASSE.into(),
    ];
    let releve = BTreeSet::from(lignes);
    assert_eq!(traces(&releve), [&SA_CLASSE.to_uppercase(), &nom]);
}

#[test]
#[ignore = "écrit sous la racine d'essai du vrai registre : à lancer à la main"]
fn le_releve_voit_une_valeur_changee() {
    let racine = RacineDEssai::nouvelle();
    let cle = format!(r"{ESSAIS}\{}", std::process::id());
    let ici = Valeur::nouvelle(r"une clé\dessous", "nom");
    let lire = |texte: &str| {
        racine.0.ecrire(&ici, &Brut::texte(texte)).unwrap();
        detail(&cle)
    };
    let avant = lire("un");
    assert_ne!(avant, lire("deux"));
    assert_eq!(avant, lire("un"));
}

/// Le garde-fou laisse passer ce nom seul.
#[test]
fn les_vrais_noms_ne_sont_pas_celui_de_l_essai() {
    assert_eq!(ESSAI, format!("{}{SUFFIXE}", VRAIS[0]));
    assert!(VRAIS.iter().all(|vrai| !vrai.starts_with(ESSAI)));
    let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\packaging");
    let lu = nom_du_manifeste(&packaging.join(COMPAGNONS[2]));
    assert_eq!(lu, VRAIS[0]);
}
