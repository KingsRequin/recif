//! Ce que mpv lit d'un fichier selon ses pistes.

use super::*;

#[test]
#[ignore = "charge la vraie DLL de mpv, sous un parent caché : à lancer à la main"]
fn essai_une_video_sans_image_n_a_rien_a_lire() {
    use EvenementLecteur::*;
    let dossier = tempfile::tempdir().unwrap();
    // La même vidéo, son codec changé pour un que personne ne connaît : elle a une image, illisible.
    let mut octets = fs::read(media("extrait.mp4")).unwrap();
    let description = octets.windows(4).position(|m| m == b"stsd").unwrap();
    let codec = octets[description..].windows(4).position(|m| m == b"avc1");
    let codec = description + codec.unwrap();
    octets[codec..codec + 4].copy_from_slice(b"zz99");
    let inconnue = dossier.path().join("codec inconnu.mp4");
    fs::write(&inconnue, octets).unwrap();

    let parent = ParentCache::nouveau();
    let enfant = FenetreEnfant::creer(parent.hwnd(), 0x0010_1113).unwrap();
    let wid = enfant.hwnd();
    let (lecteur, recus) = en_pompant(move || lecteur(Some(wid)));
    let fichiers = [
        (media("son-seul.mp4"), RienALire),
        (media("pochette-seule.mp4"), RienALire),
        (inconnue, Erreur),
        (media("extrait.mp4"), PremiereImage),
    ];
    en_pompant(move || {
        for (n, (chemin, attendu)) in (1..).zip(fichiers) {
            lecteur.charger(&chemin, n);
            let fin = loop {
                let (chargement, e) = recus.recv_timeout(GARDE_FOU).expect("une réponse");
                assert_eq!(chargement, n);
                if matches!(e, RienALire | Erreur | PremiereImage) {
                    break e;
                }
            };
            println!("{:?} : {fin:?}", chemin.file_name().unwrap());
            assert_eq!(fin, attendu, "{:?}", chemin.file_name());
        }
    });
    jamais_au_premier_plan("vidéos sans image");
}
