use std::fs;
use std::io::Read;
use std::path::Path;
use std::thread;
use std::time::Duration;

use recif_core::distant::{NomDistant, Voulu, nom_provisoire};
use recif_distant::faux::Geste;

use super::*;
use crate::ailleurs::apercus::Cache;
use crate::ailleurs::essai_reel::{DossierDEssai, jeton};
use crate::ailleurs::places::Places;

fn media(nom: &str) -> Vec<u8> {
    let medias = Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias");
    fs::read(medias.join(nom)).unwrap()
}

/// Cette photo sans son en-tête EXIF, comme l'est une vignette.
fn sans_exif(jpeg: &[u8]) -> Vec<u8> {
    let mut rendue = jpeg[..2].to_vec();
    let mut rang = 2;
    while jpeg[rang + 1] != 0xda {
        let taille = usize::from(u16::from_be_bytes([jpeg[rang + 2], jpeg[rang + 3]])) + 2;
        if jpeg[rang + 1] != 0xe1 {
            rendue.extend(&jpeg[rang..rang + taille]);
        }
        rang += taille;
    }
    rendue.extend(&jpeg[rang..]);
    rendue
}

/// Une photo prise téléphone tourné, dont l'en-tête porte `vignette`, et qui pèse `taille` octets.
fn photo(vignette: &[u8], taille: usize) -> Vec<u8> {
    let mut tiff =
        b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\x1a\0\0\0\x03\0".to_vec();
    let longueur = u32::try_from(vignette.len()).unwrap();
    for (etiquette, valeur) in [(0x0103_u16, 6), (0x0201, 68), (0x0202, longueur)] {
        tiff.extend(etiquette.to_le_bytes());
        tiff.extend([4, 0, 1, 0, 0, 0]);
        tiff.extend(valeur.to_le_bytes());
    }
    tiff.extend([0; 4]);
    tiff.extend(vignette);
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1];
    jpeg.extend(u16::try_from(tiff.len() + 8).unwrap().to_be_bytes());
    jpeg.extend(b"Exif\0\0");
    jpeg.extend(tiff);
    jpeg.extend(&sans_exif(&media("photo.jpg"))[2..]);
    jpeg.resize(taille.max(jpeg.len()), 0);
    jpeg
}

fn poser(e: &DossierDEssai, nom: &str, contenu: &[u8]) -> Voulue {
    let provisoire = e.chemin("").joindre(&nom_provisoire(1));
    let (mut s, j, voulu) = (e.session(), jeton(), Voulu::default());
    let (source, taille) = (&mut &*contenu as &mut dyn Read, contenu.len() as u64);
    s.ecrire_provisoire(&provisoire, source, taille, &voulu, &j, &mut |_| {})
        .unwrap();
    s.mettre_en_place(&provisoire, &e.chemin(nom), &j).unwrap();
    Voulue {
        cle: 0,
        lieu: e.lieu(nom),
        taille,
        modifie: s.etat(&e.chemin(nom), &j).unwrap().modifie,
        cote_px: 256,
    }
}

/// La couleur du pixel, en part de la largeur et de la hauteur.
fn couleur(image: &ImageRgba, x: f32, y: f32) -> [u8; 3] {
    let (colonne, rangee) = (image.largeur as f32 * x, image.hauteur as f32 * y);
    let debut = (rangee as usize * image.largeur as usize + colonne as usize) * 4;
    image.pixels[debut..debut + 3].try_into().unwrap()
}

/// L'en-tête suffit, et la petite image se redresse ; sans elle, ou abîmée, la photo se lit entière jusqu'à 8 Mo.
#[test]
fn une_photo_ne_donne_que_son_en_tete() {
    let (e, faux) = DossierDEssai::faux_telephone();
    let mut s = e.session();
    let mut lire = |voulue: &Voulue| vignette(&mut *s, voulue, &jeton(), &|| false).unwrap();
    let vue = sans_exif(&media("portrait.jpg"));

    let grosse = poser(&e, "a.jpg", &photo(&vue, 20 << 20));
    let (image, lus) = lire(&grosse);
    let image = image.unwrap();
    assert_eq!((lus, faux.octets_lus()), (EN_TETE, EN_TETE));
    assert!(image.hauteur > image.largeur, "{image:?}");
    // Le bleu, en bas à gauche de la photo stockée, est en haut à gauche de la photo droite.
    let bleu = couleur(&image, 0.2, 0.2);
    assert!(bleu[2] > 180 && bleu[0] < 80, "{bleu:?}");

    let mut abimee = vue.clone();
    abimee.truncate(300);
    let moyenne = poser(&e, "b.jpg", &photo(&abimee, 5 << 20));
    let (image, lus) = lire(&moyenne);
    assert!(image.is_some());
    assert_eq!(lus, EN_TETE + (5 << 20));
    let trop = poser(&e, "c.jpg", &photo(&abimee, (8 << 20) + 1));
    assert_eq!(lire(&trop), (None, EN_TETE));

    let petite = media("photo.jpg");
    let petite_lue = lire(&poser(&e, "d.jpg", &petite));
    assert!(petite_lue.0.is_some());
    assert_eq!(petite_lue.1, petite.len() as u64);
    let image = lire(&poser(&e, "e.png", &media("affiche.png")));
    assert!(image.0.is_some());
    assert_eq!(faux.compte(Geste::Lire), 6);
}

#[test]
fn seules_les_images_ont_une_miniature() {
    let (e, faux) = DossierDEssai::faux_telephone();
    let element = |nom: &str, taille| {
        let chemin = e.chemin(nom).affiche();
        faux.gros_fichier(&e.hote, &chemin, taille);
        EntreeDistante {
            nom: NomDistant::new(nom).unwrap(),
            etat: faux.voir(&e.hote, &chemin).unwrap(),
            cible: None,
        }
    };
    for (nom, taille, attendu) in [
        ("a.JPG", 40 << 20, true),
        ("a.png", ENTIERE_MAX, true),
        ("b.png", ENTIERE_MAX + 1, false),
        ("vide.jpg", 0, false),
        ("a.mp4", 100, false),
        ("a.pdf", 100, false),
        ("jpg", 100, false),
    ] {
        assert_eq!(en_a_une(&element(nom, taille)), attendu, "{nom}");
    }
}

/// Ce que coûte un téléphone : vingt photos de 4 Mo dont l'en-tête porte l'image, trois de 6 Mo qui n'en ont pas, le débit, et un
/// aperçu demandé pendant que deux miniatures se lisent.
/// Les octets sont ceux que ce PC garde : une lecture arrêtée en route en a fait partir davantage du téléphone, que rien ne compte.
fn mesurer(e: &DossierDEssai) {
    e.exiger_la_place(100 << 20);
    let vue = sans_exif(&media("portrait.jpg"));
    let avec = photo(&vue, 4 << 20);
    let mut sans = media("photo.jpg");
    sans.resize(6 << 20, 0);
    let avec: Vec<_> = (0..20)
        .map(|n| poser(e, &format!("{n:02}.jpg"), &avec))
        .collect();
    let sans: Vec<_> = (0..3)
        .map(|n| poser(e, &format!("sans {n}.jpg"), &sans))
        .collect();

    let debut = Instant::now();
    let mut s = e.session();
    println!("ouvrir une session : {} ms", debut.elapsed().as_millis());
    let mut une_a_une = |quoi: &str, voulues: &[Voulue]| {
        let (debut, mut octets) = (Instant::now(), 0);
        for voulue in voulues {
            let (image, lus) = vignette(&mut *s, voulue, &jeton(), &|| false).unwrap();
            assert!(image.is_some());
            octets += lus;
        }
        let ms = debut.elapsed().as_millis();
        let (combien, chacune) = (voulues.len(), ms / voulues.len() as u128);
        println!(
            "{quoi} : {combien} en {ms} ms, {chacune} ms chacune, {} Kio gardés",
            octets >> 10
        );
        octets
    };
    assert_eq!(une_a_une("en-tête, une à la fois", &avec), 20 * EN_TETE);
    une_a_une("photo entière, une à la fois", &sans);
    let debut = Instant::now();
    thread::scope(|fils| {
        for moitie in avec.chunks(10) {
            let e = &*e;
            fils.spawn(move || {
                let mut s = e.session();
                for voulue in moitie {
                    let lue = vignette(&mut *s, voulue, &jeton(), &|| false);
                    assert!(lue.unwrap().0.is_some());
                }
            });
        }
    });
    let ms = debut.elapsed().as_millis();
    println!("en-tête, deux à la fois, sessions comprises : 20 en {ms} ms");
    let (debut, mut lus) = (Instant::now(), 0);
    let mut bloc = |octets: &[u8]| {
        lus += octets.len();
        ControlFlow::Continue(())
    };
    let gros = &sans[0].lieu.chemin;
    s.lire(gros, None, &jeton(), &mut bloc).unwrap();
    let secondes = debut.elapsed().as_secs_f64().max(f64::EPSILON);
    println!(
        "aperçu d'un fichier de 6 Mio : {:.0} ms, {:.1} Mo/s",
        secondes * 1e3,
        lus as f64 / secondes / 1e6
    );
    mesurer_l_apercu_devant_deux_miniatures(e, &sans);
}

/// Six photos de 6 Mo se lisent entières, deux à la fois, quand l'aperçu en demande une.
fn mesurer_l_apercu_devant_deux_miniatures(e: &DossierDEssai, sans: &[Voulue]) {
    let places = Arc::new(Places::default());
    let file: VecDeque<_> = sans.iter().chain(sans).cloned().collect();
    let (combien, file, rendues) = (file.len(), Mutex::new(file), Mutex::new(0));
    let ici = tempfile::tempdir().unwrap();
    let cache = Cache::dans(ici.path().join("apercus"), 100 << 20);
    let debut = Instant::now();
    thread::scope(|fils| {
        for _ in 0..A_LA_FOIS {
            fils.spawn(|| {
                let mut session = Session::nouvelle(Arc::clone(&e.lieux), e.hote.clone());
                session.places = Arc::clone(&places);
                servir(&mut session, &file, &jeton(), 0, &|rendue| {
                    assert!(matches!(rendue, Rendue::Image(prete) if prete.pixels.is_some()));
                    *rendues.lock().unwrap() += 1;
                });
            });
        }
        while places.miniatures_en_route() < 2 {
            // Une lecture tombée avant l'autre : la panique laisse finir les fils, puis efface le dossier.
            assert!(
                debut.elapsed() < Duration::from_secs(60),
                "deux miniatures ne se lisent pas ensemble"
            );
            thread::yield_now();
        }
        let mut s = e.session();
        let lieu = &sans[0].lieu;
        let etat = s.etat(&lieu.chemin, &jeton()).unwrap();
        let debut = Instant::now();
        let place = places.apercu(&jeton()).unwrap();
        let attente = debut.elapsed().as_millis();
        (cache.faire_venir(&mut *s, lieu, &etat, "a.jpg", false, &jeton())).unwrap();
        drop(place);
        println!(
            "aperçu de 6 Mio devant deux miniatures : {} ms, dont {attente} à attendre sa place",
            debut.elapsed().as_millis()
        );
    });
    assert_eq!(*rendues.lock().unwrap(), combien);
    println!(
        "et {combien} miniatures entières avec lui : {} ms en tout",
        debut.elapsed().as_millis()
    );
}

/// L'outil de mesure fait bien lire deux fichiers ensemble, l'aperçu devant les miniatures, et jamais trois.
#[test]
fn la_mesure_met_l_apercu_devant_deux_miniatures() {
    let (e, faux) = DossierDEssai::faux_telephone();
    mesurer(&e);
    assert_eq!(faux.lectures_a_la_fois(), 2);
}

/// La miniature s'arrête au bloc suivant, et se relit une fois l'aperçu servi.
#[test]
fn une_miniature_cede_a_l_apercu_et_revient() {
    let (e, faux) = DossierDEssai::faux_telephone();
    faux.par_blocs_de(1 << 10);
    let taille = media("affiche.png").len() as u64;
    let file = Mutex::new(VecDeque::from([poser(&e, "a.png", &media("affiche.png"))]));
    let mut session = Session::nouvelle(Arc::clone(&e.lieux), e.hote.clone());
    let places = Arc::clone(session.places());
    let (servi, attendu) = std::sync::mpsc::channel();
    let ici = Arc::clone(&places);
    faux.pendant(&e.hote, Geste::Lire, move |_| {
        let places = Arc::clone(&ici);
        let apercu = thread::spawn(move || {
            drop(places.apercu(&jeton()));
            servi.send(()).unwrap();
        });
        while !ici.l_apercu_est_annonce() && !apercu.is_finished() {
            thread::yield_now();
        }
    });
    let rendues = Mutex::new(Vec::new());
    {
        // L'autre miniature, qui garde sa place.
        let _autre = places.miniature(&jeton()).unwrap();
        servir(&mut session, &file, &jeton(), 0, &|rendue| {
            rendues.lock().unwrap().push(rendue);
        });
    }
    attendu.recv().unwrap();
    let rendues = rendues.into_inner().unwrap();
    assert!(
        matches!(&rendues[..], [Rendue::Image(prete)] if prete.pixels.is_some()),
        "{rendues:?}"
    );
    assert_eq!(faux.compte(Geste::Lire), 2);
    assert!(
        faux.octets_lus() <= taille + (2 << 10),
        "{}",
        faux.octets_lus()
    );
}

/// Petite sur le téléphone, énorme une fois décodée : elle garde son pictogramme.
#[test]
fn une_image_enorme_une_fois_decodee_n_a_pas_de_miniature() {
    let (e, _faux) = DossierDEssai::faux_telephone();
    let mut s = e.session();
    let mut lire = |nom: &str, cote| {
        let voulue = poser(&e, nom, &tiff(cote));
        vignette(&mut *s, &voulue, &jeton(), &|| false).unwrap().0
    };
    assert!(lire("a.tif", 1000).is_some());
    assert!(lire("b.tif", 6000).is_none());
}

/// Un TIFF gris de `cote` pixels, noir, compressé : énorme une fois décodé, petit sur le disque.
pub(crate) fn tiff(cote: u32) -> Vec<u8> {
    let mut ligne = Vec::new();
    let mut reste = cote as usize;
    while reste > 0 {
        let suite = reste.min(128);
        ligne.extend([(257 - suite) as u8, 0]);
        reste -= suite;
    }
    let donnees = ligne.repeat(cote as usize);
    let mut tiff = b"II*\0\x08\0\0\0\x09\0".to_vec();
    let entrees: [(u16, u16, u32); 9] = [
        (256, 4, cote),
        (257, 4, cote),
        (258, 3, 8),
        (259, 3, 32773),
        (262, 3, 1),
        (273, 4, 122),
        (277, 3, 1),
        (278, 4, cote),
        (279, 4, donnees.len() as u32),
    ];
    for (etiquette, genre, valeur) in entrees {
        tiff.extend(etiquette.to_le_bytes());
        tiff.extend(genre.to_le_bytes());
        tiff.extend(1_u32.to_le_bytes());
        tiff.extend(valeur.to_le_bytes());
    }
    tiff.extend([0; 4]);
    tiff.extend(donnees);
    tiff
}

/// Seul, par son nom entier : `cargo test -p recif -j 1 --bin recif -- --ignored --exact --nocapture
/// ailleurs::vignettes::tests::mesurer_un_vrai_telephone`, avec `RECIF_ESSAI_ECRIRE_TELEPHONE`.
#[test]
#[ignore = "ÉCRIT chez un vrai téléphone : à lancer à la main, avec l'accord de l'utilisateur"]
fn mesurer_un_vrai_telephone() {
    if let Some(e) = DossierDEssai::vrai_telephone() {
        mesurer(&e);
    }
}
