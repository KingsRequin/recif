//! Ce que l'essai d'une page fabrique pour la compléter : des projets ou des jeux inventés, dans un dossier
//! temporaire à lui. Rien ne s'écrit ailleurs.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use recif_core::pages::{Element, IdPage, ReglagesDeJeu};

use crate::journal;

/// Les côtés d'une jaquette de Steam.
const JAQUETTE: (u32, u32) = (600, 900);

/// Le dossier de l'essai, effacé quand il est lâché.
pub struct Fabrique {
    racine: PathBuf,
    /// Vide : la fenêtre s'ouvre dessus, et y revient entre deux mesures.
    pub depart: PathBuf,
    /// De quoi compléter la page.
    pub elements: Vec<Element>,
}

impl Fabrique {
    /// Fabrique dans `dossier`, qui existe, `nombre` éléments pour la page `page`.
    pub fn nouvelle(dossier: &Path, page: &IdPage, nombre: usize) -> io::Result<Self> {
        let racine = dossier.join(format!("recif-essai-page-{}", std::process::id()));
        fs::create_dir(&racine)?;
        let mut fabrique = Self {
            depart: racine.join("depart"),
            racine,
            elements: Vec::new(),
        };
        fs::create_dir(&fabrique.depart)?;
        for rang in 0..nombre {
            let element = if *page == IdPage::jeux() {
                fabrique.jeu(rang)?
            } else {
                fabrique.projet(rang)?
            };
            fabrique.elements.push(element);
        }
        Ok(fabrique)
    }

    /// Un projet Rust sur une branche : sa fiche a tout à lire.
    fn projet(&self, rang: usize) -> io::Result<Element> {
        let dossier = self.racine.join(format!("projet-{rang:02}"));
        fs::create_dir_all(dossier.join(".git"))?;
        fs::write(dossier.join(".git").join("HEAD"), "ref: refs/heads/essai\n")?;
        fs::write(dossier.join("Cargo.toml"), "[package]\n")?;
        Ok(Element::nouveau(dossier, true))
    }

    /// Un jeu ajouté à la main, avec une image choisie, à lui seul.
    fn jeu(&self, rang: usize) -> io::Result<Element> {
        let dossier = self.racine.join(format!("jeu-{rang:02}"));
        fs::create_dir(&dossier)?;
        let image = self.racine.join(format!("jaquette-{rang:02}.png"));
        dessiner(&image, rang)?;
        Ok(Element {
            jeu: ReglagesDeJeu {
                image: Some(image),
                ..ReglagesDeJeu::default()
            },
            ..Element::nouveau(dossier, true)
        })
    }
}

impl Drop for Fabrique {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.racine) {
            // Sans son chemin : il porte le nom du compte.
            journal::avertissement(format_args!(
                "ESSAI page : le dossier fabriqué n'a pas pu être effacé des fichiers temporaires : {e}"
            ));
        }
    }
}

/// Un dégradé, d'une teinte propre à ce rang.
fn dessiner(image: &Path, rang: usize) -> io::Result<()> {
    let (largeur, hauteur) = JAQUETTE;
    let teinte = (rang * 37 % 256) as u8;
    let points = (0..hauteur).flat_map(|y| (0..largeur).map(move |x| (x, y)));
    let octets: Vec<u8> = points
        .flat_map(|(x, y)| [teinte, (x * 255 / largeur) as u8, (y * 255 / hauteur) as u8])
        .collect();
    let mut encodeur = png::Encoder::new(BufWriter::new(File::create(image)?), largeur, hauteur);
    encodeur.set_color(png::ColorType::Rgb);
    encodeur.set_depth(png::BitDepth::Eight);
    encodeur.set_compression(png::Compression::Fast);
    let mut ecrivain = encodeur.write_header()?;
    ecrivain.write_image_data(&octets)?;
    ecrivain.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_fabrique_est_a_part_et_s_efface_sans_toucher_au_reste() {
        let dossier = tempfile::tempdir().unwrap();
        let precieux = dossier.path().join("a.txt");
        fs::write(&precieux, "à garder").unwrap();
        let fabrique = Fabrique::nouvelle(dossier.path(), &IdPage::jeux(), 2).unwrap();
        // Celle d'un autre essai n'est ni reprise, ni effacée par l'échec.
        assert!(Fabrique::nouvelle(dossier.path(), &IdPage::jeux(), 1).is_err());
        assert_eq!(fabrique.elements.len(), 2);
        for element in &fabrique.elements {
            assert!(element.chemin.is_dir());
            assert!(element.jeu.image.as_ref().unwrap().is_file());
        }
        drop(fabrique);
        let restes: Vec<_> = fs::read_dir(dossier.path())
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        assert_eq!(restes, [precieux]);
    }
}
