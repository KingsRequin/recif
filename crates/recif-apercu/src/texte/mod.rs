//! Le texte de l'aperçu (R269) : ses 2 premiers Mo au plus, décodés, bornés, et colorés pour un
//! fichier de code (`code.rs`, R271) ; un Markdown, en blocs (`markdown.rs`, R272).

mod code;
mod ecriture;
mod html;
mod markdown;
mod powershell;
mod tableau;

use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::path::Path;

use recif_core::apercu::texte::{
    Coupe, Encodage, LIGNES_MAX, OCTETS_MAX, SONDE, borner, colonnes, decoder, est_un_binaire,
    reindenter_json,
};
use recif_core::apercu::{Genre, Jeton};

use crate::Echec;
use code::Syntaxe;

pub use code::role_de_portee;
pub(crate) use code::{lacher_les_syntaxes, lacher_les_syntaxes_libres};
pub use markdown::{A_FAIRE, BlocMd, FAITE, GenreBloc, MarkdownLu, lire_markdown};

/// Les octets lus d'un coup, entre deux regards au jeton.
const MORCEAU_LU: usize = 256 * 1024;

/// Ce qu'est un morceau de code : sa couleur (`Balise.code`, qui reçoit ce rang).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Defaut,
    MotCle,
    Chaine,
    Nombre,
    Type,
    Fonction,
    Constante,
    Attribut,
    Commentaire,
}

/// Une ligne et ses morceaux, qui la couvrent d'un bout à l'autre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LigneColoree {
    pub texte: String,
    pub morceaux: Vec<(Range<usize>, Role)>,
    /// La ligne du fichier, si elle ne se montre pas telle quelle : ses tabulations, sa suite coupée.
    pub origine: Option<Box<str>>,
}

impl LigneColoree {
    /// Une ligne d'une seule couleur, celle du texte.
    pub fn simple(texte: String) -> Self {
        let morceaux = if texte.is_empty() {
            Vec::new()
        } else {
            vec![(0..texte.len(), Role::Defaut)]
        };
        Self {
            texte,
            morceaux,
            origine: None,
        }
    }

    /// La ligne telle que le fichier l'écrit.
    pub fn d_origine(&self) -> &str {
        self.origine.as_deref().unwrap_or(&self.texte)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexteLu {
    pub lignes: Vec<LigneColoree>,
    /// La largeur de la plus longue ligne, en colonnes.
    pub colonnes: usize,
    pub coupe: Coupe,
    pub encodage: Encodage,
    /// Le nom de la syntaxe qui l'a coloré.
    pub langage: Option<String>,
    /// Vrai pour un JSON d'une seule ligne, montré remis en lignes.
    pub remis_en_lignes: bool,
}

/// Le début d'un fichier, décodé.
struct Debut {
    texte: String,
    encodage: Encodage,
    /// Faux s'il manque la suite, au-delà de [`OCTETS_MAX`].
    entier: bool,
}

/// Lit le texte `chemin`, coloré s'il est du code. Un genre `Autre` n'est du texte que s'il est en
/// UTF-8 sans NUL : sinon [`Echec::SansLecteur`], et il garde sa fiche ; un Texte ou un Code qui
/// n'en est pas est illisible (R269).
pub fn lire_texte(chemin: &Path, genre: Genre, jeton: &Jeton) -> Result<TexteLu, Echec> {
    let mut debut = lire_debut(chemin, genre, jeton)?;
    let remis_en_lignes = remettre_en_lignes(chemin, &mut debut);
    let borne = borner(&debut.texte, debut.entier);
    drop(debut.texte);
    let nom = chemin
        .file_name()
        .map_or_else(Default::default, |n| n.to_string_lossy());
    let syntaxe = borne
        .lignes
        .first()
        .filter(|_| genre != Genre::Texte)
        .and_then(|premiere| Syntaxe::du_fichier(&nom, premiere));
    let mut lignes = match &syntaxe {
        Some(syntaxe) => code::colorer(borne.lignes, syntaxe, &mut { code::COLORES_MAX }, jeton)?,
        None => borne.lignes.into_iter().map(LigneColoree::simple).collect(),
    };
    rendre_l_origine(&mut lignes, borne.origines);
    if jeton.perime() {
        return Err(Echec::Annule);
    }
    Ok(TexteLu {
        colonnes: les_plus_longues(&lignes),
        lignes,
        coupe: borne.coupe,
        encodage: debut.encodage,
        langage: syntaxe.map(|s| s.nom().to_owned()),
        remis_en_lignes,
    })
}

/// Rend à chacune des `lignes` ce que le fichier en écrit.
fn rendre_l_origine(lignes: &mut [LigneColoree], origines: Vec<Option<Box<str>>>) {
    for (ligne, origine) in lignes.iter_mut().zip(origines) {
        ligne.origine = origine;
    }
}

/// La largeur de la plus longue des `lignes`, en colonnes.
fn les_plus_longues(lignes: &[LigneColoree]) -> usize {
    let largeurs = lignes.iter().map(|l| colonnes(&l.texte));
    largeurs.max().unwrap_or_default()
}

/// Remet en lignes un JSON entier écrit sur une seule (R269) ; vrai si c'est fait.
fn remettre_en_lignes(chemin: &Path, debut: &mut Debut) -> bool {
    let json = chemin
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    if !json || !debut.entier || debut.texte.trim().contains(['\n', '\r']) {
        return false;
    }
    let Some(texte) = reindenter_json(&debut.texte) else {
        return false;
    };
    // `reindenter_json` s'arrête juste après la borne : le nombre de lignes n'est plus connu.
    debut.entier = texte.lines().count() <= LIGNES_MAX;
    debut.texte = texte;
    true
}

/// Lit et décode les [`OCTETS_MAX`] premiers octets de `chemin`, jamais davantage.
fn lire_debut(chemin: &Path, genre: Genre, jeton: &Jeton) -> Result<Debut, Echec> {
    let inconnu = genre == Genre::Autre;
    let refus = if inconnu {
        Echec::SansLecteur
    } else {
        Echec::Illisible
    };
    let mut fichier = File::open(chemin).map_err(|_| Echec::Illisible)?;
    let mut octets = Vec::new();
    // La sonde suffit à écarter un binaire inconnu, sans lire la suite.
    if inconnu {
        lire_encore(&mut fichier, &mut octets, SONDE)?;
        if est_un_binaire(&octets) {
            return Err(refus);
        }
    }
    // Un octet de plus dit si le fichier continue.
    let mut entier = false;
    while !entier && octets.len() <= OCTETS_MAX {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        let voulus = MORCEAU_LU.min(OCTETS_MAX + 1 - octets.len());
        entier = lire_encore(&mut fichier, &mut octets, voulus)? < voulus;
    }
    octets.truncate(OCTETS_MAX);
    if !entier {
        sans_caractere_coupe(&mut octets);
    }
    let (texte, encodage) = decoder(&octets).ok_or(refus)?;
    if inconnu && (encodage != Encodage::Utf8 || octets.contains(&0)) {
        return Err(refus);
    }
    Ok(Debut {
        texte,
        encodage,
        entier,
    })
}

/// Ajoute à `octets` les `voulus` octets suivants, ou ce qu'il en reste ; rend combien.
fn lire_encore(fichier: &mut File, octets: &mut Vec<u8>, voulus: usize) -> Result<usize, Echec> {
    fichier
        .take(voulus as u64)
        .read_to_end(octets)
        .map_err(|_| Echec::Illisible)
}

/// Retire de la fin d'une lecture bornée un caractère UTF-8 coupé en deux, qui ferait prendre tout
/// le texte pour du Windows-1252.
fn sans_caractere_coupe(octets: &mut Vec<u8>) {
    if let Err(e) = std::str::from_utf8(octets)
        && e.error_len().is_none()
    {
        octets.truncate(e.valid_up_to());
    }
}

#[cfg(test)]
mod tests;
