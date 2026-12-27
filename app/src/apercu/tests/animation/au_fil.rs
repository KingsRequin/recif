//! Un GIF trop lourd pour se garder (R267) : ses images viennent d'un ouvrier, une à chaque échéance.
//! Le GIF est petit : ce sont les bornes du banc qui le disent lourd.

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;

use slint::Rgba8Pixel;

use super::*;
use crate::apercu::image::tampon;

/// Un GIF de douze images de 80 ms copié dans un dossier à lui, et montré au fil de l'eau.
struct Lourd {
    b: Banc,
    chemin: PathBuf,
    /// Ses images, telles qu'elles se liraient en mémoire.
    images: Vec<SharedPixelBuffer<Rgba8Pixel>>,
    _dossier: tempfile::TempDir,
}

impl Lourd {
    /// Reçu à l'heure 0.
    fn montre() -> Self {
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("a.gif");
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../outils/rendus/medias/anime.gif");
        fs::copy(source, &chemin).unwrap();
        let sujet = Sujet::Fichier {
            element: Element {
                chemin: chemin.clone(),
                ..element("a.gif", false)
            },
            genre: Genre::Animation,
        };
        let mut en_memoire = Banc::new(|_| Conduite::Vraie);
        horloge_a(0);
        lue(&mut en_memoire, &sujet);
        let Some(Ok(Lu::Animation { images, .. })) = &en_memoire.apercu.etat().lu else {
            panic!("une animation");
        };
        let images = images.clone();
        assert_eq!(images.len(), 12);
        let mut b = Banc::new(|_| Conduite::AuFil);
        lue(&mut b, &sujet);
        Self {
            b,
            chemin,
            images,
            _dossier: dossier,
        }
    }

    /// Le rang de l'image posée.
    fn rang(&self) -> usize {
        let (_, posee) = self.b.apercu.etat().animation().expect("une animation");
        let pareille = |i: &SharedPixelBuffer<_>| i.as_bytes() == posee.as_bytes();
        self.images.iter().position(pareille).expect("une image")
    }

    /// Avance à l'heure `n`, où une image est due, dès qu'elle est prête.
    fn image_due(&mut self, n: u64) -> Option<Duration> {
        self.quand_pret(|apercu| !apercu.suite_d_animation().is_some_and(Suite::a_sec));
        self.b.apercu.avancer_animation(ms(n))
    }

    fn quand_pret(&mut self, pret: impl Fn(&mut Apercu) -> bool) {
        let debut = Instant::now();
        while !pret(&mut self.b.apercu) {
            assert!(debut.elapsed() < GARDE_FOU, "rien ne vient");
            thread::yield_now();
        }
    }

    fn lache(&self) -> bool {
        lache(&self.chemin)
    }
}

/// Vrai si personne ne tient le fichier `chemin`.
fn lache(chemin: &Path) -> bool {
    let mut seul = OpenOptions::new();
    seul.read(true).share_mode(0).open(chemin).is_ok()
}

#[test]
fn chaque_image_vient_a_son_heure_et_la_boucle_reprend() {
    let mut l = Lourd::montre();
    assert_eq!(l.b.apercu.avancer_animation(ms(0)), Some(ms(80)));
    assert_eq!(l.rang(), 0);
    let vue = modele::vue(l.b.apercu.etat());
    assert_eq!((vue.genre, vue.message.as_str()), (GenreVue::Animation, ""));
    for n in 1..=25 {
        assert_eq!(l.image_due(n * 80), Some(ms(80)));
        assert_eq!(l.rang(), n as usize % 12, "à {} ms", n * 80);
        // Avant l'heure, elle reste.
        assert_eq!(l.b.apercu.avancer_animation(ms(n * 80 + 50)), Some(ms(30)));
        assert_eq!(l.rang(), n as usize % 12);
    }
    // Le cadrage montre l'image posée ; la vue, elle, ne change pas.
    let (_, posee) = l.b.apercu.etat().animation().unwrap();
    assert_eq!(
        modele::cadrage(l.b.apercu.etat()).trame,
        Some(Pixels::from(posee.clone()))
    );
    assert_eq!(modele::vue(l.b.apercu.etat()), vue);
}

#[test]
fn en_retard_l_image_reste_et_aucune_ne_se_saute() {
    let mut l = Lourd::montre();
    assert_eq!(l.b.apercu.avancer_animation(ms(0)), Some(ms(80)));
    // 30 ms de retard se rattrapent sur l'image suivante.
    assert_eq!(l.image_due(110), Some(ms(50)));
    assert_eq!(l.rang(), 1);
    // Cinq secondes, non : la suivante, pas celle que l'horloge donnerait, et tout son temps.
    assert_eq!(l.image_due(5000), Some(ms(80)));
    assert_eq!(l.rang(), 2);
    assert_eq!(l.image_due(5080), Some(ms(80)));
    assert_eq!(l.rang(), 3);
}

#[test]
fn cache_l_ouvrier_finit_et_l_animation_recommence_au_retour() {
    let mut l = Lourd::montre();
    l.b.apercu.avancer_animation(ms(0));
    l.image_due(80);
    assert!(!l.lache(), "l'ouvrier lit le fichier");
    l.b.apercu.voir(Visibilite::FenetreCachee);
    assert_eq!(l.b.apercu.avancer_animation(ms(160)), None);
    assert!(l.b.apercu.etat().lu.is_none());
    let chemin = l.chemin.clone();
    l.quand_pret(|_| lache(&chemin));
    // Revenu, il se relit et repart de sa première image.
    l.b.apercu.voir(Visibilite::Vu);
    l.b.debut().lacher();
    let reponse = l.b.reponse();
    assert!(l.b.apercu.recevoir(reponse));
    assert_eq!(l.b.apercu.avancer_animation(ms(9000)), Some(ms(80)));
    assert_eq!(l.rang(), 0);
}

#[test]
fn animations_coupees_la_premiere_image_revient_et_l_ouvrier_finit() {
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let mut l = Lourd::montre();
    fictif.animations.set(false);
    assert_eq!(l.b.apercu.avancer_animation(ms(0)), None);
    assert!(l.lache(), "aucun ouvrier n'est né");
    fictif.animations.set(true);
    l.b.apercu.avancer_animation(ms(1000));
    l.image_due(1080);
    // Coupées pendant qu'elle bouge : la première image revient, l'ouvrier finit, plus aucun tir.
    fictif.animations.set(false);
    assert_eq!(l.b.apercu.avancer_animation(ms(1160)), None);
    assert_eq!(l.rang(), 0);
    let chemin = l.chemin.clone();
    l.quand_pret(|_| lache(&chemin));
    fictif.animations.set(true);
    assert_eq!(l.b.apercu.avancer_animation(ms(5000)), Some(ms(80)));
    assert_eq!(l.rang(), 0);
    assert_eq!(l.image_due(5080), Some(ms(80)));
    assert_eq!(l.rang(), 1);
}

#[test]
fn une_operation_attend_que_l_ouvrier_lache_le_fichier() {
    let mut l = Lourd::montre();
    let dossier = vec![l.chemin.parent().unwrap().to_path_buf()];
    assert!(!l.b.apercu.tient(&dossier), "rien ne bouge encore");
    l.b.apercu.avancer_animation(ms(0));
    l.image_due(80);
    assert!(l.b.apercu.tient(&dossier));
    assert!(!l.b.apercu.tient(&[PathBuf::from(r"D:\Photos")]));
    l.b.apercu.lacher(1, dossier.clone());
    l.quand_pret(|apercu| apercu.avancer_animation(ms(160)).is_none());
    assert!(!l.b.apercu.tient(&dossier));
    assert!(l.lache());
    assert_eq!(l.rang(), 1, "l'image posée reste");
    l.b.apercu.reprendre(1);
    assert_eq!(l.b.apercu.avancer_animation(ms(500)), Some(ms(80)));
    assert_eq!(l.rang(), 0);
    assert!(l.b.apercu.tient(&dossier));
}

#[test]
fn un_ouvrier_abandonne_tient_encore_son_fichier() {
    // Un autre sujet, puis l'aperçu fermé : l'ouvrier d'avant finit sans animation montrée.
    for fermer in [false, true] {
        let mut l = Lourd::montre();
        let dossier = vec![l.chemin.parent().unwrap().to_path_buf()];
        // Retenu dans sa première image, il ne part pas avant que l'essai le veuille.
        let (compose, entree) = mpsc::channel();
        let (feu, attente) = mpsc::channel::<()>();
        let porte = Mutex::new(Some((compose, attente)));
        let Some(Ok(Lu::Animation {
            suite: Some(suite), ..
        })) = &mut l.b.apercu.etat.lu
        else {
            panic!("au fil de l'eau");
        };
        suite.naitre_par(Box::new(move |source| {
            let (compose, attente) = porte.lock().unwrap().take().expect("une naissance");
            source.derouler(move |image| {
                let _ = compose.send(());
                let _ = attente.recv_timeout(GARDE_FOU);
                tampon(image)
            })
        }));
        l.b.apercu.avancer_animation(ms(0));
        entree.recv_timeout(GARDE_FOU).expect("il compose");
        if fermer {
            l.b.apercu.voir(Visibilite::Ferme);
        } else {
            l.b.montrer(&photo("b.jpg"));
        }
        assert!(l.b.apercu.suite_d_animation().is_none());
        assert!(l.b.apercu.tient(&dossier), "il lit encore");
        // Personne ne l'attend, ou une opération ailleurs : aucun tir.
        assert_eq!(l.b.apercu.avancer_animation(ms(100)), None);
        l.b.apercu.lacher(1, vec![PathBuf::from(r"D:\Ailleurs")]);
        assert_eq!(l.b.apercu.avancer_animation(ms(100)), None);
        l.b.apercu.lacher(2, dossier.clone());
        // Il tarde, comme sur un partage qui ne répond plus : l'aperçu revient de moins en moins souvent.
        for (heure, delai) in [(5, 15), (100, 100), (5000, 250)] {
            assert_eq!(l.b.apercu.avancer_animation(ms(heure)), Some(ms(delai)));
        }
        drop(feu);
        // Parti juste après le tri, il ne quitte `partantes` qu'au tour suivant.
        l.quand_pret(|apercu| {
            apercu.avancer_animation(ms(115)).is_none() && apercu.partantes.is_empty()
        });
        assert!(!l.b.apercu.tient(&dossier));
        assert!(l.lache());
    }
}

#[test]
fn sous_un_plein_ecran_l_ouvrier_finit_et_tout_repart_seul() {
    let fictif = Rc::new(Fictif::default());
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let mut l = Lourd::montre();
    l.b.apercu.avancer_animation(ms(0));
    l.image_due(80);
    assert_eq!(
        fictif.ecran_demande.get(),
        1,
        "une réponse vaut une seconde"
    );
    fictif.plein_ecran.set(true);
    assert_eq!(l.image_due(160), Some(ms(80)), "pas encore redemandé");
    assert_eq!(l.b.apercu.avancer_animation(ms(1000)), Some(ms(1000)));
    assert_eq!(l.rang(), 2, "l'image posée reste");
    let chemin = l.chemin.clone();
    l.quand_pret(|_| lache(&chemin));
    assert_eq!(l.b.apercu.avancer_animation(ms(1400)), Some(ms(600)));
    assert_eq!(l.b.apercu.avancer_animation(ms(2000)), Some(ms(1000)));
    assert_eq!(fictif.ecran_demande.get(), 3);
    assert!(l.lache(), "aucun ouvrier n'est né");
    // Le jeu quitté : elle repart de sa première image, sans geste.
    fictif.plein_ecran.set(false);
    assert_eq!(l.b.apercu.avancer_animation(ms(3000)), Some(ms(80)));
    assert_eq!(l.rang(), 0);
    assert_eq!(l.image_due(3080), Some(ms(80)));
    assert_eq!(l.rang(), 1);
}

#[test]
fn fichier_supprime_la_derniere_image_reste_sans_tir() {
    let mut l = Lourd::montre();
    l.b.apercu.avancer_animation(ms(0));
    l.image_due(80);
    fs::remove_file(&l.chemin).unwrap();
    let mut n = 160;
    while l.image_due(n).is_some() {
        n += 80;
        assert!(n < 12 * 3 * 80, "sans fichier, il boucle encore");
    }
    assert_eq!(l.rang(), 11, "un tour fini, pas de suivant");
    assert_eq!(l.b.apercu.avancer_animation(ms(n + 1000)), None);
}
