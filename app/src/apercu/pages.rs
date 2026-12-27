//! Les pages d'un PDF dans l'aperçu (R280) : toutes ont leur place dès que le document s'ouvre
//! (`recif_core::apercu::pages`) ; celles qui se voient se rendent, trois à la fois au plus, du
//! haut vers le bas ; les autres se gardent dans un budget, et rendent leurs pixels au-delà sans
//! rendre leur place (R419).
//!
//! Le défilement est tenu ici, pas par Slint (R420) : le panneau et la vue en grand montrent le
//! même endroit, et chaque page tombe sur des pixels entiers de l'écran.

use std::collections::BTreeMap;
use std::path::Path;

use recif_apercu::Echec;
use recif_apercu::pdf::atelier::Besoin;
use recif_apercu::pdf::{Atelier, PdfOuvert};
use recif_core::apercu::pages::{Ancre, PagePosee, Pile, pages_a_demander, pages_a_lacher};
use recif_core::apercu::{Genre, Info, Jeton, Sujet};
use recif_core::format::nombre;
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::demandes::{Lu, Partage, Quoi, ReponseApercu, Sorte};
use super::image::tampon;
use super::{Apercu, EtatApercu, Visibilite};

/// Les pixels des pages gardées, en octets ; celles qui se voient restent toujours.
pub(super) const BUDGET: usize = 96 << 20;

/// Ouvre le PDF `chemin` : ses pages à leur place, encore vides, et sa fiche.
pub fn lire(chemin: &Path, atelier: &Atelier, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    let document = match atelier.ouvrir(chemin, jeton) {
        Ok(document) => document,
        Err(echec) => return (Err(echec), Vec::new()),
    };
    let pages = Info::new("Pages", nombre(document.tailles().len() as u64));
    let textes = [("Titre", document.titre()), ("Auteur", document.auteur())];
    let textes = textes
        .into_iter()
        .filter_map(|(libelle, texte)| Some(Info::new(libelle, texte?.to_owned())));
    let infos = std::iter::once(pages).chain(textes).collect();
    (Ok(Lu::Pdf(Partage::new(document))), infos)
}

/// Rend une page de `document`, de `taille` pixels.
pub fn lire_une_page(
    document: &PdfOuvert,
    numero: u32,
    taille: (u32, u32),
    atelier: &Atelier,
    jeton: &Jeton,
) -> (Result<Lu, Echec>, Vec<Info>) {
    let lu = atelier.page(document, numero, taille, jeton);
    (lu.map(|image| Lu::Page(tampon(&image))), Vec::new())
}

/// Les pages du PDF montré ; vide sans lui.
#[derive(Debug, Default)]
pub struct PagesMontrees {
    pile: Pile,
    ancre: Ancre,
    rendues: BTreeMap<u32, PageRendue>,
}

/// Ce qu'on a d'une page : ses pixels, peut-être d'une autre taille ou du fichier d'avant tant que
/// sa relecture n'est pas revenue ; sans eux, elle n'a pas pu se rendre.
struct PageRendue {
    image: Option<SharedPixelBuffer<Rgba8Pixel>>,
    /// Ce qui a été demandé en dernier : une taille, d'une révision du fichier (R314).
    demandee: ((u32, u32), u64),
    /// Cette demande a échoué.
    en_echec: bool,
}

impl std::fmt::Debug for PageRendue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PageRendue({:?})", self.demandee)
    }
}

/// Une page qui se voit : sa place, et ce qu'on en a.
pub struct PageVisible<'a> {
    pub posee: PagePosee,
    pub image: Option<&'a SharedPixelBuffer<Rgba8Pixel>>,
    /// Elle n'a pas pu se rendre.
    pub illisible: bool,
}

impl PagesMontrees {
    /// Plus rien à montrer, mais on en était là : le même sujet, revenu, y reprend (R296).
    pub(super) fn lacher(&mut self) {
        self.pile = Pile::default();
        self.rendues.clear();
    }

    pub fn hauteur(&self) -> u64 {
        self.pile.hauteur()
    }

    /// Le haut de la vue, haute de `vue` pixels, sur un pixel entier.
    pub fn defilement(&self, vue: u32) -> u64 {
        self.pile.defilement(self.ancre, vue).round() as u64
    }

    fn bornes(&self, vue: u32) -> Option<(u32, u32)> {
        self.pile.visibles(self.defilement(vue) as f64, vue)
    }

    /// Les pages qui se voient dans une vue haute de `vue` pixels.
    pub fn visibles(&self, vue: u32) -> impl Iterator<Item = PageVisible<'_>> {
        let bornes = self.bornes(vue);
        bornes
            .into_iter()
            .flat_map(|(premiere, derniere)| premiere..=derniere)
            .filter_map(|numero| {
                let rendue = self.rendues.get(&numero);
                let image = rendue.and_then(|r| r.image.as_ref());
                Some(PageVisible {
                    posee: self.pile.page(numero)?,
                    image,
                    illisible: rendue.is_some() && image.is_none(),
                })
            })
    }

    /// Les pages en échec qui ne se voient plus se rendront de nouveau.
    fn oublier_les_echecs_hors_de(&mut self, bornes: (u32, u32)) {
        self.rendues
            .retain(|numero, r| !r.en_echec || (bornes.0..=bornes.1).contains(numero));
    }

    /// Rend les pixels des pages les plus loin de `bornes`, au-delà du budget.
    fn alleger(&mut self, bornes: (u32, u32)) {
        let octets = |r: &PageRendue| r.image.as_ref().map_or(0, |i| i.as_bytes().len());
        let rendues: Vec<(u32, usize)> = self
            .rendues
            .iter()
            .map(|(&numero, rendue)| (numero, octets(rendue)))
            .collect();
        for numero in pages_a_lacher(&rendues, bornes, BUDGET) {
            self.rendues.remove(&numero);
        }
    }

    /// Les octets des pixels gardés.
    #[cfg(test)]
    pub(super) fn octets(&self) -> usize {
        let images = self.rendues.values().filter_map(|r| r.image.as_ref());
        images.map(|i| i.as_bytes().len()).sum()
    }
}

impl EtatApercu {
    /// La hauteur de la vue des pages, en pixels physiques.
    pub fn vue_des_pages(&self) -> u32 {
        (self.cadre().zone.1 * self.echelle).round().max(0.0) as u32
    }
}

impl Apercu {
    /// Dit au processus des PDF si l'on en montre un. Fermé dans une fenêtre qui se voit, l'aperçu
    /// peut rouvrir aussitôt : le processus reste un moment (R436).
    pub(super) fn suivre_les_pdf(&self) {
        let un_pdf = matches!(
            self.etat.sujet,
            Sujet::Fichier {
                genre: Genre::Pdf,
                ..
            }
        );
        self.travaux.besoin(match self.visibilite {
            Visibilite::Vu if un_pdf => Besoin::Montre,
            Visibilite::Vu | Visibilite::Ferme => Besoin::Repos,
            Visibilite::FenetreCachee => Besoin::Aucun,
        });
    }

    /// Un défilement de `pas` pixels logiques dans le PDF montré, positif vers le bas.
    pub fn defiler_les_pages(&mut self, pas: f32) {
        let vue = self.etat.vue_des_pages();
        let pas = f64::from(pas * self.etat.echelle);
        let pages = &mut self.etat.pages;
        if pages.hauteur() == 0 {
            return;
        }
        pages.ancre = pages.pile.defiler(pages.ancre, pas, vue);
        self.suivre_les_pages();
    }

    /// Pose les pages du PDF montré à la largeur du média, connue avant que Slint ne le pose
    /// (R332) ; les lâche quand ce qui est montré n'en est plus un, ou n'a plus de place.
    pub(super) fn poser_les_pages(&mut self) {
        let largeur = self.etat.cadre().ajuste.0;
        if let (Some(Ok(Lu::Pdf(document))), true) = (&self.etat.lu, largeur > 0.0) {
            self.etat.pages.pile = Pile::poser(document.tailles(), largeur, self.etat.echelle);
            self.suivre_les_pages();
        } else {
            self.etat.pages.lacher();
        }
    }

    /// Demande les pages qui se voient et qu'on n'a pas à leur taille ; celles qu'on ne voit plus ne
    /// se demandent plus. Rien pendant que le document lui-même se relit : le suivant les rendra.
    pub(super) fn suivre_les_pages(&mut self) {
        if !self.est_visible() || self.voulues.attend(Sorte::Contenu) {
            return;
        }
        let Some(Ok(Lu::Pdf(document))) = &self.etat.lu else {
            return;
        };
        let document = document.clone();
        let vue = self.etat.vue_des_pages();
        let pages = &mut self.etat.pages;
        let Some(bornes) = pages.bornes(vue) else {
            return;
        };
        // Un échec peut n'être qu'un moment du partage ou du disque : la page se redemandera en
        // revenant, sans insister tant qu'elle se voit (R426).
        pages.oublier_les_echecs_hors_de(bornes);
        let pages = &self.etat.pages;
        let taille = |numero| pages.pile.page(numero).map(|p| p.taille);
        self.voulues.garder(|demande| match &demande.quoi {
            Quoi::Page {
                document: d,
                numero,
                taille: t,
            } => {
                *d == document
                    && (bornes.0..=bornes.1).contains(numero)
                    && taille(*numero) == Some(*t)
            }
            _ => true,
        });
        let en_route: Vec<u32> = (bornes.0..=bornes.1)
            .filter(|&numero| self.voulues.attend(Sorte::Page(numero)))
            .collect();
        let a_jour = |numero| {
            let demandee = pages.rendues.get(&numero).map(|r| r.demandee);
            demandee.is_some_and(|(t, r)| Some(t) == taille(numero) && r == self.etat.revision_lue)
        };
        let mut suivantes = pages_a_demander(
            bornes.0,
            bornes.1,
            |numero| en_route.contains(&numero) || a_jour(numero),
            en_route.len(),
        );
        suivantes.extend(&en_route);
        // Le haut de la vue en dernier : les travaux servent la dernière demande d'abord.
        suivantes.sort_unstable_by(|a, b| b.cmp(a));
        let demandes: Vec<_> = suivantes
            .into_iter()
            .filter_map(|numero| {
                let deja = self.voulues.en_attente(Sorte::Page(numero)).cloned();
                deja.or_else(|| {
                    self.demande(Quoi::Page {
                        document: document.clone(),
                        numero,
                        taille: taille(numero)?,
                    })
                })
            })
            .collect();
        for demande in demandes {
            self.voulues.vouloir(demande);
        }
        self.faire_lire();
        self.etat.pages.alleger(bornes);
    }

    /// Une page rendue se montre ; en échec, elle garde ce qu'elle montrait, ou le dit. Puis la
    /// suivante part.
    pub(super) fn recevoir_la_page(&mut self, reponse: ReponseApercu) -> bool {
        let Quoi::Page { numero, taille, .. } = reponse.demande.quoi else {
            return false;
        };
        self.voulues.retirer(Sorte::Page(numero));
        let image = match reponse.lu {
            Ok(Lu::Page(image)) => Some(image),
            // Le fichier vient de changer : son nouveau document dira ce qu'il en est.
            _ if self.voulues.attend(Sorte::Contenu) => return false,
            _ => None,
        };
        let en_echec = image.is_none();
        let rendues = &mut self.etat.pages.rendues;
        let image = image.or_else(|| rendues.remove(&numero)?.image);
        rendues.insert(
            numero,
            PageRendue {
                image,
                demandee: (taille, self.etat.revision_lue),
                en_echec,
            },
        );
        self.suivre_les_pages();
        true
    }
}
