//! Tests des icônes, des vignettes et des noms de type de Windows (vrais appels au shell, dans
//! un dossier temporaire). Les attentes passent par un canal avec délai, jamais par une pause.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use recif_sys::images::{
    DemandeImage, GenreImage, ImageRgba, ReponseImage, ServiceImages, vignette_dans,
};
use recif_sys::types::nom_de_type_windows;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

/// Délai maximal pour une réponse : la première vignette d'une session peut charger les codecs.
const ATTENTE: Duration = Duration::from_secs(20);

fn service_vers_canal(fils: usize) -> (ServiceImages, Receiver<ReponseImage>) {
    let (envoi, reception) = mpsc::channel();
    let service = ServiceImages::nouveau(
        fils,
        Arc::new(move |reponse| {
            let _ = envoi.send(reponse);
        }),
    );
    (service, reception)
}

fn demande(
    generation: u64,
    cle: u64,
    chemin: &Path,
    genre: GenreImage,
    taille_px: u32,
) -> DemandeImage {
    DemandeImage {
        generation,
        cle,
        chemin: chemin.to_path_buf(),
        genre,
        taille_px,
    }
}

/// Demande une seule image sur un service neuf et attend sa réponse.
fn une_image(chemin: &Path, genre: GenreImage, taille_px: u32) -> ReponseImage {
    let (service, reception) = service_vers_canal(1);
    service.demander(demande(1, 7, chemin, genre, taille_px));
    let reponse = reception.recv_timeout(ATTENTE).expect("réponse");
    assert_eq!((reponse.generation, reponse.cle), (1, 7));
    reponse
}

/// En RGBA prémultiplié, aucune composante ne dépasse l'alpha de son pixel.
fn verifier_premultipliee(image: &ImageRgba) {
    assert_eq!(
        image.pixels.len(),
        image.largeur as usize * image.hauteur as usize * 4
    );
    for (rang, p) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
        assert!(p[0].max(p[1]).max(p[2]) <= p[3], "pixel {rang} : {p:?}");
    }
}

/// Un chemin qui n'existe pas, dans le dossier temporaire.
fn absent(dossier: &Path, numero: u64) -> PathBuf {
    dossier.join(format!("absent-{numero}.png"))
}

// --- Un PNG codé à la main : zlib en blocs « stockés » (sans compression), CRC-32, Adler-32.

/// Un PNG 8 bits d'une seule couleur : RGB pour 3 octets par pixel, RGBA pour 4.
fn png_uni(largeur: u32, hauteur: u32, pixel: &[u8]) -> Vec<u8> {
    let genre_de_couleur = match pixel.len() {
        3 => 2,
        4 => 6,
        n => panic!("{n} octets par pixel"),
    };
    // Chaque ligne : l'octet du filtre « aucun », puis ses pixels.
    let ligne: Vec<u8> = std::iter::once(0)
        .chain(pixel.repeat(largeur as usize))
        .collect();
    let brut = ligne.repeat(hauteur as usize);
    // En-tête zlib : deflate, fenêtre de 32 Ko, sans dictionnaire (0x7801 est multiple de 31).
    let mut zlib = vec![0x78, 0x01];
    let blocs: Vec<&[u8]> = brut.chunks(usize::from(u16::MAX)).collect();
    for (rang, bloc) in blocs.iter().enumerate() {
        zlib.push(u8::from(rang + 1 == blocs.len()));
        let longueur = u16::try_from(bloc.len()).unwrap();
        zlib.extend(longueur.to_le_bytes());
        zlib.extend((!longueur).to_le_bytes());
        zlib.extend_from_slice(bloc);
    }
    zlib.extend(adler32(&brut).to_be_bytes());

    let mut entete = Vec::new();
    entete.extend(largeur.to_be_bytes());
    entete.extend(hauteur.to_be_bytes());
    // 8 bits, RGB ou RGBA, deflate, filtres standard, sans entrelacement.
    entete.extend([8, genre_de_couleur, 0, 0, 0]);

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    morceau(&mut png, b"IHDR", &entete);
    morceau(&mut png, b"IDAT", &zlib);
    morceau(&mut png, b"IEND", &[]);
    png
}

fn morceau(png: &mut Vec<u8>, genre: &[u8; 4], donnees: &[u8]) {
    png.extend(u32::try_from(donnees.len()).unwrap().to_be_bytes());
    let debut = png.len();
    png.extend_from_slice(genre);
    png.extend_from_slice(donnees);
    let crc = crc32(&png[debut..]);
    png.extend(crc.to_be_bytes());
}

fn crc32(octets: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &octet in octets {
        crc ^= u32::from(octet);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(octets: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &octet in octets {
        a = (a + u32::from(octet)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

// --- Les tests.

#[test]
fn icone_de_notepad_en_32_px() {
    let notepad = Path::new(r"C:\Windows\notepad.exe");
    assert!(
        notepad.exists(),
        "{} absent de cette machine",
        notepad.display()
    );
    let image = une_image(notepad, GenreImage::IconeProgramme, 32)
        .image
        .expect("icône de notepad");
    assert_eq!((image.largeur, image.hauteur), (32, 32));
    verifier_premultipliee(&image);
    assert!(
        image.pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0),
        "icône entièrement transparente"
    );
}

#[test]
fn vignette_d_un_png_rouge_garde_ses_proportions() {
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("rouge.png");
    fs::write(&chemin, png_uni(400, 200, &[255, 0, 0])).unwrap();

    let image = une_image(&chemin, GenreImage::Vignette, 64)
        .image
        .expect("vignette du PNG");
    assert!(image.largeur <= 64, "largeur {}", image.largeur);
    assert_eq!((image.largeur, image.hauteur), (64, 32));
    verifier_premultipliee(&image);
    let centre = ((image.hauteur / 2 * image.largeur + image.largeur / 2) * 4) as usize;
    let [r, g, b, a] = image.pixels[centre..centre + 4] else {
        unreachable!()
    };
    assert!(
        r > 200 && g < 50 && b < 50 && a > 200,
        "pixel central : {:?}",
        [r, g, b, a]
    );
}

/// Un écran à 100 % a mis en cache une vignette de 44 px : à 150 %, puis en miniatures, elle se refait à
/// la taille demandée.
#[test]
fn une_petite_vignette_en_cache_ne_suffit_pas() {
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("photo.png");
    fs::write(&chemin, png_uni(1200, 800, &[40, 120, 200])).unwrap();
    // Celle de 180 px se réduit ensuite, sans se refaire plus petite que voulu.
    for attendue in [(44, 29), (66, 44), (180, 120), (120, 80)] {
        let image = une_image(&chemin, GenreImage::Vignette, attendue.0);
        let image = image.image.expect("vignette");
        assert_eq!((image.largeur, image.hauteur), attendue);
    }
}

/// Ce que coûte une liste de 400 photos dont le cache de Windows n'a que des vignettes de 44 px :
/// `cargo test --release -p recif-sys --test images quatre_cents -- --ignored --nocapture`. `RECIF_PHOTO`
/// nomme une autre photo à copier.
#[test]
#[ignore = "une mesure"]
fn quatre_cents_vignettes_trop_petites() {
    let photo = std::env::var_os("RECIF_PHOTO").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../outils/rendus/medias/portrait.jpg"),
        PathBuf::from,
    );
    let tmp = tempfile::tempdir().unwrap();
    let chemins: Vec<PathBuf> = (0..400)
        .map(|i| tmp.path().join(format!("{i}.jpg")))
        .collect();
    for chemin in &chemins {
        fs::copy(&photo, chemin).unwrap();
    }
    // Autant de fils que la liste.
    let (service, reception) = service_vers_canal(3);
    for (nom, taille) in [("jamais vues", 44), ("trop petites", 66), ("en cache", 66)] {
        let debut = Instant::now();
        for (cle, chemin) in (0..).zip(&chemins) {
            service.demander(demande(1, cle, chemin, GenreImage::Vignette, taille));
        }
        let mut plus_petites = 0;
        for recues in 0..chemins.len() {
            let image = reception.recv_timeout(ATTENTE).unwrap().image.unwrap();
            plus_petites += usize::from(image.largeur.max(image.hauteur) < taille);
            if recues + 1 == 30 {
                println!(
                    "{nom}, {taille} px : les 30 premières en {:?}",
                    debut.elapsed()
                );
            }
        }
        println!("{nom} : {:?}, {plus_petites} trop petites", debut.elapsed());
    }
}

#[test]
fn une_petite_image_n_est_pas_agrandie() {
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("petite.png");
    fs::write(&chemin, png_uni(32, 32, &[40, 120, 200])).unwrap();
    let image = une_image(&chemin, GenreImage::Vignette, 180);
    let image = image.image.expect("vignette");
    assert_eq!((image.largeur, image.hauteur), (32, 32));
}

#[test]
fn une_image_entiere_tient_dans_son_cadre_sans_s_agrandir() {
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("jaquette.png");
    fs::write(&chemin, png_uni(400, 600, &[40, 120, 200])).unwrap();
    for ((largeur, hauteur), attendue) in [
        ((1000, 900), (400, 600)),
        ((1000, 300), (200, 300)),
        ((100, 900), (100, 150)),
    ] {
        let genre = GenreImage::Entiere { largeur, hauteur };
        let image = une_image(&chemin, genre, largeur.max(hauteur)).image;
        let image = image.expect("vignette");
        assert_eq!((image.largeur, image.hauteur), attendue);
    }
}

#[test]
fn vignette_d_un_png_entierement_transparent_est_vide() {
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("transparent.png");
    fs::write(&chemin, png_uni(64, 64, &[0, 0, 0, 0])).unwrap();

    // Pas de rectangle noir : la liste garde le pictogramme de famille.
    let reponse = une_image(&chemin, GenreImage::Vignette, 64);
    assert!(reponse.image.is_none(), "{reponse:?}");
}

/// La vignette d'une image rouge de 40 × 20 au bout d'un chemin de plus de 260 caractères, sous
/// `racine`.
fn vignette_au_bout_d_un_chemin_long(racine: &Path) {
    let tmp = tempfile::tempdir_in(racine).unwrap();
    let mut dossier = tmp.path().to_path_buf();
    while dossier.as_os_str().len() < 280 {
        dossier.push("un dossier au nom assez long pour depasser la limite");
    }
    fs::create_dir_all(&dossier).unwrap();
    let chemin = dossier.join("rouge.png");
    fs::write(&chemin, png_uni(40, 20, &[255, 0, 0])).unwrap();

    let image = une_image(&chemin, GenreImage::Vignette, 32)
        .image
        .unwrap_or_else(|| panic!("pas de vignette pour {}", chemin.display()));
    assert_eq!((image.largeur, image.hauteur), (32, 16));
}

/// Dans le dossier temporaire (C:, qui a des noms courts 8.3).
#[test]
fn vignette_dans_un_chemin_de_plus_de_260_caracteres() {
    vignette_au_bout_d_un_chemin_long(&std::env::temp_dir());
}

/// Dans le dossier de compilation du dépôt (D: ici, qui n'a pas de noms courts 8.3 : le shell
/// ne peut pas y raccourcir le chemin de lui-même).
#[test]
fn vignette_dans_un_chemin_long_sans_noms_courts() {
    // `CARGO_TARGET_DIR` peut s'écrire avec des `/`, que le shell refuse dans un chemin long.
    let dossier = std::path::absolute(env!("CARGO_TARGET_TMPDIR")).unwrap();
    vignette_au_bout_d_un_chemin_long(&dossier);
}

/// Sur un fil en COM MTA, comme les ouvriers de l'aperçu (R336) : `f`, puis COM rendu.
fn en_mta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    thread::spawn(move || {
        // SAFETY: appel sans pointeur, équilibré par `CoUninitialize` sur ce fil.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .expect("COM en MTA");
        let resultat = f();
        // SAFETY: rend l'initialisation réussie de ce fil.
        unsafe { CoUninitialize() };
        resultat
    })
    .join()
    .unwrap()
}

#[test]
fn vignette_d_apercu_depuis_un_fil_mta_dans_son_cadre() {
    // L'aperçu demande la vignette d'une image trop lourde pour lui (R342) depuis un ouvrier
    // en MTA : elle se calcule sur un fil STA à elle, et tient dans le cadre, qui n'est pas
    // un carré (64 × 8 : 16 × 8 pour une image de 40 × 20).
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("rouge.png");
    fs::write(&chemin, png_uni(40, 20, &[255, 0, 0])).unwrap();
    let image = en_mta({
        let chemin = chemin.clone();
        move || vignette_dans(&chemin, (64, 8))
    })
    .unwrap_or_else(|| panic!("pas de vignette pour {}", chemin.display()));
    assert_eq!((image.largeur, image.hauteur), (16, 8));
    verifier_premultipliee(&image);
    assert_eq!(&image.pixels[..4], &[255, 0, 0, 255]);
    // Absent, ou un cadre vide : rien.
    let absent = absent(tmp.path(), 3);
    assert!(en_mta(move || vignette_dans(&absent, (64, 64))).is_none());
    assert!(en_mta(move || vignette_dans(&chemin, (0, 64))).is_none());
}

#[test]
fn vignette_d_apercu_pas_celle_de_la_liste_en_cache() {
    // La liste a déjà demandé sa vignette de 32 px, que le shell garde dans son cache :
    // l'aperçu veut la sienne à la taille de son cadre, pas celle-là agrandie ou en timbre.
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("vert.png");
    fs::write(&chemin, png_uni(400, 200, &[0, 160, 0])).unwrap();
    let liste = une_image(&chemin, GenreImage::Vignette, 32)
        .image
        .expect("vignette");
    assert_eq!((liste.largeur, liste.hauteur), (32, 16));
    let apercu = en_mta(move || vignette_dans(&chemin, (300, 300))).expect("vignette");
    assert_eq!((apercu.largeur, apercu.hauteur), (300, 150));
}

#[test]
fn chemin_absent_rend_none_sans_planter() {
    let tmp = tempfile::tempdir().unwrap();
    let reponse = une_image(&absent(tmp.path(), 1), GenreImage::Vignette, 64);
    assert!(reponse.image.is_none(), "{reponse:?}");
    let reponse = une_image(&absent(tmp.path(), 2), GenreImage::IconeProgramme, 32);
    assert!(reponse.image.is_none(), "{reponse:?}");
}

#[test]
fn taille_nulle_rend_none() {
    let reponse = une_image(
        Path::new(r"C:\Windows\notepad.exe"),
        GenreImage::IconeProgramme,
        0,
    );
    assert!(reponse.image.is_none(), "{reponse:?}");
}

/// Un service à un seul fil, dont l'ouvrier reste bloqué dans le rappel de sa première réponse
/// jusqu'à `liberer` : la file peut alors être remplie sans que l'ordonnanceur s'en mêle.
struct OuvrierRetenu {
    service: ServiceImages,
    reception: Receiver<ReponseImage>,
    liberation: Sender<()>,
}

impl OuvrierRetenu {
    /// Lance le service et sa première demande (génération `generation`, clé 0), puis attend
    /// que l'ouvrier soit retenu dans le rappel.
    fn demarrer(dossier: &Path, generation: u64) -> Self {
        let (envoi, reception) = mpsc::channel();
        let (liberation, attente) = mpsc::channel::<()>();
        let attente = Mutex::new(attente);
        let service = ServiceImages::nouveau(
            1,
            Arc::new(move |reponse: ReponseImage| {
                let retenir = reponse.cle == 0;
                let _ = envoi.send(reponse);
                if retenir {
                    let _ = attente.lock().unwrap().recv_timeout(ATTENTE);
                }
            }),
        );
        service.demander(demande(
            generation,
            0,
            &absent(dossier, 0),
            GenreImage::Vignette,
            64,
        ));
        let premiere = reception.recv_timeout(ATTENTE).expect("première réponse");
        assert_eq!((premiere.generation, premiere.cle), (generation, 0));
        Self {
            service,
            reception,
            liberation,
        }
    }

    fn liberer(&self) {
        self.liberation.send(()).unwrap();
    }
}

#[test]
fn les_dernieres_demandes_passent_d_abord() {
    let tmp = tempfile::tempdir().unwrap();
    let retenu = OuvrierRetenu::demarrer(tmp.path(), 1);
    for cle in 1..=50 {
        retenu.service.demander(demande(
            1,
            cle,
            &absent(tmp.path(), cle),
            GenreImage::Vignette,
            64,
        ));
    }
    retenu.service.demander(demande(
        2,
        100,
        &absent(tmp.path(), 100),
        GenreImage::Vignette,
        64,
    ));
    retenu.liberer();

    let ordre: Vec<(u64, u64)> = (0..51)
        .map(|_| {
            let r = retenu.reception.recv_timeout(ATTENTE).expect("réponse");
            (r.generation, r.cle)
        })
        .collect();
    // Avec la réponse retenue, la plus récente arrive parmi les deux premières ; puis la
    // génération 1, de la dernière demande à la première.
    let attendu: Vec<(u64, u64)> = std::iter::once((2, 100))
        .chain((1..=50).rev().map(|cle| (1, cle)))
        .collect();
    assert_eq!(ordre, attendu);
}

#[test]
fn nom_de_type_windows_du_png() {
    let nom = nom_de_type_windows("png").expect("nom du type PNG");
    assert!(!nom.trim().is_empty());
    // Même extension en majuscules : même entrée du cache.
    assert_eq!(nom_de_type_windows("PNG").as_deref(), Some(nom.as_str()));
}

/// Le premier appel a lieu dans les fils, partis ensemble, sur une extension qu'aucun autre
/// test n'utilise : `SHGetFileInfoW` et sa garde COM tournent vraiment en parallèle.
#[test]
fn nom_de_type_windows_depuis_plusieurs_fils() {
    let depart = Arc::new(Barrier::new(4));
    let fils: Vec<_> = (0..4)
        .map(|_| {
            let depart = Arc::clone(&depart);
            thread::spawn(move || {
                depart.wait();
                nom_de_type_windows("ini")
            })
        })
        .collect();
    let noms: Vec<Option<String>> = fils.into_iter().map(|f| f.join().unwrap()).collect();
    let premier = noms[0].clone().expect("nom du type INI");
    assert!(
        noms.iter().all(|n| n.as_deref() == Some(premier.as_str())),
        "{noms:?}"
    );
    // Ensuite, depuis ce fil-ci : la valeur du cache.
    assert_eq!(nom_de_type_windows("ini"), Some(premier));
}

// --- Les images de l'aperçu, à leur taille exacte (R397), et les fichiers du nuage (R396).

#[test]
fn une_vignette_carree_couvre_son_carre() {
    let tmp = tempfile::tempdir().unwrap();
    for (nom, l, h) in [("large.png", 300, 100), ("haute.png", 90, 300)] {
        let chemin = tmp.path().join(nom);
        fs::write(&chemin, png_uni(l, h, &[200, 40, 40])).unwrap();
        // La liste a déjà mis la sienne dans le cache de Windows, plus petite.
        une_image(&chemin, GenreImage::Vignette, 32);
        let image = une_image(&chemin, GenreImage::VignetteCarree, 72)
            .image
            .unwrap();
        assert_eq!((image.largeur, image.hauteur), (72, 72), "{nom}");
        assert_eq!(image.pixels.len(), 72 * 72 * 4);
        verifier_premultipliee(&image);
    }
    // Plus petite que son carré, elle garde ses pixels.
    let petite = tmp.path().join("petite.png");
    fs::write(&petite, png_uni(20, 10, &[200, 40, 40])).unwrap();
    let image = une_image(&petite, GenreImage::VignetteCarree, 72)
        .image
        .unwrap();
    assert_eq!((image.largeur, image.hauteur), (20, 10));
}

#[test]
fn une_grande_icone_a_la_taille_demandee() {
    let notepad = Path::new(r"C:\Windows\System32\notepad.exe");
    une_image(notepad, GenreImage::IconeProgramme, 32);
    for cote in [96, 144] {
        let image = une_image(notepad, GenreImage::GrandeIcone, cote)
            .image
            .unwrap();
        assert_eq!((image.largeur, image.hauteur), (cote, cote));
    }
}

/// Pose l'attribut « hors ligne », celui d'un fichier dont le contenu est ailleurs.
fn mettre_hors_ligne(chemin: &Path) {
    // SAFETY: chemin en UTF-16 terminé, vivant pendant l'appel.
    unsafe { SetFileAttributesW(&HSTRING::from(chemin.as_os_str()), FILE_ATTRIBUTE_OFFLINE) }
        .unwrap();
}

#[test]
fn la_vignette_en_cache_d_un_fichier_du_nuage_remplit_sa_case_ou_se_tait() {
    let tmp = tempfile::tempdir().unwrap();
    // Le cache en a une de 48 × 32 : elle s'agrandit jusqu'au double, pas au-delà.
    for (cote, attendue) in [(60, Some((60, 60))), (96, None)] {
        let chemin = tmp.path().join(format!("{cote}.png"));
        fs::write(&chemin, png_uni(300, 200, &[200, 40, 40])).unwrap();
        une_image(&chemin, GenreImage::Vignette, 48).image.unwrap();
        mettre_hors_ligne(&chemin);
        let image = une_image(&chemin, GenreImage::VignetteCarree, cote).image;
        if let Some(image) = &image {
            verifier_premultipliee(image);
        }
        assert_eq!(image.map(|i| (i.largeur, i.hauteur)), attendue, "{cote}");
    }
}

/// Trop petite pour la liste, elle y reste pourtant : la refaire téléchargerait le fichier.
#[test]
fn la_vignette_d_un_fichier_du_nuage_ne_se_refait_pas() {
    let tmp = tempfile::tempdir().unwrap();
    let vignette = |nom: &str, vue: bool| {
        let chemin = tmp.path().join(nom);
        fs::write(&chemin, png_uni(300, 200, &[200, 40, 40])).unwrap();
        if vue {
            une_image(&chemin, GenreImage::Vignette, 44).image.unwrap();
        }
        mettre_hors_ligne(&chemin);
        let image = une_image(&chemin, GenreImage::Vignette, 180).image;
        image.map(|image| (image.largeur, image.hauteur))
    };
    assert_eq!(vignette("vue.png", true), Some((48, 32)));
    assert_eq!(vignette("jamais-vue.png", false), None);
}

#[test]
fn l_icone_d_un_raccourci_ne_lit_pas_une_cible_du_nuage() {
    let tmp = tempfile::tempdir().unwrap();
    let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let raccourci = |nom: &str, nuage: bool| {
        let (cible, lien) = (tmp.path().join(nom), tmp.path().join(format!("{nom}.lnk")));
        fs::copy(windows.join("regedit.exe"), &cible).unwrap();
        creer_raccourci(&lien, &cible);
        if nuage {
            mettre_hors_ligne(&cible);
        }
        une_image(&lien, GenreImage::GrandeIcone, 96).image
    };
    assert!(raccourci("ici.exe", false).is_some());
    assert!(raccourci("nuage.exe", true).is_none());
}

fn creer_raccourci(lien: &Path, cible: &Path) {
    thread::scope(|s| {
        s.spawn(|| {
            // SAFETY: COM entré et quitté sur ce fil, interfaces rendues avant ; chemins en
            // UTF-16 terminés, vivants pendant les appels.
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
                let raccourci: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                raccourci
                    .SetPath(&HSTRING::from(cible.as_os_str()))
                    .unwrap();
                let fichier: IPersistFile = raccourci.cast().unwrap();
                fichier
                    .Save(&HSTRING::from(lien.as_os_str()), false)
                    .unwrap();
                drop((raccourci, fichier));
                CoUninitialize();
            }
        });
    });
}

/// Sur une machine chargée, Windows répond parfois sans image pour une vidéo : l'essai la redemande, et dit
/// combien de fois.
#[test]
fn affiche_d_une_video_a_la_taille_exacte() {
    let media =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../outils/rendus/medias/extrait.mp4");
    let media = std::path::absolute(media).unwrap();
    // Plus petite que la vidéo (640 × 360), à sa taille, et au-delà.
    for (largeur, hauteur) in [(507, 285), (640, 360), (960, 540)] {
        let genre = GenreImage::Affiche { largeur, hauteur };
        let (reprises, image) = (0..5)
            .find_map(|fois| Some((fois, une_image(&media, genre, largeur).image?)))
            .expect("Windows ne donne pas l'affiche, malgré 4 reprises");
        println!("Affiche en {largeur} × {hauteur} : {reprises} reprise(s)");
        assert_eq!((image.largeur, image.hauteur), (largeur, hauteur));
        let opaque = image.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        assert!(opaque, "sans bord transparent");
    }
}
