//! Ce que fait chaque touche, sous chaque combinaison de Ctrl, Maj et Alt, pressée puis tenue, dans chaque lieu où
//! peut être le clavier : de vraies touches, dans une fenêtre que rien ne montre. Les relevés
//! (`touches/`, un par lieu) datent d'avant la table des raccourcis (R2818) : les touches d'origine font toujours ce
//! qu'elles faisaient. Ceux de « Ctrl+Alt » ont été refaits depuis : le clavier d'essai n'y disait pas ce que Windows dit
//! (R2868).
//!
//! Un raccourci d'origine ajouté ou changé exprès se note par `RECIF_NOTER_LES_TOUCHES=1`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::iter;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use recif_core::session::{FenetreRetenue, RangeeRetenue};
use recif_ui::{
    ApercuUi, Boites, CoteUi, FenetrePrincipale, GenreBoite, GenreMenuUi, ModeAdresse, Panneaux,
    PointDuTexte,
};
use slint::platform::{InternalEvent, Key, WindowEvent};
use slint::{LogicalPosition, Model, PhysicalSize, SharedString};

use super::fiches::tourner;
use super::session::Banc;
use super::*;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::incidents::boucle_d_essai::{self, Travail};
use crate::liaison::essais::{chemins_choisis, dossier_montre, noms_choisis, rang_de};
use crate::navigation::decrit::FenetreDecrite;

mod changees;
mod montres;

const UN: CoteUi = CoteUi::Premier;

/// Où est le clavier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lieu {
    Liste,
    /// La saisie d'un chemin.
    Chemin,
    Recherche,
    Renommage,
    /// Le menu d'actions d'un fichier.
    Menu,
    MenuDuChemin,
    /// La vue en grand.
    EnGrand,
    /// L'aperçu, un texte choisi.
    Texte,
    /// L'aperçu, après un clic dans son texte.
    TexteSansChoix,
    Boite,
}

struct Essai {
    banc: Banc,
    fictif: Rc<Fictif>,
    ui: FenetrePrincipale,
    numero: u64,
    boucle: Receiver<Travail>,
}

type Releve = Vec<(&'static str, String)>;

impl Essai {
    fn nouveau() -> Self {
        let boucle = boucle_d_essai::tenir();
        let fictif = Rc::new(Fictif::default());
        exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
        let banc = Banc::vide();
        banc.tenir_l_horloge();
        for nom in ["k1.txt", "k2.txt", "k3.txt"] {
            fs::write(banc.chemin("a").join(nom), "un texte\n").unwrap();
        }
        banc.ouvrir(Some("a"));
        let ui = banc.fenetre();
        ui.window().set_size(PhysicalSize::new(1920, 1030));
        ui.window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        Self {
            numero: banc.montrees()[0],
            banc,
            fictif,
            ui,
            boucle,
        }
    }

    fn tourner(&self) {
        tourner(&self.boucle, self.numero);
    }

    /// Un dessin : ce qui paraît naît, et prend le clavier.
    fn dessiner(&self) {
        self.tourner();
        self.ui.window().take_snapshot().unwrap();
        self.tourner();
    }

    fn geste(&self, geste: impl FnOnce(Panneaux)) {
        geste(self.ui.global::<Panneaux>());
        self.tourner();
    }

    /// Deux panneaux, trois onglets, un onglet fermé, un historique dans les deux sens, un fichier choisi, et le
    /// clavier à ce lieu.
    fn remettre(&self, lieu: Lieu) {
        self.ui.global::<ApercuUi>().set_menu_texte(false);
        self.ui.invoke_fermer_menu_actions();
        self.ui.invoke_fermer_menu();
        liaison::suspendre(self.numero);
        self.tourner();
        self.fictif.disques.borrow_mut().truncate(3);
        let rangee = |noms: &[&str]| RangeeRetenue {
            onglets: (noms.iter())
                .map(|nom| self.banc.chemin(nom).as_path().into())
                .collect(),
            actif: 1.min(noms.len() - 1),
        };
        let fenetre = FenetreRetenue {
            double: true,
            rangees: vec![rangee(&["e", "b", "d", "f"]), rangee(&["c"])],
            ..FenetreRetenue::default()
        };
        let decrite = Depart::Fenetre(FenetreDecrite::depuis(&fenetre, None));
        liaison::recommencer(self.numero, decrite, true);
        self.tourner();
        self.geste(|p| p.invoke_fermer_onglet(UN, 3));
        for nom in ["a", "c"] {
            self.geste(|p| p.invoke_saisir(UN));
            let chemin = self.banc.chemin(nom).display().to_string();
            self.geste(|p| p.invoke_valider_saisie(UN, chemin.as_str().into()));
        }
        self.geste(|p| p.invoke_precedent(UN));
        assert_eq!(dossier_montre(self.numero), Some(self.banc.chemin("a")));
        let rang = rang_de(self.numero, &self.banc.chemin(r"a\k2.txt")).unwrap();
        self.geste(|p| p.invoke_cliquer_ligne(UN, rang, false, false));
        self.ui.invoke_clavier_a_la_liste(false);
        self.dessiner();
        match lieu {
            Lieu::Liste => {}
            Lieu::Chemin => self.frapper("l", [true, false, false], 0),
            Lieu::Recherche => self.frapper("f", [true, false, false], 0),
            Lieu::Renommage => self.frapper(Key::F2, [false; 3], 0),
            Lieu::Menu => self.frapper(Key::Menu, [false; 3], 0),
            Lieu::MenuDuChemin => self.geste(|p| p.invoke_derouler(UN, 0, 300.0)),
            Lieu::EnGrand => self.frapper(Key::Space, [false; 3], 0),
            Lieu::Texte | Lieu::TexteSansChoix => {
                let (apercu, ici) = (self.ui.global::<ApercuUi>(), PointDuTexte::default());
                apercu.invoke_appuyer_texte(ici.clone(), false);
                apercu.invoke_relacher_texte(ici, true, LogicalPosition::default());
                if lieu == Lieu::Texte {
                    apercu.invoke_tout_le_texte();
                }
            }
            Lieu::Boite => self.frapper(",", [true, false, false], 0),
        }
        self.dessiner();
        assert!(self.est_a(lieu), "{lieu:?}");
        let f = &self.fictif;
        f.lances.take();
        f.demandes.take();
        f.presse_papiers.take();
        f.texte.take();
        // Un disque branché : seul « Actualiser » le montre.
        f.avoir_des_disques(4);
    }

    fn est_a(&self, lieu: Lieu) -> bool {
        let apercu = self.ui.global::<ApercuUi>();
        let mode = self.ui.global::<Panneaux>().get_adresse_1().mode;
        match lieu {
            Lieu::Liste => !self.ui.get_focus_ailleurs(),
            Lieu::Chemin => mode == ModeAdresse::Saisie,
            Lieu::Recherche => mode == ModeAdresse::Recherche,
            Lieu::Renommage => self.ui.get_rang_edite() >= 0,
            Lieu::Menu => self.ui.get_menu_genre() != GenreMenuUi::Aucun,
            Lieu::MenuDuChemin => self.ui.get_menu_ouvert(),
            Lieu::EnGrand => apercu.get_en_grand(),
            Lieu::Texte | Lieu::TexteSansChoix => {
                apercu.get_texte_a_le_clavier()
                    && apercu.get_texte_choisi() == (lieu == Lieu::Texte)
            }
            Lieu::Boite => self.ui.global::<Boites>().get_genre() == GenreBoite::Reglages,
        }
    }

    /// Une vraie touche sous Ctrl, Maj et Alt tenues ou non, que le clavier répète `repetitions` fois.
    fn frapper(
        &self,
        texte: impl Into<SharedString>,
        [ctrl, maj, alt]: [bool; 3],
        repetitions: u32,
    ) {
        let tenues = [(ctrl, Key::Control), (maj, Key::Shift), (alt, Key::Alt)];
        let tenues = tenues.into_iter().filter(|(tenue, _)| *tenue);
        let tenues: Vec<Key> = tenues.map(|(_, touche)| touche).collect();
        let texte = texte.into();
        let seule = texte.to_lowercase();
        self.frapper_sous(&tenues, texte, &seule, repetitions);
    }

    /// De même sous ces touches ; `seule`, ce qu'elle écrit sans elles : à cela, Slint reconnaît AltGr dans Ctrl+Alt.
    fn frapper_sous(&self, tenues: &[Key], texte: SharedString, seule: &str, repetitions: u32) {
        let fenetre = self.ui.window();
        let tenues: Vec<SharedString> = tenues.iter().map(|touche| (*touche).into()).collect();
        for text in tenues.iter().cloned() {
            fenetre.dispatch_event(WindowEvent::KeyPressed { text });
        }
        let alt = [Key::Alt, Key::AltGr].map(SharedString::from);
        (self.fictif.alt_tenu).set(tenues.iter().any(|t| alt.contains(t)));
        for fois in 0..=repetitions {
            let mut touche = InternalEvent::Key(Default::default());
            if let InternalEvent::Key(touche) = &mut touche {
                touche.key_event.text = texte.clone();
                touche.key_event.repeat = fois > 0;
                touche.text_without_modifiers = seule.into();
            }
            fenetre.dispatch_event(WindowEvent::internal(touche));
            self.tourner();
        }
        let text = texte;
        fenetre.dispatch_event(WindowEvent::KeyReleased { text });
        self.fictif.alt_tenu.set(false);
        for text in tenues.into_iter().rev() {
            fenetre.dispatch_event(WindowEvent::KeyReleased { text });
        }
        self.tourner();
    }

    /// Tout ce qu'une touche peut changer.
    fn releve(&self) -> Releve {
        let (ui, f) = (&self.ui, &self.fictif);
        let (p, a) = (ui.global::<Panneaux>(), ui.global::<ApercuUi>());
        let (adresse, onglets) = (p.get_adresse_1(), p.get_onglets_1());
        let noms: Vec<_> = (onglets.onglets.iter())
            .map(|onglet| onglet.titre.to_string())
            .collect();
        let choisis: Vec<_> = (noms_choisis(self.numero).iter())
            .map(|nom| nom.display().to_string())
            .collect();
        vec![
            ("onglets", format!("{} [{}]", noms.join(" "), onglets.actif)),
            ("panneau", format!("{:?}", p.get_actif())),
            (
                "double",
                format!("{} {}", p.get_second_ouvert(), p.get_empiles()),
            ),
            ("dossier", format!("{:?}", dossier_montre(self.numero))),
            ("adresse", format!("{:?}", adresse.mode)),
            (
                "recherche",
                format!(
                    "{} {:?} {}",
                    adresse.cherche, adresse.recherche_texte, adresse.partout
                ),
            ),
            ("vue", format!("{:?}", p.get_liste_1().vue)),
            ("choisis", choisis.join(" ")),
            ("aperçu", a.get_ouvert().to_string()),
            ("en grand", a.get_en_grand().to_string()),
            ("texte choisi", a.get_texte_choisi().to_string()),
            ("barre", ui.get_largeur_cote().to_string()),
            ("boîte", format!("{:?}", ui.global::<Boites>().get_genre())),
            (
                "menu",
                format!(
                    "{:?} {} {}",
                    ui.get_menu_genre(),
                    ui.get_menu_actions_curseur(),
                    ui.get_menu_ouvert()
                ),
            ),
            ("lancés", format!("{:?}", f.lances.borrow())),
            ("opérations", format!("{:?}", f.demandes.borrow())),
            (
                "fichiers copiés",
                format!("{:?}", f.presse_papiers.borrow()),
            ),
            ("texte copié", format!("{:?}", f.texte.borrow())),
            ("disques", ui.get_disques().row_count().to_string()),
            ("avis", ui.get_etat_avis().texte.to_string()),
            (
                "nom",
                format!("{} {:?}", ui.get_rang_edite(), ui.get_texte_edite()),
            ),
            ("clavier ailleurs", ui.get_focus_ailleurs().to_string()),
        ]
    }

    /// Ce qui a changé, écrit sans dire où est le dossier de l'essai, qui n'est jamais le même.
    fn change(&self, avant: &Releve, apres: &Releve) -> String {
        let racine = self.banc.chemin("");
        let noms = ["(racine)", "(au-dessus)", "(encore au-dessus)"].into_iter();
        let noms = noms.chain(iter::repeat("(plus haut)"));
        let mut dit = Vec::new();
        for ((quoi, avant), (_, apres)) in avant.iter().zip(apres) {
            if avant == apres {
                continue;
            }
            let mut apres = apres.clone();
            // Du plus long au plus court : chacun commence comme le suivant.
            for (dossier, neutre) in racine.ancestors().zip(noms.clone()) {
                let Some(nom) = dossier.file_name() else {
                    break;
                };
                let nom = nom.display().to_string();
                let chemin = dossier.display().to_string();
                let chemin = chemin.trim_end_matches('\\');
                for chemin in [chemin.replace('\\', r"\\"), chemin.to_owned()] {
                    apres = (apres.replace(&format!(r"{chemin}\\"), ""))
                        .replace(&format!(r"{chemin}\"), "")
                        .replace(&chemin, neutre);
                }
                // Le titre d'un onglet, ou une ligne choisie.
                let mots = apres.split(' ');
                let mots: Vec<_> = mots.map(|m| if m == nom { neutre } else { m }).collect();
                apres = mots.join(" ");
            }
            dit.push(format!("{quoi} : {apres}"));
        }
        dit.join(" ; ")
    }
}

/// Le nom d'une touche dans le relevé, et ce que Slint en dit.
fn touches() -> Vec<(String, SharedString)> {
    let nommees = [
        ("Échap", Key::Escape),
        ("Tab", Key::Tab),
        ("Tab inverse", Key::Backtab),
        ("Entrée", Key::Return),
        ("Espace", Key::Space),
        ("Retour arrière", Key::Backspace),
        ("Suppr", Key::Delete),
        ("Inser", Key::Insert),
        ("Origine", Key::Home),
        ("Fin", Key::End),
        ("Page préc.", Key::PageUp),
        ("Page suiv.", Key::PageDown),
        ("←", Key::LeftArrow),
        ("→", Key::RightArrow),
        ("↑", Key::UpArrow),
        ("↓", Key::DownArrow),
        ("Menu", Key::Menu),
        ("F1", Key::F1),
        ("F2", Key::F2),
        ("F3", Key::F3),
        ("F4", Key::F4),
        ("F5", Key::F5),
        ("F6", Key::F6),
        ("F7", Key::F7),
        ("F8", Key::F8),
        ("F9", Key::F9),
        ("F10", Key::F10),
        ("F11", Key::F11),
        ("F12", Key::F12),
    ];
    // Chaque lettre dans ses deux casses : le verrouillage des majuscules donne l'une ou l'autre, avec Maj ou sans.
    // Les chiffres sont sur la même touche en AZERTY et en QWERTY ; les signes d'autres touches n'ont pas ce sort.
    let lettres = ('a'..='z').chain('A'..='Z');
    let signes = lettres.chain(['1', '2', '3', '5', '6', '9', ',', ';', '<']);
    let signes = signes.map(|c| (c.to_string(), SharedString::from(c)));
    let nommees = nommees.map(|(nom, touche)| (nom.to_owned(), touche.into()));
    nommees.into_iter().chain(signes).collect()
}

/// Ce que chaque touche fait dans `lieu` ; ce qui ne fait rien n'y est pas.
fn relever(lieu: Lieu) -> BTreeMap<String, String> {
    let e = Essai::nouveau();
    let mut dits = BTreeMap::new();
    e.remettre(lieu);
    let mut avant = e.releve();
    for (nom, texte) in touches() {
        for n in 0..8 {
            let [ctrl, maj, alt] = [n & 1 != 0, n & 2 != 0, n & 4 != 0];
            // Une lettre sans Ctrl ni Alt s'écrit : une seule dit ce que font toutes.
            let ecrite = nom.chars().count() == 1 && texte.chars().all(char::is_alphanumeric);
            if ecrite && !ctrl && !alt && !matches!(&*nom, "k" | "K" | "5") {
                continue;
            }
            let tenues = [(ctrl, "Ctrl+"), (alt, "Alt+"), (maj, "Maj+")];
            let tenues: String = (tenues.into_iter())
                .filter_map(|(tenue, nom)| tenue.then_some(nom))
                .collect();
            let mut fait = |repetitions| {
                e.frapper(texte.clone(), [ctrl, maj, alt], repetitions);
                let change = e.change(&avant, &e.releve());
                // Tab passe à un bouton sans que rien d'autre ne le dise : la touche suivante ne partirait pas de là.
                if !change.is_empty() || nom.starts_with("Tab") {
                    e.remettre(lieu);
                    avant = e.releve();
                }
                change
            };
            let une_fois = fait(0);
            if une_fois.is_empty() {
                continue;
            }
            let tenue = fait(2);
            let mut dit = une_fois.clone();
            if tenue != une_fois {
                write!(dit, " || tenue : {tenue}").unwrap();
            }
            dits.insert(format!("{tenues}{nom}"), dit);
        }
    }
    assert!(chemins_choisis(e.numero).len() <= 1);
    dits
}

fn releve_de(lieu: Lieu) -> PathBuf {
    let nom = format!("{lieu:?}.txt").to_lowercase();
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/vie/tests/touches")
        .join(nom)
}

#[track_caller]
fn rien_n_a_change(lieu: Lieu) {
    let dits: Vec<String> = (relever(lieu).into_iter())
        .map(|(touche, dit)| format!("{touche} | {dit}"))
        .collect();
    let fichier = releve_de(lieu);
    if std::env::var_os("RECIF_NOTER_LES_TOUCHES").is_some() {
        fs::create_dir_all(fichier.parent().unwrap()).unwrap();
        fs::write(&fichier, dits.join("\n") + "\n").unwrap();
        return;
    }
    let notes = fs::read_to_string(&fichier).unwrap();
    let notes: Vec<&str> = notes.lines().collect();
    let perdues: Vec<_> = notes
        .iter()
        .filter(|n| !dits.iter().any(|d| d == *n))
        .collect();
    let neuves: Vec<_> = dits
        .iter()
        .filter(|d| !notes.contains(&d.as_str()))
        .collect();
    assert!(
        perdues.is_empty() && neuves.is_empty(),
        "{lieu:?}\navant : {perdues:#?}\nmaintenant : {neuves:#?}"
    );
    assert!(!notes.is_empty());
}

/// Un essai par lieu : ils se font ensemble.
macro_rules! rien_n_a_change_de_touche {
    ($($nom:ident : $lieu:ident),+ $(,)?) => {
        mod rien_n_a_change_de_touche {
            use super::*;
            $(
                #[test]
                fn $nom() {
                    rien_n_a_change(Lieu::$lieu);
                }
            )+
        }
    };
}

rien_n_a_change_de_touche! {
    dans_la_liste: Liste,
    dans_la_saisie_d_un_chemin: Chemin,
    dans_la_recherche: Recherche,
    dans_un_renommage: Renommage,
    dans_un_menu: Menu,
    dans_le_menu_du_chemin: MenuDuChemin,
    en_grand: EnGrand,
    dans_le_texte_choisi: Texte,
    dans_une_boite: Boite,
}
