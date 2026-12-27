//! L'état de navigation d'une fenêtre : la rangée d'onglets de chacun de ses panneaux
//! ([`Rangee`] : chaque onglet un [`Panneau`], et la barre d'adresse) et le poste
//! de ses ouvriers. Un geste vise le panneau actif (`navigation/double.rs`). Rien ici ne touche à
//! Slint : la liaison (`liaison.rs`) montre cet état et lui transmet les gestes.
//!
//! Les ouvriers rapportent par le [`Poste`] de la fenêtre, qui ne livre qu'à elle : chaque
//! réponse retrouve ensuite son onglet ou son menu par son numéro.

mod affichage;
pub mod decrit;
pub mod double;
pub mod rangee;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use recif_core::chemin::{self, normaliser_saisie};
use recif_core::disposition::Cote;
use recif_core::grille::Grille;
use recif_core::historique::Lieu;
use recif_core::noms_suivis::Deplacements;
use recif_core::selection::Modificateurs;
use recif_sys::chrome::Sens;

use crate::actions::chantier::HoteChange;
use crate::clavier::Touche;
use crate::journal;
use crate::ouvriers::{Lecture, Retour};
use crate::panneau::Panneau;
use crate::reglages;
use crate::sous_dossiers::{Destination, Menu, SousDossiers};
use rangee::{Onglet, Rangee};

/// Ce qu'un ouvrier rapporte à la fenêtre qui l'a lancé.
#[derive(Debug)]
pub enum Evenement {
    /// Une lecture du dossier de l'onglet de ce numéro.
    Lecture { onglet: u64, lecture: Lecture },
    /// Les sous-dossiers d'un menu du chemin.
    Menu(SousDossiers),
}

impl Evenement {
    /// Son nom, pour dire ce que faisait l'interface pendant un arrêt.
    pub fn nom(&self) -> &'static str {
        match self {
            Self::Menu(_) => "les sous-dossiers d'un menu",
            Self::Lecture { lecture, .. } => match lecture {
                Lecture::Lot { .. } => "un lot du dossier",
                Lecture::Fin { .. } => "la fin d'une lecture",
                Lecture::Changements { .. } => "des changements du dossier",
                Lecture::Surveillance { .. } => "la surveillance armée",
                Lecture::Tailles(_) => "les tailles des dossiers",
                _ => "une autre nouvelle du dossier",
            },
        }
    }

    /// Everything, lancé par une recherche, répond : toutes les fenêtres en profitent.
    pub fn dit_everything_lance(&self) -> bool {
        let Self::Lecture { lecture, .. } = self else {
            return false;
        };
        matches!(lecture, Lecture::EverythingLance { lance: true, .. })
    }

    /// Des conteneurs viennent d'être lus, ou n'ont pas pu l'être.
    pub fn vient_de_docker(&self) -> bool {
        let Self::Lecture { lecture, .. } = self else {
            return false;
        };
        matches!(lecture, Lecture::Docker { .. })
    }

    /// Un dossier s'écrit autrement sur le disque (sa casse, un nom court) : il reste le même.
    pub fn corrige_l_ecriture(&self) -> bool {
        let Self::Lecture { lecture, .. } = self else {
            return false;
        };
        matches!(lecture, Lecture::Emplacement { .. })
    }
}

/// Rapporte un événement à la fenêtre de la navigation, et à elle seule.
pub type Poste = Retour<Evenement>;

/// Ce qu'une réponse d'ouvrier a changé : la liaison ne remontre que cela.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Effets {
    /// Le panneau que cela touche.
    pub cote: Cote,
    /// L'emplacement d'un onglet (titres, adresse, chemin).
    pub chemin: bool,
    /// La liste de l'onglet montré.
    pub liste: bool,
    /// Le menu du chemin.
    pub menu: bool,
    /// Une salve de la surveillance est arrivée pour l'onglet montré (appliquée, différée ou qui
    /// fait relire le dossier) : l'espace libre de son disque a pu changer.
    pub surveillance: bool,
}

/// Le chemin passé à `recif.exe`, tel quel : le lancement l'a normalisé et rendu absolu
/// (`lancement`). Un chemin relatif, qu'aucun lancement de Récif n'envoie (un autre programme a pu
/// écrire à l'instance), est refusé : il se lirait depuis le dossier courant de l'instance.
pub fn chemin_demande(argument: Option<PathBuf>) -> Option<PathBuf> {
    argument.filter(|chemin| {
        let absolu = chemin.is_absolute();
        if !absolu {
            journal::avertissement("Demande d'ouverture d'un chemin relatif refusée");
        }
        absolu
    })
}

/// Le dossier montré au lancement : [`chemin_demande`], sinon le dossier de démarrage des réglages,
/// normalisé comme une saisie (`%VAR%`, guillemets, `/`). Chaque chemin n'est développé
/// qu'une fois : un `%` d'un nom ne change pas de dossier.
pub fn dossier_de_depart(argument: Option<PathBuf>) -> PathBuf {
    chemin_demande(argument).unwrap_or_else(|| {
        let voulu = reglages::avec(|r| r.dossier_demarrage.clone());
        PathBuf::from(normaliser_saisie(&voulu, &|v| std::env::var(v).ok()))
    })
}

/// Le nom d'un dossier : son dernier segment (« E: » pour la racine d'un disque).
pub fn nom_du_dossier(chemin: &Path) -> String {
    chemin::segments(chemin)
        .pop()
        .map_or_else(|| chemin.to_string_lossy().into_owned(), |s| s.nom)
}

pub struct Navigation {
    /// Le premier panneau, toujours là.
    premiere: Rangee,
    /// Le second, ou ses onglets endormis quand il est refermé ; `None` jusqu'à son ouverture.
    seconde: Option<Rangee>,
    /// Le second est ouvert.
    double: bool,
    actif: Cote,
    poste: Poste,
    /// Vrai quand la fenêtre est cachée (de [`Self::suspendre`] à [`Self::recommencer`]
    /// ou [`Self::reprendre`]) : ses
    /// onglets ne lisent ni ne surveillent plus rien, et rien ne les fait repartir.
    suspendue: bool,
}

impl Navigation {
    /// Une navigation avec un onglet sur `depart` ; ses ouvriers rapportent par `poste`.
    pub fn new(depart: &Path, poste: Poste) -> Self {
        let premier = Onglet::sur(depart, &poste);
        Self::avec(Rangee::nouvelle(premier), poste)
    }

    /// Une navigation d'un seul panneau, qui a ces onglets.
    fn avec(premiere: Rangee, poste: Poste) -> Self {
        Self {
            premiere,
            seconde: None,
            double: false,
            actif: Cote::Premier,
            poste,
            suspendue: false,
        }
    }

    // ---- Ce que la liaison montre du panneau actif ----

    /// Le panneau de l'onglet montré.
    pub fn panneau(&self) -> &Panneau {
        self.active().panneau()
    }

    pub fn panneau_mut(&mut self) -> &mut Panneau {
        self.active_mut().panneau_mut()
    }

    pub fn onglet_actif(&self) -> usize {
        self.active().onglet_actif()
    }

    /// Le numéro de l'onglet montré : il change quand un autre onglet se montre.
    pub fn numero_onglet(&self) -> u64 {
        self.active().numero_onglet()
    }

    pub fn menu(&self) -> Option<&Menu> {
        self.active().menu()
    }

    pub fn menu_x(&self) -> f32 {
        self.active().menu_x()
    }

    pub fn segments(&self) -> &[Destination] {
        self.active().segments()
    }

    // ---- Les réponses des ouvriers ----

    /// Une réponse d'ouvrier, routée vers son onglet ou son menu ; celle d'un onglet fermé ou
    /// d'un menu refermé est jetée. Rend ce qui a changé.
    pub fn recevoir(&mut self, evenement: Evenement) -> Effets {
        match evenement {
            Evenement::Lecture { onglet, lecture } => self.recevoir_lecture(onglet, lecture),
            // Le menu du chemin est au panneau actif : en changer le ferme.
            Evenement::Menu(reponse) => Effets {
                cote: self.actif,
                menu: self.active_mut().recevoir_menu(reponse),
                ..Effets::default()
            },
        }
    }

    // ---- Les onglets ----

    /// Ctrl+T et « + » : un onglet au même endroit que celui qui se montre.
    pub fn nouvel_onglet(&mut self) {
        let onglet = Onglet::au_meme_endroit(self.panneau(), &self.poste);
        self.active_mut().ouvrir(onglet);
    }

    /// Un onglet sur ce lieu, montré.
    pub fn nouvel_onglet_a(&mut self, lieu: Lieu) {
        let onglet = Onglet::nouveau(lieu, &self.poste);
        self.active_mut().ouvrir(onglet);
    }

    /// Un onglet sur `chemin` (déjà normalisé), montré : Ctrl+clic ou clic du milieu sur un
    /// favori ou un disque.
    pub fn nouvel_onglet_sur(&mut self, chemin: &Path) {
        let onglet = Onglet::sur(chemin, &self.poste);
        self.active_mut().ouvrir(onglet);
    }

    /// Un seul onglet, neuf, sur `chemin` (déjà normalisé), dans un seul panneau : une fenêtre
    /// cachée qui resert repart de là. Les lectures des anciens onglets sont jetées à leur retour.
    pub fn recommencer(&mut self, chemin: &Path) {
        self.suspendue = false;
        let onglet = Onglet::sur(chemin, &self.poste);
        self.premiere.recommencer(onglet);
        self.seconde = None;
        self.double = false;
        self.actif = Cote::Premier;
    }

    /// La fenêtre est cachée : chaque onglet coupe sa surveillance et sa lecture (voir
    /// [`Panneau::suspendre`]), et rien ne les fait repartir (un déplacement, un disque revenu)
    /// avant que la fenêtre remontrée reparte par [`Self::recommencer`] ou [`Self::reprendre`].
    pub fn suspendre(&mut self) {
        self.suspendue = true;
        self.rangees_mut().for_each(Rangee::suspendre);
    }

    pub fn est_suspendue(&self) -> bool {
        self.suspendue
    }

    pub fn activer_onglet(&mut self, i: usize) {
        self.active_mut().activer_onglet(i);
    }

    pub fn onglet_suivant(&mut self) {
        self.active_mut().onglet_suivant();
    }

    pub fn onglet_precedent(&mut self) {
        self.active_mut().onglet_precedent();
    }

    // ---- La navigation ----

    pub fn aller(&mut self, chemin: &Path) {
        self.active_mut().aller(chemin);
    }

    /// Voir [`Panneau::aller_a`].
    pub fn aller_a(&mut self, lieu: Lieu) {
        self.active_mut().aller_a(lieu);
    }

    pub fn precedent(&mut self) {
        self.active_mut().precedent();
    }

    pub fn suivant(&mut self) {
        self.active_mut().suivant();
    }

    pub fn parent(&mut self) {
        self.active_mut().parent();
    }

    /// Les disques ont été relus : chaque onglet dont le disque n'est plus là (`present` dit
    /// ceux qui le sont) se relit, une fois, et dira que son dossier n'existe plus ; la
    /// surveillance ne le dit pas toujours (un volume optique démonté). Chaque onglet en erreur
    /// (dossier disparu, lecteur vidé « pas prêt », partage injoignable) dont le disque vient
    /// de réapparaître ou de redevenir utilisable (`apparus`) se relit aussi : le volume est
    /// revenu. Vrai si un onglet montré est relu. Rien dans une fenêtre cachée.
    pub fn volumes_changes(&mut self, present: impl Fn(char) -> bool, apparus: &[char]) -> bool {
        let mut montre = false;
        if !self.suspendue {
            for rangee in self.rangees_mut() {
                montre |= rangee.volumes_changes(&present, apparus);
            }
        }
        montre
    }

    /// Récif a renommé ou déplacé des éléments (les `Suite::Deplace` d'une même opération) : chaque
    /// onglet rebase son emplacement et son historique, et ceux qui montraient un `ancien` ou un
    /// dossier dessous se relisent (voir [`Panneau::chemins_deplaces`]). Le même dossier montré
    /// sous un autre nom (un lecteur réseau, `subst`, une jonction) ne se rebase pas : chaque
    /// onglet fait aussi relire son chemin réel, qui le suivra, une fois pour tous les
    /// déplacements. Le menu du chemin montré se ferme si ses segments ont changé. Une fenêtre
    /// cachée n'a rien à suivre : elle repartira d'onglets neufs, ou décrits à ce moment-là. Vrai
    /// si un onglet a changé.
    pub fn chemins_deplaces(&mut self, suivis: &Deplacements) -> bool {
        if self.suspendue {
            return false;
        }
        let mut change = false;
        for rangee in self.rangees_mut() {
            change |= rangee.chemins_deplaces(suivis);
        }
        change
    }

    /// Les pages ont changé, ou viennent de se lire : chaque onglet les suit (voir
    /// [`Panneau::pages_changees`]). Une fenêtre cachée n'a rien à suivre, comme pour les déplacements. Vrai
    /// si un onglet a changé.
    pub fn pages_changees(&mut self) -> bool {
        if self.suspendue {
            return false;
        }
        let mut change = false;
        for rangee in self.rangees_mut() {
            change |= rangee.pages_changees();
        }
        change
    }

    /// L'historique a changé : chaque onglet qui le montre le suit (voir [`Panneau::recents_changes`]). Vrai si
    /// un onglet a changé. Rien dans une fenêtre cachée.
    pub fn recents_changes(&mut self) -> bool {
        if self.suspendue {
            return false;
        }
        let mut change = false;
        for rangee in self.rangees_mut() {
            change |= rangee.recents_changes();
        }
        change
    }

    /// La fenêtre redevient active : chaque onglet fait relire le chemin réel de son dossier,
    /// renommé ou déplacé par un autre programme pendant qu'on était ailleurs (R233). Rien
    /// dans une fenêtre cachée : ses onglets ne surveillent plus rien.
    pub fn verifier_chemins(&self) {
        if self.suspendue {
            return;
        }
        for cote in Cote::TOUS {
            if let Some(rangee) = self.rangee(cote) {
                rangee.verifier_chemins();
            }
        }
    }

    /// Ces éléments n'existent plus : les résultats de chaque onglet les perdent. Vrai si un onglet montré
    /// a changé.
    pub fn perdre_ces_resultats(&mut self, chemins: &[PathBuf]) -> bool {
        if self.suspendue || chemins.is_empty() {
            return false;
        }
        let mut change = false;
        for rangee in self.rangees_mut() {
            change |= rangee.perdre_ces_resultats(chemins);
        }
        change
    }

    /// Une opération vient de changer ces chemins : les résultats de chaque onglet les relisent.
    pub fn relire_ces_resultats(&mut self, chemins: &[PathBuf]) {
        if self.suspendue || chemins.is_empty() {
            return;
        }
        for panneau in self.rangees_mut().flat_map(Rangee::panneaux_mut) {
            panneau.relire_ces_resultats(chemins);
        }
    }

    /// Un hôte distant a changé : chaque onglet qui en montre une part se relit, caché ou non. Vrai si l'un d'eux se montre.
    pub fn relire_l_hote(&mut self, change: &HoteChange) -> bool {
        if self.suspendue {
            return false;
        }
        let mut montre = false;
        for rangee in self.rangees_mut() {
            montre |= rangee.relire_l_hote(change);
        }
        montre
    }

    /// Une opération vient de finir : les tailles des dossiers se redemanderont, un onglet caché à son
    /// retour. Un dossier montré dont le partage ne répondait pas se relit : aucune surveillance ne dira ce qu'elle y a fait.
    pub fn mesurer_apres_une_operation(&mut self) {
        if self.suspendue {
            return;
        }
        for panneau in self.rangees_mut().flat_map(Rangee::panneaux_mut) {
            panneau.reessayer();
            panneau.mesurer_apres_une_operation();
        }
    }

    /// Everything, que Récif a lancé, répond : les tailles des dossiers se demandent, un onglet caché à son
    /// retour. La recherche qui l'a lancé repart d'elle-même.
    pub fn mesurer_everything_lance(&mut self) {
        if self.suspendue {
            return;
        }
        for panneau in self.rangees_mut().flat_map(Rangee::panneaux_mut) {
            panneau.mesurer_everything_lance();
        }
    }

    /// La fenêtre redevient active : chaque recherche se relance ([`Panneau::relancer_au_retour`]), une
    /// cachée à son retour ; les tailles des dossiers aussi, si elles datent. Un dossier montré dont le partage ne répondait
    /// pas se relit.
    pub fn relancer_les_recherches(&mut self) {
        if self.suspendue {
            return;
        }
        for panneau in self.rangees_mut().flat_map(Rangee::panneaux_mut) {
            panneau.reessayer();
            panneau.relancer_au_retour();
            panneau.mesurer_au_retour();
        }
    }

    /// Les boutons Précédent et Suivant de la souris.
    pub fn geste(&mut self, sens: Sens) {
        match sens {
            Sens::Precedent => self.precedent(),
            Sens::Suivant => self.suivant(),
        }
    }

    pub fn aller_segment(&mut self, i: usize) {
        self.active_mut().aller_segment(i);
    }

    // ---- La liste ----

    /// Un appui sur la ligne `i`, avec Ctrl et Maj.
    pub fn cliquer(&mut self, i: usize, m: Modificateurs) {
        self.active_mut().cliquer(i, m);
    }

    /// Une touche de la liste, dans une vue haute de `hauteur` où `grille` place ses éléments. Rend
    /// le rang du curseur quand il a bougé, pour le faire voir.
    pub fn touche(&mut self, touche: Touche, grille: &Grille, hauteur: f32) -> Option<usize> {
        self.active_mut().touche(touche, grille, hauteur)
    }

    /// Double-clic, Entrée ou « Ouvrir » sur la ligne `i` : un dossier s'ouvre dans l'onglet.
    /// Rend le fichier à ouvrir avec son appli : la liaison le lance par l'extérieur, qui sait à
    /// quelle fenêtre dire un échec (R181).
    pub fn ouvrir_element(&mut self, i: usize) -> Option<PathBuf> {
        self.active_mut().ouvrir_element(i)
    }

    // ---- La saisie et la recherche ----

    /// Ctrl+L, Alt+D, un clic dans l'adresse : taper un chemin. Un geste (R165).
    pub fn saisir(&mut self) {
        self.active_mut().saisir();
    }

    pub fn valider_saisie(&mut self, texte: &str) {
        self.active_mut().valider_saisie(texte);
    }

    pub fn annuler_saisie(&mut self) {
        self.active_mut().annuler_saisie();
    }

    pub fn chercher(&mut self, partout: bool) {
        self.active_mut().chercher(partout);
    }

    pub fn filtrer(&mut self, texte: &str) {
        self.active_mut().filtrer(texte);
    }

    pub fn ecrire_dans_la_recherche(&mut self, c: char) {
        self.active_mut().ecrire_dans_la_recherche(c);
    }

    pub fn fermer_recherche(&mut self) {
        self.active_mut().fermer_recherche();
    }

    // ---- Le menu du chemin ----

    /// La flèche d'un segment, à `x` dans la fenêtre : ses sous-dossiers, lus par un ouvrier.
    /// La même flèche referme le menu.
    pub fn derouler(&mut self, i: usize, x: f32) {
        let poste = self.poste.clone();
        self.active_mut().derouler(i, x, &poste);
    }

    /// « … », à `x` dans la fenêtre : les segments repliés, du disque au plus proche.
    pub fn derouler_plis(&mut self, x: f32) {
        self.active_mut().derouler_plis(x);
    }

    pub fn choisir_menu(&mut self, i: usize) {
        self.active_mut().choisir_menu(i);
    }

    pub fn fermer_menu(&mut self) {
        self.active_mut().fermer_menu();
    }

    // ---- Le repli du chemin, dans le panneau d'un côté ----

    /// La largeur naturelle d'un segment, annoncée par Slint ; vrai si elle a changé.
    pub fn mesure_segment(&mut self, cote: Cote, i: usize, largeur: f32) -> bool {
        (self.rangee_mut(cote)).is_some_and(|r| r.mesure_segment(i, largeur))
    }

    /// La place du chemin, annoncée par Slint ; vrai si elle a changé.
    pub fn mesure_chemin(&mut self, cote: Cote, place: f32) -> bool {
        (self.rangee_mut(cote)).is_some_and(|r| r.mesure_chemin(place))
    }

    /// Replie le chemin selon ses dernières mesures ; vrai si son repli a changé.
    pub fn replier_chemin(&mut self, cote: Cote) -> bool {
        self.rangee_mut(cote).is_some_and(Rangee::replier_chemin)
    }
}
