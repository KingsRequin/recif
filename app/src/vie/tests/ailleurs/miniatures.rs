//! Les miniatures d'un téléphone (R2217) : lesquelles se lisent, quand, et combien à la fois.

use recif_core::distant::Panne;

use super::apercu::{PATIENCE, PNG, telephone};
use super::rapporter::Copie;
use super::*;
use crate::ailleurs::est_occupe;
use crate::liaison::essais::relire;

impl Essai {
    /// Un téléphone qui porte `nombre` photos, chacune un PNG entier.
    fn photos(nombre: usize) -> Self {
        Self::apercevoir(&telephone(), |lieux, hote| {
            for n in 0..nombre {
                lieux.fichier(hote, format!("/sdcard/DCIM/{n:04}.png"), PNG);
            }
        })
    }

    fn defiler(&self, haut: f32) {
        self.ui.invoke_defiler_la_liste(UN, haut);
        self.ui.window().request_redraw();
        self.geste(|p| p.invoke_vue_changee(UN));
    }

    fn avec_leur_image(&self) -> usize {
        let lignes = lignes_de(self.numero, Cote::Premier).into_iter();
        lignes.filter(|ligne| ligne.a_image).count()
    }
}

/// Le téléphone est peu puissant et sur batterie : seules les lignes qui se voient, une fois arrêtées, lui coûtent.
#[test]
fn defiler_deux_mille_photos_n_en_lit_que_les_visibles() {
    let e = Essai::photos(2000);
    assert_eq!(e.lectures(), 0, "à peine arrivé");
    for cran in 1..50 {
        e.defiler(cran as f32 * 300.0);
        e.banc.vivre(Duration::from_millis(100));
        e.tourner();
    }
    assert_eq!(e.lectures(), 0, "pendant le défilement");
    e.patienter();
    let visibles = e.lectures();
    assert!((10..60).contains(&visibles), "{visibles}");
    assert_eq!(e.avec_leur_image(), visibles);
    // Rien ne se relit : ni sans bouger, ni en revenant sur ses pas.
    e.patienter();
    e.defiler(0.0);
    e.patienter();
    let au_debut = e.lectures();
    assert!(au_debut > visibles);
    e.defiler(49.0 * 300.0);
    e.patienter();
    assert_eq!(e.lectures(), au_debut);
}

/// Un serveur n'en a pas ; une image abîmée garde son pictogramme, et les autres viennent.
#[test]
fn une_miniature_ne_vient_que_d_un_telephone() {
    let remplir = |lieux: &recif_distant::Faux, hote: &Hote, dossier: &str| {
        lieux.fichier(hote, format!("{dossier}/abimee.jpg"), vec![0xff; 900]);
        lieux.fichier(hote, format!("{dossier}/bonne.png"), PNG);
        lieux.gros_fichier(hote, format!("{dossier}/enorme.png"), (8 << 20) + 1);
        lieux.gros_fichier(hote, format!("{dossier}/film.mp4"), 900);
        lieux.special(hote, format!("{dossier}/tube.png"));
    };
    let e = Essai::apercevoir(&app(), |lieux, hote| remplir(lieux, hote, "/srv/app"));
    e.patienter();
    assert_eq!((e.lectures(), e.avec_leur_image()), (0, 0));
    let hote = telephone().hote;
    remplir(&e.fictif.lieux, &hote, "/sdcard/DCIM");
    aller(e.numero, Lieu::ailleurs(telephone()));
    e.tourner();
    e.patienter();
    assert_eq!((e.lectures(), e.avec_leur_image()), (2, 1));
}

/// Fenêtre fermée, cachée ou réduite, rien ne se lit pour elle, ni ne reprend avant qu'elle se voie de nouveau.
#[test]
fn fenetre_cachee_aucune_miniature_ne_se_lit() {
    let e = Essai::photos(5);
    e.fictif.lieux.par_blocs_de(10);
    let retenues = e.retenir_les_lectures(2);
    e.banc.vivre(PATIENCE);
    e.sans_attendre();
    retenues.attendre(2);
    e.se_voit(false);
    retenues.lacher();
    for _ in 0..3 {
        e.patienter();
    }
    // Le bloc en route de chacune, et celui d'après, où elle s'arrête.
    let lus = e.fictif.lieux.octets_lus();
    assert!(lus <= 40, "{lus}");
    assert_eq!((e.lectures(), e.avec_leur_image()), (2, 0));
    e.se_voit(true);
    e.patienter();
    assert_eq!(e.avec_leur_image(), 5);
}

/// Le délai armé ne part pas non plus.
#[test]
fn cachee_avant_la_fin_du_defilement_rien_ne_part() {
    let e = Essai::photos(5);
    e.se_voit(false);
    e.patienter();
    assert_eq!(e.lectures(), 0);
}

/// Une vraie copie, de F7 à sa fin : ni miniature ni aperçu pendant ; et rien après, si la fenêtre ne se voit plus.
#[test]
fn rien_ne_se_lit_pendant_une_copie_ni_apres_fenetre_cachee() {
    let c = Copie::depuis(telephone());
    let (e, hote) = (&c.e, telephone().hote);
    e.ui.window().set_size(PhysicalSize::new(2400, 1000));
    for nom in ["a.png", "b.png", "c.png"] {
        e.fictif
            .lieux
            .fichier(&hote, format!("/sdcard/DCIM/{nom}"), PNG);
    }
    relire(e.numero, Cote::Premier);
    e.tourner();
    e.fictif.retenir.set(true);
    e.pointer("a.png");
    c.f7();
    e.tourner();
    assert!(c.occupe() && est_occupe(&hote));
    e.patienter();
    assert_eq!((e.lectures(), e.avec_leur_image()), (0, 0));
    let dit = e.fiche().0;
    assert!(
        dit.starts_with("Une copie est en cours avec ce téléphone"),
        "{dit}"
    );
    e.se_voit(false);
    e.fictif.retenir.set(false);
    e.fictif.finir();
    c.tourner();
    e.patienter();
    e.patienter();
    assert!(!est_occupe(&hote));
    assert_eq!(e.lectures(), 1, "celle de la copie");
    e.se_voit(true);
    e.patienter();
    assert_eq!(e.avec_leur_image(), 3);
    assert_eq!(
        e.apercu().genre,
        recif_ui::GenreVue::Image,
        "{:?}",
        e.fiche()
    );
}

/// Défaire un renommage, et chercher ce qu'un geste a besoin de savoir, parlent aussi au téléphone.
#[test]
fn ce_qui_se_defait_ou_se_prepare_occupe_aussi() {
    let c = Copie::depuis(telephone());
    let (e, hote) = (&c.e, telephone().hote);
    e.fictif.lieux.fichier(&hote, "/sdcard/DCIM/a.txt", "abc");
    relire(e.numero, Cote::Premier);
    e.tourner();
    e.pointer("a.txt");
    c.touche(Key::F2, false);
    c.nommer("b.txt");
    e.fictif.retenir.set(true);
    assert!(!est_occupe(&hote));
    e.texte("z", true, false);
    e.tourner();
    assert!(c.occupe() && est_occupe(&hote), "Ctrl+Z");
    e.fictif.retenir.set(false);
    e.fictif.finir();
    c.tourner();
    assert!(!est_occupe(&hote));

    // Envoyer demande d'abord au téléphone ce qui porte déjà ce nom.
    c.poser("c.txt", "abc");
    c.choisir_en_face(0);
    e.fictif.lieux.taire(&hote, true);
    let f7 = char::from(Key::F7).to_string();
    (e.ui).invoke_touche_liste(f7.into(), false, false, false, false, false);
    e.sans_attendre();
    assert!(est_occupe(&hote), "la préparation");
    e.fictif.lieux.taire(&hote, false);
    c.tourner();
    assert!(!est_occupe(&hote));
}

/// Le téléphone ne lit jamais plus de deux fichiers à la fois, l'aperçu compris.
#[test]
fn jamais_plus_de_deux_lectures_a_la_fois() {
    let e = Essai::photos(8);
    e.fictif
        .lieux
        .fichier(&telephone().hote, "/sdcard/DCIM/a.txt", "abc");
    relire(e.numero, Cote::Premier);
    e.tourner();
    e.fictif.lieux.par_blocs_de(10);
    let retenues = e.retenir_les_lectures(6);
    e.banc.vivre(PATIENCE);
    e.sans_attendre();
    retenues.attendre(2);
    retenues.aucune_autre();
    e.pointer_sans_attendre("a.txt");
    e.banc.vivre(PATIENCE);
    e.sans_attendre();
    retenues.aucune_autre();
    retenues.lacher();
    e.patienter();
    assert_eq!(e.fictif.lieux.lectures_a_la_fois(), 2);
    assert_eq!(e.avec_leur_image(), 8);
    assert_eq!(e.apercu().genre, recif_ui::GenreVue::Texte);
}

/// Les miniatures qu'une session coupée emporte reviennent seules.
#[test]
fn une_session_perdue_se_reprend() {
    let e = Essai::photos(5);
    let (lieux, hote) = (&e.fictif.lieux, telephone().hote);
    lieux.rater(&hote, Geste::Lire, Panne::Coupee);
    e.patienter();
    e.patienter();
    assert_eq!(e.avec_leur_image(), 5);
}

/// Une coupure ancienne, réparée depuis, n'empêche pas de reprendre après la suivante.
#[test]
fn chaque_coupure_se_reprend() {
    let e = Essai::photos(5);
    let (lieux, hote) = (&e.fictif.lieux, telephone().hote);
    e.patienter();
    assert_eq!(e.avec_leur_image(), 5);
    for contenu in [[PNG, &[0]].concat(), [PNG, &[0, 0]].concat()] {
        // Deux photos à la fois : les deux sessions sont ouvertes, quel que soit l'ouvrier qui lira la suivante. Fermée,
        // la sienne ne se rouvrirait pas d'elle-même, et la seconde panne serait une seconde coupure.
        for nom in ["0003", "0004"] {
            lieux.fichier(&hote, format!("/sdcard/DCIM/{nom}.png"), contenu.clone());
        }
        let retenues = e.retenir_les_lectures(2);
        relire(e.numero, Cote::Premier);
        e.tourner();
        e.banc.vivre(PATIENCE);
        e.sans_attendre();
        retenues.attendre(2);
        retenues.lacher();
        e.patienter();
        assert_eq!(e.avec_leur_image(), 5);
        // Une photo change : elle seule se redemande, dans la même vue.
        lieux.fichier(&hote, "/sdcard/DCIM/0000.png", contenu);
        // Après la première, la session se rouvre d'elle-même.
        for _ in 0..2 {
            lieux.rater(&hote, Geste::Lire, Panne::Coupee);
        }
        relire(e.numero, Cote::Premier);
        e.tourner();
        // La coupure, puis la reprise.
        e.patienter();
        e.patienter();
        assert_eq!(e.avec_leur_image(), 5);
    }
}

#[test]
fn un_telephone_parti_n_est_pas_appele_sans_fin() {
    let e = Essai::photos(5);
    let (lieux, hote) = (&e.fictif.lieux, telephone().hote);
    let avant = lieux.compte(Geste::Ouvrir);
    lieux.fermer(&hote, Some(Panne::Injoignable));
    for _ in 0..6 {
        e.patienter();
    }
    let essais = lieux.compte(Geste::Ouvrir) - avant;
    assert!((1..=4).contains(&essais), "{essais}");
}

/// Changée pendant qu'elle se lisait, une photo n'a pas l'image de l'ancienne : elle l'aura quand la liste se relira.
#[test]
fn une_photo_qui_change_en_route_n_a_pas_d_image() {
    let e = Essai::photos(1);
    let (lieux, hote) = (&e.fictif.lieux, telephone().hote);
    lieux.par_blocs_de(10);
    let ici = hote.clone();
    lieux.pendant(&hote, Geste::Lire, move |lieux| {
        let autre = [PNG, &[0]].concat();
        lieux.fichier(&ici, "/sdcard/DCIM/0000.png", autre);
    });
    e.patienter();
    assert_eq!((e.lectures(), e.avec_leur_image()), (1, 0));
    relire(e.numero, Cote::Premier);
    e.tourner();
    e.patienter();
    assert_eq!((e.lectures(), e.avec_leur_image()), (2, 1));
}

impl Essai {
    /// Ce qui attend déjà la boucle se fait, sans attendre ce qui se lit.
    fn sans_attendre(&self) {
        for _ in 0..5 {
            slint::platform::update_timers_and_animations();
            while let Ok(travail) = self.boucle.try_recv() {
                travail();
            }
        }
    }
}
