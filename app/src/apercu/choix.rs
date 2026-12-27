//! Le choix dans le texte montré (R294) : ce que la souris et le clavier y choisissent, ce qui s'en copie. Le
//! calcul des signes est dans `recif_core::apercu::choix_texte` ; ici, les lignes du fichier lu, la place de
//! ses rangées et les gestes.

use std::time::Duration;

use recif_apercu::texte::BlocMd;
use recif_core::apercu::choix_texte::{self, Choix, Geste, Grain, Lignes, Place, Rangee, Rangees};
use recif_core::apercu::texte::Coupe;

use super::texte::{TRANCHE, TexteMontre, Tranche, tranches};

/// Deux appuis plus rapprochés que cela, au même endroit, en font un double.
const ENTRE_DEUX_CLICS: Duration = Duration::from_millis(500);
/// De combien ils peuvent s'écarter : en pixels de haut, en colonnes de large.
const ECART: (f32, f32) = (5.0, 0.7);

/// Un point du texte, compté depuis le haut de son contenu et son premier signe.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub y: f32,
    pub colonne: f32,
    /// Le bloc de code défilé en largeur, et de combien de colonnes.
    pub decale: Option<(usize, f32)>,
    /// La hauteur d'une ligne de code.
    pub h_ligne: f32,
    /// Dans la vue en grand.
    pub en_grand: bool,
}

/// Les lignes qui se choisissent dans le texte montré : celles d'un fichier, ou, d'un Markdown, chaque ligne
/// de ses codes et de ses tableaux, et ses autres blocs entiers.
#[derive(Debug, Default)]
struct AChoisir {
    montre: Option<TexteMontre>,
    /// D'un Markdown : le bloc de chaque ligne et son rang dedans, et les rangées de la vue.
    places: Vec<(usize, usize)>,
    tranches: Vec<Tranche>,
}

impl AChoisir {
    fn de(montre: Option<&TexteMontre>) -> Self {
        let mut lignes = Self {
            montre: montre.cloned(),
            ..Self::default()
        };
        if let Some(TexteMontre::Blocs(lu)) = montre {
            let blocs = lu.blocs.iter().enumerate();
            lignes.places = blocs
                .flat_map(|(i, bloc)| (0..bloc.code.len().max(1)).map(move |rang| (i, rang)))
                .collect();
            lignes.tranches = tranches(&lu.blocs);
        }
        lignes
    }

    /// Le bloc de Markdown où est `ligne`, et son rang dedans.
    fn bloc_de(&self, ligne: usize) -> Option<(&BlocMd, usize)> {
        let Some(TexteMontre::Blocs(lu)) = &self.montre else {
            return None;
        };
        let &(bloc, rang) = self.places.get(ligne)?;
        Some((&lu.blocs[bloc], rang))
    }

    /// La rangée `rang` de la vue : sa première ligne, combien elle en porte, et son bloc.
    fn rangee(&self, rang: usize) -> Option<(usize, usize, usize)> {
        match &self.montre {
            Some(TexteMontre::Lignes(lu)) => (rang < lu.lignes.len()).then_some((rang, 1, 0)),
            Some(TexteMontre::Blocs(lu)) => {
                let tranche = self.tranches.get(rang)?;
                let reste = lu.blocs[tranche.bloc].code.len().max(1) - tranche.debut;
                Some((tranche.ligne, reste.min(TRANCHE), tranche.bloc))
            }
            _ => None,
        }
    }

    fn coupe(&self) -> Coupe {
        match &self.montre {
            Some(TexteMontre::Lignes(lu)) => lu.coupe,
            Some(TexteMontre::Blocs(lu)) => lu.coupe,
            _ => Coupe::Aucune,
        }
    }
}

/// Ce que copie un choix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copie {
    pub texte: String,
    /// Ce qui manque au fichier, si le choix en atteint la fin.
    pub coupe: Coupe,
    /// Il prend d'un bloc de Markdown trop long, que l'aperçu finit par « … ».
    pub bloc_coupe: bool,
}

impl Lignes for AChoisir {
    fn nombre(&self) -> usize {
        match &self.montre {
            Some(TexteMontre::Lignes(lu)) => lu.lignes.len(),
            Some(TexteMontre::Blocs(_)) => self.places.len(),
            _ => 0,
        }
    }

    fn signes(&self, ligne: usize) -> Option<&str> {
        if let Some(TexteMontre::Lignes(lu)) = &self.montre {
            return lu.lignes.get(ligne).map(|l| l.d_origine());
        }
        let (bloc, rang) = self.bloc_de(ligne)?;
        bloc.code.get(rang).map(|l| l.d_origine())
    }

    fn bloc(&self, ligne: usize) -> String {
        let bloc = self.bloc_de(ligne);
        bloc.map_or_else(String::new, |(bloc, _)| bloc.a_copier())
    }

    fn apres(&self, ligne: usize) -> &'static str {
        match (self.bloc_de(ligne), self.bloc_de(ligne + 1)) {
            (Some((bloc, _)), Some((suivant, 0))) => bloc.avant_le(suivant),
            _ => "\r\n",
        }
    }
}

/// Un appui, pour reconnaître le suivant.
#[derive(Debug, Clone, Copy)]
struct Appui {
    quand: Duration,
    ou: Point,
    clics: u8,
}

/// Ce que l'aperçu d'une fenêtre a de choisi dans son texte.
#[derive(Debug, Default)]
pub struct ChoixDuTexte {
    lignes: AChoisir,
    /// Les rangées du panneau, et celles de la vue en grand.
    rangees: [Rangees; 2],
    choix: Choix,
    /// D'où part le choix : Maj+clic le reprend.
    geste: Option<Geste>,
    /// Le bouton est tenu depuis un appui dans ce texte-ci.
    tenu: bool,
    dernier: Option<Appui>,
    /// Le texte a le clavier : Ctrl+A et Ctrl+C sont à lui.
    clavier: bool,
}

impl ChoixDuTexte {
    /// Un autre texte se montre, ou aucun : rien n'y est choisi, et un glisser en cours n'y mène pas. S'il est
    /// le même fichier `relu`, où ce qui est choisi n'a pas changé, le choix, le geste et le clavier restent ;
    /// rend vrai alors.
    pub fn poser(&mut self, montre: Option<&TexteMontre>, relu: bool) -> bool {
        let lignes = AChoisir::de(montre);
        let reste = relu && self.reste_dans(&lignes);
        let avant = std::mem::take(self);
        self.lignes = lignes;
        if reste {
            self.choix = avant.choix;
            self.geste = avant.geste;
            self.tenu = avant.tenu;
            self.dernier = avant.dernier;
            self.clavier = avant.clavier;
        }
        reste
    }

    /// Vrai si `autres` disent la même chose là où est le choix ; sans choix, sur la ligne du dernier appui.
    fn reste_dans(&self, autres: &AChoisir) -> bool {
        let choix = match (self.choix.est_vide(), &self.geste) {
            (false, _) => self.choix,
            (true, Some(geste)) => {
                let place = |colonne| Place {
                    ligne: geste.ligne(),
                    colonne,
                };
                Choix {
                    ancre: place(0),
                    tete: place(usize::MAX),
                }
            }
            (true, None) => return autres.nombre() > 0,
        };
        choix.bornes().1.ligne < autres.nombre()
            && choix_texte::texte(&self.lignes, &choix) == choix_texte::texte(autres, &choix)
    }

    /// Le bloc de code ou le tableau d'un Markdown d'où part le geste, et sa largeur en colonnes : il défile
    /// quand le pointeur en sort.
    pub fn code_de_l_ancre(&self) -> Option<(usize, usize)> {
        let ligne = self.geste?.ligne();
        let (bloc, _) = self.lignes.bloc_de(ligne)?;
        (!bloc.code.is_empty()).then(|| (self.lignes.places[ligne].0, bloc.colonnes))
    }

    /// Rien n'est plus choisi, et le clavier revient à la liste. Vrai si quelque chose l'était.
    pub fn lacher(&mut self) -> bool {
        let choisi = !self.choix.est_vide();
        self.choix = Choix::default();
        self.geste = None;
        self.tenu = false;
        self.clavier = false;
        choisi
    }

    pub fn choix(&self) -> &Choix {
        &self.choix
    }

    pub fn a_le_clavier(&self) -> bool {
        self.clavier
    }

    pub fn prendre_le_clavier(&mut self) {
        self.clavier = true;
    }

    /// Vrai s'il y a un texte où choisir.
    pub fn est_possible(&self) -> bool {
        self.lignes.nombre() > 0
    }

    /// La rangée `rang` est à `haut` dans le contenu de sa vue.
    pub fn ranger(&mut self, en_grand: bool, rang: usize, haut: f32, rangee: Rangee) {
        self.rangees[usize::from(en_grand)].poser(rang, haut, rangee);
    }

    /// La ligne et la colonne sous `point`, et le bloc du Markdown qui les porte.
    fn viser(&self, point: Point) -> Option<(usize, f32, usize)> {
        let (rang, y, rangee) = self.rangees[usize::from(point.en_grand)].viser(point.y)?;
        // Sous la dernière ligne, celle qui dit ce qui manque : la fin du texte.
        let Some((premiere, lignes, bloc)) = self.lignes.rangee(rang) else {
            let derniere = self.lignes.nombre().checked_sub(1)?;
            return Some((derniere, f32::MAX, usize::MAX));
        };
        let dedans = ((y - rangee.lignes) / point.h_ligne.max(1.0)).floor();
        let ligne = premiere + (dedans.max(0.0) as usize).min(lignes - 1);
        let decale = point.decale.filter(|&(numero, _)| numero == bloc);
        Some((ligne, point.colonne - decale.map_or(0.0, |d| d.1), bloc))
    }

    /// Le bouton gauche s'enfonce sur `point`, à cet instant. Avec `maj`, le choix s'étend jusque-là ; un
    /// deuxième appui prend le mot, un troisième la ligne.
    pub fn appuyer(&mut self, point: Point, maj: bool, quand: Duration) {
        let Some((ligne, colonne, _)) = self.viser(point) else {
            return;
        };
        self.tenu = true;
        if let Some(geste) = self.geste.filter(|_| maj) {
            self.dernier = None;
            self.choix = geste.jusqu_au_point(&self.lignes, ligne, colonne);
            return;
        }
        let suite = self.dernier.filter(|avant| {
            quand.saturating_sub(avant.quand) <= ENTRE_DEUX_CLICS
                && avant.ou.en_grand == point.en_grand
                && (avant.ou.y - point.y).abs() <= ECART.0
                && (avant.ou.colonne - point.colonne).abs() <= ECART.1
        });
        let clics = suite.map_or(1, |avant| avant.clics % 3 + 1);
        self.dernier = Some(Appui {
            quand,
            ou: point,
            clics,
        });
        let grain = match clics {
            1 => Grain::Signe,
            2 => Grain::Mot,
            _ => Grain::Ligne,
        };
        let geste = Geste::au_point(&self.lignes, ligne, colonne, grain);
        self.choix = geste.choix();
        self.geste = Some(geste);
    }

    /// Le bouton tenu mène à `point`.
    pub fn glisser(&mut self, point: Point) {
        let Some(geste) = self.geste.filter(|_| self.tenu) else {
            return;
        };
        if let Some((ligne, colonne, _)) = self.viser(point) {
            self.choix = geste.jusqu_au_point(&self.lignes, ligne, colonne);
        }
    }

    /// Le bouton se relâche. Vrai après un simple clic, qui n'a rien choisi : un lien peut s'ouvrir.
    pub fn relacher(&mut self) -> bool {
        std::mem::take(&mut self.tenu)
            && self.choix.est_vide()
            && self.dernier.is_some_and(|appui| appui.clics == 1)
    }

    /// Vrai si le bloc sous `point` porte un lien.
    pub fn a_un_lien(&self, point: Point) -> bool {
        let Some((_, _, bloc)) = self.viser(point) else {
            return false;
        };
        let Some(TexteMontre::Blocs(lu)) = &self.lignes.montre else {
            return false;
        };
        lu.blocs.get(bloc).is_some_and(BlocMd::a_un_lien)
    }

    /// Choisit tout le texte.
    pub fn tout(&mut self) {
        self.choix = choix_texte::tout(&self.lignes);
        self.geste = None;
        self.tenu = false;
    }

    /// Ce que copie le choix ; `None` s'il est vide.
    pub fn copie(&self) -> Option<Copie> {
        if self.choix.est_vide() {
            return None;
        }
        let (debut, fin) = self.choix.bornes();
        let coupe = if choix_texte::touche_la_fin(&self.lignes, &self.choix) {
            self.lignes.coupe()
        } else {
            Coupe::Aucune
        };
        let mut blocs = (debut.ligne..=fin.ligne).filter_map(|ligne| self.lignes.bloc_de(ligne));
        Some(Copie {
            texte: choix_texte::texte(&self.lignes, &self.choix),
            coupe,
            bloc_coupe: blocs.any(|(bloc, _)| bloc.coupe),
        })
    }
}

#[cfg(test)]
mod tests;
