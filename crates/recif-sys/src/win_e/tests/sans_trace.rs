//! Le crochet ne laisse aucune trace des touches, n'alloue rien, et rend la main aussitôt.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::hint::black_box;
use std::io;
use std::path::Path;
use std::time::Instant;

use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW};

use super::super::boucle::{self, Minuterie, Signal};
use super::super::juger::Modificateurs;
use super::super::rappel::{Brut, E, Etat, Systeme, recevoir};
use super::super::reel::Windows;
use super::WIN;

/// L'allocateur ordinaire, qui compte par fil. Il sert à tous les essais de ce paquet.
struct Compteur;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: tout est confié à l'allocateur du système ; le compteur du fil n'alloue pas et n'a rien à détruire.
unsafe impl GlobalAlloc for Compteur {
    unsafe fn alloc(&self, forme: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: arguments reçus tels quels.
        unsafe { System.alloc(forme) }
    }

    unsafe fn dealloc(&self, place: *mut u8, forme: Layout) {
        // SAFETY: arguments reçus tels quels.
        unsafe { System.dealloc(place, forme) }
    }

    unsafe fn alloc_zeroed(&self, forme: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: arguments reçus tels quels.
        unsafe { System.alloc_zeroed(forme) }
    }

    unsafe fn realloc(&self, place: *mut u8, forme: Layout, taille: usize) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: arguments reçus tels quels.
        unsafe { System.realloc(place, forme, taille) }
    }
}

#[global_allocator]
static COMPTEUR: Compteur = Compteur;

fn allocations(geste: impl FnOnce()) -> u64 {
    let avant = ALLOCATIONS.get();
    geste();
    ALLOCATIONS.get() - avant
}

/// Les lectures du vrai Windows, dont la touche Windows est dite tenue ou non au choix de l'essai. Rien ne s'écrit ni
/// ne se pose, et l'état réel des touches, lu pour son coût, est jeté.
struct Lectures {
    tenues: Cell<Modificateurs>,
}

impl Systeme for Lectures {
    fn poser(&self) -> io::Result<()> {
        unreachable!()
    }
    fn retirer(&self) {
        unreachable!()
    }
    fn restant(&self) -> Option<Signal> {
        unreachable!()
    }
    fn envoyer_la_touche_neutre(&self) {
        unreachable!()
    }
    fn tenues(&self) -> Modificateurs {
        black_box(Windows.tenues());
        self.tenues.get()
    }
    fn exe_de_devant(&self, place: &mut [u16]) -> usize {
        black_box(Windows.exe_de_devant(place));
        0
    }
    fn maintenant(&self) -> u32 {
        Windows.maintenant()
    }
    fn poster(&self, signal: Signal) -> bool {
        Windows.poster(signal)
    }
    fn armer(&self, minuterie: Minuterie, ms: u32) -> bool {
        Windows.armer(minuterie, ms)
    }
    fn desarmer(&self, minuterie: Minuterie) {
        Windows.desarmer(minuterie);
    }
}

fn evenement(touche: u32, relachement: bool) -> Brut {
    Brut {
        touche,
        relachement,
        simule: false,
        heure: Windows.maintenant(),
    }
}

/// Vide la file du fil, et dit combien de messages y étaient.
fn vider_la_file() -> usize {
    let mut message = MSG::default();
    let mut nombre = 0;
    // SAFETY: structure locale, messages de ce fil.
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        nombre += 1;
    }
    nombre
}

fn etats(etat: &Etat) -> [bool; 3] {
    [etat.avale.get(), etat.releve.get(), etat.en_panne.get()]
}

#[test]
fn aucune_autre_touche_ne_laisse_de_trace() {
    boucle::ouvrir_la_file();
    let lectures = Lectures {
        tenues: Cell::new(WIN),
    };
    let etat = Etat::nouveau();
    // Les deux états de départ : rien, puis pendant qu'un E avalé est tenu.
    for avale in [false, true] {
        etat.avale.set(avale);
        let mut avalees = 0_u32;
        let allouees = allocations(|| {
            for n in 0..500_000_u32 {
                // Tous les codes sauf E, appui puis relâchement.
                let touche = (n / 2) % 254 + 1;
                let touche = if touche == E { 0x41 } else { touche };
                avalees += u32::from(recevoir(&etat, &lectures, &evenement(touche, n % 2 == 1)));
            }
        });
        assert_eq!((allouees, avalees), (0, 0));
        assert_eq!(etats(&etat), [avale, false, false]);
        assert_eq!(vider_la_file(), 0, "aucun message");
    }
}

/// Les vrais appels à Windows du rappel compris : devant, minuterie, message.
#[test]
fn win_e_n_alloue_rien_non_plus() {
    boucle::ouvrir_la_file();
    let lectures = Lectures {
        tenues: Cell::new(WIN),
    };
    let etat = Etat::nouveau();
    let mut avales = 0;
    let allouees = allocations(|| {
        for _ in 0..200 {
            for relachement in [false, false, true] {
                let brut = evenement(E, relachement);
                avales += u32::from(recevoir(&etat, &lectures, &brut));
            }
        }
    });
    assert_eq!((allouees, avales), (0, 600));
    assert_eq!(vider_la_file(), 200, "une demande par Win+E");
}

/// Le compteur compte : sans cela, les deux essais d'avant ne prouveraient rien.
#[test]
fn le_compteur_voit_une_allocation() {
    assert_eq!(
        allocations(|| {
            black_box(Box::new(1));
        }),
        1
    );
}

/// Le code du module, sans ses essais ni ses commentaires, fichier par fichier.
fn sources() -> Vec<(String, String)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut fichiers = vec![src.join("win_e.rs")];
    for entree in fs::read_dir(src.join("win_e")).unwrap() {
        let chemin = entree.unwrap().path();
        if chemin.is_file() && !chemin.ends_with("tests.rs") {
            fichiers.push(chemin);
        }
    }
    assert!(fichiers.len() >= 6, "{fichiers:?}");
    fichiers
        .iter()
        .map(|chemin| {
            let texte = fs::read_to_string(chemin).unwrap();
            let code: Vec<&str> = texte
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .collect();
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            (nom, code.join("\n"))
        })
        .collect()
}

#[test]
fn les_sources_ne_gardent_ni_ne_disent_aucune_touche() {
    let sources = sources();
    let code = |nom: &str| &sources.iter().find(|(n, _)| n == nom).unwrap().1;
    let compte = |texte: &str| -> usize {
        sources
            .iter()
            .map(|(_, code)| code.matches(texte).count())
            .sum()
    };

    // Le code d'une touche entre par un seul endroit, et ne sert qu'à une comparaison avec E.
    assert_eq!(compte("vkCode"), 1);
    assert_eq!(compte("touche: evenement.vkCode"), 1);
    assert_eq!(compte(".touche"), 1);
    assert_eq!(compte("brut.touche != E"), 1);
    for autre in [
        "scanCode",
        "dwExtraInfo",
        "GetKeyboardState",
        "GetKeyNameText",
        "ToUnicode",
    ] {
        assert_eq!(compte(autre), 0, "{autre}");
    }

    // Rien de ce qui voit passer une touche ne sait écrire, ni où que ce soit, ni dans une panique.
    for nom in ["rappel.rs", "juger.rs", "reel.rs", "boucle.rs"] {
        for interdit in [
            "signaler",
            "appeler",
            "format!",
            "format_args",
            "print",
            "write",
            "log::",
            "trace",
            "dbg!",
            "fs::",
            "File::",
            "expect(",
            "unwrap()",
            "assert_",
            "static mut",
            "Mutex",
            "Vec",
            "String",
        ] {
            assert!(!code(nom).contains(interdit), "{interdit} dans {nom}");
        }
        for ligne in code(nom).lines().filter(|l| l.contains("panic!(")) {
            assert!(!ligne.contains('{'), "{nom} : {ligne}");
        }
    }
    let rappel = code("rappel.rs");
    assert!(!rappel.contains("Debug"), "un événement ne s'écrit pas");
    assert!(!code("juger.rs").contains("Debug"));

    // Tout ce qui se garde est un oui ou un non : trois en tout, dont un seul parle d'une touche.
    let etat = rappel.split("struct Etat {").nth(1).unwrap();
    let champs: Vec<&str> = etat
        .split('}')
        .next()
        .unwrap()
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    assert_eq!(champs.len(), 3, "{champs:?}");
    assert!(
        champs.iter().all(|c| c.ends_with(": Cell<bool>")),
        "{champs:?}"
    );
    // Et rien ne se garde ailleurs : l'état, le crochet, les numéros des minuteries, l'accord des essais.
    assert_eq!(
        compte("static "),
        4,
        "une variable statique de plus ou de moins : vérifier qu'elle ne garde rien d'une touche, puis corriger ce nombre et la liste ci-dessus"
    );
}

/// Le coût de la décision par événement, vraies lectures de Windows comprises ; sans le passage de Windows d'un fil à
/// l'autre, qui ne se mesure qu'avec un vrai crochet. En `--release` :
/// `cargo test -p recif-sys --release -j 1 --lib -- --ignored --nocapture mesure_du_rappel`
#[test]
#[ignore = "une mesure, à lancer seule en --release"]
fn mesure_du_rappel() {
    boucle::ouvrir_la_file();
    let lectures = Lectures {
        tenues: Cell::new(WIN),
    };
    let etat = Etat::nouveau();
    let mesurer = |nom: &str, tours: usize, touche: u32, avant: &dyn Fn()| {
        let mut durees = Vec::with_capacity(tours);
        for n in 0..tours {
            avant();
            let brut = evenement(touche, touche != E && n % 2 == 1);
            let debut = Instant::now();
            black_box(recevoir(&etat, &lectures, black_box(&brut)));
            durees.push(debut.elapsed().as_nanos());
            if touche == E {
                vider_la_file();
            }
        }
        durees.sort_unstable();
        let rang = |pour_mille: usize| durees[(tours * pour_mille / 1000).min(tours - 1)];
        println!(
            "{nom} : médiane {} ns, 99e centile {} ns, 99,9e {} ns, pire {} ns ({tours} fois)",
            rang(500),
            rang(990),
            rang(999),
            durees[tours - 1]
        );
        rang(990)
    };
    let ordinaire = mesurer("Touche ordinaire", 1_000_000, 0x41, &|| {});
    lectures.tenues.set(super::RIEN);
    mesurer("E seule", 100_000, E, &|| {});
    lectures.tenues.set(WIN);
    let win_e = mesurer("Win+E", 10_000, E, &|| etat.avale.set(false));
    assert!(ordinaire < 50_000, "objectif : 0,05 ms");
    assert!(win_e < 2_000_000, "objectif : 2 ms");
}
