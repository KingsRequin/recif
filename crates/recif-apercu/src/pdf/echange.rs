//! Ce que Récif et son processus des PDF se disent sur leurs deux tubes (R424). Des nombres
//! petit-boutistes ; une demande, puis sa réponse, qui commence par son issue.
//!
//! Les listes et les textes sont bornés, et les pixels d'une page ont la taille demandée ; tout
//! écart est une erreur (`processus/octets.rs`).

use std::io::{self, BufReader, BufWriter, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use recif_core::apercu::Jeton;
use recif_core::entree::attr;
use recif_core::image::ImageRgba;

use super::Document;
use super::flux::Empreinte;
use crate::Echec;
use crate::com::ComDuFil;
use crate::processus::octets::{
    self, ajouter_chemin, ajouter_texte, entier, malformee, octets, suite,
};

/// Un titre ou un auteur, en octets : `propre` les arrête à 300 signes.
const TEXTE_AU_PLUS: u32 = 1_200;
/// Au-delà, le document est refusé : aucun vrai n'en approche.
const PAGES_AU_PLUS: u32 = 1 << 20;

/// Les échecs qu'une réponse peut dire, par leur rang ; 0 est une réussite.
const ECHECS: [Echec; 5] = [
    Echec::Illisible,
    Echec::Vide,
    Echec::Protege,
    Echec::TropGros,
    Echec::DansLeNuage,
];

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Demande {
    Ouvrir(PathBuf),
    /// Une page du fichier `chemin` tel qu'il était à son ouverture : l'enfant le rouvre s'il ne
    /// l'a plus.
    Page {
        chemin: PathBuf,
        empreinte: Empreinte,
        numero: u32,
        taille: (u32, u32),
    },
}

/// Ce qu'on sait d'un PDF ouvert.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Fiche {
    pub empreinte: Empreinte,
    pub tailles: Vec<(f32, f32)>,
    pub titre: Option<String>,
    pub auteur: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Reponse {
    Fiche(Fiche),
    Page(ImageRgba),
}

/// Envoie `demande` et lit sa réponse ; une erreur : l'enfant ne sert plus.
pub(super) fn echanger(
    entree: &mut dyn Write,
    sortie: &mut dyn Read,
    demande: &Demande,
) -> io::Result<Result<Reponse, Echec>> {
    entree.write_all(&en_octets(demande))?;
    entree.flush()?;
    let [issue] = octets(sortie)?;
    if issue > 0 {
        let echec = ECHECS.get(usize::from(issue) - 1);
        return Ok(Err(*echec.ok_or_else(malformee)?));
    }
    Ok(Ok(match demande {
        Demande::Ouvrir(_) => Reponse::Fiche(lire_fiche(sortie)?),
        &Demande::Page { taille, .. } => {
            // La taille est la nôtre : l'enfant n'en annonce pas.
            let mut pixels = vec![0; taille.0 as usize * taille.1 as usize * 4];
            sortie.read_exact(&mut pixels)?;
            Reponse::Page(ImageRgba {
                largeur: taille.0,
                hauteur: taille.1,
                pixels,
            })
        }
    }))
}

/// Le travail du processus des PDF : répond aux demandes d'`entree` jusqu'à ce qu'elle se ferme.
pub fn servir(entree: impl Read, sortie: impl Write) {
    // Sans COM, aucune réponse : Récif le voit finir.
    let Ok(_com) = ComDuFil::initialiser() else {
        return;
    };
    let mut entree = BufReader::new(entree);
    let mut sortie = BufWriter::new(sortie);
    let mut ouvert = None;
    while let Ok(demande) = lire_demande(&mut entree) {
        let reponse = repondre(&mut ouvert, demande);
        if ecrire_reponse(&mut sortie, &reponse).is_err() {
            return;
        }
    }
}

fn repondre(ouvert: &mut Option<(PathBuf, Document)>, demande: Demande) -> Result<Reponse, Echec> {
    // Personne n'annule ici : Récif tue le processus.
    let jeton = Jeton::new(Arc::new(AtomicU64::new(0)), 0);
    match demande {
        Demande::Ouvrir(chemin) => {
            // L'ancien d'abord : jamais deux à la fois en mémoire.
            *ouvert = None;
            let document = ouvrir(&chemin, &jeton)?;
            let fiche = Fiche {
                empreinte: document.source.empreinte(),
                tailles: document.tailles().to_vec(),
                titre: document.titre.clone(),
                auteur: document.auteur.clone(),
            };
            *ouvert = Some((chemin, document));
            Ok(Reponse::Fiche(fiche))
        }
        Demande::Page {
            chemin,
            empreinte,
            numero,
            taille,
        } => {
            let est_lui =
                |(c, d): &(PathBuf, Document)| *c == chemin && d.source.empreinte() == empreinte;
            if !ouvert.as_ref().is_some_and(est_lui) {
                *ouvert = None;
                let document = ouvrir(&chemin, &jeton)?;
                *ouvert = Some((chemin.clone(), document));
            }
            // Réécrit depuis, ce n'est plus le document montré : sa relecture va venir.
            let (_, document) = ouvert
                .as_ref()
                .filter(|o| est_lui(o))
                .ok_or(Echec::Illisible)?;
            document.page(numero, taille, &jeton).map(Reponse::Page)
        }
    }
}

/// Ouvre `chemin`, jamais resté dans le nuage : le lire le téléchargerait (R396).
fn ouvrir(chemin: &Path, jeton: &Jeton) -> Result<Document, Echec> {
    let vu = std::fs::metadata(chemin).map_err(|_| Echec::Illisible)?;
    if attr::dans_le_nuage(vu.file_attributes()) {
        return Err(Echec::DansLeNuage);
    }
    let document = Document::ouvrir(chemin, jeton)?;
    if document.tailles().len() > PAGES_AU_PLUS as usize {
        return Err(Echec::TropGros);
    }
    Ok(document)
}

fn en_octets(demande: &Demande) -> Vec<u8> {
    let mut sortie = Vec::new();
    let mut ajouter = |genre: u8, chemin: &Path| {
        sortie.push(genre);
        ajouter_chemin(&mut sortie, chemin);
    };
    match demande {
        Demande::Ouvrir(chemin) => ajouter(1, chemin),
        Demande::Page {
            chemin,
            empreinte,
            numero,
            taille,
        } => {
            ajouter(2, chemin);
            sortie.extend(empreinte.0.to_le_bytes());
            sortie.extend(empreinte.1.to_le_bytes());
            for n in [*numero, taille.0, taille.1] {
                sortie.extend(n.to_le_bytes());
            }
        }
    }
    sortie
}

pub(super) fn lire_demande(entree: &mut dyn Read) -> io::Result<Demande> {
    let [genre] = octets(entree)?;
    let chemin = octets::chemin(entree)?;
    match genre {
        1 => Ok(Demande::Ouvrir(chemin)),
        2 => Ok(Demande::Page {
            chemin,
            empreinte: lire_empreinte(entree)?,
            numero: entier(entree)?,
            taille: (entier(entree)?, entier(entree)?),
        }),
        _ => Err(malformee()),
    }
}

pub(super) fn ecrire_reponse(
    sortie: &mut dyn Write,
    reponse: &Result<Reponse, Echec>,
) -> io::Result<()> {
    match reponse {
        Err(echec) => {
            // Un échec sans rang (`Annule`, qui n'arrive pas ici) se dit illisible.
            let rang = ECHECS.iter().position(|e| e == echec).unwrap_or(0);
            sortie.write_all(&[rang as u8 + 1])?;
        }
        Ok(Reponse::Page(image)) => {
            sortie.write_all(&[0])?;
            sortie.write_all(&image.pixels)?;
        }
        Ok(Reponse::Fiche(fiche)) => {
            sortie.write_all(&[0])?;
            sortie.write_all(&fiche.empreinte.0.to_le_bytes())?;
            sortie.write_all(&fiche.empreinte.1.to_le_bytes())?;
            sortie.write_all(&(fiche.tailles.len() as u32).to_le_bytes())?;
            for (largeur, hauteur) in &fiche.tailles {
                sortie.write_all(&largeur.to_le_bytes())?;
                sortie.write_all(&hauteur.to_le_bytes())?;
            }
            let mut textes = Vec::new();
            for texte in [&fiche.titre, &fiche.auteur] {
                ajouter_texte(&mut textes, texte.as_deref().unwrap_or_default());
            }
            sortie.write_all(&textes)?;
        }
    }
    sortie.flush()
}

fn lire_fiche(sortie: &mut dyn Read) -> io::Result<Fiche> {
    let empreinte = lire_empreinte(sortie)?;
    let tailles = suite(sortie, PAGES_AU_PLUS, |o: [u8; 8]| {
        let [a, b, c, d, e, f, g, h] = o;
        let cote = |octets| {
            let cote = f32::from_le_bytes(octets);
            if cote.is_finite() { cote.max(0.0) } else { 0.0 }
        };
        (cote([a, b, c, d]), cote([e, f, g, h]))
    })?;
    if tailles.is_empty() {
        return Err(malformee());
    }
    let mut texte = || {
        let texte = octets::texte(sortie, TEXTE_AU_PLUS)?;
        io::Result::Ok(Some(texte).filter(|t| !t.is_empty()))
    };
    Ok(Fiche {
        empreinte,
        tailles,
        titre: texte()?,
        auteur: texte()?,
    })
}

fn lire_empreinte(flux: &mut dyn Read) -> io::Result<Empreinte> {
    Ok((
        u64::from_le_bytes(octets(flux)?),
        u64::from_le_bytes(octets(flux)?),
    ))
}
