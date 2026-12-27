//! Un modèle 3D (R287) dans le pilote : son fichier lu une fois, ses angles dessinés un à la fois,
//! son image posée à ses pixels, et tout ce qu'il rend en partant.

use std::sync::atomic::AtomicU64;

use recif_apercu::modele3d::{Finesse, Maillage, Teintes};
use recif_ui::GenreVue;

use super::*;
use crate::apercu::demandes::Partage;
use crate::apercu::modele3d::Vue3d;
use crate::apercu::{lecteurs, modele};

/// Les couleurs du thème, telles que la liaison les donne.
pub(super) const TEINTES: Teintes = Teintes {
    matiere: [172, 200, 50],
};

/// Ce que rend `demande` : le modèle, ou l'angle demandé.
pub(super) fn modele_lu(demande: &DemandeApercu, jeton: &Jeton) -> Result<Lu, Echec> {
    match &demande.quoi {
        Quoi::Vue3d(vue) => crate::apercu::modele3d::dessiner(vue, jeton),
        _ => Ok(Lu::Modele(maillage())),
    }
}

/// Un tétraèdre.
fn maillage() -> Partage<Maillage> {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join("a.obj");
    let texte = "v 0 0 0\nv 4 0 0\nv 0 4 0\nv 0 0 4\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";
    std::fs::write(&chemin, texte).unwrap();
    let jeton = Jeton::new(Default::default(), 0);
    Partage::new(recif_apercu::modele3d::lire_modele(&chemin, &jeton).unwrap())
}

/// Le départ, en dixièmes de degré.
const DEPART: (i32, i32) = (300, 200);

fn piece(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Modele3d,
    }
}

fn angle(demande: &DemandeApercu) -> &Vue3d {
    match &demande.quoi {
        Quoi::Vue3d(vue) => vue,
        autre => panic!("pas un angle : {autre:?}"),
    }
}

fn pose(demande: &DemandeApercu) -> (i32, i32) {
    let vue = angle(demande);
    (vue.lacet, vue.tangage)
}

/// Laisse finir la prochaine lecture, et reçoit sa réponse comme si elle avait pris `ms` : la finesse
/// en dépend, pas du temps que met la machine.
fn finir_en(b: &mut Banc, ms: u32) -> DemandeApercu {
    b.debut().lacher();
    let mut reponse = b.reponse();
    reponse.duree_ms = ms;
    let demande = reponse.demande.clone();
    b.apercu.recevoir(reponse);
    demande
}

fn finir(b: &mut Banc) -> DemandeApercu {
    finir_en(b, 0)
}

/// Le banc d'un modèle déjà montré, à son départ.
fn montre() -> Banc {
    let mut b = Banc::new(|_| Conduite::Modele);
    b.montrer(&piece("a.stl"));
    assert_eq!(finir(&mut b).quoi.sorte(), Sorte::Contenu);
    assert_eq!(pose(&finir(&mut b)), DEPART);
    assert!(b.apercu.attentes().is_empty());
    b
}

fn image(b: &Banc) -> Option<crate::pixels::Pixels> {
    b.apercu.etat().modele.image().cloned()
}

/// Les lectures du fichier, angles mis à part.
fn lectures_du_fichier(b: &Banc) -> usize {
    let releve = b.releve();
    releve.iter().filter(|d| d.quoi.lit_le_fichier()).count()
}

#[test]
fn glisser_tourne_le_modele() {
    let mut b = montre();
    let premier = angle(&b.releve()[1]).clone();
    assert_eq!(premier.cadre, b.apercu.etat().cadre_px());
    assert_eq!((premier.zoom, premier.teintes), (1000, TEINTES));
    let avant = image(&b);
    b.apercu.tourner((90.0, 0.0));
    let tourne = finir(&mut b);
    assert_eq!(pose(&tourne), (DEPART.0 + 450, DEPART.1));
    assert!(angle(&tourne).maillage == premier.maillage);
    assert_ne!(image(&b), avant);
    // Le tangage s'arrête avant que le modèle ne passe sur sa tête ; le lacet fait le tour.
    b.apercu.tourner((0.0, 9_000.0));
    assert_eq!(pose(&finir(&mut b)), (750, 890));
    b.apercu.tourner((-150.0, -9_000.0));
    assert_eq!(pose(&finir(&mut b)), (0, -890));
    assert_eq!(lectures_du_fichier(&b), 1);
}

#[test]
fn ancien_angle_jete() {
    let mut b = montre();
    b.apercu.tourner((10.0, 0.0));
    let ancien = b.debut();
    // Un autre fichier : l'angle du premier ne se montre pas sur lui.
    b.montrer(&piece("b.stl"));
    ancien.lacher();
    let reponse = b.reponse();
    assert_eq!(pose(&reponse.demande), (350, 200));
    assert!(matches!(reponse.lu, Err(Echec::Annule)), "{reponse:?}");
    assert!(!b.apercu.recevoir(reponse));
    assert_eq!(image(&b), None);
    finir(&mut b);
    // Il repart du départ.
    assert_eq!(pose(&finir(&mut b)), DEPART);
}

#[test]
fn un_angle_depasse_se_montre_puis_le_dernier_part() {
    let mut b = montre();
    let avant = image(&b);
    b.apercu.tourner((10.0, 0.0));
    let premier = b.debut();
    for _ in 0..20 {
        b.apercu.tourner((10.0, 0.0));
    }
    // Un seul se dessine, un seul attend ; l'image d'avant reste.
    assert_eq!(b.releve().len(), 3);
    assert_eq!(image(&b), avant);
    premier.lacher();
    let mut reponse = b.reponse();
    reponse.duree_ms = 0;
    assert!(b.apercu.recevoir(reponse), "il se montre");
    assert_ne!(image(&b), avant);
    assert_eq!(pose(&finir(&mut b)), (300 + 21 * 50, 200));
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve().len(), 4);
}

#[test]
fn un_modele_lourd_se_dessine_vite_tant_qu_on_le_tient() {
    let mut b = montre();
    // Une image nette de `ms`, puis la finesse des suivantes, tenu puis lâché.
    let finesses = |b: &mut Banc, ms: u32| {
        b.apercu.tourner((10.0, 0.0));
        finir_en(b, ms);
        b.apercu.tourner((10.0, 0.0));
        let tenu = angle(&finir(b)).finesse;
        b.apercu.lacher_modele();
        tenu
    };
    assert_eq!(finesses(&mut b, 33), Finesse::Nette);
    assert!(b.apercu.attentes().is_empty(), "lâché, déjà net");
    assert_eq!(finesses(&mut b, 34), Finesse::Rapide);
    let net = finir(&mut b);
    assert_eq!(angle(&net).finesse, Finesse::Nette);
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn changer_de_vue_lache_le_modele() {
    let mut b = montre();
    b.apercu.tourner((10.0, 0.0));
    finir_en(&mut b, 100);
    b.apercu.tourner((10.0, 0.0));
    assert_eq!(angle(&finir_en(&mut b, 100)).finesse, Finesse::Rapide);
    // Le bouton se relâchera sur une vue qui n'est plus là.
    b.apercu.ouvrir_en_grand();
    assert_eq!(angle(&finir_en(&mut b, 100)).finesse, Finesse::Nette);
    b.apercu.tourner((10.0, 0.0));
    assert_eq!(angle(&finir_en(&mut b, 100)).finesse, Finesse::Rapide);
    b.apercu.fermer_en_grand();
    assert_eq!(angle(&finir_en(&mut b, 100)).finesse, Finesse::Nette);
}

#[test]
fn l_angle_survit_a_la_vue_en_grand() {
    let mut b = montre();
    b.apercu.tourner((20.0, 10.0));
    finir(&mut b);
    b.apercu.lacher_modele();
    b.apercu.molette(2.0, (0.0, 0.0));
    assert_eq!(angle(&finir(&mut b)).zoom, 1563);
    b.apercu.ouvrir_en_grand();
    let grand = finir(&mut b);
    assert_eq!(angle(&grand).cadre, (1800, 1000));
    assert_eq!((pose(&grand), angle(&grand).zoom), ((400, 250), 1000));
    b.apercu.fermer_en_grand();
    assert_eq!(pose(&finir(&mut b)), (400, 250));
    // Une relecture le garde aussi, sur le maillage relu.
    b.montrer(&avec_taille(&piece("a.stl"), 12));
    finir(&mut b);
    let relu = finir(&mut b);
    assert_eq!(pose(&relu), (400, 250));
    assert!(angle(&relu).maillage != angle(&grand).maillage);
    // Caché puis revenu, encore.
    b.apercu.voir(Visibilite::Ferme);
    assert_eq!(image(&b), None);
    b.apercu.voir(Visibilite::Vu);
    finir(&mut b);
    assert_eq!(pose(&finir(&mut b)), (400, 250));
}

#[test]
fn le_theme_et_l_ecran_redessinent_l_angle_courant() {
    let mut b = montre();
    b.apercu.tourner((20.0, 0.0));
    finir(&mut b);
    let clair = Teintes {
        matiere: [109, 129, 3],
    };
    b.apercu.teindre(clair);
    let demande = finir(&mut b);
    assert_eq!(
        (pose(&demande), angle(&demande).teintes),
        ((400, 200), clair)
    );
    // Le même thème et la même place ne redessinent rien.
    b.apercu.teindre(clair);
    b.apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.0);
    assert!(b.apercu.attentes().is_empty());
    let avant = angle(&demande).cadre;
    b.apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.5);
    let demande = finir(&mut b);
    let voulu = |c: u32| (c as f32 * 1.5).round() as u32;
    assert_eq!(angle(&demande).cadre, (voulu(avant.0), voulu(avant.1)));
    // Son image se pose à ses pixels, qui remplissent le média.
    let place = modele::cadrage(b.apercu.etat()).place_image;
    assert_eq!(place.largeur * 1.5, angle(&demande).cadre.0 as f32);
    assert_eq!(place.hauteur * 1.5, angle(&demande).cadre.1 as f32);
    assert_eq!(lectures_du_fichier(&b), 1);
}

#[test]
fn la_molette_agrandit_et_le_double_clic_remet() {
    let mut b = montre();
    let zoom = |b: &Banc| modele::cadrage(b.apercu.etat()).zoom;
    assert_eq!(zoom(&b), "");
    b.apercu.molette(1.0, (0.0, 0.0));
    assert_eq!(angle(&finir(&mut b)).zoom, 1250);
    assert_eq!(zoom(&b), "125 %");
    b.apercu.molette(100.0, (0.0, 0.0));
    assert_eq!(angle(&finir(&mut b)).zoom, 8000);
    b.apercu.tourner((10.0, 0.0));
    finir(&mut b);
    b.apercu.remettre();
    let depart = finir(&mut b);
    assert_eq!((pose(&depart), angle(&depart).zoom), (DEPART, 1000));
    // Déjà ajusté, il ne rapetisse pas et ne se redessine pas.
    b.apercu.molette(-3.0, (0.0, 0.0));
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn le_maillage_part_avec_son_sujet() {
    let mut b = montre();
    let temoin = b.apercu.etat().maillage().unwrap().temoin();
    b.releve.lock().unwrap().clear();
    assert!(temoin.upgrade().is_some());
    b.montrer(&piece("b.stl"));
    // Le relevé du banc ne porte que la lecture du suivant.
    finir(&mut b);
    assert!(temoin.upgrade().is_none(), "un autre fichier");
    finir(&mut b);
    let temoin = b.apercu.etat().maillage().unwrap().temoin();
    b.releve.lock().unwrap().clear();
    b.apercu.voir(Visibilite::FenetreCachee);
    assert!(temoin.upgrade().is_none(), "la fenêtre cachée");
}

#[test]
fn un_dessin_rate_montre_la_fiche_sans_recommencer() {
    let mut b = Banc::new(|d| match d.quoi {
        Quoi::Vue3d(_) => Conduite::Panique,
        _ => Conduite::Modele,
    });
    b.montrer(&piece("a.stl"));
    finir(&mut b);
    let vue = modele::vue(b.apercu.etat());
    assert_eq!((vue.genre, vue.message.as_str()), (GenreVue::Rien, ""));
    let reponse = b.reponse();
    b.apercu.recevoir(reponse);
    let vue = modele::vue(b.apercu.etat());
    assert_eq!(vue.genre, GenreVue::Fiche);
    assert_eq!(Some(vue.message.as_str()), Echec::Illisible.message());
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn un_angle_ne_tient_pas_le_fichier() {
    let mut b = Banc::new(|_| Conduite::Modele);
    let sujet = piece("a.stl");
    let touches = vec![chemin(&sujet).to_path_buf()];
    b.montrer(&sujet);
    let lecture = b.debut();
    assert!(b.apercu.tient(&touches), "la lecture, si");
    lecture.lacher();
    let reponse = b.reponse();
    b.apercu.recevoir(reponse);
    let dessin = b.debut();
    assert!(!b.apercu.tient(&touches));
    // Une opération sur le fichier : le dessin reprend, et tourne toujours.
    b.apercu.lacher(7, touches);
    dessin.lacher();
    let annule = b.reponse();
    assert!(!b.apercu.recevoir(annule));
    assert_eq!(pose(&finir(&mut b)), DEPART);
    assert!(image(&b).is_some());
    b.apercu.tourner((10.0, 0.0));
    assert_eq!(pose(&finir(&mut b)), (350, 200));
    b.apercu.reprendre(7);
    assert!(b.apercu.attentes().is_empty());
}

/// Lit `octets`, un modèle nommé `nom`, par le vrai lecteur.
fn lire(nom: &str, octets: &[u8]) -> (Result<Lu, Echec>, Vec<Info>) {
    let dossier = tempfile::tempdir().unwrap();
    let chemin = dossier.path().join(nom);
    std::fs::write(&chemin, octets).unwrap();
    let demande = demande(chemin, Genre::Modele3d, contenu(CADRE));
    let jeton = Jeton::new(Arc::new(AtomicU64::new(1)), 1);
    lecteurs::lire(&demande, &jeton)
}

#[test]
fn un_modele_se_lit_par_son_lecteur() {
    let tore = include_bytes!("../../../../outils/rendus/medias/tore.stl");
    let (lu, infos) = lire("tore.stl", tore);
    assert!(matches!(lu, Ok(Lu::Modele(_))), "{lu:?}");
    let lignes: Vec<_> = infos
        .iter()
        .map(|i| (i.libelle, i.valeur.as_str()))
        .collect();
    assert_eq!(lignes[0], ("Triangles", "1 024"));
    assert_eq!(
        (lignes[1].0, lignes[2]),
        ("Dimensions", ("Format", "STL binaire"))
    );
    assert_eq!(infos.len(), lignes_au_plus(Genre::Modele3d, false) - 4);
    // L'objet d'un compilateur garde sa fiche ; un glTF en plusieurs fichiers est du texte.
    assert!(matches!(
        lire("main.obj", &[0x64, 0x86, 0, 0]).0,
        Ok(Lu::Rien)
    ));
    let gltf = br#"{"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
        "bufferViews":[{"buffer":0,"byteLength":36}],"buffers":[{"uri":"a.bin","byteLength":36}]}"#;
    let (lu, infos) = lire("a.gltf", gltf);
    assert!(matches!(lu, Ok(Lu::Texte(_))), "{lu:?}");
    assert!(infos.len() <= lignes_au_plus(Genre::Modele3d, false) - 4);
    assert_eq!(lire("a.stl", &[7; 50]).0.err(), Some(Echec::Illisible));
}

#[test]
fn le_journal_nomme_l_angle() {
    let mut b = montre();
    b.apercu.tourner((10.0, 0.0));
    b.debut().lacher();
    let mut reponse = b.reponse();
    reponse.duree_ms = 12;
    let ligne = reponse.ligne_du_journal(false);
    let voulue = r"aperçu : vue du modèle 3D « D:\…\*.stl » lue en 12 ms";
    assert_eq!(ligne.as_deref(), Some(voulue));
}
