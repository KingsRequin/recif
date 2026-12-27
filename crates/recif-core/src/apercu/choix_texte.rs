//! Ce qui est choisi dans le texte de l'aperçu, et le texte d'origine qui s'en copie (R294).
//!
//! Un texte à chasse fixe se choisit par signes : la colonne se calcule, sans rien demander à Slint.
//! Un bloc mis en forme (un paragraphe de Markdown) se prend tout entier : `StyledText` ne dit pas où
//! est un signe.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::texte::{CARACTERES_MAX, colonnes_d_un_signe, espaces_de_tabulation, ligne_montree};

mod rangees;

pub use rangees::{Rangee, Rangees};

/// Ce qui se choisit, ligne par ligne.
pub trait Lignes {
    fn nombre(&self) -> usize;

    /// Le texte de `ligne` tel que le fichier l'écrit ; `None` pour un bloc, qui se prend entier.
    fn signes(&self, ligne: usize) -> Option<&str>;

    /// Ce qui se copie du bloc `ligne`.
    fn bloc(&self, ligne: usize) -> String;

    /// Ce qui sépare `ligne` de la suivante dans la copie.
    fn apres(&self, ligne: usize) -> &'static str;
}

/// Un signe d'une ligne : les colonnes qu'il prend à l'écran, et ses octets dans le texte d'origine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signe {
    pub colonnes: Range<usize>,
    pub octets: Range<usize>,
}

/// Les signes de `ligne`, une ligne d'origine, tels que l'œil les voit (les graphèmes d'Unicode) : un émoji
/// composé, un drapeau, une lettre et ses accents en sont un ; une tabulation aussi. Ce qui n'a pas de largeur
/// suit le signe d'avant. Au-delà de ce qui s'en montre, « … » vaut toute la suite.
///
/// Ils se comptent dans la ligne montrée : une marque s'y joint à l'espace d'une tabulation, alors qu'elle est
/// seule dans l'origine.
pub fn signes(ligne: &str) -> impl Iterator<Item = Signe> {
    let montree = ligne_montree(ligne);
    let mut groupes = montree.graphemes(true).peekable();
    let mut origine = ligne.char_indices();
    let mut signes = Vec::new();
    let (mut colonne, mut octet) = (0, 0);
    // Les caractères montrés que les signes couvrent, et ceux que fait l'origine lue.
    let (mut couverts, mut lus) = (0, 0);
    while let Some(groupe) = groupes.next() {
        let debut = (colonne, octet);
        colonne += colonnes_d_un_signe(groupe);
        couverts += groupe.chars().count();
        loop {
            if couverts > CARACTERES_MAX {
                octet = ligne.len();
                break;
            }
            if lus < couverts {
                let Some((_, c)) = origine.next() else { break };
                lus += if c == '\t' {
                    espaces_de_tabulation(lus)
                } else {
                    1
                };
                octet = origine.offset();
                continue;
            }
            let Some(suite) = groupes.next_if(|&g| couverts < lus || colonnes_d_un_signe(g) == 0)
            else {
                break;
            };
            colonne += colonnes_d_un_signe(suite);
            couverts += suite.chars().count();
        }
        signes.push(Signe {
            colonnes: debut.0..colonne,
            octets: debut.1..octet,
        });
    }
    signes.into_iter()
}

/// Un point du texte, entre deux signes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub ligne: usize,
    pub colonne: usize,
}

/// Ce qui est choisi, de l'ancre à la tête, que le geste déplace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Choix {
    pub ancre: Place,
    pub tete: Place,
}

impl Choix {
    pub fn est_vide(&self) -> bool {
        self.ancre == self.tete
    }

    /// Son début et sa fin, dans l'ordre du texte.
    pub fn bornes(&self) -> (Place, Place) {
        (self.ancre.min(self.tete), self.ancre.max(self.tete))
    }
}

/// Ce dont un geste grandit : un clic part d'un signe, un double d'un mot, un triple d'une ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grain {
    Signe,
    Mot,
    Ligne,
}

/// Un geste de la souris, là où il a commencé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geste {
    grain: Grain,
    /// Ce qui est sous le premier point, et reste choisi.
    depart: (Place, Place),
}

impl Geste {
    /// Il commence sur `ligne`, à la colonne `x`, entre deux signes ou au milieu d'un.
    pub fn au_point(lignes: &impl Lignes, ligne: usize, x: f32, grain: Grain) -> Self {
        Self {
            grain,
            depart: unite(lignes, ligne, x, grain),
        }
    }

    /// La ligne d'où il part.
    pub fn ligne(&self) -> usize {
        self.depart.0.ligne
    }

    /// Ce qu'il choisit avant tout mouvement.
    pub fn choix(&self) -> Choix {
        let (ancre, tete) = self.depart;
        match self.grain {
            Grain::Signe => Choix { ancre, tete: ancre },
            Grain::Mot | Grain::Ligne => Choix { ancre, tete },
        }
    }

    /// Ce qu'il choisit, mené jusqu'à la colonne `x` de `ligne`.
    pub fn jusqu_au_point(&self, lignes: &impl Lignes, ligne: usize, x: f32) -> Choix {
        let (debut, fin) = unite(lignes, ligne, x, self.grain);
        if debut < self.depart.0 {
            Choix {
                ancre: self.depart.1,
                tete: debut,
            }
        } else {
            Choix {
                ancre: self.depart.0,
                tete: fin.max(self.depart.1),
            }
        }
    }
}

/// Ce que `grain` prend à la colonne `x` de `ligne` : pour un signe, le bord le plus proche.
fn unite(lignes: &impl Lignes, ligne: usize, x: f32, grain: Grain) -> (Place, Place) {
    let colonnes = match lignes.signes(ligne) {
        None => 0..1,
        Some(texte) => match grain {
            Grain::Signe => {
                let bord = bord_proche(texte, x);
                bord..bord
            }
            Grain::Mot => mot(texte, x),
            Grain::Ligne => 0..largeur(texte),
        },
    };
    let place = |colonne| Place { ligne, colonne };
    (place(colonnes.start), place(colonnes.end))
}

/// Les colonnes que prend la ligne d'origine `texte`.
pub fn largeur(texte: &str) -> usize {
    signes(texte).last().map_or(0, |s| s.colonnes.end)
}

fn bord_proche(texte: &str, x: f32) -> usize {
    let mut bord = 0;
    for Signe { colonnes, .. } in signes(texte) {
        if x < (colonnes.start + colonnes.end) as f32 / 2.0 {
            return colonnes.start;
        }
        bord = colonnes.end;
    }
    bord
}

/// Ce que prend un double-clic.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sorte {
    Mot,
    Blanc,
    Autre,
}

fn sorte(texte: &str, signe: &Signe) -> Sorte {
    match texte[signe.octets.clone()].chars().next() {
        Some(c) if c.is_alphanumeric() || c == '_' => Sorte::Mot,
        Some(c) if c.is_whitespace() || c.is_control() => Sorte::Blanc,
        _ => Sorte::Autre,
    }
}

/// Les colonnes du mot sous la colonne `x`, ou des blancs, ou des autres signes qui s'y suivent.
fn mot(texte: &str, x: f32) -> Range<usize> {
    let mut suite: Option<(Sorte, Range<usize>)> = None;
    for signe in signes(texte) {
        let sorte = sorte(texte, &signe);
        match &mut suite {
            Some((deja, colonnes)) if *deja == sorte => colonnes.end = signe.colonnes.end,
            Some((_, colonnes)) if x < colonnes.end as f32 => break,
            _ => suite = Some((sorte, signe.colonnes)),
        }
    }
    suite.map_or(0..0, |(_, colonnes)| colonnes)
}

/// Tout le texte.
pub fn tout(lignes: &impl Lignes) -> Choix {
    let Some(ligne) = lignes.nombre().checked_sub(1) else {
        return Choix::default();
    };
    Choix {
        ancre: Place::default(),
        tete: unite(lignes, ligne, 0.0, Grain::Ligne).1,
    }
}

/// Vrai si `choix` prend de la dernière ligne : ce qui manque ensuite au texte manque à la copie.
pub fn touche_la_fin(lignes: &impl Lignes, choix: &Choix) -> bool {
    choix.bornes().1.ligne + 1 == lignes.nombre()
}

/// Ce que `choix` copie : le texte d'origine, ses tabulations comprises.
pub fn texte(lignes: &impl Lignes, choix: &Choix) -> String {
    let mut copie = String::new();
    if choix.est_vide() {
        return copie;
    }
    let (debut, fin) = choix.bornes();
    for ligne in debut.ligne..=fin.ligne.min(lignes.nombre().saturating_sub(1)) {
        let de = if ligne == debut.ligne {
            debut.colonne
        } else {
            0
        };
        let a = if ligne == fin.ligne {
            fin.colonne
        } else {
            usize::MAX
        };
        match lignes.signes(ligne) {
            // Entière, sans en compter les signes : il peut y en avoir deux millions.
            Some(texte) if (de, a) == (0, usize::MAX) => copie.push_str(texte),
            Some(texte) => {
                let mut pris = signes(texte)
                    .skip_while(|s| s.colonnes.start < de)
                    .take_while(|s| s.colonnes.end <= a);
                if let Some(premier) = pris.next() {
                    let bout = pris.last().map_or(premier.octets.end, |s| s.octets.end);
                    copie.push_str(&texte[premier.octets.start..bout]);
                }
            }
            None if de < a => copie.push_str(&lignes.bloc(ligne)),
            None => {}
        }
        if ligne < fin.ligne {
            copie.push_str(lignes.apres(ligne));
        }
    }
    // Un NUL y finirait le presse-papiers.
    if copie.contains('\0') {
        copie = copie.replace('\0', " ");
    }
    copie
}

#[cfg(test)]
mod tests;
