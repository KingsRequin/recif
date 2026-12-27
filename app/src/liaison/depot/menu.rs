//! Le menu d'un dépôt de fichiers au bouton droit (R209) : « Déplacer ici », « Copier ici »,
//! puis « Annuler », ouvert au point du dépôt après le retour de `Drop` ; l'effet qu'aurait eu
//! le bouton gauche y est en gras. Il ne propose que ce que la source permet et qu'un dépôt
//! ici ne refuse pas. Il se ferme comme les autres menus d'actions ; sa fenêtre inactive (le
//! glissé venait d'une autre appli), il se garde : un clic hors de la fenêtre, Échap, ou une
//! minute sans réponse le ferment (R220). Fermé ainsi, il ne fait rien. Une source asynchrone
//! attend son choix.

use std::mem;
use std::path::PathBuf;
use std::time::Duration;

use recif_core::depot::EffetsDepot;
use recif_sys::depot::geste_ailleurs;
use recif_ui::{ActionUi, LigneAction};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::actions::chantier::{Depot, FinDeDepot, Origine, agir_au_chantier};
use crate::liaison::menus::GenreMenu;
use crate::liaison::{Liaison, agir};
use crate::{recents, vie};

/// La cadence à laquelle le menu, la fenêtre inactive, regarde si un geste vise ailleurs.
const SURVEILLANCE: Duration = Duration::from_millis(50);

/// Le temps qu'un menu de dépôt attend une réponse, sa fenêtre inactive, avant de se fermer
/// sans rien faire (R220).
const SANS_REPONSE: Duration = Duration::from_secs(60);

/// Le dépôt d'un glissé au bouton droit, tel que l'hôte le remet : son menu reste à ouvrir.
pub(in crate::liaison) struct Proposition {
    /// Voir `Depot::origine`.
    pub origine: Origine,
    pub sources: Vec<PathBuf>,
    pub dossier: PathBuf,
    /// L'effet en gras : celui du bouton gauche, ou le premier proposé.
    pub defaut: EffetsDepot,
    /// Ce que le menu propose, dans son ordre (`effets_proposes`).
    pub proposes: Vec<EffetsDepot>,
    /// Le point du dépôt, en pixels physiques du client.
    pub point: (i32, i32),
    pub fin: Option<FinDeDepot>,
    /// Voir `Depot::d_ailleurs`.
    pub d_ailleurs: bool,
}

/// Le dépôt que le menu ouvert propose. Choisi, il part au chantier ; le menu fermé autrement,
/// il n'a pas lieu, et sa source asynchrone apprend qu'il n'y avait rien à faire.
pub(in crate::liaison) struct DepotPropose {
    origine: Origine,
    sources: Vec<PathBuf>,
    dossier: PathBuf,
    /// Aucun autre effet ne se choisit.
    proposes: Vec<EffetsDepot>,
    fin: Option<FinDeDepot>,
    d_ailleurs: bool,
    /// Arrêtée avec le menu (ses minuteries partent avec lui).
    garde: Garde,
}

/// La garde du menu d'un dépôt, tant que sa fenêtre est inactive (R220) : Windows ne lui dit ni
/// un clic ailleurs ni Échap, et personne ne lui répondra peut-être. Elle guette l'un et
/// l'autre toutes les 50 ms, et ferme le menu après `delai` sans réponse. Elle s'arrête au
/// retour de la fenêtre et repart du début à son départ suivant : rien ne tourne fenêtre active.
#[derive(Default)]
struct Garde {
    guet: Timer,
    delai: Timer,
}

impl Garde {
    /// Part, si elle ne tourne pas déjà, pour le menu de la fenêtre `numero`.
    fn partir(&self, numero: u64, delai: Duration) {
        if self.guet.running() {
            return;
        }
        self.guet.start(TimerMode::Repeated, SURVEILLANCE, move || {
            agir(numero, Liaison::surveiller_le_menu_du_depot);
        });
        self.delai.start(TimerMode::SingleShot, delai, move || {
            agir(numero, Liaison::fermer_le_menu_du_depot);
        });
    }

    fn arreter(&self) {
        self.guet.stop();
        self.delai.stop();
    }
}

impl Drop for DepotPropose {
    fn drop(&mut self) {
        if let Some(fin) = self.fin.take() {
            fin.appeler(Some(EffetsDepot::AUCUN));
        }
    }
}

/// L'effet que choisit une ligne du menu d'un dépôt (`AUCUN` : « Annuler ») ; `None` pour une
/// autre action.
pub(in crate::liaison) fn effet_choisi(action: ActionUi) -> Option<EffetsDepot> {
    match action {
        ActionUi::DeplacerIci => Some(EffetsDepot::DEPLACEMENT),
        ActionUi::CopierIci => Some(EffetsDepot::COPIE),
        ActionUi::AbandonnerDepot => Some(EffetsDepot::AUCUN),
        _ => None,
    }
}

/// Les lignes du menu d'un dépôt : les effets proposés (le défaut en gras), un séparateur, et
/// « Annuler ».
pub(in crate::liaison) fn vues_du_depot(
    deplacer: bool,
    copier: bool,
    defaut: EffetsDepot,
) -> Vec<LigneAction> {
    let ligne = |action, libelle: &str, effet| LigneAction {
        action,
        libelle: libelle.into(),
        active: true,
        defaut: effet == defaut,
        ..LigneAction::default()
    };
    let mut lignes = Vec::new();
    if deplacer {
        lignes.push(ligne(
            ActionUi::DeplacerIci,
            "Déplacer ici",
            EffetsDepot::DEPLACEMENT,
        ));
    }
    if copier {
        lignes.push(ligne(ActionUi::CopierIci, "Copier ici", EffetsDepot::COPIE));
    }
    lignes.push(LigneAction {
        separateur: true,
        ..LigneAction::default()
    });
    lignes.push(LigneAction {
        defaut: false,
        ..ligne(ActionUi::AbandonnerDepot, "Annuler", EffetsDepot::AUCUN)
    });
    lignes
}

impl Liaison {
    /// Ouvre le menu du dépôt `proposition` à son point. Une boîte de confirmation ouverte
    /// entre-temps l'emporte : il n'a pas lieu.
    pub(in crate::liaison) fn proposer_le_depot(&mut self, proposition: Proposition) {
        let Proposition {
            origine,
            sources,
            dossier,
            defaut,
            proposes,
            point,
            fin,
            d_ailleurs,
        } = proposition;
        let genre = GenreMenu::Depot {
            deplacer: proposes.contains(&EffetsDepot::DEPLACEMENT),
            copier: proposes.contains(&EffetsDepot::COPIE),
            defaut,
        };
        let propose = DepotPropose {
            origine,
            sources,
            dossier,
            proposes,
            fin,
            d_ailleurs,
            garde: Garde::default(),
        };
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if self.boite.is_some() || propose.proposes.is_empty() {
            return;
        }
        let echelle = ui.window().scale_factor();
        let place = (point.0 as f32 / echelle, point.1 as f32 / echelle);
        self.ouvrir_menu(genre, place, place.1, Some(propose));
        self.garder_le_menu_du_depot();
    }

    /// La garde du menu d'un dépôt ouvert suit l'activité de la fenêtre : elle tourne tant
    /// qu'elle est inactive, et seulement alors.
    pub(in crate::liaison) fn garder_le_menu_du_depot(&self) {
        let Some(propose) = self.menu_actions.as_ref().and_then(|m| m.depot.as_ref()) else {
            return;
        };
        if self.inactive {
            propose.garde.partir(self.numero, SANS_REPONSE);
        } else {
            propose.garde.arreter();
        }
    }

    /// La fenêtre inactive, Windows ne lui dit ni un clic ailleurs ni Échap : le menu du dépôt
    /// les guette et se ferme.
    fn surveiller_le_menu_du_depot(&mut self) {
        if let Some(hwnd) = vie::hwnd_de(self.numero)
            && geste_ailleurs(hwnd)
        {
            self.fermer_menu_actions();
        }
    }

    /// Ferme le menu d'un dépôt s'il est ouvert : le dépôt n'a pas lieu, et sa source
    /// asynchrone apprend qu'il n'y avait rien à faire (la fin de Récif).
    pub(in crate::liaison) fn fermer_le_menu_du_depot(&mut self) {
        if self
            .menu_actions
            .as_ref()
            .is_some_and(|menu| menu.depot.is_some())
        {
            self.fermer_menu_actions();
        }
    }

    /// Une ligne du menu du dépôt : le menu se ferme, puis le dépôt part au chantier avec
    /// `effet` (derrière un renommage en cours de la fenêtre) ; « Annuler » ne fait rien.
    pub(in crate::liaison) fn choisir_au_depot(&mut self, effet: EffetsDepot) {
        let propose = self
            .menu_actions
            .as_mut()
            .and_then(|menu| menu.depot.take());
        self.fermer_menu_actions();
        let Some(mut propose) = propose else {
            return;
        };
        // « Annuler » n'est pas un effet proposé.
        if !propose.proposes.contains(&effet) {
            return;
        }
        let depot = Depot {
            origine: propose.origine,
            sources: mem::take(&mut propose.sources),
            dossier: mem::take(&mut propose.dossier),
            effet,
            fin: propose.fin.take(),
            apres_le_glisse: true,
            d_ailleurs: propose.d_ailleurs,
        };
        recents::noter_un_dossier(&depot.dossier);
        agir_au_chantier(move |c| c.deposer(depot));
    }
}
