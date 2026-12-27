//! Un Markdown découpé en blocs (R272), chacun écrit par un élément de l'interface. Le texte d'un
//! bloc est réécrit (`ecriture.rs`) : une référence y devient un lien, une image son texte de
//! remplacement, et le HTML s'en va en laissant ce qu'il disait.

use std::borrow::Cow;
use std::path::Path;

use pulldown_cmark::{
    BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd,
};
use recif_core::apercu::texte::{Coupe, Encodage, debut};
use recif_core::apercu::{Genre, Jeton};

use super::code;
use super::ecriture::{Ecriture, OCTETS_MAX_DU_BLOC};
use super::html::{en_exposant, nom_de_balise};
use super::tableau::{self, Tableau};
use super::{LigneColoree, lire_debut};
use crate::Echec;

mod copie;
mod pose;

/// Les marques d'une tâche ; KingsRequin n'a pas la première.
pub const FAITE: &str = "✓";
pub const A_FAIRE: &str = "□";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenreBloc {
    /// De niveau 1 à 6.
    Titre(u8),
    Paragraphe,
    /// Un élément de liste : sa marque (« • », « 1. », une tâche), vide pour sa suite ; la
    /// profondeur de sa liste, à partir de 1 ; et les chiffres en plus du premier dans le plus
    /// long numéro de chaque liste ouverte, additionnés : ils élargissent son retrait.
    Element {
        marque: String,
        niveau: u8,
        chiffres: u8,
    },
    Citation,
    Code,
    Regle,
    /// Ses lignes sont dans `code`, en colonnes de chasse fixe.
    Tableau,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlocMd {
    pub genre: GenreBloc,
    /// Son texte, en Markdown que `StyledText` sait lire.
    pub source: String,
    pub code: Vec<LigneColoree>,
    /// La largeur de `code`, en colonnes.
    pub colonnes: usize,
    /// Il y manque de ce que le fichier écrit : trop long, il finit par « … ».
    pub coupe: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownLu {
    pub blocs: Vec<BlocMd>,
    pub coupe: Coupe,
    pub encodage: Encodage,
    /// Le nombre de lignes lues.
    pub lignes: usize,
}

/// Lit le Markdown `chemin`, borné comme un texte.
pub fn lire_markdown(chemin: &Path, jeton: &Jeton) -> Result<MarkdownLu, Echec> {
    let lu = lire_debut(chemin, Genre::Markdown, jeton)?;
    let (texte, coupe) = debut(&lu.texte, lu.entier);
    let lignes = texte.lines().count();
    let (texte, coupes) = lignes_bornees(texte);
    Ok(MarkdownLu {
        blocs: blocs(&texte, &coupes, jeton)?,
        coupe,
        encodage: lu.encodage,
        lignes,
    })
}

/// `texte`, ses lignes géantes coupées à ce qu'un bloc en montre : `pulldown-cmark` garde jusqu'à
/// 140 octets par octet lu. Rend aussi où sont les « … » de ces coupes.
fn lignes_bornees(texte: &str) -> (Cow<'_, str>, Vec<usize>) {
    if texte.lines().all(|l| l.len() <= OCTETS_MAX_DU_BLOC) {
        return (Cow::Borrowed(texte), Vec::new());
    }
    let (mut bornees, mut coupes) = (String::new(), Vec::new());
    for ligne in texte.split_inclusive('\n') {
        if ligne.len() <= OCTETS_MAX_DU_BLOC {
            bornees.push_str(ligne);
        } else {
            bornees.push_str(&ligne[..ligne.floor_char_boundary(OCTETS_MAX_DU_BLOC)]);
            coupes.push(bornees.len());
            bornees.push_str("…\n");
        }
    }
    (Cow::Owned(bornees), coupes)
}

/// Les blocs de `texte`, dont des lignes sont coupées aux octets `coupes`.
fn blocs(texte: &str, coupes: &[usize], jeton: &Jeton) -> Result<Vec<BlocMd>, Echec> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_GFM;
    let mut decoupe = Decoupe::new(jeton);
    for (evenement, plage) in Parser::new_ext(texte, options).into_offset_iter() {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        if !matches!(evenement, Event::Start(_) | Event::End(_)) {
            let suivante = coupes.partition_point(|&coupe| coupe < plage.start);
            decoupe.coupe |= coupes.get(suivante).is_some_and(|&coupe| coupe < plage.end);
        }
        decoupe.recevoir(evenement)?;
    }
    decoupe.fermer_le_texte();
    decoupe.fermer_la_citation();
    Ok(decoupe.blocs)
}

/// Ce que l'on rassemble tel quel jusqu'à la fin du bloc.
enum Brut {
    Code(String),
    Html,
}

/// Une liste ouverte.
struct Liste {
    /// Le prochain numéro, `None` pour une liste à puces.
    numero: Option<u64>,
    /// Le premier bloc qui est à elle.
    debut: usize,
}

struct Decoupe<'a> {
    jeton: &'a Jeton,
    blocs: Vec<BlocMd>,
    texte: Option<Ecriture>,
    titre: Option<u8>,
    listes: Vec<Liste>,
    /// La marque de l'élément ouvert, tant qu'aucun bloc ne l'a montrée.
    marque: Option<String>,
    citations: usize,
    citation: Vec<String>,
    /// Il manque quelque chose au texte ouvert, et à la citation.
    coupe: bool,
    citation_coupee: bool,
    tableau: Option<Tableau>,
    brut: Option<(Brut, String)>,
    /// Dans un `<sup>`.
    exposant: bool,
    /// Un bloc de code a déjà pris une syntaxe.
    colore: bool,
    /// Les octets que l'on peut encore colorer, tous blocs compris.
    a_colorer: usize,
    /// Ceux que les tableaux peuvent encore écrire.
    a_aligner: usize,
}

impl<'a> Decoupe<'a> {
    fn new(jeton: &'a Jeton) -> Self {
        Self {
            jeton,
            blocs: Vec::new(),
            texte: None,
            titre: None,
            listes: Vec::new(),
            marque: None,
            citations: 0,
            citation: Vec::new(),
            coupe: false,
            citation_coupee: false,
            tableau: None,
            brut: None,
            exposant: false,
            colore: false,
            a_colorer: code::COLORES_MAX,
            a_aligner: tableau::OCTETS_MAX,
        }
    }

    fn recevoir(&mut self, evenement: Event<'_>) -> Result<(), Echec> {
        match evenement {
            Event::Start(balise) => self.ouvrir(balise),
            Event::End(balise) => return self.fermer(balise),
            Event::Text(texte) | Event::Html(texte) if self.brut.is_some() => {
                if let Some((_, brut)) = &mut self.brut {
                    brut.push_str(&texte);
                }
            }
            Event::Text(texte) if self.exposant => self.ecriture().texte(&en_exposant(&texte)),
            Event::Text(texte) => self.ecriture().texte(&texte),
            Event::Code(code) => self.ecriture().code(&code),
            Event::SoftBreak => self.ecriture().espace(),
            Event::HardBreak => self.ecriture().retour(),
            Event::InlineHtml(balise) => match nom_de_balise(&balise).as_str() {
                "br" => self.ecriture().retour(),
                "sup" => self.exposant = !balise.starts_with("</"),
                _ => {}
            },
            Event::TaskListMarker(faite) => {
                self.marque = Some(if faite { FAITE } else { A_FAIRE }.to_owned());
            }
            Event::Rule => {
                self.avant_un_bloc();
                self.poser(GenreBloc::Regle, String::new(), Vec::new(), false);
            }
            // Le reste ne vient qu'avec des extensions qui ne sont pas demandées.
            _ => {}
        }
        Ok(())
    }

    /// Le texte du bloc ouvert ; un élément de liste en a un sans paragraphe.
    fn ecriture(&mut self) -> &mut Ecriture {
        self.texte.get_or_insert_with(Ecriture::balisee)
    }

    fn ouvrir(&mut self, balise: Tag<'_>) {
        match balise {
            Tag::Paragraph => self.fermer_le_texte(),
            Tag::Heading { level, .. } => {
                self.fermer_le_texte();
                if self.citations == 0 {
                    self.poser_la_marque();
                }
                self.titre = Some(niveau(level));
            }
            Tag::BlockQuote(alerte) => {
                self.fermer_le_texte();
                self.citations += 1;
                if let Some(alerte) = alerte {
                    self.citer(format!("**{}**", nom_de_l_alerte(alerte)), false);
                }
            }
            Tag::CodeBlock(genre) => {
                self.avant_un_bloc();
                let langage = match genre {
                    CodeBlockKind::Fenced(infos) => infos
                        .split([' ', ',', '{'])
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.brut = Some((Brut::Code(langage), String::new()));
            }
            // L'en-tête d'un document (`---`) se montre comme il est écrit.
            Tag::MetadataBlock(_) => {
                self.brut = Some((Brut::Code("yaml".to_owned()), String::new()));
            }
            Tag::HtmlBlock => {
                self.fermer_le_texte();
                self.brut = Some((Brut::Html, String::new()));
            }
            Tag::List(numero) => {
                self.fermer_le_texte();
                self.poser_la_marque();
                self.listes.push(Liste {
                    numero,
                    debut: self.blocs.len(),
                });
            }
            Tag::Item => {
                self.marque = Some(match self.listes.last_mut() {
                    Some(Liste {
                        numero: Some(numero),
                        ..
                    }) => {
                        let marque = format!("{numero}.");
                        *numero = numero.saturating_add(1);
                        marque
                    }
                    _ => "•".to_owned(),
                });
            }
            Tag::Table(alignements) => {
                self.avant_un_bloc();
                self.tableau = Some(Tableau::new(alignements));
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(tableau) = &mut self.tableau {
                    tableau.ouvrir_une_rangee();
                }
            }
            Tag::TableCell => self.texte = Some(Ecriture::brute()),
            Tag::Emphasis => self.ecriture().ouvrir_une_emphase("*"),
            // Un titre est déjà gras d'un bout à l'autre.
            Tag::Strong if self.titre.is_none() => self.ecriture().ouvrir_une_emphase("**"),
            Tag::Strikethrough => self.ecriture().ouvrir_une_emphase("~~"),
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                let protocole = if link_type == LinkType::Email {
                    "mailto:"
                } else {
                    ""
                };
                self.ecriture()
                    .ouvrir_un_lien(format!("{protocole}{dest_url}"));
            }
            // D'une image, son texte de remplacement, qui suit.
            _ => {}
        }
    }

    fn fermer(&mut self, balise: TagEnd) -> Result<(), Echec> {
        match balise {
            TagEnd::Paragraph | TagEnd::Heading(_) => self.fermer_le_texte(),
            TagEnd::BlockQuote(_) => {
                self.fermer_le_texte();
                self.citations -= 1;
                if self.citations == 0 {
                    self.fermer_la_citation();
                }
            }
            TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::MetadataBlock(_) => {
                return self.fermer_le_brut();
            }
            TagEnd::List(_) => {
                self.fermer_le_texte();
                self.fermer_la_liste();
            }
            TagEnd::Item => {
                self.fermer_le_texte();
                // Un élément vide montre sa marque.
                self.poser_la_marque();
            }
            TagEnd::TableCell => {
                self.exposant = false;
                let cellule = self.texte.take();
                self.coupe |= cellule.as_ref().is_some_and(Ecriture::est_coupee);
                let cellule = cellule.and_then(Ecriture::finir);
                if let Some(tableau) = &mut self.tableau {
                    tableau.ajouter(cellule.unwrap_or_default());
                }
            }
            TagEnd::Table => {
                if let Some(tableau) = self.tableau.take() {
                    let (lignes, coupe) = tableau.en_colonnes(&mut self.a_aligner, self.jeton)?;
                    let coupe = coupe | std::mem::take(&mut self.coupe);
                    self.poser(GenreBloc::Tableau, String::new(), lignes, coupe);
                }
            }
            // Un titre est déjà gras d'un bout à l'autre.
            TagEnd::Strong if self.titre.is_some() => {}
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                self.ecriture().fermer();
            }
            _ => {}
        }
        Ok(())
    }
}

fn niveau(niveau: HeadingLevel) -> u8 {
    niveau as u8
}

/// Le titre d'une alerte de GitHub (`> [!NOTE]`).
fn nom_de_l_alerte(alerte: BlockQuoteKind) -> &'static str {
    match alerte {
        BlockQuoteKind::Note => "Note",
        BlockQuoteKind::Tip => "Astuce",
        BlockQuoteKind::Important => "Important",
        BlockQuoteKind::Warning => "Avertissement",
        BlockQuoteKind::Caution => "Attention",
    }
}
