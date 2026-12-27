//! Le rendu hors écran (`--rendu`) : l'interface rendue dans une image PNG, sans fenêtre, à
//! l'échelle et dans le thème demandés, identique d'une fois à l'autre. Chaque test a son
//! dossier temporaire : les données de Récif (`APPDATA`) et le dossier temporaire du rendu
//! (`TMP`, où naît `recif-rendu\<nom du scénario>`) y vont. Le rendu n'écrit ni l'état ni les
//! réglages, son journal est `recif-rendu.log`, et il ne laisse pas son dossier d'essai.
//!
//! Les essais sont rangés par thème, un module chacun ; ce fichier porte ce qu'ils partagent
//! (l'essai, le rendu, l'image et les aides de lecture du journal).

mod a_plat;
mod apercu;
mod barre_d_etat;
mod base;
mod compacte;
mod contraste;
mod depot;
mod double;
mod ecritures;
mod filtre;
mod glisser;
mod liste;
mod menus;
mod miniatures;
mod onglets;
mod options;
mod pages;
mod portee;
mod rail;
mod recherche;
mod rectangle;
mod reglages;
mod relectures;
mod renommage;
mod resultats;
mod sans_everything;
mod session;
mod suivi;
mod theme;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// Déplie la barre latérale (212 px) d'une fenêtre de moins de 1400 px, sinon en rail (56 px) :
/// la carte y perd 156 px, et peut descendre à 412 px.
const DEPLIER: &str = r#"{ touche = "b", ctrl = true }"#;
/// Les fichiers des scénarios simples : un dossier et un fichier.
const PHOTOS_ET_NOTES: &str = "fichiers = [\"Photos/\", \"notes.txt:2048\"]\n";

/// Ce qu'a laissé un rendu.
struct Rendu {
    sortie: Option<ExitStatus>,
    image: PathBuf,
    journal: String,
    erreurs: String,
    donnees: PathBuf,
}

/// Le dossier d'un test : ses scénarios, ses images, les données de Récif et le dossier
/// temporaire du rendu.
struct Essai {
    dossier: TempDir,
    /// L'aperçu ouvert au départ de ses scénarios.
    apercu: bool,
    /// Le niveau de son journal (`RECIF_LOG`).
    niveau: &'static str,
}

impl Essai {
    /// Un essai aux scénarios aperçu fermé : la mise en page des essais du plan 2 (R263).
    fn nouveau() -> Self {
        Self::avec(false)
    }

    /// Un essai aux scénarios aperçu ouvert, comme une fenêtre au premier lancement.
    fn avec_apercu() -> Self {
        Self::avec(true)
    }

    fn avec(apercu: bool) -> Self {
        let dossier = tempfile::tempdir().unwrap();
        std::fs::create_dir(dossier.path().join("temp")).unwrap();
        Self {
            dossier,
            apercu,
            niveau: "info",
        }
    }

    /// Son journal dit aussi le détail.
    fn detaille(self) -> Self {
        Self {
            niveau: "debug",
            ..self
        }
    }

    /// Écrit le scénario `nom` : 640 × 400, plus `contenu` (TOML).
    fn scenario(&self, nom: &str, contenu: &str) -> PathBuf {
        self.scenario_de(nom, (640, 400), contenu)
    }

    /// Écrit le scénario `nom` : `taille` (pixels logiques), plus `contenu` (TOML).
    fn scenario_de(&self, nom: &str, (largeur, hauteur): (u32, u32), contenu: &str) -> PathBuf {
        let scenario = self.dossier.path().join(format!("{nom}.toml"));
        let apercu = if self.apercu { "" } else { "apercu = false\n" };
        std::fs::write(
            &scenario,
            format!("largeur = {largeur}\nhauteur = {hauteur}\n{apercu}{contenu}"),
        )
        .unwrap();
        scenario
    }

    /// Le dossier temporaire où le rendu prépare ses dossiers d'essai.
    fn recif_rendu(&self) -> PathBuf {
        self.dossier.path().join("temp").join("recif-rendu")
    }

    /// Rend `scenario` dans `image` avec `options` ; attend au plus 90 s (garde-fou).
    fn rendre(&self, scenario: &Path, image: &str, options: &[&str]) -> Rendu {
        let image = self.dossier.path().join(image);
        let donnees = self.dossier.path().join("donnees");
        let temp = self.dossier.path().join("temp");
        let erreurs = self.dossier.path().join("erreurs.txt");
        let debut = Instant::now();
        let mut enfant = Command::new(env!("CARGO_BIN_EXE_recif"))
            .arg("--rendu")
            .arg(scenario)
            .arg("--sortie")
            .arg(&image)
            .args(options)
            .env("RECIF_LOG", self.niveau)
            .env("APPDATA", &donnees)
            .env("TMP", &temp)
            .env("TEMP", &temp)
            .stderr(File::create(&erreurs).unwrap())
            .spawn()
            .unwrap();
        let sortie = loop {
            if let Some(statut) = enfant.try_wait().unwrap() {
                break Some(statut);
            }
            if debut.elapsed() > Duration::from_secs(90) {
                enfant.kill().unwrap();
                let _ = enfant.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let recif = donnees.join("Recif");
        Rendu {
            sortie,
            image,
            journal: std::fs::read_to_string(recif.join("recif-rendu.log")).unwrap_or_default(),
            erreurs: std::fs::read_to_string(&erreurs).unwrap_or_default(),
            donnees: recif,
        }
    }

    /// Rend `scenario` et lit l'image ; le rendu doit réussir.
    fn image(&self, scenario: &Path, image: &str) -> Image {
        let rendu = self.rendre(scenario, image, &[]);
        rendu.reussi();
        Image::lire(&rendu.image)
    }

    /// Rend le scénario `nom` : `Photos/` et `notes.txt`, puis `gestes` (TOML, sans crochets).
    fn apres(&self, nom: &str, gestes: &str) -> Image {
        self.apres_avec(nom, gestes, &[])
    }

    /// [`Essai::apres`], avec `options` (l'échelle, le thème) ; le rendu doit réussir.
    fn apres_avec(&self, nom: &str, gestes: &str, options: &[&str]) -> Image {
        let scenario = self.scenario(nom, &format!("{PHOTOS_ET_NOTES}gestes = [{gestes}]"));
        let rendu = self.rendre(&scenario, &format!("{nom}.png"), options);
        rendu.reussi();
        Image::lire(&rendu.image)
    }
}

impl Rendu {
    /// Le rendu a réussi ; sinon le test échoue avec le journal et la sortie d'erreur.
    #[track_caller]
    fn reussi(&self) -> &Self {
        let statut = self.sortie.expect("le rendu devait sortir seul");
        assert!(
            statut.success(),
            "code {statut:?}\njournal :\n{}\nsortie d'erreur :\n{}",
            self.journal,
            self.erreurs
        );
        self
    }
}

/// Une image PNG lue : sa taille et ses pixels RGB.
struct Image {
    largeur: u32,
    hauteur: u32,
    pixels: Vec<u8>,
}

impl Image {
    /// Lit `chemin`, qui doit être en RGB 8 bits.
    fn lire(chemin: &Path) -> Self {
        let decodeur = png::Decoder::new(BufReader::new(File::open(chemin).unwrap()));
        let mut lecteur = decodeur.read_info().unwrap();
        let mut pixels = vec![0; lecteur.output_buffer_size().unwrap()];
        let info = lecteur.next_frame(&mut pixels).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb, "RGB");
        assert_eq!(info.bit_depth, png::BitDepth::Eight, "8 bits");
        pixels.truncate(info.buffer_size());
        Self {
            largeur: info.width,
            hauteur: info.height,
            pixels,
        }
    }

    /// Le pixel `(x, y)`, en `0xRRGGBB`.
    fn pixel(&self, x: u32, y: u32) -> u32 {
        let i = ((y * self.largeur + x) * 3) as usize;
        let p = &self.pixels[i..i + 3];
        u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])
    }

    /// Les lignes de pixels `haut..bas`, sur toute la largeur.
    fn bande(&self, haut: u32, bas: u32) -> &[u8] {
        let ligne = self.largeur as usize * 3;
        &self.pixels[haut as usize * ligne..bas as usize * ligne]
    }

    /// Les pixels du rectangle `gauche..droite` × `haut..bas`, ligne après ligne.
    fn zone(&self, haut: u32, bas: u32, gauche: u32, droite: u32) -> Vec<u8> {
        let largeur = ((droite - gauche) * 3) as usize;
        (haut..bas)
            .flat_map(|y| {
                let debut = ((y * self.largeur + gauche) * 3) as usize;
                self.pixels[debut..debut + largeur].iter().copied()
            })
            .collect()
    }

    /// La barre du bas : actions et barre d'état.
    fn barre_d_etat(&self) -> &[u8] {
        self.bande(self.hauteur - 40, self.hauteur)
    }

    /// La barre du bas, de `gauche` au bord droit.
    fn barre_depuis(&self, gauche: u32) -> Vec<u8> {
        self.zone(self.hauteur - 40, self.hauteur, gauche, self.largeur)
    }

    /// Le bord gauche du groupe de dessins qui précède le choix de la vue dans la barre du bas
    /// (sur les lignes de ses textes, en thème sombre, à l'échelle 1) : des pixels autres que le
    /// fond, à moins de 40 px les uns des autres. Sans opération, c'est le début de l'état.
    fn debut_avant_la_vue(&self) -> u32 {
        let encree = |x: u32| {
            (self.hauteur - 32..self.hauteur - 12).any(|y| self.pixel(x, y) != BOITIER_SOMBRE)
        };
        let mut debut = None;
        for x in (0..self.largeur - APRES_L_ETAT).rev() {
            if encree(x) {
                debut = Some(x);
            } else if debut.is_some_and(|d| d - x > 40) {
                break;
            }
        }
        debut.expect("rien avant le choix de la vue")
    }

    /// La dernière colonne de la barre du bas (sur les lignes de ses textes, en thème sombre, à
    /// l'échelle 1) où quelque chose est dessiné sur le fond, avant la colonne `avant`.
    fn derniere_colonne_dessinee_avant(&self, avant: u32) -> u32 {
        (0..avant)
            .rev()
            .find(|&x| {
                (self.hauteur - 32..self.hauteur - 12).any(|y| self.pixel(x, y) != BOITIER_SOMBRE)
            })
            .expect("rien de dessiné")
    }

    /// Pour chaque colonne de la barre du bas, de `gauche` à `droite` : y a-t-il un dessin
    /// sur le fond (thème sombre, échelle 1) à hauteur du choix de la vue ? Ces lignes sont dans
    /// la rangée unique comme dans la seconde de deux : de quoi suivre le choix de la vue de
    /// l'une à l'autre, à un pixel de hauteur près.
    fn colonnes_dessinees(&self, gauche: u32, droite: u32) -> Vec<bool> {
        (gauche..droite)
            .map(|x| {
                (self.hauteur - 44..self.hauteur - 14).any(|y| self.pixel(x, y) != BOITIER_SOMBRE)
            })
            .collect()
    }

    /// Tout ce qui est sous la barre d'adresse (à l'échelle 1) : l'onglet, l'adresse et la
    /// recherche disent le nom du dossier d'essai, qui est celui du scénario.
    fn sous_l_adresse(&self) -> &[u8] {
        self.bande(90, self.hauteur)
    }
}

/// `Balise.boitier` (app/ui/theme.slint), en sombre puis en clair.
const BOITIER_SOMBRE: u32 = 0x16171A;
const BOITIER_CLAIR: u32 = 0xF1F2F4;

/// La part de la barre du bas (à l'échelle 1) où se tient le choix de la vue, et rien d'autre : l'état la
/// précède d'au moins 8 px, et 6 px la suivent. Sur deux rangées, elle finit au bord droit ; sur une seule,
/// au bouton des options.
const CHOIX_DE_LA_VUE: u32 = 128;
/// Ce bouton, ses 4 px et la marge de la barre.
const BOUTON_DES_OPTIONS: u32 = 36;
/// Ce qui suit l'état sur une seule rangée.
const APRES_L_ETAT: u32 = CHOIX_DE_LA_VUE + BOUTON_DES_OPTIONS;

/// Un nom très long, cité dans un avis (R167).
const NOM_LONG: &str =
    "Rapport annuel de la direction financière pour l'exercice 2026 version définitive.docx";

/// `nom` cité comme par `recif_core::citation::citer` (délimiteurs U+2068 et U+2069), en TOML.
fn cite(nom: &str) -> String {
    format!("« \\u2068{nom}\\u2069 »")
}

/// Les lignes du journal d'un rendu où l'extérieur fictif a « montré » le menu de Windows.
fn menus_de_windows(journal: &str) -> Vec<&str> {
    journal
        .lines()
        .filter(|l| l.contains("Menu de Windows fictif, rien n'est montré"))
        .collect()
}

/// Les opérations que l'extérieur fictif d'un rendu a reçues, au journal, sans rien faire.
fn operations(journal: &str) -> Vec<&str> {
    journal
        .lines()
        .filter(|l| l.contains("Opération fictive, rien n'est fait"))
        .collect()
}

/// Rend le scénario `nom` (`Photos/` et `notes.txt`, puis `gestes`) dans un essai à lui : le
/// journal, ouvert en ajout, ne porte alors que ce rendu. Rend l'image et le journal.
fn rendu_seul(nom: &str, gestes: &str) -> (Image, String) {
    let essai = Essai::nouveau();
    let scenario = essai.scenario(nom, &format!("{PHOTOS_ET_NOTES}gestes = [{gestes}]"));
    let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &[]);
    rendu.reussi();
    (Image::lire(&rendu.image), rendu.journal)
}

/// Le journal du seul rendu du scénario `nom` ([`rendu_seul`]).
fn journal_apres(nom: &str, gestes: &str) -> String {
    rendu_seul(nom, gestes).1
}
