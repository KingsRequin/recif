//! Compresser et extraire, de nombreux petits fichiers puis un gros, à côté du `tar.exe` de Windows ; puis l'arrêt.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use recif_sys::operations::{Annulation, Demande};
use recif_sys::systeme::memoire_privee;

use super::{Atelier, Rendu, chronometrer, passes, remplir, texte_ms};
use crate::journal::{decimale, mo};

const PETIT: usize = 4096;
const GROS: u64 = 1 << 30;
/// Un programme de console n'en montre pas.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// La cadence du relevé de la mémoire, et de ce qui arrive encore après un arrêt.
const RELEVE: Duration = Duration::from_millis(2);

pub fn mesurer(atelier: &Atelier) -> Rendu {
    let petits = atelier.dossier("petits")?;
    remplir(&petits, atelier.nombre, true, |rang| bloc(rang as u64))?;
    let gros = atelier.dossier("gros")?;
    let octets = match atelier.entier {
        true => GROS,
        false => atelier.gros.unwrap_or((atelier.nombre * PETIT) as u64),
    };
    let mut fichier = BufWriter::new(File::create(gros.join("gros.bin"))?);
    for rang in 0..octets / PETIT as u64 {
        fichier.write_all(&bloc(rang))?;
    }
    fichier.into_inner()?.sync_all()?;
    let total = (atelier.nombre * PETIT) as u64;
    for (quoi, source, octets) in [
        ("petits fichiers", petits, total),
        ("un gros fichier", gros, octets),
    ] {
        une_source(atelier, quoi, &source, octets)?;
    }
    Ok(())
}

/// Un bloc dont la moitié ne se compresse pas, différent pour chaque `graine`.
fn bloc(graine: u64) -> Vec<u8> {
    let mut etat = (graine + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let hasard = (0..PETIT / 16).flat_map(|_| {
        etat ^= etat << 13;
        etat ^= etat >> 7;
        etat ^= etat << 17;
        etat.to_le_bytes()
    });
    let mut bloc: Vec<u8> = hasard.collect();
    bloc.extend(
        b"Un texte ordinaire, qui revient. "
            .iter()
            .cycle()
            .take(PETIT / 2),
    );
    bloc
}

fn une_source(atelier: &Atelier, quoi: &str, source: &Path, octets: u64) -> Rendu {
    let zip = atelier.racine.join(format!(
        "{}.zip",
        source.file_name().unwrap_or_default().display()
    ));
    let compresser = || Demande::Compresser {
        sources: vec![source.to_path_buf()],
        archive: zip.clone(),
    };
    let mut pointe = 0;
    let compression = passes(|_| {
        if zip.exists() {
            fs::remove_file(&zip)?;
        }
        let (duree, bilan) =
            chronometrer(|| au_plus_haut(&mut pointe, || atelier.faire(compresser())));
        bilan.map(|_| duree)
    })?;
    atelier.dire(format_args!(
        "{quoi}, {} : compresser {compression}, zip de {}, mémoire {} de plus",
        mo(Some(octets)),
        mo(fs::metadata(&zip).ok().map(|m| m.len())),
        mo(Some(pointe))
    ));

    let mut pointe = 0;
    // L'un après l'autre à chaque passage : ce qui dérange le PC les touche tous les deux.
    let mut par_tar = Vec::new();
    let extraction = passes(|_| {
        let sortie = atelier.dossier("sortie")?;
        let demande = Demande::Extraire {
            archive: zip.clone(),
            dossier: sortie.clone(),
        };
        let (duree, bilan) = chronometrer(|| au_plus_haut(&mut pointe, || atelier.faire(demande)));
        bilan?;
        fs::remove_dir_all(&sortie)?;
        if atelier.entier {
            let sortie = atelier.dossier("sortie")?;
            par_tar.push(extraire_par_tar(&zip, &sortie)?);
            fs::remove_dir_all(&sortie)?;
        }
        Ok(duree)
    })?;
    atelier.dire(format_args!(
        "{quoi} : extraire {extraction}, mémoire {} de plus",
        mo(Some(pointe))
    ));
    if atelier.entier {
        let mut durees = par_tar.into_iter();
        let par_tar = passes(|_| Ok(durees.next().unwrap_or_default()))?;
        let rapport = extraction.mediane().as_secs_f64() / par_tar.mediane().as_secs_f64();
        atelier.dire(format_args!(
            "{quoi} : tar.exe {par_tar}, Récif met {} fois son temps",
            decimale(rapport, 2)
        ));
    }

    let sortie = atelier.racine.join("sortie");
    let arrets = [
        (
            "la compression",
            Demande::Compresser {
                sources: vec![source.to_path_buf()],
                archive: sortie.join("arret.zip"),
            },
        ),
        (
            "l'extraction",
            Demande::Extraire {
                archive: zip,
                dossier: sortie.clone(),
            },
        ),
    ];
    for (geste, demande) in arrets {
        fs::create_dir(&sortie)?;
        let arret = arreter(atelier, demande, &sortie)?;
        let vide = fs::read_dir(&sortie)?.next().is_none();
        fs::remove_dir_all(&sortie)?;
        let Some(arret) = arret else {
            atelier.dire(format_args!("{quoi} : {geste} a fini avant son arrêt"));
            continue;
        };
        if !vide {
            return Err(format!("{quoi} : {geste}, arrêtée, a laissé quelque chose").into());
        }
        atelier.dire(format_args!(
            "{quoi} : {geste} arrêtée à mi-chemin, plus rien n'arrive après {} (regardé toutes les {} au plus), tout est effacé après {}",
            texte_ms(arret.derniere_arrivee),
            texte_ms(arret.regard),
            texte_ms(arret.fin),
        ));
    }
    Ok(())
}

/// Fait `travail`, et porte `pointe` à la mémoire privée qu'il a prise en plus, au plus haut.
fn au_plus_haut<T>(pointe: &mut u64, travail: impl FnOnce() -> T) -> T {
    let avant = memoire_privee().unwrap_or(0);
    let fini = AtomicBool::new(false);
    thread::scope(|portee| {
        let releve = portee.spawn(|| {
            let mut haut = avant;
            while !fini.load(Ordering::Acquire) {
                haut = haut.max(memoire_privee().unwrap_or(0));
                thread::sleep(RELEVE);
            }
            haut
        });
        let rendu = travail();
        fini.store(true, Ordering::Release);
        *pointe = (*pointe).max(releve.join().unwrap_or(avant) - avant);
        rendu
    })
}

fn extraire_par_tar(zip: &Path, sortie: &Path) -> Rendu<Duration> {
    let windows = std::env::var_os("SystemRoot").ok_or("SystemRoot absent")?;
    let tar = PathBuf::from(windows).join(r"System32\tar.exe");
    let mut commande = Command::new(tar);
    commande.arg("-xf").arg(zip).arg("-C").arg(sortie);
    commande
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let (duree, statut) = chronometrer(|| commande.status());
    match statut?.success() {
        true => Ok(duree),
        false => Err("tar.exe a échoué".into()),
    }
}

/// Du geste d'arrêt à la dernière arrivée dans le dossier, puis à la fin de l'opération.
struct Arret {
    derniere_arrivee: Duration,
    /// Le temps que prend, au plus, un regard sur le dossier.
    regard: Duration,
    fin: Duration,
}

/// Mène `demande`, qui écrit dans `sortie`, et l'arrête à la moitié. `None` si elle a fini avant.
fn arreter(atelier: &Atelier, demande: Demande, sortie: &Path) -> Rendu<Option<Arret>> {
    let annulation = Annulation::new();
    let mut geste = None;
    let fini = AtomicBool::new(false);
    let (bilan, (derniere, regard), fin) = thread::scope(|portee| {
        let releve = portee.spawn(|| {
            let (mut place, mut derniere, mut regard) = (None, None, Duration::ZERO);
            while !fini.load(Ordering::Acquire) {
                if annulation.est_levee() {
                    let (duree, maintenant) = chronometrer(|| place_prise(sortie));
                    regard = regard.max(duree + RELEVE);
                    if place.is_some_and(|avant| maintenant > avant) {
                        derniere = Some(Instant::now());
                    }
                    place = Some(maintenant);
                }
                thread::sleep(RELEVE);
            }
            (derniere, regard)
        });
        let bilan = atelier.mener(demande, &annulation, |part| {
            if geste.is_none() && part >= 0.5 {
                geste = Some(Instant::now());
                annulation.annuler();
            }
        });
        let fin = Instant::now();
        fini.store(true, Ordering::Release);
        (bilan, releve.join().unwrap_or_default(), fin)
    });
    let bilan = bilan?;
    let Some(geste) = geste.filter(|_| bilan.annulee) else {
        return Ok(None);
    };
    Ok(Some(Arret {
        derniere_arrivee: derniere.map_or(Duration::ZERO, |d| d.saturating_duration_since(geste)),
        regard,
        fin: fin - geste,
    }))
}

/// Combien d'éléments et d'octets sont sous `dossier`, provisoires compris.
fn place_prise(dossier: &Path) -> u64 {
    let Ok(entrees) = fs::read_dir(dossier) else {
        return 0;
    };
    let mut place = 0;
    for entree in entrees.flatten() {
        place += 1;
        match entree.metadata() {
            Ok(m) if m.is_dir() => place += place_prise(&entree.path()),
            Ok(m) => place += m.len(),
            Err(_) => {}
        }
    }
    place
}
