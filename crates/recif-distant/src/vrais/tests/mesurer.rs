//! Les débits et le coût de chaque geste chez un vrai hôte, à la main, face aux outils d'OpenSSH et d'Android dans les mêmes conditions.
//! Tout se passe dans le dossier neuf d'un [`Chantier`], sous des noms sans genre : la galerie d'un téléphone n'en montre rien.

use std::io::Cursor;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use recif_core::distant::{Voulu, nom_provisoire};

use super::ecrire::{Chantier, accord, jeton};
use super::*;
use crate::{Efface, FICHIERS_MAX, Petit, Sort};

const PASSAGES: usize = 3;
const PETITS: usize = 60;
const TAILLE_D_UN_PETIT: usize = 2_000;

/// Des octets que rien ne comprime.
fn au_hasard(combien: usize) -> Vec<u8> {
    let mut graine = 0x9E37_79B9_7F4A_7C15_u64;
    let mut octets = Vec::with_capacity(combien + 8);
    while octets.len() < combien {
        graine ^= graine << 13;
        graine ^= graine >> 7;
        graine ^= graine << 17;
        octets.extend(graine.to_le_bytes());
    }
    octets.truncate(combien);
    octets
}

fn debit(octets: usize, duree: Duration) -> String {
    format!("{:.1} Mo/s", octets as f64 / duree.as_secs_f64() / 1e6)
}

fn en_ms(duree: Duration, par: usize) -> String {
    format!("{:.1} ms", duree.as_secs_f64() * 1e3 / par as f64)
}

/// Le gros fichier dans les deux sens, puis de petits, geste par geste. `temoin` : de quoi envoyer un dossier de ce PC par l'outil de
/// l'hôte ; il dit s'il a réussi.
fn mesurer(essai: &HoteDEssai, ou: &str, gros: usize, temoin: &dyn Fn(&Path, &str) -> bool) {
    let chantier = Chantier::ouvrir(essai, essai.hote(), ou);
    let (j, voulu) = (
        jeton(),
        Voulu {
            modifie: Some(1_700_000_000),
            droits: None,
        },
    );
    let mut s = essai.ouvrir(essai.hote(), &j).unwrap();
    let libre = match essai.hote() {
        Hote::Serveur(_) => s.place(&chantier.dossier, &j).unwrap().map(|p| p.libre),
        Hote::Telephone(_) => essai.place_du_telephone(ou),
        Hote::Multimedia(_) => None,
    };
    // Les envois du témoin restent jusqu'à la fin.
    assert!(
        libre.is_some_and(|libre| libre >= 10 * gros as u64),
        "pas assez de place"
    );
    let octets = au_hasard(gros);

    let debut = Instant::now();
    for _ in 0..20 {
        s.etat(&chantier.dossier, &j).unwrap();
    }
    println!("un état : {}", en_ms(debut.elapsed(), 20));

    for n in 0..PASSAGES {
        let p = chantier.joindre(&nom_provisoire(n as u64).affiche());
        let f = chantier.joindre(&format!("gros-{n}"));
        let debut = Instant::now();
        let mut verse = Duration::ZERO;
        s.ecrire_provisoire(
            &p,
            &mut Cursor::new(&octets),
            gros as u64,
            &voulu,
            &j,
            &mut |_| {
                verse = debut.elapsed();
            },
        )
        .unwrap();
        let ecrit = debut.elapsed();
        s.mettre_en_place(&p, &f, &j).unwrap();
        println!(
            "envoi : {} en tout ; versé en {verse:.2?}, vérifié en {:.2?}, placé en {:.2?}",
            debit(gros, debut.elapsed()),
            ecrit - verse,
            debut.elapsed() - ecrit
        );
        let (debut, mut lus) = (Instant::now(), 0);
        s.lire(&f, None, &j, &mut |bloc| {
            lus += bloc.len();
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(lus, gros);
        println!("lecture : {}", debit(gros, debut.elapsed()));
        s.supprimer_fichier(&f, &j).unwrap();
    }

    let petit = &octets[..TAILLE_D_UN_PETIT];
    let (mut ecrits, mut places) = (Duration::ZERO, Duration::ZERO);
    for n in 0..PETITS {
        let p = chantier.joindre(&nom_provisoire(n as u64).affiche());
        let f = chantier.joindre(&format!("petit-{n}"));
        let debut = Instant::now();
        s.ecrire_provisoire(
            &p,
            &mut &petit[..],
            petit.len() as u64,
            &voulu,
            &j,
            &mut |_| {},
        )
        .unwrap();
        ecrits += debut.elapsed();
        let debut = Instant::now();
        s.mettre_en_place(&p, &f, &j).unwrap();
        places += debut.elapsed();
    }
    println!(
        "un petit : écrit en {}, placé en {}",
        en_ms(ecrits, PETITS),
        en_ms(places, PETITS)
    );
    let debut = Instant::now();
    for n in 0..PETITS {
        let f = chantier.joindre(&format!("petit-{n}"));
        s.supprimer_fichier(&f, &j).unwrap();
    }
    println!(
        "un petit, supprimé seul : {}",
        en_ms(debut.elapsed(), PETITS)
    );

    for n in 0..PASSAGES {
        let petits = (0..FICHIERS_MAX).map(|rang| Petit {
            provisoire: chantier.joindre(&nom_provisoire(rang as u64).affiche()),
            arrivee: chantier.joindre(&format!("ensemble-{n}-{rang}")),
            octets: petit.to_vec(),
            voulu,
        });
        let petits: Vec<_> = petits.collect();
        let debut = Instant::now();
        let (sorts, fait) = s.envoyer_ensemble(&petits, &j);
        let duree = debut.elapsed();
        assert!(
            fait.is_ok() && sorts.iter().all(|sort| matches!(sort, Sort::La { .. })),
            "{sorts:?}"
        );
        println!(
            "un petit, dans un ensemble : {} ({duree:.2?})",
            en_ms(duree, FICHIERS_MAX)
        );
        let arrivees: Vec<_> = petits.iter().map(|petit| &petit.arrivee).collect();
        let debut = Instant::now();
        for lot in arrivees.chunks(s.suppressions_a_la_fois()) {
            let (sorts, fait) = s.supprimer_fichiers(lot, None, &j);
            assert!(
                fait.is_ok() && sorts.iter().all(|sort| *sort == Efface::Parti),
                "{sorts:?}"
            );
        }
        let duree = debut.elapsed();
        println!(
            "un petit, supprimé par lots : {} ({duree:.2?})",
            en_ms(duree, FICHIERS_MAX)
        );
    }

    let ici = tempfile::tempdir().unwrap();
    let (un, tous) = (ici.path().join("un"), ici.path().join("tous"));
    for dossier in [&un, &tous] {
        std::fs::create_dir(dossier).unwrap();
    }
    std::fs::write(un.join("gros"), &octets).unwrap();
    for n in 0..PETITS {
        std::fs::write(tous.join(format!("petit-{n}")), petit).unwrap();
    }
    for n in 0..PASSAGES {
        for (dossier, dit) in [(&un, "gros"), (&tous, "petits")] {
            let la = chantier.joindre(&format!("temoin-{dit}-{n}"));
            let debut = Instant::now();
            assert!(temoin(dossier, &la.affiche()), "le témoin a échoué");
            let duree = debut.elapsed();
            match dit {
                "gros" => println!("témoin : {} ({duree:.2?})", debit(gros, duree)),
                _ => println!("témoin, un petit : {} ({duree:.2?})", en_ms(duree, PETITS)),
            }
        }
    }
}

fn reussit(commande: &mut Command) -> bool {
    let commande = commande.stdin(Stdio::null()).stdout(Stdio::null());
    commande.stderr(Stdio::null()).status().unwrap().success()
}

/// `RECIF_ESSAI_ECRIRE_SERVEUR`, comme les autres essais. Le témoin est le `scp.exe` de Windows, sur les mêmes réglages.
#[test]
#[ignore = "ÉCRIT chez un vrai serveur : à lancer à la main, avec l'accord de l'utilisateur"]
fn un_vrai_serveur_se_mesure() {
    let Some(alias) = accord("RECIF_ESSAI_ECRIRE_SERVEUR") else {
        return;
    };
    let ici = tempfile::tempdir().unwrap();
    let essai = HoteDEssai::serveur(&alias, ici.path()).unwrap();
    let scp = recif_sys::dossiers::systeme()
        .unwrap()
        .join(r"OpenSSH\scp.exe");
    mesurer(&essai, "/tmp", 100_000_000, &|dossier, la| {
        let mut commande = Command::new(&scp);
        commande.arg("-F").arg(ici.path().join("config"));
        for option in [
            "BatchMode=yes",
            "StrictHostKeyChecking=yes",
            "UpdateHostKeys=no",
        ] {
            commande.args(["-o", option]);
        }
        reussit(
            commande
                .arg("-pr")
                .arg(dossier)
                .arg(format!("{alias}:{la}")),
        )
    });
}

/// `RECIF_ESSAI_ECRIRE_TELEPHONE`, comme les autres essais. `RECIF_ESSAI_ADB` : l'`adb.exe` qui a démarré le serveur en place, pour
/// témoin ; d'une autre version, il l'arrêterait.
#[test]
#[ignore = "ÉCRIT chez un vrai téléphone : à lancer à la main, avec l'accord de l'utilisateur"]
fn un_vrai_telephone_se_mesure() {
    let Some(numero) = accord("RECIF_ESSAI_ECRIRE_TELEPHONE") else {
        return;
    };
    let Some(adb) = accord("RECIF_ESSAI_ADB") else {
        return;
    };
    let ici = tempfile::tempdir().unwrap();
    let essai = HoteDEssai::telephone(&numero, ici.path()).unwrap();
    mesurer(&essai, "/sdcard/Download", 100_000_000, &|dossier, la| {
        let mut commande = Command::new(&adb);
        commande
            .args(["-s", &numero, "push", "-Z"])
            .arg(dossier)
            .arg(la);
        reussit(&mut commande)
    });
}
