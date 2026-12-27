//! Les petites images que Windows dessine pour l'aperçu (R397) : les vignettes d'un dossier et de
//! plusieurs éléments, la grande icône d'un programme ou d'un raccourci, l'affiche d'une vidéo ou d'un document. Un fil
//! à part les demande au shell, à leur taille exacte à l'écran : Slint n'en redimensionne aucune.
//!
//! Elles suivent le sujet : à chaque changement, celles qui restent gardent leur image, celles
//! qui changent (une autre version, une autre échelle) gardent l'ancienne jusqu'à la nouvelle, et
//! les demandes de celles qui partent sont oubliées. Un aperçu qui ne se voit pas n'en a aucune.

use std::path::PathBuf;
use std::time::Duration;

use recif_core::apercu::{Element, Genre, Sujet};
use recif_core::famille::{Famille, famille_de, picto_de};
use recif_sys::images::{DemandeImage, GenreImage};

use super::horloge;
use super::{Apercu, EtatApercu, Lu};
use crate::liste::genre_image;
use crate::ouvriers::nouvelle_generation;
use crate::pixels::{ImagePrete, Pixels};

/// L'écart entre deux cases (dessin F), en pixels logiques.
const ECART: f32 = 8.0;
/// Le côté des cases d'un dossier et de la grande icône, puis de plusieurs éléments.
const GRANDE_CASE: f32 = 96.0;
const PETITE_CASE: f32 = 72.0;
/// Le côté, au plus, de l'affiche d'un document : Windows n'en garde guère de plus grande.
const AFFICHE_D_UN_DOCUMENT: f32 = 256.0;
/// Le temps laissé à une image pour venir avant que son pictogramme se montre : presque toutes
/// viennent plus vite, et il ne ferait que clignoter.
const RETARD: Duration = Duration::from_millis(300);
/// La part d'une case que prend l'icône d'un programme : elle ne touche pas son cadre.
const PART_DE_L_ICONE: f32 = 2.0 / 3.0;

/// La grille où se rangent les illustrations, en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grille {
    pub colonnes: u32,
    pub cote: u32,
    pub ecart: u32,
    /// Chaque case a son cadre ; la grande icône d'un programme n'en a pas.
    pub cadree: bool,
}

/// D'où vient une illustration : la même source a la même image.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    chemin: PathBuf,
    /// Ce que Windows en dessine ; rien, elle garde le pictogramme de sa famille.
    genre: Option<GenreImage>,
    /// Date et taille du fichier, ou révision du dossier qui le contient.
    version: (i64, u64),
    cote: u32,
}

/// Une case de la grille.
#[derive(Debug, Clone, PartialEq)]
pub struct Illustration {
    source: Source,
    /// Le jeu qu'elle représente : une autre image de lui prend sa place.
    jeu: Option<PathBuf>,
    pub famille: Famille,
    pub picto: &'static str,
    /// La dernière image rendue ; aucune en attendant, ou si Windows n'en a pas.
    pub image: Option<Pixels>,
    /// La demande qui attend sa réponse.
    attend: Option<Attente>,
}

/// Une image demandée à Windows, pas encore rendue.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Attente {
    cle: u64,
    /// L'heure de l'horloge de l'aperçu où le pictogramme prend sa place.
    echeance: Duration,
    en_retard: bool,
}

impl Attente {
    fn nouvelle() -> Self {
        Self {
            cle: nouvelle_generation(),
            echeance: horloge::maintenant() + RETARD,
            en_retard: false,
        }
    }
}

impl Illustration {
    pub fn en_attente(&self) -> bool {
        self.attend.is_some()
    }

    /// L'image entière d'un jeu, pas l'icône de son programme.
    pub fn est_entiere(&self) -> bool {
        matches!(self.source.genre, Some(GenreImage::Entiere { .. }))
    }

    /// Attendue depuis peu : sa place reste vide.
    pub fn arrive(&self) -> bool {
        self.attend.is_some_and(|a| !a.en_retard)
    }
}

/// La grille du sujet montré : les cases tiennent dans le média connu avant la lecture (R332), au
/// plus à leur taille du dessin ; aucune sans place.
pub fn grille(etat: &EtatApercu) -> Option<Grille> {
    let (colonnes, rangees, case) = match &etat.sujet {
        Sujet::Dossier(_) => (3, 2, GRANDE_CASE),
        Sujet::Plusieurs(_) => (3, 3, PETITE_CASE),
        Sujet::Fichier {
            genre: Genre::Programme | Genre::Raccourci,
            ..
        } => (1, 1, GRANDE_CASE),
        Sujet::Fichier { .. } | Sujet::Rien | Sujet::Absent { .. } => return None,
    };
    let (largeur, hauteur) = etat.cadre_px();
    let ecart = (ECART * etat.echelle).round() as u32;
    let tient = |place: u32, n: u32| place.saturating_sub((n - 1) * ecart) / n;
    let cote = ((case * etat.echelle).round() as u32)
        .min(tient(largeur, colonnes))
        .min(tient(hauteur, rangees));
    (cote > 0).then_some(Grille {
        colonnes,
        cote,
        ecart,
        cadree: colonnes > 1,
    })
}

/// Les cases que veut le sujet montré, sans image encore.
fn voulues(etat: &EtatApercu) -> Vec<Illustration> {
    if etat.jeu.is_some() {
        return d_un_jeu(etat).into_iter().collect();
    }
    if let Some(affiche) = affiche(etat) {
        return vec![affiche];
    }
    let Some(grille) = grille(etat) else {
        return Vec::new();
    };
    let case = |chemin: PathBuf, nom: &str, est_dossier, genre, version| {
        let cote = match genre {
            Some(GenreImage::GrandeIcone) if grille.cadree => {
                (grille.cote as f32 * PART_DE_L_ICONE).round() as u32
            }
            _ => grille.cote,
        };
        Illustration {
            source: Source {
                chemin,
                genre,
                version,
                cote,
            },
            jeu: None,
            famille: famille_de(nom, est_dossier),
            picto: picto_de(nom, est_dossier),
            image: None,
            attend: None,
        }
    };
    let d_un_element = |element: &Element, genre| {
        case(
            element.chemin.clone(),
            &element.nom.to_string_lossy(),
            element.est_dossier,
            genre,
            // La taille d'un dossier ne change pas son image.
            (
                element.modifie_ms,
                if element.est_dossier {
                    0
                } else {
                    element.taille
                },
            ),
        )
    };
    match (&etat.sujet, &etat.lu) {
        (Sujet::Dossier(_), Some(Ok(Lu::Dossier(fiche)))) => fiche
            .a_montrer
            .iter()
            .map(|chemin| {
                let nom = chemin.file_name().unwrap_or_default().to_string_lossy();
                let version = (0, etat.revision_lue);
                let genre = Some(GenreImage::VignetteCarree);
                case(chemin.clone(), &nom, false, genre, version)
            })
            .collect(),
        (Sujet::Plusieurs(plusieurs), _) => plusieurs
            .premiers
            .iter()
            .map(|element| {
                let genre = match genre_image(&element.nom, element.est_dossier) {
                    Some(GenreImage::Vignette) => Some(GenreImage::VignetteCarree),
                    Some(GenreImage::IconeProgramme) => Some(GenreImage::GrandeIcone),
                    autre => autre,
                };
                // Un absent garde son pictogramme : rien ne se demande à son disque.
                d_un_element(element, genre.filter(|_| element.present))
            })
            .collect(),
        (Sujet::Fichier { element, .. }, _) => {
            vec![d_un_element(element, Some(GenreImage::GrandeIcone))]
        }
        _ => Vec::new(),
    }
}

/// L'affiche de la vidéo montrée, à sa taille exacte à l'écran, ou celle d'un document Office, qui
/// tient dans [`AFFICHE_D_UN_DOCUMENT`].
fn affiche(etat: &EtatApercu) -> Option<Illustration> {
    let (largeur, hauteur) = if etat.est_un_document() {
        let cote = (AFFICHE_D_UN_DOCUMENT * etat.echelle).round() as u32;
        let (largeur, hauteur) = etat.cadre_px();
        (largeur.min(cote), hauteur.min(cote))
    } else {
        etat.taille_de_l_affiche()?
    };
    if largeur == 0 || hauteur == 0 {
        return None;
    }
    let Sujet::Fichier { element, .. } = &etat.sujet else {
        return None;
    };
    Some(Illustration {
        source: Source {
            chemin: element.chemin.clone(),
            genre: Some(GenreImage::Affiche { largeur, hauteur }),
            version: (element.modifie_ms, element.taille),
            cote: largeur.max(hauteur),
        },
        jeu: None,
        famille: element.famille,
        picto: picto_de(&element.nom.to_string_lossy(), false),
        image: None,
        attend: None,
    })
}

/// L'image du jeu montré. D'un jeu absent, rien ne se lit : il dit pourquoi.
fn d_un_jeu(etat: &EtatApercu) -> Option<Illustration> {
    let (Sujet::Fichier { element, .. } | Sujet::Dossier(element)) = &etat.sujet else {
        return None;
    };
    let jeu = etat.jeu.as_ref()?;
    let (image, genre, cote, relecture) = jeu.image(etat.cadre_px(), etat.echelle)?;
    Some(Illustration {
        source: Source {
            chemin: image.fichier().to_path_buf(),
            genre: Some(genre),
            version: (0, relecture),
            cote,
        },
        jeu: Some(element.chemin.clone()),
        famille: element.famille,
        picto: super::jeu::PICTO,
        image: None,
        attend: None,
    })
}

/// Deux genres pour la même image, à la taille près : l'ancienne tient la place de la nouvelle.
fn meme_image(a: Option<GenreImage>, b: Option<GenreImage>) -> bool {
    let affiche = |genre| matches!(genre, Some(GenreImage::Affiche { .. }));
    a == b || (affiche(a) && affiche(b))
}

impl Apercu {
    /// Accorde les illustrations au sujet montré, et demande celles qui manquent, dans leur
    /// ordre. Sans changement, ne fait rien.
    pub(super) fn suivre_les_illustrations(&mut self) {
        let mut nouvelles = if self.est_visible() {
            voulues(&self.etat)
        } else {
            Vec::new()
        };
        let avant = &mut self.etat.illustrations;
        if nouvelles
            .iter()
            .map(|n| &n.source)
            .eq(avant.iter().map(|a| &a.source))
        {
            return;
        }
        for nouvelle in &mut nouvelles {
            let ancienne = avant.iter().position(|a| {
                a.source.chemin == nouvelle.source.chemin
                    && meme_image(a.source.genre, nouvelle.source.genre)
                    || a.jeu.is_some() && a.jeu == nouvelle.jeu
            });
            let ancienne = ancienne.map(|rang| avant.swap_remove(rang));
            let meme_source = ancienne
                .as_ref()
                .is_some_and(|a| a.source == nouvelle.source);
            nouvelle.attend = if meme_source {
                ancienne.as_ref().and_then(|a| a.attend)
            } else {
                nouvelle.source.genre.map(|_| Attente::nouvelle())
            };
            nouvelle.image = ancienne.and_then(|a| a.image);
        }
        self.etat.illustrations = nouvelles;
        self.demander_les_illustrations();
    }

    /// Toutes les demandes en attente repartent dans une génération neuve : le service oublie
    /// les autres. Il sert la dernière demandée d'abord ; une déjà en calcul y garde sa clé, sa
    /// réponse vaudra.
    fn demander_les_illustrations(&self) {
        let generation = nouvelle_generation();
        self.images.oublier_avant(generation);
        for illustration in self.etat.illustrations.iter().rev() {
            if let (Some(attente), Some(genre)) = (illustration.attend, illustration.source.genre) {
                self.images.demander(DemandeImage {
                    generation,
                    cle: attente.cle,
                    chemin: illustration.source.chemin.clone(),
                    genre,
                    taille_px: illustration.source.cote,
                });
            }
        }
    }

    /// Une image de Windows est revenue : vrai si une case l'attendait. Sans image, elle montre
    /// le pictogramme de sa famille ; un jeu, sa suivante.
    pub fn recevoir_image(&mut self, prete: ImagePrete) -> bool {
        let attendue = self
            .etat
            .illustrations
            .iter_mut()
            .find(|i| i.attend.is_some_and(|a| a.cle == prete.cle));
        let Some(illustration) = attendue else {
            return false;
        };
        illustration.attend = None;
        if let (None, Some(jeu)) = (&prete.pixels, &mut self.etat.jeu) {
            jeu.ecarter_l_image();
            self.suivre_les_illustrations();
            return true;
        }
        illustration.image = prete.pixels;
        true
    }

    /// Laisse leur pictogramme aux images qui tardent à l'heure `maintenant` de l'horloge de
    /// l'aperçu (un partage absent tient un fil des dizaines de secondes), et rend le temps
    /// jusqu'à la prochaine échéance : le délai du tir. `None` quand il n'y en a pas : rien ne
    /// tourne au repos.
    pub fn avancer_les_illustrations(&mut self, maintenant: Duration) -> Option<Duration> {
        let sans_image = self.etat.illustrations.iter_mut();
        sans_image
            .filter(|i| i.image.is_none())
            .filter_map(|i| i.attend.as_mut())
            .filter_map(|attente| {
                attente.en_retard = maintenant >= attente.echeance;
                (!attente.en_retard).then(|| attente.echeance - maintenant)
            })
            .min()
    }

    pub(super) fn attend_des_illustrations(&self) -> bool {
        self.etat.illustrations.iter().any(Illustration::en_attente)
    }

    /// Les chemins de celles qui n'ont pas eu leur réponse.
    pub(super) fn illustrations_attendues(&self) -> impl Iterator<Item = PathBuf> {
        let attendues = self.etat.illustrations.iter().filter(|i| i.en_attente());
        attendues.map(|i| i.source.chemin.clone())
    }
}
