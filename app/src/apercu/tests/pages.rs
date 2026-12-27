//! Les pages d'un PDF dans le pilote (R280) : demandées quand elles se voient, trois à la fois,
//! gardées dans un budget, l'endroit où l'on en est tenu d'une vue à l'autre.

use tempfile::TempDir;

use super::*;
use crate::apercu::modele::{self, Feuilles};
use crate::apercu::pages::BUDGET;

/// Un PDF dont les pages ont ces formes, une bande noire au bas de chacune.
fn pdf(formes: &[(u32, u32)]) -> Vec<u8> {
    let enfants: String = (0..formes.len())
        .map(|i| format!("{} 0 R ", i + 4))
        .collect();
    let bande = "0 0 5000 20 re f";
    let mut objets = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{enfants}] /Count {} >>",
            formes.len()
        ),
        format!("<< /Length {} >>\nstream\n{bande}\nendstream", bande.len()),
    ];
    objets.extend(formes.iter().map(|(l, h)| {
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {l} {h}] /Resources << >> /Contents 3 0 R >>"
        )
    }));
    let mut sortie = "%PDF-1.4\n".to_owned();
    let mut lignes = String::new();
    for (i, objet) in objets.iter().enumerate() {
        lignes += &format!("{:010} 00000 n \n", sortie.len());
        sortie += &format!("{} 0 obj\n{objet}\nendobj\n", i + 1);
    }
    let (nombre, table) = (objets.len() + 1, sortie.len());
    sortie += &format!(
        "xref\n0 {nombre}\n0000000000 65535 f \n{lignes}trailer\n\
         << /Size {nombre} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
    );
    sortie.into_bytes()
}

/// Des pages quatre fois plus larges que hautes : dans le média du banc (600 × 400), 592 × 148,
/// une tous les 160 px, trois à la fois.
const BANDEAU: (u32, u32) = (800, 200);

/// Un banc qui montre un PDF aux pages de ces formes, son document lu, ses pages pas encore.
fn ouvert(formes: &[(u32, u32)]) -> (Banc, Sujet, TempDir) {
    ouvert_par(formes, |_| Conduite::Vraie)
}

fn ouvert_par(
    formes: &[(u32, u32)],
    conduite: impl Fn(&DemandeApercu) -> Conduite + Send + Sync + 'static,
) -> (Banc, Sujet, TempDir) {
    let dossier = tempfile::tempdir().unwrap();
    let mut element = element("a.pdf", false);
    element.chemin = dossier.path().join("a.pdf");
    std::fs::write(&element.chemin, pdf(formes)).unwrap();
    let sujet = Sujet::Fichier {
        element,
        genre: Genre::Pdf,
    };
    let mut b = Banc::new(conduite);
    b.montrer(&sujet);
    b.finir_une_lecture();
    let etat = b.apercu.etat();
    assert!(matches!(etat.lu, Some(Ok(Lu::Pdf(_)))), "{:?}", etat.lu);
    (b, sujet, dossier)
}

/// Le numéro de la page demandée.
fn numero(demande: &DemandeApercu) -> u32 {
    match demande.quoi {
        Quoi::Page { numero, .. } => numero,
        ref autre => panic!("{autre:?}"),
    }
}

/// Mène toutes les lectures à leur réponse ; rend les pages lues, dans l'ordre où elles sont
/// revenues.
fn finir(b: &mut Banc) -> Vec<u32> {
    let mut lues = Vec::new();
    while !b.apercu.attentes().is_empty() {
        b.debut().lacher();
        let reponse = b.reponse();
        if matches!(reponse.demande.quoi, Quoi::Page { .. }) {
            lues.push(numero(&reponse.demande));
        }
        b.apercu.recevoir(reponse);
    }
    lues
}

fn feuilles(b: &Banc) -> Feuilles {
    modele::feuilles(b.apercu.etat())
}

#[test]
fn pages_demandees_seulement_quand_elles_se_voient() {
    let (mut b, _, _dossier) = ouvert(&[BANDEAU; 40]);
    // Les 40 ont leur place ; trois se voient, encore vides.
    let vues = feuilles(&b);
    assert_eq!(vues.hauteur, 40.0 * 160.0 - 12.0);
    assert_eq!(vues.pages.len(), 3);
    assert!(vues.pages.iter().all(|p| p.image.is_none() && !p.illisible));
    let mut lues = finir(&mut b);
    lues.sort_unstable();
    assert_eq!(lues, [0, 1, 2], "les autres ne se lisent pas");
    assert!(feuilles(&b).pages.iter().all(|p| p.image.is_some()));
    // Cinq pages à la fois (10 à 14) : trois en route au plus.
    b.apercu.defiler_les_pages(1600.0);
    b.apercu.carte(Some(carte((600, 700))), EN_GRAND, 1.0);
    assert_eq!(b.apercu.voulues.a_faire().len(), 3);
    let mut lues = finir(&mut b);
    lues.sort_unstable();
    assert_eq!(lues.len(), feuilles(&b).pages.len());
    assert_eq!(lues, [10, 11, 12, 13, 14]);
}

#[test]
fn le_haut_de_la_vue_se_lit_d_abord() {
    let (mut b, _, _dossier) = ouvert(&[BANDEAU; 40]);
    assert_eq!(finir(&mut b), [0, 1, 2]);
}

#[test]
fn une_page_depassee_ne_se_demande_plus() {
    let (mut b, _, _dossier) = ouvert(&[BANDEAU; 40]);
    let en_route = b.debut();
    // Loin, d'un trait : seules celles de l'arrivée restent voulues.
    for _ in 0..20 {
        b.apercu.defiler_les_pages(160.0);
    }
    let voulues = b.apercu.voulues.a_faire();
    let mut voulues: Vec<u32> = voulues.iter().map(numero).collect();
    voulues.sort_unstable();
    assert_eq!(voulues, [20, 21, 22]);
    en_route.lacher();
    let reponse = b.reponse();
    assert!(!b.apercu.recevoir(reponse), "périmée, elle est jetée");
    finir(&mut b);
    let mut lues: Vec<u32> = b.releve()[1..].iter().map(numero).collect();
    lues.sort_unstable();
    assert_eq!(lues, [0, 20, 21, 22]);
}

#[test]
fn les_pages_gardees_tiennent_dans_le_budget() {
    // Des pages de 1 200 × 1 200 en grand : 5,8 Mo chacune.
    let (mut b, _, _dossier) = ouvert(&[(500, 500); 40]);
    b.apercu.ouvrir_en_grand();
    finir(&mut b);
    let mut au_plus = 0;
    for _ in 0..45 {
        b.apercu.defiler_les_pages(1000.0);
        let avant = feuilles(&b);
        finir(&mut b);
        let apres = feuilles(&b);
        assert_eq!(avant.defilement, apres.defilement, "rien ne saute");
        au_plus = au_plus.max(b.apercu.etat().pages.octets());
    }
    assert!(au_plus <= BUDGET, "{au_plus}");
    assert!(au_plus > BUDGET / 2, "le budget sert : {au_plus}");
    // Une voisine est gardée ; la première, lâchée, se relit à sa place.
    b.apercu.defiler_les_pages(-1212.0);
    assert!(finir(&mut b).is_empty());
    b.apercu.defiler_les_pages(-100_000.0);
    assert!(feuilles(&b).pages[0].image.is_none());
    assert_eq!(feuilles(&b).pages[0].place.y, 0.0);
    assert!(finir(&mut b).contains(&0));
}

#[test]
fn une_page_se_refait_a_la_largeur_de_la_vue() {
    let (mut b, _, _dossier) = ouvert(&[(595, 842); 10]);
    finir(&mut b);
    let taille = |b: &Banc| {
        let vues = feuilles(b);
        let (pixels, place) = vues.pages[0].image.clone().expect("rendue");
        let page = vues.pages[0].place;
        (
            pixels.taille(),
            (place.largeur, place.hauteur),
            (page.largeur, page.hauteur),
        )
    };
    let panneau = taille(&b);
    assert_eq!(panneau, ((592, 838), (592.0, 838.0), (592.0, 838.0)));
    b.apercu.defiler_les_pages(1700.0);
    finir(&mut b);
    let premiere = |b: &Banc| b.apercu.voulues.a_faire().iter().map(numero).min();
    b.apercu.ouvrir_en_grand();
    // La même page, plus grande ; l'image d'avant en attendant, à ses pixels.
    assert_eq!(premiere(&b), Some(2));
    let attente = taille(&b);
    assert_eq!((attente.0, attente.2), ((592, 838), (1200.0, 1698.0)));
    assert_eq!(attente.1, (592.0, 838.0));
    finir(&mut b);
    assert_eq!(taille(&b).0, (1200, 1698));
    // Un écran à 1,5 : ses pixels, pour la même place.
    b.apercu.carte(Some(carte(CADRE)), EN_GRAND, 1.5);
    finir(&mut b);
    let (pixels, place, _) = taille(&b);
    assert_eq!((pixels, place.0), ((1800, 2547), 1200.0));
    // Le document, lui, ne s'est ouvert qu'une fois.
    let contenus = b.releve();
    let contenus = contenus
        .iter()
        .filter(|d| matches!(d.quoi, Quoi::Contenu { .. }));
    assert_eq!(contenus.count(), 1);
}

#[test]
fn une_page_en_echec_laisse_les_autres() {
    let (mut b, _, _dossier) = ouvert_par(&[BANDEAU; 40], |d| match d.quoi {
        Quoi::Page { numero: 1, .. } => Conduite::RetenueEnEchec,
        _ => Conduite::Vraie,
    });
    let lues = finir(&mut b);
    assert_eq!(lues.len(), 3, "elle ne se redemande pas : {lues:?}");
    let vues = feuilles(&b).pages;
    let montrees = vues.iter().map(|p| (p.image.is_some(), p.illisible));
    let montrees: Vec<_> = montrees.collect();
    assert_eq!(montrees, [(true, false), (false, true), (true, false)]);
}

#[test]
fn une_page_en_echec_se_redemande_quand_elle_revient() {
    // La page 1 échoue une fois, d'abord sans image, puis à une nouvelle taille.
    let echecs = Arc::new(Mutex::new(vec![(1200, 300), (592, 148)]));
    let (mut b, _, _dossier) = ouvert_par(&[BANDEAU; 40], move |d| match d.quoi {
        Quoi::Page {
            numero: 1, taille, ..
        } => {
            let mut echecs = echecs.lock().unwrap();
            if echecs.last() == Some(&taille) {
                echecs.pop();
                Conduite::RetenueEnEchec
            } else {
                Conduite::Vraie
            }
        }
        _ => Conduite::Vraie,
    });
    let page_1 = |b: &Banc| {
        let vues = feuilles(b);
        let page = vues.pages[1].image.as_ref();
        (page.map(|(i, _)| i.taille().0), vues.pages[1].illisible)
    };
    finir(&mut b);
    assert_eq!(page_1(&b), (None, true));
    b.apercu.defiler_les_pages(50.0);
    assert!(finir(&mut b).iter().all(|&n| n != 1), "elle se voit encore");
    let partir_et_revenir = |b: &mut Banc| {
        b.apercu.defiler_les_pages(3200.0);
        finir(b);
        b.apercu.defiler_les_pages(-100_000.0);
        finir(b)
    };
    assert_eq!(partir_et_revenir(&mut b), [1]);
    assert_eq!(page_1(&b), (Some(592), false));
    b.apercu.ouvrir_en_grand();
    finir(&mut b);
    assert_eq!(page_1(&b), (Some(592), false), "l'image d'avant reste");
    assert_eq!(partir_et_revenir(&mut b), [1]);
    assert_eq!(page_1(&b), (Some(1200), false));
}

#[test]
fn un_pdf_coince_laisse_lire_le_reste() {
    let (mut b, _, _dossier) = ouvert(&[BANDEAU; 40]);
    let coincee = b.debut();
    assert!(matches!(coincee.demande.quoi, Quoi::Page { .. }));
    // Deux textes se lisent en même temps que lui : aucune page n'occupe un de leurs fils.
    let textes = ["b.txt", "c.txt"].map(|nom| {
        let element = element(nom, false);
        let genre = Genre::Texte;
        b.montrer(&Sujet::Fichier { element, genre });
        let debut = b.debut();
        assert_eq!(
            debut.demande.genre,
            Genre::Texte,
            "le PDF est encore retenu"
        );
        debut
    });
    assert!(b.debuts.try_recv().is_err(), "et aucune autre page");
    // Tous retenus jusqu'ici.
    for lecture in textes.iter().chain([&coincee]) {
        lecture.lacher();
    }
}

#[test]
fn le_processus_des_pdf_suit_ce_que_l_apercu_montre() {
    let (mut b, sujet, _dossier) = ouvert(&[BANDEAU; 40]);
    finir(&mut b);
    assert_eq!(b.processus_nes(), 1);
    b.montrer(&Sujet::Rien);
    b.montrer(&sujet);
    finir(&mut b);
    assert_eq!(b.processus_nes(), 1, "il sert le PDF suivant");
    // Fermé puis rouvert dans sa fenêtre : le même.
    b.apercu.voir(Visibilite::Ferme);
    assert!(!b.processus_finis(), "il reste un moment");
    b.apercu.voir(Visibilite::Vu);
    finir(&mut b);
    assert_eq!(b.processus_nes(), 1);
    assert!(feuilles(&b).pages.iter().all(|p| p.image.is_some()));
    // La fenêtre s'en va, l'aperçu ouvert ou déjà fermé.
    b.apercu.voir(Visibilite::FenetreCachee);
    assert!(b.processus_finis(), "fenêtre cachée, plus rien ne tourne");
    b.apercu.voir(Visibilite::Vu);
    finir(&mut b);
    assert_eq!(b.processus_nes(), 2);
    b.apercu.voir(Visibilite::Ferme);
    assert!(!b.processus_finis());
    b.apercu.voir(Visibilite::FenetreCachee);
    assert!(b.processus_finis());
    // Changer de sujet, caché, n'en relance pas.
    b.montrer(&Sujet::Rien);
    b.montrer(&sujet);
    assert!(b.processus_finis());
}

#[test]
fn un_pdf_relu_garde_sa_place_et_ses_pages() {
    let (mut b, sujet, dossier) = ouvert(&[BANDEAU; 40]);
    b.apercu.defiler_les_pages(1000.0);
    finir(&mut b);
    let avant = feuilles(&b);
    // Le même, plus court de dix pages.
    let chemin = dossier.path().join("a.pdf");
    std::fs::write(&chemin, pdf(&[BANDEAU; 30])).unwrap();
    b.montrer(&avec_taille(&sujet, 1));
    assert_eq!(feuilles(&b), avant, "rien ne bouge pendant la relecture");
    b.finir_une_lecture();
    let pendant = feuilles(&b);
    assert_eq!(
        (pendant.defilement, &pendant.pages),
        (avant.defilement, &avant.pages)
    );
    let mut lues = finir(&mut b);
    lues.sort_unstable();
    assert_eq!(lues, [6, 7, 8, 9], "les pages vues se refont");
    assert_eq!(feuilles(&b).defilement, 1000.0);
    // Illisible un instant (un autre programme l'écrit) : tout reste, et défile encore.
    std::fs::write(&chemin, b"%PDF-1.4").unwrap();
    b.montrer(&avec_taille(&sujet, 2));
    finir(&mut b);
    assert_eq!(feuilles(&b).defilement, 1000.0);
    assert!(feuilles(&b).pages.iter().all(|p| p.image.is_some()));
}

#[test]
fn un_pdf_revenu_reprend_ou_l_on_en_etait_un_autre_du_haut() {
    let (mut b, sujet, _dossier) = ouvert(&[BANDEAU; 40]);
    b.apercu.defiler_les_pages(1000.0);
    finir(&mut b);
    b.apercu.voir(Visibilite::Ferme);
    assert_eq!(feuilles(&b), Feuilles::default(), "caché, il ne garde rien");
    b.apercu.voir(Visibilite::Vu);
    finir(&mut b);
    assert_eq!(feuilles(&b).defilement, 1000.0);
    b.montrer(&Sujet::Rien);
    assert_eq!(feuilles(&b), Feuilles::default());
    b.montrer(&sujet);
    finir(&mut b);
    assert_eq!(feuilles(&b).defilement, 0.0);
}

#[test]
fn le_journal_nomme_la_page() {
    let (b, _, _dossier) = ouvert(&[BANDEAU; 1]);
    b.debut().lacher();
    let ligne = b.reponse().ligne_du_journal(false).unwrap();
    assert!(
        ligne.starts_with(r"aperçu : page 1 du PDF « C:\…\*.pdf » lue en "),
        "{ligne}"
    );
}
