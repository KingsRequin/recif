//! Les mesures de la mémoire : des images jusqu'à 20 000 × 20 000 (JPEG et PNG, ordinaires,
//! progressif et entrelacé), décodées chacune dans un processus à part pour lire sa mémoire
//! privée et sa pointe. À lancer à la main :
//! `cargo test -p recif-apercu --release -- --ignored memoire_d_une_tres_grande_image --nocapture`.

use std::process::Command;
use std::time::Instant;

use super::*;

/// L'essai lancé dans un processus à part par [`memoire_d_une_tres_grande_image`].
const MESURE: &str = "image::tests::mesures::mesurer_un_decodage";

/// La mémoire privée du processus, maintenant et au plus haut, en Mo.
pub(crate) fn memoire() -> (u64, u64) {
    let (privee, pointe) = crate::memoire::du_processus().unwrap();
    (privee >> 20, pointe >> 20)
}

/// Écrit un JPEG de `largeur` × `hauteur` par bandes de 64 lignes, sans jamais l'avoir entier
/// en mémoire : un dégradé et des rayures.
fn jpeg_geant(chemin: &Path, largeur: u32, hauteur: u32) {
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::{
        GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR, WICBitmapEncoderNoCache,
    };
    use windows::core::HSTRING;
    let wic = fabrique().expect("fabrique");
    // SAFETY: appels COM sur des objets valides, tampons locaux qui vivent pendant chaque appel.
    unsafe {
        let flux = wic.CreateStream().unwrap();
        flux.InitializeFromFilename(&HSTRING::from(chemin.as_os_str()), GENERIC_WRITE.0)
            .unwrap();
        let encodeur = wic
            .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
            .unwrap();
        encodeur.Initialize(&flux, WICBitmapEncoderNoCache).unwrap();
        let mut image = None;
        encodeur
            .CreateNewFrame(&mut image, std::ptr::null_mut())
            .unwrap();
        let image = image.unwrap();
        image.Initialize(None).unwrap();
        image.SetSize(largeur, hauteur).unwrap();
        let mut format = GUID_WICPixelFormat24bppBGR;
        image.SetPixelFormat(&mut format).unwrap();
        let bande = 64u32;
        let mut tampon = vec![0u8; (largeur * 3 * bande) as usize];
        let mut y0 = 0;
        while y0 < hauteur {
            let lignes = bande.min(hauteur - y0);
            for dy in 0..lignes {
                let y = y0 + dy;
                for x in 0..largeur {
                    let i = ((dy * largeur + x) * 3) as usize;
                    tampon[i] = (x * 255 / largeur) as u8;
                    tampon[i + 1] = (y * 255 / hauteur) as u8;
                    tampon[i + 2] = if (x / 500 + y / 500).is_multiple_of(2) {
                        40
                    } else {
                        200
                    };
                }
            }
            let taille = (lignes * largeur * 3) as usize;
            image
                .WritePixels(lignes, largeur * 3, &tampon[..taille])
                .unwrap();
            y0 += lignes;
        }
        image.Commit().unwrap();
        encodeur.Commit().unwrap();
    }
}

#[test]
#[ignore = "mesure : écrit des images jusqu'à 20 000 × 20 000, à lancer à la main"]
fn memoire_d_une_tres_grande_image() {
    let _com = ComDuFil::initialiser().unwrap();
    let dossier = tempfile::tempdir().unwrap();
    let chemin = |nom: &str| dossier.path().join(nom);
    jpeg_geant(&chemin("geante.jpg"), 20_000, 20_000);
    png(&chemin("geante.png"), 20_000, 20_000, |x, y| {
        degrade(x, y, 20_000)
    });
    // Sous la garde de l'en-tête (R342), puis bien au-delà : refusées sans être décodées.
    jpeg_progressif(&chemin("progressive-6000.jpg"), 6_000);
    png_entrelace(&chemin("entrelacee-5600.png"), 5_600);
    jpeg_progressif(&chemin("progressive-20000.jpg"), 20_000);
    png_entrelace(&chemin("entrelacee-20000.png"), 20_000);
    for nom in [
        "geante.jpg",
        "geante.png",
        "progressive-6000.jpg",
        "entrelacee-5600.png",
        "progressive-20000.jpg",
        "entrelacee-20000.png",
    ] {
        let chemin = chemin(nom);
        let taille = fs::metadata(&chemin).unwrap().len() >> 20;
        let sortie = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", MESURE, "--ignored", "--nocapture"])
            .env("RECIF_MESURE_IMAGE", &chemin)
            .output()
            .unwrap();
        let texte = String::from_utf8_lossy(&sortie.stdout);
        assert!(sortie.status.success(), "{texte}");
        for ligne in texte.lines().filter(|l| l.starts_with("mesure")) {
            println!("{nom} ({taille} Mo) : {ligne}");
        }
    }
}

#[test]
#[ignore = "lancé par memoire_d_une_tres_grande_image, dans un processus à part"]
fn mesurer_un_decodage() {
    let Some(chemin) = std::env::var_os("RECIF_MESURE_IMAGE") else {
        return;
    };
    let chemin = Path::new(&chemin);
    let _com = ComDuFil::initialiser().unwrap();
    let jeton = Jeton::new(Default::default(), 0);
    let (avant, _) = memoire();
    let debut = Instant::now();
    let lue = decoder(chemin, (600, 600), 1.0, &jeton);
    let duree = debut.elapsed().as_millis();
    let (apres, haut) = memoire();
    let resultat = match &lue {
        Ok(lue) => format!(
            "{:?} décodée en {} × {}",
            lue.taille_reelle, lue.image.largeur, lue.image.hauteur
        ),
        Err(echec) => format!("{echec:?}"),
    };
    println!(
        "mesure du contenu : {resultat} en {duree} ms ; mémoire privée {avant} Mo avant, {apres} \
         Mo après, {haut} Mo au plus haut"
    );
    let Ok(lue) = lue else {
        return;
    };
    // La région du milieu, à 100 % dans un cadre de 600 × 600.
    let (l, h) = lue.taille_reelle;
    drop(lue);
    let region = Region {
        x: l / 2 - 300,
        y: h / 2 - 300,
        largeur: 600,
        hauteur: 600,
    };
    let debut = Instant::now();
    let image = decoder_region(chemin, region, (600, 600), &jeton).expect("région");
    let duree = debut.elapsed().as_millis();
    let (apres, haut) = memoire();
    println!(
        "mesure de la région : {} × {} à 100 % en {duree} ms ; mémoire privée {apres} Mo après, \
         {haut} Mo au plus haut",
        image.largeur, image.hauteur
    );
}
