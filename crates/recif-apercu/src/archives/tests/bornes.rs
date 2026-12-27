//! Les archives hostiles ou démesurées : rien ne s'alloue d'après une annonce.

use super::fabriques::{ZipBrut, blocs, entete_tar, zip_brut};
use super::*;

/// Un zip qui annonce des milliards d'entrées dans quelques octets.
#[test]
fn un_nombre_d_entrees_absurde_est_refuse() {
    let entrees = [ZipBrut::new(b"a.txt", 1)];
    let octets = zip_brut(&entrees, 4_000_000_000);
    assert_eq!(listee("a.zip", &octets), Err(Echec::Illisible));
}

/// Des tailles annoncées énormes se totalisent sans déborder.
#[test]
fn des_tailles_absurdes_ne_debordent_pas() {
    let un = entete_tar(b"a", b'0', u64::MAX - 1_000);
    let deux = entete_tar(b"b", b'0', u64::MAX - 1_000);
    let liste = listee("a.tar", &[un, deux].concat()).unwrap();
    assert_eq!(liste.entrees.len(), 1);
    assert_eq!(liste.total, None);
}

/// Un dictionnaire xz de 4 Gio, une fenêtre zstd de 2 Gio : refusés avant d'être réservés.
#[test]
fn un_dictionnaire_demesure_est_refuse() {
    let mut octets = xz(&tar(&EXEMPLE));
    // En-tête de flux (12 octets), puis celui du bloc : taille, drapeaux, filtre 0x21, taille de
    // ses propriétés, propriétés (la taille du dictionnaire), remplissage, CRC32.
    let entete = 12..12 + (octets[12] as usize + 1) * 4;
    let filtre = octets[entete.clone()]
        .windows(2)
        .position(|o| o == [0x21, 1])
        .unwrap();
    octets[12 + filtre + 2] = 40;
    let mut crc = flate2::Crc::new();
    crc.update(&octets[entete.start..entete.end - 4]);
    octets[entete.end - 4..entete.end].copy_from_slice(&crc.sum().to_le_bytes());
    assert_eq!(listee("a.tar.xz", &octets), Err(Echec::TropGros));

    // Magique, descripteur sans taille ni segment unique, fenêtre 2^(10+21), un bloc vide.
    let octets = [0x28, 0xB5, 0x2F, 0xFD, 0x00, 21 << 3, 0x01, 0, 0];
    assert_eq!(listee("a.tar.zst", &octets), Err(Echec::TropGros));
}

/// Un nom long de tar qui annonce un gigaoctet n'est pas lu en mémoire.
#[test]
fn un_nom_long_demesure_arrete_la_lecture() {
    let octets = [
        entete_tar(b"a.txt", b'0', 0),
        entete_tar(b"././@LongLink", b'L', 1 << 30),
        blocs(&[b'n'; 4_096]),
    ]
    .concat();
    let liste = listee("a.tar", &octets).unwrap();
    assert_eq!(liste.entrees, [fichier("a.txt", 0)]);
    assert_eq!(liste.total, None);
}

/// Au-delà des octets décompressés permis, un tar compressé se coupe ; un tar nu, jamais.
#[test]
fn un_tar_compresse_se_coupe_aux_octets_lus() {
    let brut = tar(&[
        ("un.bin", 600_000),
        ("deux.bin", 600_000),
        ("trois.bin", 10),
    ]);
    for (nom, octets) in [
        ("a.tar.gz", gz(&brut)),
        ("a.tar.xz", xz(&brut)),
        ("a.tar.zst", zst(&brut)),
    ] {
        let posee = poser(nom, &octets);
        let bornee = |octets| lister_borne(&posee.chemin, &jeton(), octets).unwrap();
        let coupee = bornee(1_000_000);
        assert_eq!(coupee.entrees.len(), 2, "{nom}");
        assert_eq!((coupee.total, coupee.taille_totale), (None, None), "{nom}");
        assert_eq!(bornee(2_000_000).total, Some(3), "{nom}");
    }
    let posee = poser("a.tar", &brut);
    let nue = lister_borne(&posee.chemin, &jeton(), 1_000).unwrap();
    assert_eq!(nue.total, Some(3));
}

/// Le jeton se consulte aussi pendant qu'un gros fichier se décompresse, pas seulement entre
/// deux entrées.
#[test]
fn une_decompression_s_arrete_avec_le_jeton() {
    struct Compteur {
        lus: u64,
        courante: Arc<AtomicU64>,
    }
    impl Read for Compteur {
        fn read(&mut self, tampon: &mut [u8]) -> std::io::Result<usize> {
            self.lus += tampon.len() as u64;
            self.courante.store(2, std::sync::atomic::Ordering::Release);
            tampon.fill(0);
            Ok(tampon.len())
        }
    }
    let courante = Arc::new(AtomicU64::new(1));
    let mut compteur = Compteur {
        lus: 0,
        courante: courante.clone(),
    };
    let mut borne = Borne::new(&mut compteur, u64::MAX, Jeton::new(courante, 1));
    assert!(borne.avancer(1 << 40).is_err());
    assert!(compteur.lus <= 1 << 20, "{}", compteur.lus);
}

/// Une archive de dossiers sans nombre : leur mémoire est bornée, et le total ne ment pas.
#[test]
fn des_dossiers_sans_nombre_ne_se_retiennent_pas_tous() {
    let recolte = |nombre: usize| {
        let mut recolte = Recolte::default();
        for n in 0..nombre {
            recolte.ajouter(&format!("{n}/a"), false, Some(1));
        }
        assert!(recolte.dossiers.len() <= DOSSIERS_MAX);
        recolte.finir("ZIP", true)
    };
    let juste = recolte(DOSSIERS_MAX);
    assert_eq!(juste.total, Some(2 * DOSSIERS_MAX as u64));
    let trop = recolte(DOSSIERS_MAX + 1);
    assert_eq!((trop.total, trop.taille_totale), (None, None));
    assert_eq!(trop.entrees.len(), ENTREES_MAX);
}
