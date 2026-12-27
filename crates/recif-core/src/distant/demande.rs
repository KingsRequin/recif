//! Ce qui se demande d'un lieu distant, et ce qu'il en est advenu.

use std::borrow::Cow;
use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use crate::citation::{citer, minuscule};

use super::{CheminDistant, Hote, LieuDistant, NomDistant, Original};

/// Ce que devient une arrivée dont le nom est déjà pris, pour tout le lot (R2215). La question se pose avant la demande.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SiPris {
    #[default]
    GarderLesDeux,
    Ignorer,
    /// Un fichier par un fichier seulement ; un dossier garde les deux.
    Remplacer,
}

/// Un élément compté avant une suppression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Recense {
    /// Son vrai chemin.
    pub chemin: CheminDistant,
    pub est_un_dossier: bool,
}

/// Un fichier rapporté, et où en est la copie sur ce PC.
#[derive(Clone, PartialEq, Eq)]
pub struct Rapporte {
    pub original: Original,
    pub copie: PathBuf,
}

/// Sans aucun nom.
impl fmt::Debug for Rapporte {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.original)
    }
}

/// Ce qu'une suppression peut prendre, et rien d'autre.
#[derive(Clone, PartialEq, Eq)]
pub enum AEffacer {
    /// Tout ce que la question a compté, contenu des dossiers compris. Un seul élément de plus au moment d'effacer, et rien
    /// ne s'efface.
    Recenses(Arc<[Recense]>),
    /// Les originaux d'un F8 : ces fichiers, s'ils sont encore les mêmes et que leur copie est toujours là, puis ces dossiers,
    /// s'ils sont vides.
    Originaux {
        fichiers: Vec<Rapporte>,
        dossiers: Vec<CheminDistant>,
    },
}

impl Default for AEffacer {
    fn default() -> Self {
        Self::Recenses(Arc::default())
    }
}

/// Une opération où un hôte a sa part. Elle n'en vise qu'un.
#[derive(Clone, PartialEq, Eq)]
pub enum DemandeDistante {
    /// Copier sur ce PC, dans `dossier`, ces éléments de `de`.
    Rapporter {
        de: LieuDistant,
        noms: Vec<NomDistant>,
        dossier: PathBuf,
        si_pris: SiPris,
        /// Les noms, dans `dossier`, que la question a cités : [`SiPris::Remplacer`] ne vaut que pour eux.
        cites: Vec<OsString>,
        /// La liste de `de` n'était pas entière, et `noms` est tout ce qu'elle montrait : il en manque, on ne sait lesquels.
        liste_incomplete: bool,
        /// F8 : une fois tout vérifié, le bilan donne les originaux que l'utilisateur pourra effacer (R2212). La demande,
        /// elle, n'efface rien.
        pour_deplacer: bool,
    },
    /// Copier dans `vers` ces éléments de ce PC.
    Envoyer {
        sources: Vec<PathBuf>,
        vers: LieuDistant,
        si_pris: SiPris,
        /// Les noms, dans `vers`, que la question a cités : [`SiPris::Remplacer`] ne vaut que pour eux.
        cites: Vec<NomDistant>,
        /// Vide, sauf pour renvoyer un fichier ouvert d'ailleurs : un par source, dans l'ordre, chacun étant alors
        /// l'arrivée exacte de la sienne, et ne se remplaçant que s'il est encore tel qu'on l'a lu.
        attendus: Vec<Original>,
        /// Un attendu qui n'est plus là y revient sous son nom ; sinon rien ne s'y crée, et [`BilanDistant::original_disparu`] le dit.
        recreer: bool,
        /// L'utilisateur accepte que ce qui n'est encore qu'en ligne se télécharge sur ce PC. Sinon, un seul fichier du nuage, et
        /// rien ne part.
        nuage_accepte: bool,
    },
    Creer {
        dans: LieuDistant,
        nom: NomDistant,
        /// Sinon, un fichier vide.
        dossier: bool,
    },
    Renommer {
        dans: LieuDistant,
        nom: NomDistant,
        nouveau: NomDistant,
    },
    /// Déplacer dans le dossier `vers` du même hôte.
    Deplacer {
        de: LieuDistant,
        noms: Vec<NomDistant>,
        vers: CheminDistant,
    },
    /// Effacer pour de bon ; Récif a déjà demandé (R2216).
    Supprimer {
        de: LieuDistant,
        noms: Vec<NomDistant>,
        quoi: AEffacer,
    },
}

impl DemandeDistante {
    /// Le dossier distant que la demande lit ou change.
    pub fn lieu(&self) -> &LieuDistant {
        match self {
            Self::Rapporter { de: lieu, .. }
            | Self::Envoyer { vers: lieu, .. }
            | Self::Creer { dans: lieu, .. }
            | Self::Renommer { dans: lieu, .. }
            | Self::Deplacer { de: lieu, .. }
            | Self::Supprimer { de: lieu, .. } => lieu,
        }
    }

    pub fn hote(&self) -> &Hote {
        &self.lieu().hote
    }

    /// Combien d'éléments l'utilisateur a désignés.
    pub fn nombre(&self) -> usize {
        match self {
            Self::Rapporter { noms, .. }
            | Self::Deplacer { noms, .. }
            | Self::Supprimer { noms, .. } => noms.len(),
            Self::Envoyer { sources, .. } => sources.len(),
            Self::Creer { .. } | Self::Renommer { .. } => 1,
        }
    }

    /// Vrai si elle ne fait que lire chez l'hôte.
    pub fn laisse_l_hote_intact(&self) -> bool {
        matches!(self, Self::Rapporter { .. })
    }
}

/// Sans un nom, même de ce PC : seulement le geste, le genre d'hôte et le nombre d'éléments.
impl fmt::Debug for DemandeDistante {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let geste = match self {
            Self::Rapporter { .. } => "Rapporter",
            Self::Envoyer { .. } => "Envoyer",
            Self::Creer { .. } => "Creer",
            Self::Renommer { .. } => "Renommer",
            Self::Deplacer { .. } => "Deplacer",
            Self::Supprimer { .. } => "Supprimer",
        };
        write!(f, "{geste}({}, {})", self.hote().genre(), self.nombre())
    }
}

/// Ce qui fait qu'un élément demandé n'est pas là, ou pas tel qu'il était.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Defaut {
    /// Il a échoué.
    Rate,
    /// Un dossier qui a échoué, et tout ce qu'il contient avec lui.
    DossierRate,
    /// Un dossier, dont la liste n'a pas pu se lire en entier.
    Incomplet,
    Lien,
    Special,
    /// Laissé, son nom étant pris.
    Ignore,
    /// « Remplacer » : il est arrivé, mais sous un autre nom, à côté de celui qui a gardé le sien.
    NonRemplace,
    /// Il est arrivé, sans sa date de modification.
    SansDate,
    /// La liaison s'est perdue pendant son geste, et rien ne dit s'il est fait.
    Incertain,
}

/// Un élément qui n'est pas là, ou pas tel qu'il était, et pourquoi.
#[derive(Clone, PartialEq, Eq)]
pub struct Manquant {
    /// Depuis le dossier d'où il vient, avec des « / ».
    pub chemin: String,
    pub defaut: Defaut,
    /// Une phrase.
    pub raison: Cow<'static, str>,
}

/// Sans son nom, ni la raison, qui peut en citer un.
impl fmt::Debug for Manquant {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.defaut)
    }
}

impl Manquant {
    /// « « a.txt », ce lieu en refuse l'accès. »
    pub fn dit(&self) -> String {
        format!("{}, {}", citer(self.nom()), minuscule(&self.raison))
    }

    pub fn nom(&self) -> &str {
        self.chemin.rsplit('/').next().unwrap_or_default()
    }

    /// Sa raison, à lire à côté de son chemin : un dossier manque avec tout ce qu'il contient.
    pub fn raison_entiere(&self) -> Cow<'_, str> {
        match self.defaut {
            Defaut::DossierRate => {
                format!("Tout le dossier manque : {}", minuscule(&self.raison)).into()
            }
            _ => Cow::Borrowed(&*self.raison),
        }
    }
}

/// Un élément rapporté : d'où, et où il est sur ce PC.
#[derive(Clone, PartialEq, Eq)]
pub struct Venu {
    pub de: LieuDistant,
    pub copie: PathBuf,
}

/// Sans aucun nom.
impl fmt::Debug for Venu {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self.de)
    }
}

/// Ce qu'une demande distante a de plus à dire que toute opération.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BilanDistant {
    /// Combien d'arrivées ont pris un autre nom, que Windows accepte (R2219).
    pub corriges: usize,
    /// Combien ont été laissées, leur nom étant pris.
    pub ignores: usize,
    /// Combien de liens, puis de prises, tubes et périphériques, n'ont pas été copiés (R2220).
    pub liens: usize,
    pub speciaux: usize,
    /// Combien de dossiers sont arrivés sans tout leur contenu.
    pub incomplets: usize,
    /// Combien d'éléments ont échoué, où qu'ils soient dans ce qui était demandé ; `Bilan::erreurs` dit les premiers.
    pub rates: usize,
    /// Et combien de dossiers, avec tout ce qu'ils contiennent.
    pub dossiers_rates: usize,
    /// « Remplacer » : combien d'anciens sont à la corbeille, et combien d'arrivées n'ont rien remplacé et ont pris un
    /// autre nom.
    pub remplaces: usize,
    pub non_remplaces: usize,
    /// Et combien ont quitté le dossier sans que Récif les retrouve dans la corbeille. Ceux que Windows a effacés sont dans
    /// `Bilan::effaces`.
    pub egares: usize,
    /// Combien sont arrivés sans leur date de modification.
    pub sans_date: usize,
    /// Combien de gestes se sont perdus en route, sans qu'une relecture ait pu dire s'ils sont faits.
    pub incertains: usize,
    /// L'un d'eux a laissé là-bas sa copie provisoire, entière : elle est peut-être la seule bonne, et le prochain envoi
    /// l'effacerait.
    pub ancien_en_doute: bool,
    /// Combien d'arrivées ne se lisent que du compte qui les a envoyées : le serveur a refusé leurs droits.
    pub prives: usize,
    /// Combien d'éléments ont été effacés de l'hôte, contenu des dossiers compris.
    pub supprimes: usize,
    /// Voir [`DemandeDistante::Rapporter`].
    pub liste_incomplete: bool,
    /// Tout ce que comptent ces nombres, un par un, sauf les noms corrigés ; et combien n'y tiennent pas.
    pub manquants: Arc<[Manquant]>,
    pub manquants_tus: usize,
    /// D'un F8 : les originaux dont la copie est arrivée et vérifiée, à effacer si l'utilisateur le confirme.
    pub originaux: Vec<Rapporte>,
    /// Et les dossiers copiés avec eux.
    pub dossiers: Vec<CheminDistant>,
    /// Pour chaque élément demandé et arrivé sur ce PC, d'où il vient.
    pub venus: Vec<Venu>,
    /// Les éléments demandés dont une suppression a pris quelque chose, ou a pu le prendre.
    pub entames: Vec<LieuDistant>,
    /// Ceux d'entre eux dont rien ne dit si c'est fait.
    pub entames_en_doute: Vec<LieuDistant>,
    /// Un renvoi n'a pas eu lieu : son original n'est plus là, et la demande ne disait pas de l'y remettre.
    pub original_disparu: bool,
    /// Ce qui a changé de nom ou de dossier, dans l'ordre : les lieux d'avant et d'après, aucun lien suivi au-dessus d'eux, comme se
    /// retiennent les fichiers ouverts.
    pub renommes: Vec<(LieuDistant, LieuDistant)>,
    /// Les dossiers changés ailleurs que là où la demande le disait : un lien y menait.
    pub changes_ailleurs: Vec<LieuDistant>,
    /// Chaque fichier arrivé d'un côté ou de l'autre, tel que l'hôte l'a à la fin : lu et vérifié ([`DemandeDistante::Rapporter`]),
    /// ou écrit ([`DemandeDistante::Envoyer`], remplacement compris). C'est ce qu'un prochain renvoi doit y retrouver ;
    /// relu plus tard, un changement fait entre-temps passerait pour le nôtre.
    pub vus: Vec<Original>,
    /// Ce qui est apparu chez l'hôte, pour le choisir à son arrivée.
    pub crees: Vec<LieuDistant>,
    /// Ce qu'une demande arrêtée ou ratée a laissé là d'où elle devait partir.
    pub restes: Vec<LieuDistant>,
}

impl BilanDistant {
    /// Vrai si rien de ce qui était demandé n'a été laissé de côté. Un nom corrigé est arrivé quand même.
    pub fn est_complet(&self) -> bool {
        self.ignores == 0
            && self.liens == 0
            && self.speciaux == 0
            && self.incomplets == 0
            && self.rates == 0
            && self.dossiers_rates == 0
            && self.incertains == 0
            && !self.liste_incomplete
            && self.restes.is_empty()
    }

    /// Vrai si tout est là, tel qu'il était, et si rien d'autre ne s'est perdu : l'utilisateur n'a rien à en apprendre.
    pub fn est_sans_defaut(&self) -> bool {
        self.est_complet()
            && self.non_remplaces == 0
            && self.egares == 0
            && self.sans_date == 0
            && self.prives == 0
    }
}
