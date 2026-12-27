//! Le texte de l'aperçu se choisit et se copie (R294), par de vrais gestes de souris et de vraies touches, dans
//! une fenêtre que rien ne montre : à qui est Ctrl+C après chaque chemin du clavier. Le presse-papiers est
//! fictif.

mod signes;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use recif_sys::liste::vraie_casse;
use recif_ui::{ApercuUi, Boites, CoteUi, FenetrePrincipale, GenreVue, Panneaux};
use slint::platform::software_renderer::{PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{LogicalPosition, PhysicalSize};

use super::fiches::tourner;
use super::session::{Banc, DERNIERE};
use super::*;
use crate::actions::Action;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::liaison::essais::{chemins_choisis, rang_de, relire, vers_ui};

/// Le haut du texte dans la fenêtre de 1920 × 1030, sa première colonne après deux chiffres de numéro, et la
/// taille d'un signe.
const HAUT: f32 = 101.0;
const GAUCHE: f32 = 1391.0 + 26.0;
const SIGNE: (f32, f32) = (13.0 * 1200.0 / 2048.0, 20.0);

const CONTENU: &str = "fn main() {\n\tlet x = 1;\n}\nfin\n";

struct Essai {
    banc: Banc,
    fictif: Rc<Fictif>,
    ui: FenetrePrincipale,
    numero: u64,
    boucle: Receiver<Travail>,
    dossier: PathBuf,
}

impl Essai {
    /// `a.txt` choisi, et montré par l'aperçu.
    fn nouveau() -> Self {
        let boucle = boucle_d_essai::tenir();
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        let banc = Banc::vide();
        banc.tenir_l_horloge();
        for (nom, contenu) in [
            ("a.txt", CONTENU),
            ("b.txt", "autre\ntexte\n"),
            ("c.md", "# Titre\n\n[lien](b.txt)\n"),
        ] {
            std::fs::write(banc.chemin("a").join(nom), contenu).unwrap();
        }
        banc.ouvrir(Some("a"));
        let dossier = vraie_casse(&banc.chemin("a")).unwrap();
        let essai = Self {
            ui: banc.fenetre(),
            numero: banc.montrees()[0],
            banc,
            fictif,
            boucle,
            dossier,
        };
        essai.activer(true);
        essai.ui.window().set_size(PhysicalSize::new(1920, 1030));
        essai.tourner();
        essai.choisir("a.txt");
        assert_eq!(essai.apercu().get_vue().genre, GenreVue::Texte);
        essai
    }

    /// Tout ce qui attend, et un dessin : les rangées du texte naissent et s'annoncent.
    fn tourner(&self) {
        for _ in 0..3 {
            tourner(&self.boucle, self.numero);
            self.ui.window().take_snapshot().unwrap();
        }
    }

    fn apercu(&self) -> ApercuUi<'_> {
        self.ui.global::<ApercuUi>()
    }

    fn activer(&self, active: bool) {
        let evenement = WindowEvent::WindowActiveChanged(active);
        self.ui.window().dispatch_event(evenement);
    }

    /// Un clic dans la liste sur `nom`.
    fn choisir(&self, nom: &str) {
        let rang = rang_de(self.numero, &self.dossier.join(nom)).unwrap();
        let place = crate::liaison::essais::centre_de(
            self.numero,
            recif_core::disposition::Cote::Premier,
            rang as usize,
        );
        self.cliquer(place, PointerEventButton::Left);
        assert_eq!(chemins_choisis(self.numero), [self.dossier.join(nom)]);
    }

    fn souris(&self, evenement: WindowEvent) {
        self.ui.window().dispatch_event(evenement);
        self.tourner();
    }

    fn cliquer(&self, (x, y): (f32, f32), button: PointerEventButton) {
        let position = LogicalPosition::new(x, y);
        self.souris(WindowEvent::PointerMoved { position });
        self.souris(WindowEvent::PointerPressed { position, button });
        self.souris(WindowEvent::PointerReleased { position, button });
    }

    /// Le point du texte entre deux signes.
    fn dans_le_texte(ligne: usize, colonne: usize) -> (f32, f32) {
        (
            GAUCHE + colonne as f32 * SIGNE.0,
            HAUT + (ligne as f32 + 0.5) * SIGNE.1,
        )
    }

    fn cliquer_le_texte(&self, ligne: usize, colonne: usize) {
        self.cliquer(
            Self::dans_le_texte(ligne, colonne),
            PointerEventButton::Left,
        );
    }

    /// Glisse d'un point du texte à l'autre, sans relâcher.
    fn tirer(&self, de: (usize, usize), a: (usize, usize)) {
        let ((x, y), button) = (Self::dans_le_texte(de.0, de.1), PointerEventButton::Left);
        let position = LogicalPosition::new(x, y);
        self.souris(WindowEvent::PointerMoved { position });
        self.souris(WindowEvent::PointerPressed { position, button });
        self.mener(a);
    }

    fn mener(&self, a: (usize, usize)) {
        let (x, y) = Self::dans_le_texte(a.0, a.1);
        let position = LogicalPosition::new(x, y);
        self.souris(WindowEvent::PointerMoved { position });
    }

    fn relacher(&self, a: (usize, usize)) {
        let ((x, y), button) = (Self::dans_le_texte(a.0, a.1), PointerEventButton::Left);
        let position = LogicalPosition::new(x, y);
        self.souris(WindowEvent::PointerReleased { position, button });
    }

    fn glisser(&self, de: (usize, usize), a: (usize, usize)) {
        self.tirer(de, a);
        self.relacher(a);
    }

    fn presser(&self, touche: impl Into<slint::SharedString>) {
        let text = touche.into();
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.tourner();
    }

    /// `touche`, une autre tenue.
    fn avec(&self, tenue: Key, touche: impl Into<slint::SharedString>) {
        let text = slint::SharedString::from(tenue);
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.presser(touche);
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.tourner();
    }

    /// Ce que copie Ctrl+C : du texte, ou des fichiers.
    fn copier(&self) -> Copie {
        self.fictif.texte.take();
        self.fictif.presse_papiers.take();
        self.avec(Key::Control, "c");
        let fichiers = self.fictif.presse_papiers.take();
        match (self.fictif.texte.take(), fichiers) {
            (Some(texte), None) => Copie::Texte(texte.into_string().unwrap()),
            (None, Some(fichiers)) => Copie::Fichiers(fichiers.chemins),
            (None, None) => Copie::Rien,
            deux => panic!("{deux:?}"),
        }
    }

    fn fichier(&self) -> Copie {
        Copie::Fichiers(vec![self.dossier.join("a.txt")])
    }

    /// Après `quoi`, plus rien n'est choisi dans le texte, et Ctrl+C copie le fichier.
    #[track_caller]
    fn au_fichier(&self, quoi: &str) {
        assert!(!self.apercu().get_texte_choisi(), "{quoi}");
        assert_eq!(self.copier(), self.fichier(), "{quoi}");
    }

    /// Choisit « main » dans la première ligne.
    #[track_caller]
    fn choisir_main(&self) {
        // Assez pour que ce ne soit pas un double-clic ; passé 2 s en tout, le banc lâche sa fenêtre.
        self.banc.passer(Duration::from_millis(600));
        self.glisser((0, 3), (0, 7));
        assert_eq!(self.copier(), Copie::Texte("main".into()));
    }
}

#[derive(Debug, PartialEq)]
enum Copie {
    Texte(String),
    Fichiers(Vec<PathBuf>),
    Rien,
}

#[test]
fn ctrl_c_sans_choix_copie_le_fichier() {
    let e = Essai::nouveau();
    e.au_fichier("l'aperçu est ouvert, personne n'y a touché");
    e.cliquer_le_texte(1, 3);
    assert!(e.apercu().get_texte_a_le_clavier());
    e.au_fichier("un clic n'a rien choisi");
}

#[test]
fn ctrl_c_copie_le_texte_choisi_avec_ses_tabulations() {
    let e = Essai::nouveau();
    e.glisser((0, 3), (2, 1));
    let attendu = Copie::Texte("main() {\r\n\tlet x = 1;\r\n}".into());
    assert_eq!(e.copier(), attendu);
    assert_eq!(e.ui.get_etat_avis().texte, "Texte copié.");
    assert_eq!(e.copier(), attendu, "le choix reste");
    e.avec(Key::Control, "a");
    let tout = CONTENU.trim_end().replace('\n', "\r\n");
    assert_eq!(e.copier(), Copie::Texte(tout));
    assert_eq!(chemins_choisis(e.numero).len(), 1, "la liste n'a pas bougé");
}

#[test]
fn ctrl_a_sans_clic_dans_le_texte_choisit_les_fichiers() {
    let e = Essai::nouveau();
    e.avec(Key::Control, "a");
    assert_eq!(chemins_choisis(e.numero).len(), 3);
}

#[test]
fn double_et_triple_clic() {
    let e = Essai::nouveau();
    e.cliquer_le_texte(1, 5);
    e.cliquer_le_texte(1, 5);
    assert_eq!(e.copier(), Copie::Texte("let".into()));
    e.cliquer_le_texte(1, 5);
    assert_eq!(e.copier(), Copie::Texte("\tlet x = 1;".into()));
}

#[test]
fn un_clic_dans_la_liste_rend_le_clavier() {
    let e = Essai::nouveau();
    e.choisir_main();
    // Sur le même fichier : l'aperçu ne change pas.
    e.choisir("a.txt");
    e.au_fichier("un clic dans la liste");
}

#[test]
fn echap_rend_le_clavier() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.presser(Key::Escape);
    e.au_fichier("Échap");
}

#[test]
fn une_fleche_va_a_la_liste() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.presser(Key::DownArrow);
    assert_eq!(chemins_choisis(e.numero), [e.dossier.join("b.txt")]);
    assert!(!e.apercu().get_texte_choisi());
    let b = Copie::Fichiers(vec![e.dossier.join("b.txt")]);
    assert_eq!(e.copier(), b);
}

#[test]
fn un_champ_prend_le_clavier() {
    let e = Essai::nouveau();
    e.choisir_main();
    // La saisie du chemin, puis Échap ; la recherche de même ; le renommage de même.
    e.avec(Key::Control, "l");
    assert!(!e.apercu().get_texte_a_le_clavier());
    e.presser(Key::Escape);
    e.au_fichier("la saisie du chemin");
    e.choisir_main();
    e.presser(Key::F3);
    assert!(!e.apercu().get_texte_a_le_clavier());
    e.presser(Key::Escape);
    e.au_fichier("la recherche");
    e.choisir_main();
    e.presser(Key::F2);
    assert!(e.ui.get_rang_edite() >= 0);
    assert!(!e.apercu().get_texte_a_le_clavier());
    e.presser(Key::Escape);
    e.au_fichier("le renommage");
}

#[test]
fn le_texte_reprend_le_clavier_a_un_champ() {
    let e = Essai::nouveau();
    e.presser(Key::F3);
    e.choisir_main();
    e.choisir("a.txt");
    e.presser(Key::F2);
    assert!(e.ui.get_rang_edite() >= 0);
    e.choisir_main();
    assert_eq!(e.ui.get_rang_edite(), -1, "le renommage est fini");
}

#[test]
fn un_menu_ou_une_boite_prend_le_clavier() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.presser(Key::Menu);
    assert!(!e.apercu().get_texte_a_le_clavier());
    e.presser(Key::Escape);
    e.au_fichier("le menu d'actions");
    e.choisir_main();
    e.ui.invoke_choisir_action(vers_ui(Action::SupprimerDefinitivement));
    e.tourner();
    assert!(e.ui.global::<Boites>().get_ouverte());
    e.ui.global::<Boites>().invoke_renoncer();
    e.tourner();
    e.au_fichier("une boîte");
}

#[test]
fn le_menu_du_texte_garde_le_choix_et_le_clavier() {
    let e = Essai::nouveau();
    e.choisir_main();
    let ici = Essai::dans_le_texte(2, 4);
    e.cliquer(ici, PointerEventButton::Right);
    assert!(e.apercu().get_menu_texte());
    e.presser(Key::Escape);
    assert!(!e.apercu().get_menu_texte());
    assert_eq!(e.copier(), Copie::Texte("main".into()));
    // « Copier », la première ligne ; « Tout choisir », la seconde.
    e.cliquer(ici, PointerEventButton::Right);
    e.fictif.texte.take();
    e.presser(Key::DownArrow);
    e.presser(Key::Return);
    assert!(!e.apercu().get_menu_texte());
    assert_eq!(e.fictif.texte.take(), Some("main".into()));
    e.cliquer(ici, PointerEventButton::Right);
    e.presser(Key::UpArrow);
    e.presser(Key::Return);
    assert!(
        matches!(e.copier(), Copie::Texte(t) if t.starts_with("fn main") && t.ends_with("fin"))
    );
    // Sans choix, « Copier » est éteint : la seule ligne du clavier est « Tout choisir ».
    e.presser(Key::Escape);
    e.cliquer(ici, PointerEventButton::Right);
    e.presser(Key::DownArrow);
    e.presser(Key::Return);
    assert!(e.apercu().get_texte_choisi());
}

#[test]
fn alt_p_ferme_l_apercu_et_rend_le_clavier() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.avec(Key::Alt, "p");
    e.au_fichier("l'aperçu fermé");
    e.avec(Key::Alt, "p");
    e.au_fichier("rouvert");
}

#[test]
fn une_autre_appli_ne_defait_pas_le_choix() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.activer(false);
    e.tourner();
    e.activer(true);
    e.ui.invoke_reprendre_le_clavier();
    e.tourner();
    assert_eq!(e.copier(), Copie::Texte("main".into()));
}

#[test]
fn du_texte_choisi_protege_le_fichier() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.presser(Key::Delete);
    e.presser(Key::F7);
    e.presser(Key::F8);
    e.avec(Key::Shift, Key::Delete);
    e.avec(Key::Control, "x");
    assert!(e.fictif.demandes.borrow().is_empty());
    assert!(!e.ui.global::<Boites>().get_ouverte());
    assert!(e.fictif.presse_papiers.borrow().is_none(), "rien de coupé");
    assert_eq!(e.copier(), Copie::Texte("main".into()));
}

#[test]
fn le_sujet_change_pendant_le_glisser() {
    let e = Essai::nouveau();
    e.tirer((0, 3), (1, 6));
    assert!(e.apercu().get_texte_choisi());
    let rang = rang_de(e.numero, &e.dossier.join("b.txt")).unwrap();
    e.ui.global::<Panneaux>()
        .invoke_cliquer_ligne(CoteUi::Premier, rang, false, false);
    e.tourner();
    e.mener((1, 3));
    e.relacher((1, 3));
    assert!(!e.apercu().get_texte_choisi());
    let b = Copie::Fichiers(vec![e.dossier.join("b.txt")]);
    assert_eq!(e.copier(), b);
}

#[test]
fn en_grand_le_texte_se_copie_de_meme() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.presser(Key::Space);
    assert!(e.apercu().get_en_grand());
    assert!(
        !e.apercu().get_texte_choisi(),
        "le choix du panneau y reste"
    );
    assert_eq!(e.copier(), e.fichier(), "sans choix, le fichier");
    e.avec(Key::Control, "a");
    assert!(matches!(e.copier(), Copie::Texte(t) if t.starts_with("fn main")));
    // Un glisser, au même endroit de la grille : le texte y commence à 64 px, sous 40 px de tête.
    let au = |ligne: f32, colonne: f32| {
        let (x, y) = (
            64.0 + 26.0 + colonne * SIGNE.0,
            40.0 + (ligne + 0.5) * SIGNE.1,
        );
        LogicalPosition::new(x, y)
    };
    let button = PointerEventButton::Left;
    let position = au(0.0, 3.0);
    e.souris(WindowEvent::PointerPressed { position, button });
    let position = au(0.0, 7.0);
    e.souris(WindowEvent::PointerMoved { position });
    e.souris(WindowEvent::PointerReleased { position, button });
    assert_eq!(e.copier(), Copie::Texte("main".into()));
    // Son menu lui rend le clavier.
    e.cliquer((position.x, position.y), PointerEventButton::Right);
    assert!(e.apercu().get_menu_texte());
    e.presser(Key::Escape);
    assert!(!e.apercu().get_menu_texte());
    assert_eq!(e.copier(), Copie::Texte("main".into()));
    e.presser(Key::Escape);
    assert!(!e.apercu().get_en_grand());
    e.au_fichier("la vue en grand fermée");
}

#[test]
fn un_markdown_se_copie_par_blocs_et_son_lien_s_ouvre_encore() {
    let e = Essai::nouveau();
    e.choisir("c.md");
    assert_eq!(e.apercu().get_vue().genre, GenreVue::Markdown);
    let au = |x: f32, y: f32| LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    // Un glisser parti du lien : le bloc est choisi, et rien ne s'ouvre.
    let lien = lien_dessous(&e);
    e.souris(WindowEvent::PointerPressed {
        position: lien,
        button,
    });
    let position = au(lien.x + 8.0, lien.y);
    e.souris(WindowEvent::PointerMoved { position });
    e.souris(WindowEvent::PointerReleased { position, button });
    assert_eq!(e.copier(), Copie::Texte("lien".into()));
    assert!(e.fictif.lances.borrow().is_empty());
    // Un simple clic l'ouvre.
    e.banc.passer(Duration::from_secs(1));
    e.cliquer((lien.x, lien.y), button);
    assert_eq!(e.fictif.lances.borrow().len(), 1);
    assert_eq!(e.copier(), Copie::Fichiers(vec![e.dossier.join("c.md")]));
}

/// Un point du lien de `c.md`, trouvé comme l'œil le trouve : la main du pointeur.
fn lien_dessous(e: &Essai) -> LogicalPosition {
    for y in (105..180).step_by(5) {
        let position = LogicalPosition::new(1400.0, y as f32);
        e.souris(WindowEvent::PointerMoved { position });
        if e.apercu().get_sur_un_lien() {
            return position;
        }
    }
    panic!("aucun lien sous le pointeur");
}

/// L'appui suit le survol dans le même tour : la sonde du survol ne lui prend pas la souris.
#[test]
fn un_appui_aussitot_apres_le_survol_d_un_lien_choisit() {
    let e = Essai::nouveau();
    e.choisir("c.md");
    let (x, y) = Essai::dans_le_texte(0, 0);
    let (position, button) = (LogicalPosition::new(x, y + 40.0), PointerEventButton::Left);
    let window = e.ui.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    e.tourner();
    let position = LogicalPosition::new(x + 200.0, y + 40.0);
    e.souris(WindowEvent::PointerMoved { position });
    e.souris(WindowEvent::PointerReleased { position, button });
    assert_eq!(e.copier(), Copie::Texte("lien".into()));
}

/// Tout genre de fichier se copie de la vue en grand ; rien ne s'y coupe ni ne s'y supprime.
#[test]
fn en_grand_ctrl_c_sans_choix_copie_le_fichier_montre() {
    let e = Essai::nouveau();
    let image = e.dossier.join("d.png");
    let encodeur = png::Encoder::new(std::fs::File::create(&image).unwrap(), 1, 1);
    let mut ecrit = encodeur.write_header().unwrap();
    ecrit.write_image_data(&[0]).unwrap();
    ecrit.finish().unwrap();
    relire(e.numero, recif_core::disposition::Cote::Premier);
    e.tourner();
    e.presser(Key::Space);
    assert!(e.apercu().get_en_grand());
    for (touche, nom) in [
        (Key::RightArrow, "b.txt"),
        (Key::RightArrow, "c.md"),
        (Key::RightArrow, "d.png"),
        (Key::LeftArrow, "c.md"),
    ] {
        e.presser(touche);
        let fichier = Copie::Fichiers(vec![e.dossier.join(nom)]);
        assert_eq!(e.copier(), fichier, "{nom}");
        e.fictif.presse_papiers.take();
        e.avec(Key::Control, "x");
        e.presser(Key::Delete);
        e.avec(Key::Shift, Key::Delete);
        assert!(e.fictif.presse_papiers.borrow().is_none(), "{nom} : coupé");
        assert!(e.fictif.demandes.borrow().is_empty(), "{nom} : supprimé");
        assert!(!e.ui.global::<Boites>().get_ouverte());
        assert!(e.apercu().get_en_grand());
    }
}

/// Un journal qui grandit ne fait pas perdre le choix ; une ligne choisie qui change, si.
#[test]
fn le_fichier_relu_garde_le_choix_si_son_texte_reste() {
    let e = Essai::nouveau();
    let ecrire = |contenu: &str| {
        std::fs::write(e.dossier.join("a.txt"), contenu).unwrap();
        relire(e.numero, recif_core::disposition::Cote::Premier);
        e.tourner();
    };
    e.choisir_main();
    ecrire(&format!("{CONTENU}une ligne de plus\n"));
    e.avec(Key::Control, "a");
    let Copie::Texte(tout) = e.copier() else {
        panic!("le clavier est encore au texte");
    };
    assert!(tout.ends_with("une ligne de plus"), "{tout}");
    e.choisir_main();
    ecrire(CONTENU);
    assert_eq!(e.copier(), Copie::Texte("main".into()));
    ecrire("autre chose, en plus long\n\tlet x = 1;\n");
    e.au_fichier("le texte choisi a changé");
}

/// L'en-tête d'une colonne trie, et rend le clavier à la liste.
#[test]
fn un_clic_sur_un_en_tete_rend_le_clavier() {
    let e = Essai::nouveau();
    e.choisir_main();
    e.cliquer((870.0, 102.0), PointerEventButton::Left);
    e.au_fichier("un clic sur l'en-tête « Modifié »");
}

/// Hors du cadre, le texte défile de la moitié de l'écart, 40 px au plus, toutes les 30 ms : ce qui se copie va
/// de l'ancre à la dernière ligne qui se voit.
#[test]
fn glisser_hors_du_cadre_choisit_jusqu_a_la_derniere_ligne_vue() {
    let e = Essai::nouveau();
    let lignes: Vec<String> = (1..=300).map(|n| format!("ligne {n}")).collect();
    std::fs::write(e.dossier.join("b.txt"), lignes.join("\n")).unwrap();
    relire(e.numero, recif_core::disposition::Cote::Premier);
    e.tourner();
    e.choisir("b.txt");
    e.tirer((2, 0), (3, 3));
    let position = LogicalPosition::new(1500.0, 1200.0);
    e.souris(WindowEvent::PointerMoved { position });
    let derniere = || {
        let Copie::Texte(texte) = e.copier() else {
            panic!("du texte est choisi");
        };
        let vues: Vec<&str> = texte.split("\r\n").collect();
        let fin = 2 + vues.len();
        // Toutes les lignes, de la troisième à la dernière, dont le pointeur coupe la fin.
        assert_eq!(vues[..vues.len() - 1], lignes[2..fin - 1]);
        assert!(lignes[fin - 1].starts_with(vues[vues.len() - 1]));
        fin
    };
    // Les lignes qu'un pas découvre ne sont choisies qu'au suivant, une fois dessinées ; sauf au premier : la
    // liste en tenait déjà deux d'avance.
    let avant = derniere();
    let pas = || {
        e.banc.passer(Duration::from_millis(30));
        e.tourner();
        derniere()
    };
    assert_eq!(pas(), avant + 2, "deux lignes de 20 px");
    for n in 1..=5 {
        assert_eq!(pas(), avant + 2 * n);
    }
    let button = PointerEventButton::Left;
    e.souris(WindowEvent::PointerReleased { position, button });
    e.banc.passer(Duration::from_millis(300));
    e.tourner();
    assert_eq!(derniere(), avant + 12, "relâché, il s'arrête, sans retard");
}

/// Un code de Markdown plus large que le cadre défile en largeur sous le glisser, jusqu'à son bout.
#[test]
fn glisser_au_bord_fait_defiler_un_code_de_markdown_en_largeur() {
    let e = Essai::nouveau();
    let longue: String = (0..120u8).map(|n| char::from(b'a' + n % 26)).collect();
    std::fs::write(e.dossier.join("c.md"), format!("```\n{longue}\n```\n")).unwrap();
    relire(e.numero, recif_core::disposition::Cote::Premier);
    e.tourner();
    e.choisir("c.md");
    let button = PointerEventButton::Left;
    // Le code commence à 10 px dans son cadre, 16 px sous le haut.
    let position = LogicalPosition::new(1391.0 + 10.0, HAUT + 26.0);
    e.souris(WindowEvent::PointerMoved { position });
    e.souris(WindowEvent::PointerPressed { position, button });
    let position = LogicalPosition::new(1918.0, HAUT + 26.0);
    e.souris(WindowEvent::PointerMoved { position });
    let choisi = || match e.copier() {
        Copie::Texte(texte) => texte,
        autre => panic!("{autre:?}"),
    };
    let vus = choisi().len();
    assert!(
        (50..80).contains(&vus),
        "{vus} signes tiennent dans le cadre"
    );
    e.banc.passer(Duration::from_millis(30));
    e.tourner();
    let apres = choisi().len();
    assert!(apres > vus && apres < 120, "{vus} puis {apres}");
    for _ in 0..45 {
        e.banc.passer(Duration::from_millis(30));
        e.tourner();
    }
    assert_eq!(choisi(), longue, "borné à son bout");
}

/// Ce que coûte un mouvement du glisser en grand, sur l'écran le plus chargé : à lancer seul et à la main, en
/// `--release`. Comme la vraie fenêtre, celle-ci garde son image et ne redessine que ce qui change.
#[test]
#[ignore = "une mesure"]
fn combien_coute_un_mouvement_en_grand() {
    let e = Essai::nouveau();
    let en_memoire = DERNIERE.take().unwrap();
    let type_d_image = |genre| {
        en_memoire.request_redraw();
        assert!(en_memoire.draw_if_needed(|moteur| moteur.set_repaint_buffer_type(genre)));
    };
    let ligne = "let mot = fonction(\"chaîne\", 12) + autre[3]; // note\n";
    std::fs::write(e.dossier.join("b.rs"), ligne.repeat(600)).unwrap();
    relire(e.numero, recif_core::disposition::Cote::Premier);
    e.tourner();
    e.choisir("b.rs");
    e.presser(Key::Space);
    let window = e.ui.window();
    let button = PointerEventButton::Left;
    let au = |x: f32, y: f32| LogicalPosition::new(x, y);
    for echelle in [1.0, 1.5] {
        let (large, haut) = ((1920.0 * echelle) as usize, (1030.0 * echelle) as usize);
        let scale_factor = echelle;
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
        window.set_size(PhysicalSize::new(large as u32, haut as u32));
        e.tourner();
        let mut image = vec![PremultipliedRgbaColor::default(); large * haut];
        type_d_image(RepaintBufferType::ReusedBuffer);
        // La durée d'un dessin, et la part de la fenêtre qu'il refait.
        let mut dessiner = || {
            let (mut duree, mut aire) = (Duration::ZERO, 0);
            window.request_redraw();
            en_memoire.draw_if_needed(|moteur| {
                let debut = std::time::Instant::now();
                let refait = moteur.render(&mut image, large);
                duree = debut.elapsed();
                aire = refait.iter().map(|(_, t)| t.width * t.height).sum::<u32>();
            });
            (duree, 100.0 * f64::from(aire) / (large * haut) as f64)
        };
        dessiner();
        let position = au(110.0, 50.0);
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        dessiner();
        // De signe en signe et de ligne en ligne, puis d'un bout à l'autre de l'écran.
        let pas: Vec<_> = (1..=90u8)
            .map(|n| au(110.0 + 8.0 * f32::from(n), 50.0 + 10.0 * f32::from(n)))
            .collect();
        let sauts: Vec<_> = (0..20)
            .map(|n| au(400.0, if n % 2 == 0 { 60.0 } else { 950.0 }))
            .collect();
        for (nom, points) in [("pas", pas), ("sauts", sauts)] {
            let mut mesures: Vec<_> = points
                .into_iter()
                .map(|position| {
                    let debut = std::time::Instant::now();
                    window.dispatch_event(WindowEvent::PointerMoved { position });
                    slint::platform::update_timers_and_animations();
                    let geste = debut.elapsed();
                    let (dessin, part) = dessiner();
                    (geste + dessin, geste, dessin, part)
                })
                .collect();
            mesures.sort_by_key(|mesure| mesure.0);
            let lents = mesures.iter().filter(|m| m.0 > Duration::from_millis(8));
            eprintln!(
                "échelle {echelle}, {nom} (total, geste, dessin, % refait) : {:?}, pire {:?}, {} sur {} au-delà de 8 ms",
                mesures[mesures.len() / 2],
                mesures[mesures.len() - 1],
                lents.count(),
                mesures.len()
            );
        }
        eprintln!("échelle {echelle}, immobile : {:?}", dessiner());
        let position = au(200.0, 950.0);
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        assert!(e.apercu().get_texte_choisi());
        type_d_image(RepaintBufferType::NewBuffer);
    }
}
