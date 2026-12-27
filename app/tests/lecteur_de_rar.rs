//! Le vrai processus des RAR : `recif.exe` relancé avec son argument (R1705), sous sa limite de mémoire.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use recif_apercu::archives::enfant::{ARGUMENT, lire_par_un_enfant};
use recif_apercu::archives::{EchecDExtraction, Entete, Puits, Secret};
use recif_apercu::processus::{Controle, Lancer, Processus};
use recif_core::apercu::Jeton;
use recif_core::extraction::{Borne, Bornes};
use recif_sys::enfant::{Enfant, lancer_borne};

struct Recif(Enfant);

impl Controle for Recif {
    fn numero(&self) -> u32 {
        self.0.numero()
    }

    fn tuer(&self) {
        self.0.tuer();
    }

    fn fini(&self) -> bool {
        self.0.fini()
    }

    fn code_de_fin(&self) -> Option<u32> {
        self.0.code_de_fin(Duration::from_secs(1))
    }

    fn memoire(&self) -> Option<u64> {
        self.0.memoire()
    }
}

fn recif(memoire: usize) -> Lancer {
    Box::new(move || -> io::Result<Processus> {
        let exe = PathBuf::from(env!("CARGO_BIN_EXE_recif"));
        let lance = lancer_borne(&exe, &[OsString::from(ARGUMENT)], Some(memoire))?;
        Ok(Processus {
            entree: Box::new(lance.entree),
            sortie: Box::new(lance.sortie),
            controle: Arc::new(Recif(lance.enfant)),
        })
    })
}

#[derive(Default)]
struct Recu(Vec<(String, Vec<u8>)>);

impl Puits for Recu {
    fn annoncer(&mut self, _octets: u64) {}

    fn entree(&mut self, entete: &Entete) -> Result<(), EchecDExtraction> {
        self.0.push((entete.nom.clone(), Vec::new()));
        Ok(())
    }

    fn octets(&mut self, octets: &[u8]) -> Result<(), EchecDExtraction> {
        self.0.last_mut().unwrap().1.extend(octets);
        Ok(())
    }

    fn jeter(&mut self, _octets: u64) -> Result<(), EchecDExtraction> {
        Ok(())
    }

    fn fin_incertaine(&mut self) {}
}

fn lire(rar: &Path, memoire: usize, dictionnaire_kio: u32) -> (Result<(), EchecDExtraction>, Recu) {
    let mut recu = Recu::default();
    let lue = lire_par_un_enfant(
        &recif(memoire),
        rar,
        &Secret::default(),
        dictionnaire_kio,
        &Jeton::new(Arc::default(), 0),
        &mut recu,
    );
    (lue, recu)
}

fn version() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/recif-apercu/tests/donnees/version.rar")
}

/// Ce qu'une extraction admet pour un dictionnaire, en Kio, et la mémoire de son enfant, en octets.
fn admises() -> (u32, usize) {
    let dictionnaire_kio = Bornes::pour(u64::MAX).memoire_kio;
    (
        dictionnaire_kio,
        ((dictionnaire_kio as usize) << 10) + (512 << 20),
    )
}

#[test]
fn recif_lit_un_rar_dans_un_enfant() {
    let (dictionnaire_kio, memoire) = admises();
    let (lue, recu) = lire(&version(), memoire, dictionnaire_kio);
    assert_eq!(lue, Ok(()));
    assert_eq!(recu.0, [("VERSION".to_owned(), b"unrar-0.4.0".to_vec())]);
}

/// Pas même de quoi naître : Récif le dit, et continue.
#[test]
fn un_enfant_mort_ne_fait_pas_tomber_recif() {
    let (lue, recu) = lire(&version(), 1 << 16, admises().0);
    assert!(matches!(lue, Err(EchecDExtraction::Disque(_))), "{lue:?}");
    assert!(recu.0.is_empty());
}

fn crc32(octets: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for octet in octets {
        crc ^= u32::from(*octet);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0_u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// Un bloc de RAR5 : sa somme, sa longueur, puis `corps`.
fn bloc(corps: &[u8]) -> Vec<u8> {
    let mut suite = vec![corps.len() as u8];
    suite.extend(corps);
    [&crc32(&suite).to_le_bytes()[..], &suite].concat()
}

/// Un RAR5 d'un seul fichier, aux données sans queue ni tête, qui demande un dictionnaire de 128 Kio × 2^`puissance`.
fn gourmand(puissance: u8) -> Vec<u8> {
    const DONNEES: [u8; 16] = [0x5A; 16];
    let fichier = [
        // Fichier, suivi de ses données : 16 octets.
        &[2, 2, 16, 0][..],
        // 100 octets annoncés, sans attribut ; méthode 1, et le dictionnaire.
        &[100, 0, 0x80, puissance << 3 | 1],
        // Windows, « a ».
        &[0, 1, b'a'],
    ]
    .concat();
    [
        b"Rar!\x1A\x07\x01\x00".to_vec(),
        bloc(&[1, 0, 0]),
        bloc(&fichier),
        DONNEES.to_vec(),
        bloc(&[5, 0, 0]),
    ]
    .concat()
}

/// Un dictionnaire que rien n'a refusé avant lui ne reçoit pas sa mémoire : l'enfant le dit, au lieu d'en priver le PC.
#[test]
fn un_dictionnaire_demesure_n_a_pas_sa_memoire() {
    let dossier = tempfile::tempdir().unwrap();
    let rar = dossier.path().join("a.rar");
    // 1 Gio.
    fs::write(&rar, gourmand(13)).unwrap();
    // Refusé d'avance, sans la limite.
    let (lue, _) = lire(&rar, usize::MAX >> 1, admises().0);
    assert_eq!(lue, Err(Borne::Memoire.into()));
    // Accepté d'avance : la limite seule l'arrête.
    let (lue, recu) = lire(&rar, 256 << 20, 4 << 20);
    assert_eq!(lue, Err(Borne::Memoire.into()));
    assert!(recu.0.iter().all(|(_, octets)| octets.is_empty()));
    // 256 Mio, admis : la limite laisse l'enfant lire, et trouver l'archive abîmée.
    fs::write(&rar, gourmand(11)).unwrap();
    let (dictionnaire_kio, memoire) = admises();
    let (lue, _) = lire(&rar, memoire, dictionnaire_kio);
    assert_eq!(lue, Err(EchecDExtraction::Abime));
}
