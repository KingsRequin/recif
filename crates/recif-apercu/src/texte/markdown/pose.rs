//! Les blocs d'un Markdown, posés quand leur contenu se ferme : le texte, les éléments d'une liste
//! et leur marque, la citation, le code.

use recif_core::apercu::texte::{Coupe, borner};

use super::{BlocMd, Brut, Decoupe, GenreBloc};
use crate::Echec;
use crate::texte::code::{self, Syntaxe};
use crate::texte::ecriture::{Ecriture, OCTETS_MAX_DU_BLOC};
use crate::texte::{LigneColoree, html, les_plus_longues, rendre_l_origine};

/// Au-delà de cette imbrication, une liste ne se décale plus.
const NIVEAU_MAX: usize = 6;

impl Decoupe<'_> {
    /// Finit le bloc de texte ouvert, et le range où il va.
    pub(super) fn fermer_le_texte(&mut self) {
        let texte = self.texte.take();
        let mut coupe = std::mem::take(&mut self.coupe);
        coupe |= texte.as_ref().is_some_and(Ecriture::est_coupee);
        let texte = texte.and_then(Ecriture::finir);
        let titre = self.titre.take();
        // Un `<sup>` jamais fermé s'arrête avec son bloc.
        self.exposant = false;
        let Some(texte) = texte else {
            return;
        };
        if self.citations > 0 {
            let marque = self.marque.take();
            let texte = match (titre, marque) {
                (Some(_), _) => format!("**{texte}**"),
                // « 1. » rouvrirait une liste.
                (None, Some(marque)) => format!("{} {texte}", marque.replace('.', "\\.")),
                (None, None) => texte,
            };
            self.citer(texte, coupe);
        } else if let Some(titre) = titre {
            self.poser(GenreBloc::Titre(titre), texte, Vec::new(), coupe);
        } else {
            self.poser_le_texte(texte, coupe);
        }
    }

    /// Pose un paragraphe, ou ce qu'il est dans la liste ouverte.
    fn poser_le_texte(&mut self, texte: String, coupe: bool) {
        let genre = if self.listes.is_empty() {
            GenreBloc::Paragraphe
        } else {
            GenreBloc::Element {
                marque: self.marque.take().unwrap_or_default(),
                niveau: self.listes.len().min(NIVEAU_MAX) as u8,
                chiffres: 0,
            }
        };
        self.poser(genre, texte, Vec::new(), coupe);
    }

    /// Finit le texte ouvert avant un bloc qui se pose à part : un code, un tableau, une règle.
    pub(super) fn avant_un_bloc(&mut self) {
        self.fermer_le_texte();
        self.poser_la_marque();
        self.fermer_la_citation();
    }

    /// Pose la marque de l'élément ouvert, si aucun bloc ne l'a encore montrée : ce qui la suit
    /// vient dessous.
    pub(super) fn poser_la_marque(&mut self) {
        let Some(marque) = &self.marque else {
            return;
        };
        if self.citations == 0 {
            self.poser_le_texte(String::new(), false);
        } else {
            let marque = marque.replace('.', "\\.");
            self.marque = None;
            self.citer(marque, false);
        }
    }

    /// Ferme la dernière liste ouverte, et élargit le retrait de ses éléments à son plus long
    /// numéro.
    pub(super) fn fermer_la_liste(&mut self) {
        let Some(liste) = self.listes.pop() else {
            return;
        };
        let dernier = liste.numero.unwrap_or_default().saturating_sub(1);
        let en_plus = dernier.checked_ilog10().unwrap_or_default() as u8;
        if en_plus == 0 || self.listes.len() >= NIVEAU_MAX {
            return;
        }
        for bloc in &mut self.blocs[liste.debut..] {
            if let GenreBloc::Element { chiffres, .. } = &mut bloc.genre {
                *chiffres = chiffres.saturating_add(en_plus);
            }
        }
    }

    /// Ajoute `texte`, coupé ou non, à la citation ouverte ; trop longue, elle continue dans un autre bloc.
    pub(super) fn citer(&mut self, texte: String, coupe: bool) {
        let deja: usize = self.citation.iter().map(|t| t.len() + 2).sum();
        if deja + texte.len() > OCTETS_MAX_DU_BLOC {
            self.fermer_la_citation();
        }
        self.citation.push(texte);
        self.citation_coupee |= coupe;
    }

    /// Pose ce que la citation ouverte a rassemblé.
    pub(super) fn fermer_la_citation(&mut self) {
        if !self.citation.is_empty() {
            let texte = std::mem::take(&mut self.citation).join("\n\n");
            let coupe = std::mem::take(&mut self.citation_coupee);
            self.poser(GenreBloc::Citation, texte, Vec::new(), coupe);
        }
    }

    pub(super) fn fermer_le_brut(&mut self) -> Result<(), Echec> {
        match self.brut.take() {
            Some((Brut::Code(langage), texte)) => {
                let borne = borner(&texte, true);
                let coupe = std::mem::take(&mut self.coupe) || borne.coupe != Coupe::Aucune;
                let lignes = borne.lignes;
                let syntaxe = Some(langage)
                    .filter(|l| !l.is_empty())
                    .and_then(|l| Syntaxe::nommee(&l, !self.colore));
                self.colore |= syntaxe.is_some();
                let mut lignes = match syntaxe {
                    Some(syntaxe) => {
                        code::colorer(lignes, &syntaxe, &mut self.a_colorer, self.jeton)?
                    }
                    None => lignes.into_iter().map(LigneColoree::simple).collect(),
                };
                rendre_l_origine(&mut lignes, borne.origines);
                if !lignes.is_empty() {
                    self.poser(GenreBloc::Code, String::new(), lignes, coupe);
                }
            }
            Some((Brut::Html, balises)) => {
                self.ecriture().texte(&html::texte(&balises));
                self.fermer_le_texte();
            }
            None => {}
        }
        Ok(())
    }

    pub(super) fn poser(
        &mut self,
        genre: GenreBloc,
        source: String,
        code: Vec<LigneColoree>,
        coupe: bool,
    ) {
        self.blocs.push(BlocMd {
            genre,
            source,
            colonnes: les_plus_longues(&code),
            code,
            coupe,
        });
    }
}
