//! Ce qui se copie d'un bloc de Markdown : ce qu'on y lit, sans son balisage.

use pulldown_cmark::{Event, Options, Parser, TagEnd};

use super::{BlocMd, GenreBloc};

/// Sépare deux paragraphes.
const VIDE: &str = "\r\n\r\n";

impl BlocMd {
    /// Son texte sans balisage ; un élément de liste, avec sa marque et le retrait de son niveau. Un
    /// code et un tableau n'en ont pas : ce sont leurs lignes qui se copient.
    pub fn a_copier(&self) -> String {
        match &self.genre {
            GenreBloc::Regle => "---".to_owned(),
            GenreBloc::Element { marque, niveau, .. } => {
                let retrait = "  ".repeat(usize::from(niveau.saturating_sub(1)));
                let texte = sans_balisage(&self.source);
                match marque.as_str() {
                    "" => format!("{retrait}  {texte}"),
                    marque if texte.is_empty() => format!("{retrait}{marque}"),
                    marque => format!("{retrait}{marque} {texte}"),
                }
            }
            _ => sans_balisage(&self.source),
        }
    }

    /// Ce qui le sépare de `suivant` dans la copie : deux éléments de liste se suivent sans ligne vide.
    pub fn avant_le(&self, suivant: &BlocMd) -> &'static str {
        let element = |bloc: &BlocMd| matches!(bloc.genre, GenreBloc::Element { .. });
        if element(self) && element(suivant) {
            "\r\n"
        } else {
            VIDE
        }
    }

    /// Vrai si son texte porte un lien.
    pub fn a_un_lien(&self) -> bool {
        self.source.contains("](")
    }
}

/// `source`, écrit par `Ecriture`, tel qu'il se lit.
fn sans_balisage(source: &str) -> String {
    let mut texte = String::with_capacity(source.len());
    for evenement in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH) {
        match evenement {
            Event::Text(t) | Event::Code(t) => texte.push_str(&t),
            Event::SoftBreak | Event::HardBreak => texte.push_str("\r\n"),
            Event::End(TagEnd::Paragraph) => texte.push_str(VIDE),
            _ => {}
        }
    }
    texte.truncate(texte.trim_end().len());
    texte
}
