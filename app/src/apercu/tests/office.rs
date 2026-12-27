//! Un document Office dans l'aperçu (R279) : ce que son gestionnaire reçoit, sur une horloge que l'essai
//! avance, et ce qui se voit en attendant. Office n'est pas là.

use recif_apercu::office::{EvenementOffice, Teintes};
use recif_sys::images::GenreImage;
use recif_ui::{GenreVue, Rect};

use super::*;
use crate::apercu::enfants::place_de_l_enfant;
use crate::apercu::modele::{cadrage, vue};
use crate::apercu::office::VENU_D_INTERNET;
use crate::exterieur::OrdreOffice::{self, Defiler, Deplacer, Liberer, Retirer, Teindre};

const TEINTES: Teintes = Teintes {
    fond: 0x10_1113,
    texte: 0xE1_E5EA,
};
const DELAI: Duration = Duration::from_millis(150);
/// Le média d'un document, dans le banc.
const MEDIA: (i32, i32, i32, i32) = (0, 0, 600, 500);

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn document(nom: &str) -> Sujet {
    Sujet::Fichier {
        element: element(nom, false),
        genre: Genre::Office,
    }
}

fn montrer(nom: &str) -> OrdreOffice {
    OrdreOffice::Montrer {
        chemin: chemin(&document(nom)).to_path_buf(),
        hwnd: None,
        rect: MEDIA,
        teintes: TEINTES,
    }
}

/// Un aperçu, son gestionnaire sans Office, et l'heure.
struct Bureau {
    b: Banc,
    t: Duration,
    teintes: Teintes,
}

impl Bureau {
    fn nouveau() -> Self {
        let mut b = Banc::new(|demande| match demande.genre {
            Genre::Office => Conduite::Office,
            _ => Conduite::Retenue,
        });
        b.apercu.zone(600.0, 500.0);
        Self {
            b,
            t: Duration::ZERO,
            teintes: TEINTES,
        }
    }

    /// `nom` est demandé à son gestionnaire.
    fn sur(nom: &str) -> Self {
        let mut s = Self::nouveau();
        s.choisir(&document(nom));
        assert_eq!(s.apres(DELAI), [montrer(nom)]);
        s
    }

    fn ordres(&mut self) -> Vec<OrdreOffice> {
        let apercu = &mut self.b.apercu;
        apercu.suivre_les_documents(self.teintes, true, self.t).0
    }

    fn apres(&mut self, duree: Duration) -> Vec<OrdreOffice> {
        self.t += duree;
        self.ordres()
    }

    /// Choisit `sujet`, lu ; rend les ordres d'avant sa lecture.
    fn choisir(&mut self, sujet: &Sujet) -> Vec<OrdreOffice> {
        self.b.montrer(sujet);
        let ordres = self.ordres();
        self.b.finir_une_lecture();
        assert!(self.ordres().is_empty(), "il attend un peu");
        ordres
    }

    fn dit(&mut self, evenement: EvenementOffice) {
        self.b.apercu.recevoir_d_office(&evenement, self.t);
    }

    fn genre(&self) -> GenreVue {
        vue(self.b.apercu.etat()).genre
    }

    /// La place de la fenêtre enfant quand elle se voit.
    fn place(&self, recouvert: bool) -> Option<(i32, i32, i32, i32)> {
        let zone = Rect {
            x: 10.0,
            y: 20.0,
            largeur: 600.0,
            hauteur: 500.0,
        };
        let montre = self.b.apercu.etat().office.est_montre();
        place_de_l_enfant(zone, recouvert, montre, 1.0)
    }
}

#[test]
fn office_montre_dans_l_enfant() {
    let mut s = Bureau::nouveau();
    s.choisir(&document("a.docx"));
    s.b.recevoir_les_images();
    // Son affiche d'abord, demandée à 256 px, au milieu du média.
    let demandes = s.b.images_demandees.lock().unwrap().clone();
    let genre = GenreImage::Affiche {
        largeur: 256,
        hauteur: 256,
    };
    assert_eq!(demandes.len(), 1);
    assert_eq!(demandes[0].genre, genre);
    assert_eq!(s.genre(), GenreVue::Office);
    let (_, ou) = cadrage(s.b.apercu.etat()).region.expect("l'affiche");
    assert_eq!((ou.x, ou.y, ou.largeur), (172.0, 122.0, 256.0));
    assert!(vue(s.b.apercu.etat()).grand_picto.is_none());

    assert_eq!(s.apres(DELAI), [montrer("a.docx")]);
    assert_eq!(s.place(false), None, "pas encore là");
    s.dit(EvenementOffice::Montre);
    assert_eq!(s.place(false), Some((10, 20, 600, 500)));
    assert!(s.apres(ms(60_000)).is_empty(), "il reste");
}

#[test]
fn office_un_autre_theme_teint_le_document_sans_le_recharger() {
    let mut s = Bureau::sur("a.docx");
    let clair = Teintes {
        fond: 0xFF_FFFF,
        texte: 0x1B_1D21,
    };
    // Demandé, pas encore montré : il apprend aussi le thème, après son arrivée.
    s.teintes = clair;
    assert_eq!(s.ordres(), [Teindre(clair)]);
    assert!(s.ordres().is_empty(), "une fois");
    s.dit(EvenementOffice::Montre);
    s.teintes = TEINTES;
    assert_eq!(s.ordres(), [Teindre(TEINTES)]);
    assert!(s.b.apercu.etat().office.est_montre(), "il reste là");
    // Retiré, il n'apprend rien ; le suivant naît dans le thème du moment.
    assert_eq!(s.choisir(&photo("b.jpg")), [Retirer]);
    s.teintes = clair;
    assert!(s.apres(DELAI).is_empty());
}

#[test]
fn office_retire_quand_la_selection_change() {
    let mut s = Bureau::sur("a.docx");
    s.dit(EvenementOffice::Montre);
    assert_eq!(s.choisir(&photo("b.jpg")), [Retirer]);
    assert_eq!(s.place(false), None);
    assert!(s.apres(DELAI).is_empty(), "une fois");
}

#[test]
fn office_cache_quand_recouvert() {
    let mut s = Bureau::sur("a.docx");
    s.dit(EvenementOffice::Montre);
    assert_eq!(s.place(true), None);
    assert!(s.ordres().is_empty(), "le document reste chargé");
    assert!(s.place(false).is_some());
    assert!(s.ordres().is_empty(), "sans nouveau Montrer");
}

#[test]
fn office_retire_quand_l_apercu_n_est_plus_visible() {
    let mut s = Bureau::sur("a.docx");
    s.dit(EvenementOffice::Montre);
    s.b.apercu.voir(Visibilite::Ferme);
    assert_eq!(s.ordres(), [Retirer]);
    s.b.apercu.voir(Visibilite::Vu);
    s.b.finir_une_lecture();
    s.ordres();
    assert_eq!(s.apres(DELAI), [montrer("a.docx")]);
    // Avec sa fenêtre, les programmes d'Office s'en vont aussi.
    s.b.apercu.voir(Visibilite::FenetreCachee);
    assert_eq!(s.ordres(), [Retirer, Liberer]);
}

#[test]
fn sans_gestionnaire_la_fiche() {
    for reponse in [EvenementOffice::Aucun, EvenementOffice::Echec] {
        let mut s = Bureau::sur("a.docm");
        s.b.recevoir_les_images();
        s.dit(reponse);
        let montree = vue(s.b.apercu.etat());
        assert_eq!(montree.genre, GenreVue::Fiche);
        assert_eq!(montree.message, "");
        let affiche = cadrage(s.b.apercu.etat()).region;
        assert!(affiche.is_some(), "la vignette reste");
        assert!(s.apres(ms(1000)).is_empty(), "il n'insiste pas");
    }
}

#[test]
fn un_document_d_internet_refuse_dit_pourquoi() {
    let mut s = Bureau::sur("internet.docx");
    assert_eq!(vue(s.b.apercu.etat()).message, "", "il a sa chance");
    s.dit(EvenementOffice::Echec);
    let montree = vue(s.b.apercu.etat());
    assert_eq!(montree.genre, GenreVue::Fiche);
    assert_eq!(montree.message, VENU_D_INTERNET);
}

#[test]
fn sans_affiche_son_pictogramme() {
    let mut s = Bureau::nouveau();
    s.choisir(&document("sans.docx"));
    s.b.recevoir_les_images();
    let montree = vue(s.b.apercu.etat());
    assert_eq!(montree.genre, GenreVue::Office);
    assert!(montree.grand_picto.is_some(), "jamais un vide");
}

#[test]
fn passer_vite_ne_demande_que_le_dernier() {
    let mut s = Bureau::nouveau();
    for i in 0..100 {
        assert!(s.choisir(&document(&format!("{i}.docx"))).is_empty());
        assert!(s.apres(ms(20)).is_empty(), "{i} ne fait que passer");
    }
    assert_eq!(s.apres(DELAI), [montrer("99.docx")]);
}

#[test]
fn la_reponse_d_un_document_quitte_ne_compte_pas() {
    let mut s = Bureau::sur("a.docx");
    assert_eq!(s.choisir(&document("b.docx")), [Retirer]);
    assert_eq!(s.apres(DELAI), [montrer("b.docx")]);
    s.dit(EvenementOffice::Montre);
    assert_eq!(s.place(false), None, "c'est celle de a.docx");
    s.dit(EvenementOffice::Echec);
    assert_eq!(s.genre(), GenreVue::Fiche);
}

#[test]
fn le_document_suit_la_taille_du_media() {
    let mut s = Bureau::sur("a.docx");
    s.dit(EvenementOffice::Montre);
    s.b.apercu.zone(700.0, 400.0);
    assert_eq!(s.ordres(), [Deplacer((0, 0, 700, 400))]);
    assert!(s.ordres().is_empty(), "une fois");
}

#[test]
fn programmes_liberes_30_s_apres_le_dernier_document() {
    let mut s = Bureau::sur("a.docx");
    s.dit(EvenementOffice::Montre);
    s.choisir(&photo("b.jpg"));
    assert!(s.apres(ms(29_999)).is_empty());
    assert_eq!(s.apres(ms(1)), [Liberer]);
    assert!(s.apres(ms(60_000)).is_empty(), "une fois");
}

#[test]
fn la_molette_va_au_document_montre() {
    let mut s = Bureau::sur("a.docx");
    let molette = |s: &Bureau| s.b.apercu.defiler_le_document(-2.0, false, (30.0, 40.0));
    assert_eq!(molette(&s), None, "pas encore là");
    s.dit(EvenementOffice::Montre);
    let Some(Defiler(defilement)) = molette(&s) else {
        panic!("il défile");
    };
    assert_eq!((defilement.delta, defilement.point), (-240, (30, 40)));
    assert!(!defilement.en_largeur);
}

#[test]
fn un_document_se_retire_avant_l_operation() {
    let mut s = Bureau::sur("a.docx");
    s.dit(EvenementOffice::Montre);
    let fichier = [chemin(&document("a.docx")).to_path_buf()];
    assert!(s.b.apercu.tient(&fichier));
    s.b.apercu.lacher(1, fichier.to_vec());
    assert_eq!(s.ordres(), [Retirer]);
    assert!(s.b.apercu.tient(&fichier), "pas encore dit");
    s.dit(EvenementOffice::Retire);
    assert!(!s.b.apercu.tient(&fichier));
    assert!(s.apres(ms(1000)).is_empty(), "rien pendant l'opération");
    assert_eq!(s.genre(), GenreVue::Office, "son affiche reste");
    s.b.apercu.reprendre(1);
    s.ordres();
    assert_eq!(s.apres(DELAI), [montrer("a.docx")]);
}

#[test]
fn un_document_que_l_on_ouvre_ne_se_montre_plus() {
    let fichier = chemin(&document("a.docx")).to_path_buf();
    // Tout juste choisi, ou déjà demandé.
    let mut s = Bureau::nouveau();
    s.choisir(&document("a.docx"));
    s.b.apercu.s_ouvre(&fichier);
    assert!(s.apres(ms(1000)).is_empty());
    assert_eq!(s.genre(), GenreVue::Fiche);

    let mut s = Bureau::sur("a.docx");
    s.b.apercu.s_ouvre(&fichier);
    assert_eq!(s.apres(ms(1000)), [Retirer]);
    s.dit(EvenementOffice::Echec);
    s.dit(EvenementOffice::Retire);
    assert_eq!(s.genre(), GenreVue::Fiche);
    // Choisi de nouveau, il se montre.
    s.choisir(&document("b.docx"));
    s.choisir(&document("a.docx"));
    assert_eq!(s.apres(DELAI), [montrer("a.docx")]);
}

#[test]
fn ouvrir_laisse_un_document_deja_montre_et_les_autres() {
    let mut s = Bureau::sur("a.docx");
    let autre = chemin(&document("b.docx")).to_path_buf();
    s.b.apercu.s_ouvre(&autre);
    assert!(s.ordres().is_empty());
    s.dit(EvenementOffice::Montre);
    s.b.apercu.s_ouvre(chemin(&document("a.docx")));
    assert!(s.apres(ms(1000)).is_empty());
    assert_eq!(s.genre(), GenreVue::Office);
    assert!(s.place(false).is_some());
}

#[test]
fn un_document_perdu_puis_quitte_se_libere() {
    let mut s = Bureau::sur("a.docx");
    s.dit(EvenementOffice::Montre);
    s.dit(EvenementOffice::Perdu);
    // Un autre choix avant qu'il ne se redemande.
    s.choisir(&photo("b.jpg"));
    assert!(s.apres(ms(29_999)).is_empty());
    assert_eq!(s.apres(ms(1)), [Liberer]);
}

#[test]
fn un_document_perdu_se_redemande() {
    let mut s = Bureau::sur("a.docx");
    // Encore demandé, il aura sa réponse.
    s.dit(EvenementOffice::Perdu);
    assert!(s.apres(DELAI).is_empty());
    s.dit(EvenementOffice::Montre);
    s.dit(EvenementOffice::Perdu);
    assert_eq!(s.place(false), None, "son affiche");
    s.ordres();
    assert_eq!(s.apres(DELAI), [montrer("a.docx")]);
}
