//! L'aperçu d'un élément distant (R2217) : ce qui se lit, quand, et ce qui n'est jamais lu.

use std::fs;
use std::sync::mpsc::{self, Receiver, Sender};

use recif_core::distant::Panne;
use recif_ui::{ApercuUi, ApercuVue, GenreVue};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{LogicalPosition, Model};

use super::*;
use crate::exterieur::Operations;

pub(super) const PATIENCE: Duration = Duration::from_millis(150);
/// Un PNG d'un pixel.
pub(super) const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, 0x56, 0xc7, 0x2f, 0x0d, 0, 0,
    0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

pub(super) fn telephone() -> LieuDistant {
    let hote = recif_distant::Faux::default().telephone("SERIE-1", "Téléphone d'essai");
    lieu(hote, "/sdcard/DCIM")
}

impl Essai {
    /// `ou` montre son dossier, que `remplir` a rempli ; l'aperçu a sa place.
    pub(super) fn apercevoir(
        ou: &LieuDistant,
        remplir: impl FnOnce(&recif_distant::Faux, &Hote),
    ) -> Self {
        let e = Self::nouveau();
        remplir(&e.fictif.lieux, &ou.hote);
        let racine = e.banc.chemin("");
        e.fictif.operations.replace(Operations::Reelles { racine });
        aller(e.numero, Lieu::ailleurs(ou.clone()));
        e.tourner();
        assert_ne!(
            e.ui.global::<ApercuUi>().get_place(),
            recif_ui::PlaceVue::Cachee
        );
        e
    }

    pub(super) fn apercu(&self) -> ApercuVue {
        self.ui.global::<ApercuUi>().get_vue()
    }

    /// La phrase de la fiche, et son bouton.
    pub(super) fn fiche(&self) -> (String, String) {
        let vue = self.apercu();
        (vue.message.to_string(), vue.bouton.to_string())
    }

    fn info(&self, libelle: &str) -> Option<String> {
        let ligne = self
            .apercu()
            .infos
            .iter()
            .find(|info| info.libelle == libelle)?;
        let entiere = ligne.abreges.row_count() - 1;
        ligne
            .abreges
            .row_data(entiere)
            .map(|valeur| valeur.to_string())
    }

    pub(super) fn pointer(&self, nom: &str) {
        let noms = self.noms(Cote::Premier);
        let rang = noms.iter().position(|n| n == nom);
        self.choisir(rang.unwrap_or_else(|| panic!("{nom} : {noms:?}")));
    }

    /// Comme [`Self::prendre`], sans attendre ce qui se lit.
    pub(super) fn pointer_sans_attendre(&self, nom: &str) {
        let noms = self.noms(Cote::Premier);
        let rang = noms.iter().position(|n| n == nom).unwrap();
        (self.ui.global::<Panneaux>()).invoke_cliquer_ligne(UN, rang as i32, false, false);
    }

    fn voir(&self) {
        self.ui.global::<ApercuUi>().invoke_voir();
        self.tourner();
    }

    /// Le délai du téléphone passe.
    pub(super) fn patienter(&self) {
        self.banc.vivre(PATIENCE);
        self.tourner();
    }

    pub(super) fn lectures(&self) -> usize {
        self.fictif.lieux.compte(Geste::Lire)
    }

    /// Combien de fichiers porte le dossier des aperçus.
    fn venus(&self) -> usize {
        fichiers(&self.banc.chemin(r"local\Recif\apercus"))
    }

    /// Attend qu'il n'en porte plus aucun : le disque se touche sur un autre fil.
    #[track_caller]
    fn attendre_leur_depart(&self) {
        let debut = std::time::Instant::now();
        while self.venus() > 0 && debut.elapsed() < Duration::from_secs(60) {
            self.tourner();
            std::thread::yield_now();
        }
        assert_eq!(self.venus(), 0);
    }

    /// Les `nombre` prochaines lectures s'arrêtent après un premier bloc, jusqu'à [`Retenues::lacher`].
    pub(super) fn retenir_les_lectures(&self, nombre: usize) -> Retenues {
        let (commencee, vues) = mpsc::channel();
        let lachers = (0..nombre).map(|_| {
            let (lacher, suite) = mpsc::channel::<()>();
            let commencee = commencee.clone();
            (self.fictif.lieux).pendant(&telephone().hote, Geste::Lire, move |_| {
                let _ = commencee.send(());
                let _ = suite.recv();
            });
            lacher
        });
        Retenues {
            _lachers: lachers.collect(),
            vues,
        }
    }

    pub(super) fn se_voit(&self, oui: bool) {
        crate::liaison::visibilite(self.numero, oui);
    }
}

/// Des lectures retenues au milieu ; lâchées, elles finissent.
pub(super) struct Retenues {
    _lachers: Vec<Sender<()>>,
    vues: Receiver<()>,
}

impl Retenues {
    /// `nombre` de plus ont commencé.
    pub fn attendre(&self, nombre: usize) {
        for _ in 0..nombre {
            self.vues.recv_timeout(Duration::from_secs(60)).unwrap();
        }
    }

    /// Aucune autre ne commence : trop court, le délai laisserait passer une faute, sans jamais en inventer une.
    pub fn aucune_autre(&self) {
        let autre = self.vues.recv_timeout(Duration::from_millis(300));
        assert!(autre.is_err(), "une autre lecture a commencé");
    }

    pub fn lacher(self) {}
}

/// Les fichiers que porte `dossier`, à toute profondeur, sans ceux qui ne font que le tenir.
fn fichiers(dossier: &Path) -> usize {
    let elements = fs::read_dir(dossier).into_iter().flatten().flatten();
    // Le genre que dit la liste : redemandé, celui d'un dossier effacé entre-temps le ferait passer pour un fichier.
    let compte = |element: fs::DirEntry| match element.file_type().is_ok_and(|genre| genre.is_dir())
    {
        true => fichiers(&element.path()),
        false => usize::from(
            element
                .path()
                .extension()
                .is_none_or(|type_| type_ != "tenu"),
        ),
    };
    elements.map(compte).sum()
}

/// Un fichier piège d'un serveur ne s'ouvre pas d'une flèche du clavier.
#[test]
fn une_fleche_sur_un_serveur_ne_lit_rien() {
    let e = Essai::apercevoir(&app(), |lieux, hote| {
        for n in 0..100 {
            lieux.fichier(hote, format!("/srv/app/note {n:03}.txt"), "abc");
        }
        lieux.lien(hote, "/srv/app/zz lien.txt", "/srv/app/note 001.txt");
    });
    let avant = e.fictif.lieux.gestes().len();
    let bas = char::from(Key::DownArrow).to_string();
    for _ in 0..103 {
        e.texte(&bas, false, false);
        e.patienter();
    }
    assert_eq!(noms_choisis(e.numero), ["zz lien.txt"]);
    assert_eq!(e.fictif.lieux.gestes().len(), avant, "rien n'est demandé");
    assert_eq!(e.fiche(), (String::new(), "Voir où il mène".into()));

    e.pointer("note 007.txt");
    assert_eq!(e.apercu().genre, GenreVue::Fiche);
    assert_eq!(e.fiche(), (String::new(), "Voir (3 o)".into()));
    assert_eq!(e.info("Taille").as_deref(), Some("3 o"));
    assert_eq!(e.info("Emplacement"), None);
    e.voir();
    assert_eq!((e.lectures(), e.apercu().genre), (1, GenreVue::Texte));
    assert_eq!(e.apercu().nom, "note 007.txt");
    assert_eq!(e.info("Lignes").as_deref(), Some("1"));
    // Un autre, puis lui : il est encore là.
    e.pointer("note 008.txt");
    e.pointer("note 007.txt");
    e.voir();
    assert_eq!((e.lectures(), e.apercu().genre), (1, GenreVue::Texte));
}

#[test]
fn les_droits_et_le_proprietaire_se_lisent_sans_rien_demander() {
    let e = Essai::apercevoir(&app(), |lieux, hote| {
        lieux.fichier(hote, "/srv/app/notes.md", "abc");
        lieux.regler(hote, "/srv/app/notes.md", |etat| {
            (etat.droits, etat.proprietaire, etat.groupe) = (Some(0o640), Some(1000), Some(33));
        });
    });
    let avant = e.fictif.lieux.gestes().len();
    e.pointer("notes.md");
    e.patienter();
    assert_eq!(e.fictif.lieux.gestes().len(), avant, "rien n'est demandé");
    assert_eq!(e.info("Droits").as_deref(), Some("rw-r-----"));
    assert_eq!(e.info("Propriétaire").as_deref(), Some("1000 (groupe 33)"));
}

/// Espace fait comme « Voir », et ouvre la vue en grand ; ses flèches passent d'un fichier à l'autre sans les lire.
#[test]
fn espace_charge_le_fichier_d_un_serveur() {
    let e = Essai::apercevoir(&app(), |lieux, hote| {
        lieux.fichier(hote, "/srv/app/a.txt", "abc");
        lieux.fichier(hote, "/srv/app/b.txt", "abc");
    });
    let apercu = e.ui.global::<ApercuUi>();
    e.pointer("a.txt");
    e.texte(" ", false, false);
    assert!(apercu.get_en_grand());
    assert_eq!((e.lectures(), e.apercu().genre), (1, GenreVue::Texte));
    apercu.invoke_voisin(1);
    e.tourner();
    assert!(apercu.get_en_grand());
    assert_eq!(
        (noms_choisis(e.numero), e.lectures()),
        (vec!["b.txt".into()], 1)
    );
    assert_eq!(e.fiche().1, "Voir (3 o)");
}

#[test]
fn un_telephone_lit_seul_le_dernier_choisi() {
    let e = Essai::apercevoir(&telephone(), |lieux, hote| {
        for n in 0..20 {
            lieux.fichier(hote, format!("/sdcard/DCIM/{n:02}.txt"), "abc");
        }
        lieux.gros_fichier(hote, "/sdcard/DCIM/gros.txt", (20 << 20) + 1);
        lieux.gros_fichier(hote, "/sdcard/DCIM/film.mp4", 1000);
        lieux.gros_fichier(hote, "/sdcard/DCIM/enorme.mp4", 201 << 20);
    });
    let bas = char::from(Key::DownArrow).to_string();
    for _ in 0..10 {
        e.texte(&bas, false, false);
        e.banc.vivre(PATIENCE - Duration::from_millis(1));
        e.tourner();
    }
    assert_eq!(e.lectures(), 0, "la touche est encore tenue");
    e.patienter();
    assert_eq!((e.lectures(), e.apercu().genre), (1, GenreVue::Texte));
    for (nom, dit) in [
        ("gros.txt", ("", "Voir (20,0 Mo)")),
        ("film.mp4", ("", "Voir (1000 o)")),
        (
            "enorme.mp4",
            ("Trop gros pour l'aperçu, qui s'arrête à 200 Mo.", ""),
        ),
    ] {
        e.pointer(nom);
        e.patienter();
        assert_eq!(e.fiche(), (dit.0.to_owned(), dit.1.to_owned()), "{nom}");
    }
    assert_eq!(e.lectures(), 1);
}

/// Le téléphone ne lit qu'un fichier à la fois : celui qu'on quitte s'arrête, et n'est plus là.
#[test]
fn changer_de_choix_arrete_la_lecture() {
    let taille = 4 << 20;
    let e = Essai::apercevoir(&telephone(), |lieux, hote| {
        lieux.gros_fichier(hote, "/sdcard/DCIM/a.txt", taille);
        lieux.fichier(hote, "/sdcard/DCIM/b.txt", "abc");
        lieux.par_blocs_de(1 << 10);
    });
    let retenues = e.retenir_les_lectures(1);
    e.pointer("a.txt");
    e.banc.vivre(PATIENCE);
    retenues.attendre(1);
    assert_eq!(e.fiche(), ("Lecture…".into(), String::new()));
    // Le choix change pendant qu'elle est en route.
    e.pointer_sans_attendre("b.txt");
    retenues.lacher();
    e.patienter();
    assert_eq!(
        (e.apercu().nom.as_str(), e.apercu().genre),
        ("b.txt", GenreVue::Texte)
    );
    assert_eq!(e.lectures(), 2);
    assert!(
        e.fictif.lieux.octets_lus() < 10 << 10,
        "{}",
        e.fictif.lieux.octets_lus()
    );
    assert_eq!(e.venus(), 1);
}

/// `montrer` cache l'aperçu pendant sa lecture, qui s'arrête ; rien ne reprend avant qu'il se voie de nouveau.
fn s_arrete_sans_etre_vu(montrer: impl Fn(&Essai, bool)) {
    let e = Essai::apercevoir(&telephone(), |lieux, hote| {
        lieux.fichier(hote, "/sdcard/DCIM/a.txt", vec![b'a'; 1000]);
        lieux.par_blocs_de(100);
    });

    let retenues = e.retenir_les_lectures(1);
    e.pointer_sans_attendre("a.txt");
    e.banc.vivre(PATIENCE);
    retenues.attendre(1);
    montrer(&e, false);
    retenues.lacher();
    e.patienter();
    e.patienter();
    // Le bloc en route, et celui d'après, où elle s'arrête.
    let lus = e.fictif.lieux.octets_lus();
    assert!(lus <= 200, "{lus}");
    assert_eq!(e.lectures(), 1);
    e.attendre_leur_depart();
    montrer(&e, true);
    e.patienter();
    assert_eq!((e.lectures(), e.apercu().genre), (2, GenreVue::Texte));
}

#[test]
fn fermer_l_apercu_arrete_sa_lecture() {
    s_arrete_sans_etre_vu(|e, _| e.ui.global::<ApercuUi>().invoke_basculer());
}

#[test]
fn cacher_la_fenetre_arrete_la_lecture_de_l_apercu() {
    s_arrete_sans_etre_vu(Essai::se_voit);
}

/// D'un type inconnu, « Voir » ne lit que de quoi savoir si c'est du texte ; Office n'aurait rien à en montrer.
#[test]
fn ce_que_l_apercu_ne_sait_pas_montrer_ne_vient_pas_seul() {
    let e = Essai::apercevoir(&telephone(), |lieux, hote| {
        lieux.gros_fichier(hote, "/sdcard/DCIM/coffre.kdbx", 18 << 20);
        lieux.fichier(hote, "/sdcard/DCIM/lettre.docx", "abc");
        lieux.fichier(hote, "/sdcard/DCIM/liste.inconnu", "abc");
        lieux.fichier(hote, "/sdcard/DCIM/paquet.apk", "abc");
    });
    for (nom, dit) in [
        ("coffre.kdbx", ("", "Voir (18,0 Mo)")),
        (
            "lettre.docx",
            (
                "Office ne montre pas d'aperçu d'un document venu d'ailleurs.",
                "",
            ),
        ),
        ("liste.inconnu", ("", "Voir (3 o)")),
        ("paquet.apk", ("", "Voir (3 o)")),
    ] {
        e.pointer(nom);
        e.patienter();
        assert_eq!(e.fiche(), (dit.0.to_owned(), dit.1.to_owned()), "{nom}");
    }
    assert_eq!(e.lectures(), 0);
    e.pointer("coffre.kdbx");
    e.voir();
    assert_eq!(
        e.fiche(),
        (
            "Rien à en montrer : ce n'est pas du texte.".into(),
            String::new()
        )
    );
    assert!(e.fictif.lieux.octets_lus() <= 64 << 10);
    assert_eq!(e.venus(), 0);
    e.pointer("liste.inconnu");
    e.voir();
    assert_eq!(e.apercu().genre, GenreVue::Texte, "{:?}", e.fiche());
}

/// D'un serveur, chaque pas se demande : où il mène, puis ce qu'il y a au bout.
#[test]
fn un_lien_se_suit_sur_un_geste() {
    let e = Essai::apercevoir(&app(), |lieux, hote| {
        lieux.fichier(hote, "/srv/vrai.txt", "abcd");
        lieux.lien(hote, "/srv/app/lien", "../vrai.txt");
        lieux.lien(hote, "/srv/app/perdu.txt", "/rien/du\u{202e}tout");
        lieux.lien(hote, "/srv/app/retrouve.txt", "/retrouve");
        lieux.lien(hote, "/srv/app/vers un dossier", "/srv/app/src");
    });
    e.pointer("lien");
    assert_eq!((e.info("Cible"), e.info("Taille")), (None, None));
    e.voir();
    assert_eq!(e.info("Cible").as_deref(), Some("../vrai.txt"));
    assert_eq!((e.lectures(), e.fiche().1), (0, "Voir (4 o)".into()));
    e.voir();
    assert_eq!((e.lectures(), e.apercu().genre), (1, GenreVue::Texte));
    assert_eq!(e.info("Taille").as_deref(), Some("4 o"));

    e.pointer("perdu.txt");
    let casse = "Ce lien ne mène nulle part.";
    assert_eq!(e.fiche(), (casse.into(), "Voir où il mène".into()));
    assert_eq!(e.info("Cible"), None, "celle de l'autre");
    e.voir();
    assert_eq!(e.fiche(), (casse.into(), String::new()));
    assert_eq!(e.info("Cible").as_deref(), Some("/rien/du\u{fffd}tout"));

    // Ce que la liste en disait date : sa cible est revenue.
    e.fictif.lieux.fichier(&app().hote, "/retrouve", "abcd");
    e.pointer("retrouve.txt");
    assert_eq!(e.fiche().0, casse);
    e.voir();
    assert_eq!(e.fiche(), (String::new(), "Voir (4 o)".into()));

    e.pointer("vers un dossier");
    e.voir();
    assert_eq!(e.fiche(), (String::new(), String::new()));
    assert_eq!(e.info("Cible").as_deref(), Some("/srv/app/src"));
    assert_eq!(e.lectures(), 1);
}

#[test]
fn ce_qui_n_est_pas_un_fichier_ne_se_lit_jamais() {
    let e = Essai::apercevoir(&telephone(), |lieux, hote| {
        lieux.special(hote, "/sdcard/DCIM/tube");
        lieux.fichier(hote, "/sdcard/DCIM/vide.txt", "");
        lieux.fichier(hote, "/sdcard/DCIM/ruse.lnk", "abc");
    });
    for nom in ["tube", "vide.txt", "ruse.lnk", "vide.txt"] {
        e.pointer(nom);
        e.patienter();
        e.voir();
        let (phrase, bouton) = e.fiche();
        assert!(
            !phrase.is_empty() && bouton.is_empty(),
            "{nom} : {phrase} / {bouton}"
        );
    }
    assert_eq!(e.lectures(), 0);
}

/// Une panne se dit, et se retente ; une image abîmée ne fait tomber que sa lecture.
#[test]
fn ce_qui_rate_se_dit_et_n_emporte_rien() {
    let e = Essai::apercevoir(&app(), |lieux, hote| {
        let mut abimee = PNG.to_vec();
        abimee.truncate(50);
        abimee.extend([0xff; 3000]);
        lieux.fichier(hote, "/srv/app/abimee.png", abimee);
        lieux.fichier(hote, "/srv/app/bonne.png", PNG);
    });
    e.fictif
        .lieux
        .rater(&app().hote, Geste::Lire, Panne::DroitRefuse);
    e.pointer("bonne.png");
    e.voir();
    assert_eq!(
        e.fiche(),
        ("Ce lieu en refuse l'accès.".into(), "Réessayer".into())
    );
    e.voir();
    assert_eq!(e.apercu().genre, GenreVue::Image, "{:?}", e.fiche());
    e.pointer("abimee.png");
    e.voir();
    assert_eq!(e.apercu().genre, GenreVue::Fiche);
    assert_ne!(e.fiche().0, "");
    e.pointer("bonne.png");
    e.voir();
    assert_eq!(e.apercu().genre, GenreVue::Image);
}

/// Un document d'un hôte ne fait rien ouvrir, ni chercher, sur ce PC : seule une adresse s'ouvre.
#[test]
fn un_lien_d_un_document_d_ailleurs_ne_mene_a_rien_d_ici() {
    let e = Essai::apercevoir(&app(), |lieux, hote| {
        lieux.fichier(hote, "/srv/app/a.md", "[lien voisin](voisin.pdf)");
        lieux.fichier(hote, "/srv/app/b.md", "[adresse](https://exemple.invalid/)");
    });
    let suivre = |nom: &str| {
        e.pointer(nom);
        e.voir();
        assert_eq!(e.apercu().genre, GenreVue::Markdown);
        e.cliquer_le_lien();
        // Le clic simple attend de n'être pas double, puis un ouvrier cherche.
        e.banc.passer(Duration::from_secs(1));
        e.tourner();
    };
    suivre("a.md");
    assert_eq!(
        e.ui.get_etat_avis().texte,
        "Ce lien mène à un autre fichier : cherche-le dans la liste."
    );
    assert!(e.fictif.lances.borrow().is_empty());
    suivre("b.md");
    let lances = e.fictif.lances.borrow();
    assert!(
        matches!(&lances[..], [Programme::Adresse(adresse)] if adresse == "https://exemple.invalid/"),
        "{lances:?}"
    );
}

impl Essai {
    /// Clique le premier lien du texte montré, trouvé à la main du pointeur.
    fn cliquer_le_lien(&self) {
        let window = self.ui.window();
        let points = (105..400).step_by(8);
        let points = points.flat_map(|y| (1100..1500).step_by(20).map(move |x| (x, y)));
        for (x, y) in points {
            let position = LogicalPosition::new(x as f32, y as f32);
            window.dispatch_event(WindowEvent::PointerMoved { position });
            self.tourner();
            if self.ui.global::<ApercuUi>().get_sur_un_lien() {
                let button = PointerEventButton::Left;
                window.dispatch_event(WindowEvent::PointerPressed { position, button });
                window.dispatch_event(WindowEvent::PointerReleased { position, button });
                return self.tourner();
            }
        }
        panic!("aucun lien sous le pointeur");
    }

    /// Un fichier de serveur dont l'aperçu est venu, et une copie ouverte, qui porte un travail.
    fn un_apercu_et_un_travail() -> (Self, std::path::PathBuf) {
        let e = Self::apercevoir(&app(), |lieux, hote| {
            lieux.fichier(hote, "/srv/app/notes.md", "abc");
        });
        e.pointer("notes.md");
        e.voir();
        assert_eq!(e.venus(), 1);
        let travail = e.banc.chemin(r"local\Recif\ailleurs\1");
        fs::create_dir_all(&travail).unwrap();
        let travail = travail.join("notes.md");
        fs::write(&travail, "mon travail").unwrap();
        (e, travail)
    }
}

/// `finir` vide ce que l'aperçu a fait venir, et rien de ce que l'utilisateur a ouvert.
fn vide_les_apercus_seulement(finir: fn()) {
    let (e, travail) = Essai::un_apercu_et_un_travail();
    finir();
    assert_eq!(e.venus(), 0);
    assert_eq!(fs::read_to_string(travail).unwrap(), "mon travail");
}

#[test]
fn fermer_recif_vide_les_apercus_seulement() {
    vide_les_apercus_seulement(crate::vie::session::tout_lacher);
}

#[test]
fn la_fin_de_la_session_vide_les_apercus_seulement() {
    vide_les_apercus_seulement(crate::vie::fin_de_session);
}

/// Récif reste en fond des jours : ce qu'on a vu d'un serveur ne reste pas sur le disque.
#[test]
fn cachee_cinq_minutes_l_apercu_efface_ce_qui_est_venu() {
    let (e, travail) = Essai::un_apercu_et_un_travail();
    e.banc.fermer(e.numero);
    e.se_voit(false);
    e.tourner();
    assert_eq!(e.venus(), 1);
    e.banc.vie(|vie| vie.regle_des_5_minutes());
    e.attendre_leur_depart();
    assert_eq!(fs::read_to_string(travail).unwrap(), "mon travail");
}

/// Après une fermeture brutale, le lancement suivant efface ce qui est resté ; une fenêtre d'essai n'y touche pas.
#[test]
fn le_lancement_efface_ce_qu_une_fermeture_brutale_a_laisse() {
    let e = Essai::apercevoir(&app(), |_, _| {});
    let reste = e.banc.chemin(r"local\Recif\apercus\1\1");
    fs::create_dir_all(&reste).unwrap();
    fs::write(reste.join("notes.md"), "abc").unwrap();
    crate::ailleurs::reprendre(false);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(e.venus(), 1);
    crate::ailleurs::reprendre(true);
    e.attendre_leur_depart();
}
