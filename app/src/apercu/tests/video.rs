//! La vidéo de l'aperçu (R275 à R278, R295) : ce que son lecteur reçoit, sur une horloge que l'essai
//! avance, et où elle se pose. mpv n'est pas là. Sa fenêtre enfant s'essaie dans `enfants.rs`,
//! ce qui ne se lit pas dans `video/echecs.rs`, un son dans `video/son.rs`.

use recif_apercu::video::{EvenementLecteur, ModeLecture};
use recif_core::apercu::cadrage::Placement;
use recif_sys::images::GenreImage;
use recif_ui::GenreVue;

use super::*;
use crate::apercu::modele::{barre, cadrage, vue};
use crate::exterieur::OrdreLecteur::{self, Arreter, Chercher, Liberer, Pause, Son};

mod dossier;
mod echecs;
mod son;

const FOND: u32 = 0x10_1113;
const DELAI: Duration = Duration::from_millis(150);

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn film(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Video,
    }
}

fn charger(nom: &str) -> OrdreLecteur {
    OrdreLecteur::Charger {
        chemin: chemin(&film(nom)).to_path_buf(),
        mode: ModeLecture::Video,
        hwnd: None,
        fond: FOND,
    }
}

/// Un aperçu, son lecteur sans mpv, et l'heure.
struct Salle {
    b: Banc,
    t: Duration,
    fond: u32,
}

impl Salle {
    /// Des vidéos de `taille`.
    fn nouvelle(taille: Option<(u32, u32)>) -> Self {
        Self {
            b: Banc::new(move |demande| match demande.genre {
                Genre::Video => Conduite::Video(taille),
                Genre::Son => Conduite::Son,
                _ => Conduite::Retenue,
            }),
            t: Duration::ZERO,
            fond: FOND,
        }
    }

    /// `nom` se montre, et se lit.
    fn sur(nom: &str) -> Self {
        let mut s = Self::nouvelle(Some((640, 360)));
        s.choisir(&film(nom));
        assert_eq!(s.apres(DELAI), [charger(nom)]);
        s
    }

    /// Les ordres que veut l'aperçu maintenant.
    fn ordres(&mut self) -> Vec<OrdreLecteur> {
        let apercu = &mut self.b.apercu;
        apercu.suivre_la_lecture(self.fond, true, self.t).0
    }

    /// Les mêmes, `duree` plus tard.
    fn apres(&mut self, duree: Duration) -> Vec<OrdreLecteur> {
        self.t += duree;
        self.ordres()
    }

    /// Choisit `sujet`, lu ; rend les ordres d'avant sa lecture.
    fn choisir(&mut self, sujet: &Sujet) -> Vec<OrdreLecteur> {
        self.b.montrer(sujet);
        let ordres = self.ordres();
        self.b.finir_une_lecture();
        assert!(self.ordres().is_empty(), "elle attend un peu");
        ordres
    }

    fn dit(&mut self, evenement: EvenementLecteur) {
        self.b.apercu.recevoir_du_lecteur(evenement, self.t);
    }
}

#[test]
fn video_demarre_muette_sans_piste_son() {
    let mut s = Salle::nouvelle(Some((640, 360)));
    s.choisir(&film("extrait.mp4"));
    // Un seul ordre, et aucun `Son(true)` : mpv naît muet, sans piste son (R275).
    assert_eq!(s.apres(DELAI), [charger("extrait.mp4")]);
    s.dit(EvenementLecteur::Pret);
    s.dit(EvenementLecteur::PremiereImage);
    assert!(s.apres(ms(1000)).is_empty());
    assert!(!barre(s.b.apercu.etat()).son);
}

/// Le thème change sous elle (R2828) : elle continue, sur son fond ; la suivante prend le nouveau.
#[test]
fn une_video_en_cours_ne_redemarre_pas() {
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::Pret);
    s.dit(EvenementLecteur::PremiereImage);
    s.fond = 0xFF_FFFF;
    assert!(s.apres(ms(1000)).is_empty());
    s.choisir(&film("b.mp4"));
    let attendu = OrdreLecteur::Charger {
        chemin: chemin(&film("b.mp4")).to_path_buf(),
        mode: ModeLecture::Video,
        hwnd: None,
        fond: 0xFF_FFFF,
    };
    assert_eq!(s.apres(DELAI), [attendu]);
}

#[test]
fn son_retabli_seulement_au_clic() {
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::Position {
        secondes: 1.0,
        duree: 10.0,
    });
    let a = &mut s.b.apercu;
    assert_eq!(a.lire_ou_pause(s.t), [Pause(true)]);
    assert_eq!(a.lire_ou_pause(s.t), [Pause(false)]);
    assert_eq!(a.aller_a(0.5, s.t), [Chercher(5.0)]);
    assert!(!barre(a.etat()).son);
    assert_eq!(a.basculer_son(), [Son(true)]);
    assert!(barre(a.etat()).son);
    assert_eq!(a.basculer_son(), [Son(false)]);
    a.basculer_son();
    // La suivante est muette.
    s.choisir(&film("b.mp4"));
    assert_eq!(s.apres(DELAI), [charger("b.mp4")]);
    assert!(!barre(s.b.apercu.etat()).son);
}

#[test]
fn lecture_arretee_quand_la_selection_change() {
    let mut s = Salle::sur("a.mp4");
    assert_eq!(s.choisir(&photo("b.jpg")), [Arreter]);
    assert!(s.apres(DELAI).is_empty(), "une fois");
}

#[test]
fn changer_d_onglet_arrete_la_video() {
    // L'onglet montré donne son sujet à l'aperçu : ici, un dossier.
    let mut s = Salle::sur("a.mp4");
    assert_eq!(
        s.choisir(&Sujet::Dossier(element("Projets", true))),
        [Arreter]
    );
    assert!(s.apres(DELAI).is_empty(), "aucun nouveau Charger");
}

#[test]
fn passer_vite_ne_lit_que_la_derniere() {
    let mut s = Salle::nouvelle(Some((640, 360)));
    for nom in ["a.mp4", "b.mp4", "c.mp4"] {
        s.choisir(&film(nom));
        assert!(s.apres(ms(100)).is_empty(), "{nom} ne fait que passer");
    }
    assert_eq!(s.apres(ms(50)), [charger("c.mp4")]);
}

#[test]
fn apercu_cache_arrete_la_video_puis_la_reprend() {
    let mut s = Salle::sur("a.mp4");
    s.b.apercu.basculer_son();
    s.b.apercu.voir(Visibilite::Ferme);
    assert_eq!(s.ordres(), [Arreter]);
    s.b.apercu.voir(Visibilite::Vu);
    s.b.finir_une_lecture();
    s.ordres();
    assert_eq!(s.apres(DELAI), [charger("a.mp4")], "du début, muette");
    assert!(!barre(s.b.apercu.etat()).son);
}

#[test]
fn la_fenetre_cachee_libere_tout_de_suite() {
    let mut s = Salle::sur("a.mp4");
    s.b.apercu.voir(Visibilite::FenetreCachee);
    assert_eq!(s.ordres(), [Arreter, Liberer]);
    assert!(s.apres(ms(60_000)).is_empty(), "une fois");
    // Fermé d'abord, puis la fenêtre se cache pendant les 30 s.
    let mut s = Salle::sur("a.mp4");
    s.b.apercu.voir(Visibilite::Ferme);
    assert_eq!(s.ordres(), [Arreter]);
    s.b.apercu.voir(Visibilite::FenetreCachee);
    assert_eq!(s.ordres(), [Liberer]);
    // Rien n'a été lu : rien à libérer.
    let mut s = Salle::nouvelle(None);
    s.b.apercu.voir(Visibilite::FenetreCachee);
    assert!(s.ordres().is_empty());
}

#[test]
fn lecteur_libere_30_s_apres_l_arret() {
    let mut s = Salle::sur("a.mp4");
    assert_eq!(s.choisir(&photo("b.jpg")), [Arreter]);
    let arret = s.t;
    let (ordres, delai) = s.b.apercu.suivre_la_lecture(FOND, true, arret);
    assert!(ordres.is_empty());
    assert_eq!(delai, Some(ms(30_000)), "le tir");
    assert!(s.apres(ms(29_999)).is_empty());
    assert_eq!(s.apres(ms(1)), [Liberer]);
    let (_, delai) = s.b.apercu.suivre_la_lecture(FOND, true, s.t);
    assert_eq!(delai, None, "plus rien ne tourne");

    // Une vidéo 10 s après l'arrêt repousse l'échéance à 30 s après le sien.
    let mut s = Salle::sur("a.mp4");
    s.choisir(&photo("b.jpg"));
    s.t += ms(10_000);
    s.choisir(&film("c.mp4"));
    assert_eq!(s.apres(DELAI), [charger("c.mp4")]);
    assert!(s.apres(ms(40_000)).is_empty(), "elle se lit");
    assert_eq!(s.choisir(&photo("b.jpg")), [Arreter]);
    assert!(s.apres(ms(29_999)).is_empty());
    assert_eq!(s.apres(ms(1)), [Liberer]);
}

#[test]
fn a_la_fin_la_derniere_image_reste_puis_la_video_se_relit() {
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::PremiereImage);
    s.dit(EvenementLecteur::Position {
        secondes: 2.0,
        duree: 2.0,
    });
    // mpv se met en pause au bout, sur la dernière image.
    s.dit(EvenementLecteur::Fin);
    s.dit(EvenementLecteur::EnPause(true));
    assert!(s.apres(ms(10_000)).is_empty());
    assert!(s.b.apercu.etat().lecture.a_son_image());
    let b = barre(s.b.apercu.etat());
    assert_eq!(
        (b.lit, b.avance, b.temps.as_str()),
        (false, 1.0, "0:02 / 0:02")
    );
    // Lire la relance du début, dans le même lecteur.
    assert_eq!(s.b.apercu.lire_ou_pause(s.t), [Chercher(0.0), Pause(false)]);
    assert!(barre(s.b.apercu.etat()).lit);
    assert!(s.apres(ms(40_000)).is_empty(), "elle se lit");
    // Finie depuis 30 s, elle rend le processus, et l'affiche revient.
    s.dit(EvenementLecteur::Fin);
    assert!(s.apres(ms(29_999)).is_empty());
    assert_eq!(s.apres(ms(1)), [Liberer]);
    assert!(!s.b.apercu.etat().lecture.a_son_image());
    assert!(!barre(s.b.apercu.etat()).lit);
    assert!(s.apres(ms(1000)).is_empty(), "elle ne repart pas seule");
    s.b.apercu.lire_ou_pause(s.t);
    assert_eq!(s.ordres(), [charger("a.mp4")], "tout de suite");
}

#[test]
fn la_duree_de_windows_tient_jusqu_a_celle_de_mpv() {
    let mut s = Salle::nouvelle(Some((640, 360)));
    s.choisir(&film("a.mp4"));
    let temps = |s: &Salle| barre(s.b.apercu.etat()).temps;
    assert_eq!(temps(&s), "0:00 / 0:08", "avant même de se lire");
    s.apres(DELAI);
    assert_eq!(temps(&s), "0:00 / 0:08");
    assert_eq!(s.b.apercu.aller_a(0.5, s.t), [Chercher(4.0)]);
    s.dit(EvenementLecteur::Position {
        secondes: 4.0,
        duree: 9.0,
    });
    assert_eq!(temps(&s), "0:04 / 0:09");
    // Finie et libérée, l'affiche revient, et le début avec elle.
    s.dit(EvenementLecteur::Fin);
    s.apres(ms(30_000));
    assert_eq!(temps(&s), "0:00 / 0:09");
}

#[test]
fn un_clic_sur_la_piste_apres_la_fin_y_va() {
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::Position {
        secondes: 8.0,
        duree: 8.0,
    });
    s.dit(EvenementLecteur::Fin);
    assert_eq!(s.b.apercu.aller_a(0.25, s.t), [Chercher(2.0)]);
    let b = barre(s.b.apercu.etat());
    assert_eq!((b.avance, b.temps.as_str()), (0.25, "0:02 / 0:08"));
    assert!(s.apres(ms(40_000)).is_empty(), "elle n'est plus finie");
}

#[test]
fn l_affiche_a_la_place_et_les_pixels_de_la_video() {
    // Le média fait 600 × 400 pour neuf lignes d'infos, une de plus que n'en a une vidéo, la barre et
    // son écart 48 : la vidéo s'ajuste à 600 px de large.
    let mut s = Salle::nouvelle(Some((1920, 1080)));
    s.choisir(&film("a.mp4"));
    let genre = GenreImage::Affiche {
        largeur: 600,
        hauteur: 338,
    };
    s.b.recevoir_les_images();
    let demandes = s.b.images_demandees.lock().unwrap().clone();
    assert_eq!(demandes.len(), 1);
    assert_eq!((demandes[0].genre, demandes[0].taille_px), (genre, 600));
    s.b.apercu.zone(600.0, 426.0);
    let place = Placement {
        x: 0.0,
        y: 20.0,
        largeur: 600.0,
        hauteur: 338.0,
    };
    let c = cadrage(s.b.apercu.etat());
    assert_eq!(c.place_image, place);
    let (pixels, ou) = c.region.expect("l'affiche");
    assert_eq!(pixels.taille(), (600, 338));
    assert_eq!(ou, place);
    let b = barre(s.b.apercu.etat());
    assert_eq!((b.place.y, b.place.hauteur), (366.0, 40.0), "8 px dessous");
    assert_eq!((b.place.x, b.place.largeur), (0.0, 600.0));
    // En grand, elle ne s'agrandit pas : un pixel réel par pixel logique au plus.
    s.b.apercu.ouvrir_en_grand();
    let place = cadrage(s.b.apercu.etat()).place_image;
    assert_eq!((place.largeur, place.hauteur), (1692.0, 952.0));
    assert!(s.apres(DELAI) == [charger("a.mp4")], "une seule lecture");
}

#[test]
fn une_video_etroite_garde_une_barre_large() {
    let mut s = Salle::nouvelle(Some((100, 300)));
    s.choisir(&film("a.mp4"));
    s.b.apercu.zone(600.0, 400.0);
    let etat = s.b.apercu.etat();
    let video = cadrage(etat).place_image;
    assert_eq!((video.x, video.largeur), (250.0, 100.0));
    let place = barre(etat).place;
    assert_eq!((place.x, place.largeur), (140.0, 320.0));
}

#[test]
fn une_taille_inconnue_prend_tout_le_media() {
    let mut s = Salle::nouvelle(None);
    s.choisir(&film("a.mkv"));
    let place = cadrage(s.b.apercu.etat()).place_image;
    assert_eq!((place.largeur, place.hauteur), (600.0, 378.0));
    // Son affiche en dit les proportions : la barre vient sous l'image.
    let mut s = Salle::nouvelle(None);
    s.choisir(&film("cinema.mkv"));
    s.b.recevoir_les_images();
    let etat = s.b.apercu.etat();
    let place = cadrage(etat).place_image;
    assert_eq!((place.largeur, place.hauteur), (600.0, 189.0));
    assert_eq!(barre(etat).place.y, place.y + 189.0 + 8.0);
    s.b.recevoir_les_images();
    assert_eq!(s.b.images_demandees.lock().unwrap().len(), 1, "une fois");
}

#[test]
fn a_la_fin_la_barre_est_pleine() {
    // La dernière image commence avant la fin.
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::Position {
        secondes: 3.96,
        duree: 4.0,
    });
    s.dit(EvenementLecteur::Fin);
    let b = barre(s.b.apercu.etat());
    assert_eq!((b.avance, b.temps.as_str()), (1.0, "0:04 / 0:04"));
}

#[test]
fn sans_duree_la_piste_ne_se_clique_pas() {
    let mut s = Salle::sur("direct.mkv");
    s.dit(EvenementLecteur::Position {
        secondes: 12.0,
        duree: 0.0,
    });
    let b = barre(s.b.apercu.etat());
    assert_eq!((b.temps.as_str(), b.avance), ("0:12", 0.0));
    for part in [0.0, 0.5] {
        assert!(s.b.apercu.aller_a(part, s.t).is_empty(), "{part}");
    }
    assert_eq!(barre(s.b.apercu.etat()).temps, "0:12");
}

#[test]
fn un_clic_tout_au_bout_d_une_video_arretee_est_sa_fin() {
    // mpv, en pause, ne redit pas qu'il est au bout.
    let mut s = Salle::sur("a.mp4");
    s.dit(EvenementLecteur::Position {
        secondes: 8.0,
        duree: 8.0,
    });
    s.dit(EvenementLecteur::Fin);
    s.dit(EvenementLecteur::EnPause(true));
    assert!(s.b.apercu.aller_a(0.999, s.t).is_empty(), "elle y est déjà");
    assert_eq!(s.b.apercu.lire_ou_pause(s.t), [Chercher(0.0), Pause(false)]);
    // En pause au milieu, elle y va, et finit : les 30 s comptent de là.
    s.b.apercu.lire_ou_pause(s.t);
    assert_eq!(s.b.apercu.aller_a(1.0, s.t), [Chercher(8.0)]);
    let b = barre(s.b.apercu.etat());
    assert_eq!((b.lit, b.avance), (false, 1.0));
    assert!(s.apres(ms(29_999)).is_empty());
    assert_eq!(s.apres(ms(1)), [Liberer]);
    // En marche, mpv y finira de lui-même.
    let mut s = Salle::sur("a.mp4");
    assert_eq!(s.b.apercu.aller_a(1.0, s.t), [Chercher(8.0)]);
    assert!(barre(s.b.apercu.etat()).lit);
}
