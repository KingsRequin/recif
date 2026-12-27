//! Ce qu'une fenêtre attend encore de ses ouvriers : le rendu hors écran et l'essai de fluidité
//! attendent qu'elle soit au repos, et disent ce qui la retient sinon.

use std::path::{Path, PathBuf};

use recif_core::disposition::Cote;
use recif_core::distant::{Ailleurs, Hote};
use recif_ui::LigneUi;

use super::docker::gestes::une_action_finira;
use super::{FENETRES, outils};
use crate::exterieur::{self, Exterieur};
use crate::panneau::{GenreDEndroit, Panneau};

/// Les vignettes encore attendues par la liste de la fenêtre `numero` (essai de fluidité) ;
/// `None` si elle n'existe plus ou qu'elle travaille.
pub fn images_en_attente(numero: u64) -> Option<usize> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    let vues = liaison.vues.iter().flatten();
    Some(vues.map(|vue| vue.liste.images_en_attente()).sum())
}

/// Les lignes du panneau actif de la fenêtre `numero`, une par élément du dossier, vu ou non ; aucune
/// si elle n'existe plus ou qu'elle travaille.
pub fn lignes_du_panneau_actif(numero: u64) -> Vec<LigneUi> {
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero)) else {
        return Vec::new();
    };
    let Ok(liaison) = partage.try_borrow() else {
        return Vec::new();
    };
    let vue = liaison.vue(liaison.nav.actif());
    vue.map_or_else(Vec::new, |vue| vue.liste.lignes())
}

/// Le rang du chemin réel, même si le scénario montre un autre chemin à l'écran.
pub(crate) fn rang_du_chemin(numero: u64, chemin: &Path) -> Option<i32> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    let panneau = liaison.nav.panneau();
    let contenu = panneau.contenu();
    let mut entrees = contenu.entrees().iter();
    let rang = entrees.position(|e| panneau.chemin_de(&e.nom).as_deref() == Some(chemin))?;
    i32::try_from(rang).ok()
}

/// Vrai si le dossier montré par le panneau actif de la fenêtre `numero` ne se lit pas ; `None` si elle
/// n'existe plus ou qu'elle travaille.
pub fn dossier_en_erreur(numero: u64) -> Option<bool> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    Some(liaison.nav.panneau().erreur.is_some())
}

/// Le nombre d'éléments que place la liste du premier panneau de la fenêtre `numero` (essai de
/// fluidité).
pub fn elements_places(numero: u64) -> usize {
    let nombre = || {
        let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
        let liaison = partage.try_borrow().ok()?;
        Some(liaison.vue(Cote::Premier)?.liste.grille().nombre())
    };
    nombre().unwrap_or(0)
}

/// Le nombre d'éléments que place la liste de chaque panneau de la fenêtre `numero`, zéro pour un panneau
/// fermé (essai d'un gros lot) ; `None` si elle n'existe plus ou qu'elle travaille.
pub fn places_par_panneau(numero: u64) -> Option<[usize; 2]> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    let places = |cote| (liaison.vue(cote)).map_or(0, |vue| vue.liste.grille().nombre());
    Some(Cote::TOUS.map(places))
}

/// Ce que montre une page (essai d'une page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageVue {
    pub fiches: usize,
    /// Celles dont le disque n'a pas répondu.
    pub muettes: usize,
    /// Il lui manque un relevé des jeux, ce qu'un disque dit d'une fiche, vue ou non, ou l'image d'une cellule qui
    /// se voit. Celles de la marge, sous l'écran, n'y comptent pas : seul [`au_repos`] les attend.
    pub attend: bool,
}

/// La page du panneau actif de la fenêtre `numero`, sans fiches s'il montre un dossier ; `None` si elle
/// n'existe plus ou qu'elle travaille.
pub fn page_vue(numero: u64) -> Option<PageVue> {
    let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
    let liaison = partage.try_borrow().ok()?;
    let panneau = liaison.nav.panneau();
    let contenu = panneau.contenu();
    let entrees = contenu.entrees().iter();
    let etats: Vec<_> = (entrees.filter_map(|e| contenu.fiche(&e.nom)))
        .map(|fiche| fiche.etat)
        .collect();
    let vue = liaison.vue(liaison.nav.actif());
    let images = vue.is_some_and(|vue| vue.liste.attend_une_image_visible());
    Some(PageVue {
        fiches: etats.len(),
        muettes: (etats.iter())
            .filter(|etat| etat.attend_son_disque())
            .count(),
        attend: images || panneau.verifie_encore(),
    })
}

/// Jusqu'où peut défiler la liste du panneau actif de la fenêtre `numero`, en pixels logiques.
pub fn course_de_la_liste(numero: u64) -> f32 {
    let course = || {
        let partage = FENETRES.with(|r| r.borrow().trouver(numero))?;
        let (grille, hauteur) = partage.try_borrow().ok()?.rangees();
        Some(grille.borner(f32::MAX, hauteur))
    };
    course().unwrap_or(0.0)
}

/// Vrai si la fenêtre `numero` n'attend plus rien de ses ouvriers : aucune lecture de dossier
/// ni de sous-dossiers en cours, aucune recherche, aucune image, aucun compte ni type en attente, aucune lecture
/// de l'aperçu ni recherche d'un lien, et la barre latérale sans lecture de disques ni d'espace
/// en attente. Une fenêtre qui n'existe plus est au repos ; une fenêtre qui travaille ne l'est
/// pas.
pub fn au_repos(numero: u64) -> bool {
    attentes(numero).is_empty()
}

/// Vrai si une lecture du panneau finira d'elle-même : un essai ne retient pas la sienne.
fn finira_de_lire(panneau: &Panneau) -> bool {
    let retenu =
        |dossier| exterieur::avec(|e| e.feu_vert(dossier)).is_some_and(|feu| feu.retient());
    let finit = match panneau.genre() {
        GenreDEndroit::Dossier => !panneau.dossier_de_l_onglet().is_some_and(retenu),
        // Une page attend un fichier que personne n'a promis : rien ne dit quand elle finira. Les Récents, lus au
        // lancement, n'attendent rien.
        GenreDEndroit::Page | GenreDEndroit::Recents => false,
        GenreDEndroit::Ailleurs => !son_hote_se_tait(panneau),
        GenreDEndroit::Corbeille => !panneau.bilan_de_la_corbeille().is_some_and(|bilan| {
            let muet = |e: &Exterieur, volume: &PathBuf| {
                (e.fictif()).is_some_and(|f| f.fausse_corbeille.se_tait(volume))
            };
            let attendus = &bilan.attendus;
            !attendus.is_empty() && exterieur::avec(|e| attendus.iter().all(|v| muet(e, v)))
        }),
    };
    panneau.lit_encore() && finit
}

/// Vrai si un essai fait taire l'hôte où est l'onglet : rien n'en viendra.
fn son_hote_se_tait(panneau: &Panneau) -> bool {
    let hote = panneau.ailleurs().and_then(Ailleurs::hote);
    let muet = |hote: &Hote| exterieur::avec(|e| e.fictif().is_some_and(|f| f.lieux.se_tait(hote)));
    hote.as_ref().is_some_and(muet)
}

/// Vrai si une recherche du panneau finira d'elle-même : un essai ne retient pas la sienne.
fn finira_de_chercher(panneau: &Panneau) -> bool {
    let retenue = |e: &Exterieur| e.fictif().is_some_and(|f| f.retenir_les_recherches.get());
    panneau.cherche_encore() && !exterieur::avec(retenue)
}

/// De même pour les tailles de ses dossiers.
fn finira_de_mesurer(panneau: &Panneau) -> bool {
    let retenues = |e: &Exterieur| e.fictif().is_some_and(|f| f.retenir_les_tailles.get());
    panneau.mesure_encore() && !exterieur::avec(retenues)
}

/// Ce que la fenêtre `numero` attend encore (voir [`au_repos`]).
fn attentes(numero: u64) -> Vec<&'static str> {
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero)) else {
        return Vec::new();
    };
    let Ok(liaison) = partage.try_borrow() else {
        return vec!["la fenêtre travaille"];
    };
    let mut attentes = Vec::new();
    if liaison.nav.tous_les_panneaux().any(finira_de_lire) {
        attentes.push("lecture d'un dossier");
    }
    let place = |p: &Panneau| p.attend_la_place() && !son_hote_se_tait(p);
    if liaison.nav.tous_les_panneaux().any(place) {
        attentes.push("place d'un hôte distant");
    }
    let hote_muet = liaison.nav.tous_les_panneaux().any(son_hote_se_tait);
    if liaison.preparations.en_cours() && liaison.boite.is_none() && !hote_muet {
        attentes.push("ce qu'un geste vers un lieu distant attend");
    }
    if liaison.nav.tous_les_panneaux().any(finira_de_chercher) {
        attentes.push("recherche par Everything");
    }
    if liaison.nav.tous_les_panneaux().any(finira_de_mesurer) {
        attentes.push("taille des dossiers");
    }
    if liaison.nav.menu().is_some_and(|m| m.destinations.is_none()) {
        attentes.push("lecture des sous-dossiers");
    }
    for vue in liaison.vues.iter().flatten() {
        attentes.extend(vue.liste.attentes());
    }
    attentes.extend(liaison.apercu.attentes());
    if liaison.panneau_apercu.cherche_un_lien() {
        attentes.push("recherche de la cible d'un lien");
    }
    if liaison.panneau_apercu.attend_un_hote() && !hote_muet {
        attentes.push("aperçu d'un élément distant");
    }
    attentes.extend(liaison.barre.attentes());
    if liaison.une_question_viendra() {
        attentes.push("conteneurs relus avant une question");
    }
    if une_action_finira() {
        attentes.push("action sur Docker");
    }
    if liaison.compare_encore() {
        attentes.push("comparaison des deux dossiers");
    }
    attentes.extend(outils::attentes(&liaison));
    attentes
}

/// Ce qui empêche la fenêtre `numero` d'être au repos, avec les fichiers et dossiers attendus :
/// l'erreur d'un rendu bloqué.
pub fn ce_qui_la_retient(numero: u64) -> String {
    let attentes = attentes(numero).join(", ");
    format!("{attentes} ({})", chemins_attendus(numero).join(", "))
}

/// Les fichiers et dossiers que la fenêtre `numero` attend encore : ceux des dossiers en lecture,
/// des listes et de l'aperçu.
fn chemins_attendus(numero: u64) -> Vec<String> {
    let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero)) else {
        return Vec::new();
    };
    let Ok(liaison) = partage.try_borrow() else {
        return Vec::new();
    };
    let lus = liaison.nav.tous_les_panneaux().filter(|p| p.lit_encore());
    let lus = lus.filter_map(|p| Some(p.dossier_de_l_onglet()?.display().to_string()));
    let mut chemins: Vec<String> = lus.collect();
    for vue in liaison.vues.iter().flatten() {
        chemins.extend(vue.liste.chemins_attendus());
    }
    let apercu = liaison.apercu.chemins_attendus();
    chemins.extend(apercu.iter().map(|c| c.display().to_string()));
    chemins
}
