//! Un tableau de Markdown, écrit en colonnes de chasse fixe. Une cellule large élargit sa colonne à
//! chaque rangée : les lignes et leur total sont bornés, pas seulement le fichier lu.

use pulldown_cmark::Alignment;
use recif_core::apercu::Jeton;
use recif_core::apercu::texte::{CARACTERES_MAX, colonnes};

use super::{LigneColoree, Role};
use crate::Echec;

/// Au plus ces octets pour tous les tableaux d'un document (R392).
pub(super) const OCTETS_MAX: usize = 1_000_000;

/// Ce qui sépare deux colonnes : au-delà de [`COLONNES_MAX`], une cellule ne se verrait pas.
const SEPARATEUR: &str = " │ ";
const COLONNES_MAX: usize = CARACTERES_MAX / 4 + 1;

/// Un tableau en cours : ses cellules, sans balisage.
pub(super) struct Tableau {
    alignements: Vec<Alignment>,
    rangees: Vec<Vec<String>>,
    /// Des colonnes de trop s'en vont.
    trop_large: bool,
}

impl Tableau {
    pub(super) fn new(mut alignements: Vec<Alignment>) -> Self {
        let trop_large = alignements.len() > COLONNES_MAX;
        alignements.truncate(COLONNES_MAX);
        Self {
            alignements,
            rangees: Vec::new(),
            trop_large,
        }
    }

    pub(super) fn ouvrir_une_rangee(&mut self) {
        self.rangees.push(Vec::new());
    }

    pub(super) fn ajouter(&mut self, cellule: String) {
        if let Some(rangee) = self.rangees.last_mut()
            && rangee.len() < self.alignements.len()
        {
            rangee.push(cellule);
        }
    }

    /// Le tableau en lignes, ses colonnes alignées, un trait sous son en-tête. `reste` compte les
    /// octets que l'on peut encore écrire ; une fois épuisé, « … » finit le tableau. Rend aussi s'il y
    /// manque quelque chose.
    pub(super) fn en_colonnes(
        &self,
        reste: &mut usize,
        jeton: &Jeton,
    ) -> Result<(Vec<LigneColoree>, bool), Echec> {
        let mut largeurs = vec![1; self.alignements.len()];
        for rangee in &self.rangees {
            if jeton.perime() {
                return Err(Echec::Annule);
            }
            for (largeur, cellule) in largeurs.iter_mut().zip(rangee) {
                *largeur = (*largeur).max(colonnes(cellule));
            }
        }
        let mut lignes = Vec::new();
        let mut coupe = self.trop_large;
        for (i, rangee) in self.rangees.iter().enumerate() {
            if jeton.perime() {
                return Err(Echec::Annule);
            }
            let (ligne, pleine) = self.rangee(rangee, &largeurs);
            coupe |= pleine;
            *reste = reste.saturating_sub(ligne.texte.len());
            lignes.push(ligne);
            if i == 0 {
                lignes.push(trait_d_en_tete(&largeurs));
            }
            if *reste == 0 && i + 1 < self.rangees.len() {
                lignes.push(LigneColoree::simple("…".to_owned()));
                coupe = true;
                break;
            }
        }
        Ok((lignes, coupe))
    }

    /// Une rangée, et vrai si sa ligne est coupée.
    fn rangee(&self, rangee: &[String], largeurs: &[usize]) -> (LigneColoree, bool) {
        let mut ligne = Ligne::default();
        for (c, &largeur) in largeurs.iter().enumerate() {
            if c > 0 {
                ligne.ajouter(SEPARATEUR);
            }
            if ligne.pleine {
                break;
            }
            let cellule = rangee.get(c).map_or("", String::as_str);
            let manque = largeur.saturating_sub(colonnes(cellule));
            let avant = match self.alignements[c] {
                Alignment::Right => manque,
                Alignment::Center => manque / 2,
                Alignment::None | Alignment::Left => 0,
            };
            ligne.repeter(' ', avant);
            ligne.ajouter(cellule);
            // La police de repli d'un émoji n'a pas la chasse du code : la suite se pose à sa
            // colonne, et non au bout de lui.
            ligne.caler = !cellule.is_ascii();
            ligne.repeter(' ', manque - avant);
        }
        let pleine = ligne.pleine;
        (ligne.finir(), pleine)
    }
}

fn trait_d_en_tete(largeurs: &[usize]) -> LigneColoree {
    let mut ligne = Ligne::default();
    for (c, &largeur) in largeurs.iter().enumerate() {
        if c > 0 {
            ligne.ajouter("─┼─");
        }
        ligne.repeter('─', largeur);
        if ligne.pleine {
            break;
        }
    }
    ligne.finir()
}

/// Une ligne qui s'écrit, coupée à [`CARACTERES_MAX`].
#[derive(Default)]
struct Ligne {
    texte: String,
    signes: usize,
    /// Où commence chaque morceau posé à sa propre colonne, après le premier.
    debuts: Vec<usize>,
    /// La suite commence un morceau.
    caler: bool,
    pleine: bool,
}

impl Ligne {
    fn ajouter(&mut self, texte: &str) {
        for c in texte.chars() {
            self.signe(c);
            if self.pleine {
                return;
            }
        }
    }

    fn repeter(&mut self, c: char, fois: usize) {
        for _ in 0..fois {
            self.signe(c);
            if self.pleine {
                return;
            }
        }
    }

    fn signe(&mut self, c: char) {
        if self.pleine {
            return;
        }
        if self.signes == CARACTERES_MAX {
            self.pleine = true;
            self.texte.push('…');
            return;
        }
        if std::mem::take(&mut self.caler) {
            self.debuts.push(self.texte.len());
        }
        self.texte.push(c);
        self.signes += 1;
    }

    fn finir(mut self) -> LigneColoree {
        self.texte.truncate(self.texte.trim_end().len());
        let fin = self.texte.len();
        let debuts = std::iter::once(0).chain(self.debuts.iter().copied());
        let fins = self.debuts.iter().copied().chain([fin]);
        let morceaux = debuts
            .zip(fins)
            .map(|(debut, suivant)| debut..suivant.min(fin))
            .filter(|plage| plage.start < plage.end)
            .map(|plage| (plage, Role::Defaut))
            .collect();
        LigneColoree {
            texte: self.texte,
            morceaux,
            origine: None,
        }
    }
}
