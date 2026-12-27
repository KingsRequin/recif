//! Les textes de l'aperçu (R269 à R272) : lus sur l'ouvrier par `recif_apercu`, puis donnés à la
//! fenêtre ligne par ligne, ou bloc par bloc pour un Markdown, quand la `ListView` les demande. La
//! liste d'une archive se pose avec eux (`archive.rs`).

use std::path::Path;
use std::sync::Arc;

use recif_apercu::Echec;
use recif_apercu::archives::ListeArchive;
use recif_apercu::texte::{
    self as lecteur, BlocMd, GenreBloc, LigneColoree, MarkdownLu, Role, TexteLu,
};
use recif_core::apercu::choix_texte::signes;
use recif_core::apercu::texte::{Coupe, Encodage, indienne};
use recif_core::apercu::{Genre, Info, Jeton};
use recif_ui::{ApercuUi, BlocVue, FenetrePrincipale, LigneVue, MorceauVue};
use slint::{ComponentHandle, Model, ModelRc, ModelTracker, StyledText, VecModel};

use super::archive;
use super::demandes::Lu;

/// Un long bloc de code se montre par tranches de ce nombre de lignes : la `ListView` ne garde
/// que celles qui se voient.
pub(super) const TRANCHE: usize = 16;

/// Au plus ce nombre de signes posés un par un dans une ligne : chacun est un élément de plus à dessiner.
const SIGNES_A_PART: usize = 256;

/// Lit le texte ou le code `chemin`, avec ses lignes, son encodage et son langage pour infos.
pub fn lire(chemin: &Path, genre: Genre, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    match lecteur::lire_texte(chemin, genre, jeton) {
        Ok(lu) => {
            let lignes = if lu.remis_en_lignes {
                "1, remise en forme".to_owned()
            } else {
                lu.coupe.lignes(lu.lignes.len())
            };
            let mut infos = infos(lignes, lu.encodage);
            infos.extend(lu.langage.clone().map(|l| Info::new("Langage", l)));
            (Ok(Lu::Texte(Arc::new(lu))), infos)
        }
        Err(echec) => (Err(echec), Vec::new()),
    }
}

/// Lit le Markdown `chemin`, avec ses lignes et son encodage pour infos.
pub fn lire_markdown(chemin: &Path, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    match lecteur::lire_markdown(chemin, jeton) {
        Ok(lu) => {
            let infos = infos(lu.coupe.lignes(lu.lignes), lu.encodage);
            (Ok(Lu::Markdown(Arc::new(lu))), infos)
        }
        Err(echec) => (Err(echec), Vec::new()),
    }
}

fn infos(lignes: String, encodage: Encodage) -> Vec<Info> {
    vec![
        Info::new("Lignes", lignes),
        Info::new("Encodage", encodage.nom().to_owned()),
    ]
}

/// Ce que le panneau montre ligne par ligne. Deux se comparent par leur lecture, sans relire leurs
/// lignes.
#[derive(Debug, Clone)]
pub enum TexteMontre {
    Lignes(Arc<TexteLu>),
    Blocs(Arc<MarkdownLu>),
    Entrees(Arc<ListeArchive>),
}

impl PartialEq for TexteMontre {
    fn eq(&self, autre: &Self) -> bool {
        match (self, autre) {
            (Self::Lignes(a), Self::Lignes(b)) => Arc::ptr_eq(a, b),
            (Self::Blocs(a), Self::Blocs(b)) => Arc::ptr_eq(a, b),
            (Self::Entrees(a), Self::Entrees(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl TexteMontre {
    /// Celui de `lu`, s'il se montre ainsi.
    pub fn de(lu: &Lu) -> Option<Self> {
        match lu {
            Lu::Texte(lu) => Some(Self::Lignes(Arc::clone(lu))),
            Lu::Markdown(lu) => Some(Self::Blocs(Arc::clone(lu))),
            Lu::Archive(liste) => Some(Self::Entrees(Arc::clone(liste))),
            _ => None,
        }
    }

    /// La dernière ligne, qui dit ce qui manque ; vide si tout est là.
    fn coupe(&self) -> String {
        match self {
            Self::Lignes(lu) => lu.coupe.phrase(),
            Self::Blocs(lu) => lu.coupe.phrase(),
            Self::Entrees(liste) => archive::coupe(liste),
        }
    }
}

/// Pose `texte` dans le panneau de `ui`, ou en retire le précédent, que rien ne garde plus.
pub fn montrer(ui: &FenetrePrincipale, texte: Option<&TexteMontre>) {
    let apercu = ui.global::<ApercuUi>();
    let coupe = texte.map(TexteMontre::coupe).unwrap_or_default();
    apercu.set_coupe(coupe.into());
    match texte {
        Some(TexteMontre::Lignes(lu)) => {
            apercu.set_colonnes(lu.colonnes as i32);
            apercu.set_lignes(ModelRc::new(ModeleLignes(Arc::clone(lu))));
        }
        _ => {
            apercu.set_colonnes(0);
            apercu.set_lignes(ModelRc::default());
        }
    }
    apercu.set_blocs(match texte {
        Some(TexteMontre::Blocs(lu)) => ModelRc::new(ModeleBlocs::new(Arc::clone(lu))),
        _ => ModelRc::default(),
    });
    let liste = match texte {
        Some(TexteMontre::Entrees(liste)) => Some(liste),
        _ => None,
    };
    archive::montrer(ui, liste);
}

/// Les lignes d'un texte, puis celle qui dit ce qui manque.
pub(super) struct ModeleLignes(pub(super) Arc<TexteLu>);

impl Model for ModeleLignes {
    type Data = LigneVue;

    fn row_count(&self) -> usize {
        self.0.lignes.len() + usize::from(self.0.coupe != Coupe::Aucune)
    }

    fn row_data(&self, i: usize) -> Option<LigneVue> {
        match self.0.lignes.get(i) {
            Some(ligne) => Some(ligne_vue(ligne, i + 1, i)),
            None => (i < self.row_count()).then(LigneVue::default),
        }
    }

    // Un texte ne change pas : une relecture en fait un autre modèle.
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}

/// `ligne`, `rang`-ième de celles qui se choisissent, chaque morceau à sa colonne. Un signe large ou composé
/// est un morceau à lui seul : la police de repli qui le dessine n'a pas la chasse du code, et décalerait la
/// suite. Une ligne [`hors_grille`] n'en a pas.
fn ligne_vue(ligne: &LigneColoree, numero: usize, rang: usize) -> LigneVue {
    let texte = ligne.texte.as_str();
    let (coupes, largeur) = if texte.is_ascii() {
        let debuts = ligne
            .morceaux
            .iter()
            .map(|(p, role)| (p.start, p.start, *role));
        (debuts.collect(), texte.len())
    } else {
        coupes(ligne)
    };
    let fins = coupes.iter().skip(1).map(|c| c.0).chain([texte.len()]);
    let morceaux: Vec<_> = (coupes.iter().zip(fins))
        .filter(|((debut, ..), fin)| debut < fin)
        .map(|(&(debut, colonne, role), fin)| MorceauVue {
            texte: texte[debut..fin].into(),
            role: role as i32,
            colonne: colonne as i32,
        })
        .collect();
    LigneVue {
        numero: numero as i32,
        rang: rang as i32,
        colonnes: largeur as i32,
        morceaux: ModelRc::new(VecModel::from(morceaux)),
    }
}

/// Où commence chaque morceau de `ligne` : son octet, sa colonne et sa couleur ; puis la largeur de la ligne.
fn coupes(ligne: &LigneColoree) -> (Vec<(usize, usize, Role)>, usize) {
    let mut a_part = if ligne.texte.chars().any(hors_grille) {
        0
    } else {
        SIGNES_A_PART
    };
    let mut couleurs = ligne.morceaux.iter().peekable();
    let mut coupes = Vec::with_capacity(ligne.morceaux.len());
    let (mut role, mut apres_un_a_part, mut largeur) = (Role::Defaut, false, 0);
    for signe in signes(&ligne.texte) {
        let debut = signe.octets.start;
        let mut coupe = std::mem::take(&mut apres_un_a_part);
        // Un signe à cheval sur deux couleurs garde la première.
        while let Some((_, suivante)) = couleurs.next_if(|(plage, _)| plage.start <= debut) {
            (role, coupe) = (*suivante, true);
        }
        if a_part > 0 && est_a_part(&ligne.texte[signe.octets], signe.colonnes.len()) {
            a_part -= 1;
            (coupe, apres_un_a_part) = (true, true);
        }
        if coupe {
            coupes.push((debut, signe.colonnes.start, role));
        }
        largeur = signe.colonnes.end;
    }
    (coupes, largeur)
}

/// Vrai si `signe`, large de `prises` colonnes, ne vient sans doute pas de la police du code.
fn est_a_part(signe: &str, prises: usize) -> bool {
    let mut lettres = signe.chars();
    prises == 2 || lettres.next() >= Some('\u{2600}') || lettres.next().is_some()
}

/// Vrai pour ce qui ne se pose pas signe par signe : l'hébreu, l'arabe et leurs voisines, où l'ordre des mots
/// changerait ; les écritures [`indienne`]s, qui couvriraient la suite.
fn hors_grille(c: char) -> bool {
    indienne(c) || matches!(u32::from(c), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC)
}

/// Une rangée d'un Markdown : son bloc, la première ligne de sa tranche dans ce bloc, et parmi toutes celles
/// qui se choisissent.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tranche {
    pub bloc: usize,
    pub debut: usize,
    pub ligne: usize,
}

/// Les rangées de `blocs` : une par bloc, plusieurs pour un long code.
pub(super) fn tranches(blocs: &[BlocMd]) -> Vec<Tranche> {
    let mut tranches = Vec::with_capacity(blocs.len());
    let mut avant = 0;
    for (i, bloc) in blocs.iter().enumerate() {
        let lignes = bloc.code.len().max(1);
        tranches.extend((0..lignes).step_by(TRANCHE).map(|debut| Tranche {
            bloc: i,
            debut,
            ligne: avant + debut,
        }));
        avant += lignes;
    }
    tranches
}

/// Les blocs d'un Markdown, les longs codes en tranches, puis ce qui manque.
pub(super) struct ModeleBlocs {
    lu: Arc<MarkdownLu>,
    rangees: Vec<Tranche>,
}

impl ModeleBlocs {
    pub(super) fn new(lu: Arc<MarkdownLu>) -> Self {
        Self {
            rangees: tranches(&lu.blocs),
            lu,
        }
    }
}

impl Model for ModeleBlocs {
    type Data = BlocVue;

    fn row_count(&self) -> usize {
        self.rangees.len() + usize::from(self.lu.coupe != Coupe::Aucune)
    }

    fn row_data(&self, i: usize) -> Option<BlocVue> {
        match self.rangees.get(i) {
            Some(&tranche) => Some(bloc_vue(&self.lu.blocs[tranche.bloc], tranche)),
            None => (i < self.row_count()).then(|| BlocVue {
                genre: 7,
                premier: true,
                dernier: true,
                ..BlocVue::default()
            }),
        }
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}

/// La rangée `tranche` de `bloc`, qui en porte tout sauf d'un long code.
fn bloc_vue(bloc: &BlocMd, tranche: Tranche) -> BlocVue {
    let debut = tranche.debut;
    let (genre, niveau, marque) = match &bloc.genre {
        GenreBloc::Titre(niveau) => (0, *niveau, ""),
        GenreBloc::Paragraphe => (1, 0, ""),
        GenreBloc::Element { marque, niveau, .. } => (2, *niveau, marque.as_str()),
        GenreBloc::Citation => (3, 0, ""),
        GenreBloc::Code => (4, 0, ""),
        GenreBloc::Regle => (5, 0, ""),
        GenreBloc::Tableau => (6, 0, ""),
    };
    let chiffres = match bloc.genre {
        GenreBloc::Element { chiffres, .. } => i32::from(chiffres),
        _ => 0,
    };
    let fin = (debut + TRANCHE).min(bloc.code.len());
    let code: Vec<LigneVue> = bloc.code[debut..fin]
        .iter()
        .enumerate()
        .map(|(i, ligne)| ligne_vue(ligne, debut + i + 1, tranche.ligne + i))
        .collect();
    BlocVue {
        genre,
        niveau: i32::from(niveau),
        numero: tranche.bloc as i32,
        rang: tranche.ligne as i32,
        texte: texte_du_bloc(bloc),
        marque: marque.into(),
        chiffres,
        tache: [lecteur::FAITE, lecteur::A_FAIRE].contains(&marque),
        code: ModelRc::new(VecModel::from(code)),
        colonnes: bloc.colonnes as i32,
        premier: debut == 0,
        dernier: fin == bloc.code.len(),
    }
}

/// Le texte de `bloc`, mis en forme par Slint ; un titre est gras d'un bout à l'autre. Un balisage
/// que Slint refuse se montre tel qu'il est écrit.
fn texte_du_bloc(bloc: &BlocMd) -> StyledText {
    let lu = match bloc.genre {
        GenreBloc::Titre(_) => StyledText::from_markdown(&format!("**{}**", bloc.source)),
        _ => StyledText::from_markdown(&bloc.source),
    };
    lu.unwrap_or_else(|_| StyledText::from_plain_text(&bloc.source))
}
