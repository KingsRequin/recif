//! Les Récents (R1406) : l'historique de Récif, un seul exemplaire pour toutes les fenêtres, sur le fil de
//! l'interface. Lu au lancement dans `recents.json`, chaque changement part aussitôt à son [`Ecrivain`]. Sans
//! [`charger`] (un essai, le rendu hors écran, un mode d'essai), rien n'y entre et rien ne s'écrit.
//!
//! Aucun chemin d'ici ne va au journal, même en `debug` : des nombres seulement.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use recif_core::chemin::rebaser;
use recif_core::corbeille;
use recif_core::noms_suivis::Deplacements;
use recif_core::pages::Constat;
use recif_core::recents::{Lecture, Recent, Recents, Retrait, lire};
use recif_core::stockage::{copies, ecrire_json, effacer_les_copies, mettre_de_cote};

use crate::ecrivain::Ecrivain;
use crate::incidents::sur_la_boucle;
use crate::journal;
use crate::vie::relais;

/// À faux, Récif n'a pas d'historique : ni entrée dans la barre latérale, ni fichier.
pub const HISTORIQUE: bool = true;

/// Le temps passé dans un dossier avant qu'il n'y entre.
pub const SEJOUR: Duration = Duration::from_secs(3);

const EN_PANNE: &str = "L'historique n'a pas pu être enregistré : un autre programme tient son fichier, ou le disque refuse. Récif réessaiera au prochain changement.";
const PAS_EFFACE: &str = "L'historique est vidé ici, mais son fichier n'a pas encore pu l'être : un autre programme le tient. Récif réessaiera au prochain changement, et en se fermant.";

struct Tenus {
    recents: Recents,
    ecrivain: Ecrivain<Recents>,
    /// Quelque chose peut y entrer.
    actif: bool,
    /// Le fichier existe, mais ne s'est pas laissé lire.
    illisible: bool,
    /// Le disque garde peut-être des chemins que l'historique n'a pas : une copie de son fichier, un fichier mal
    /// lu, ou un effacement manqué.
    restes: bool,
    /// Le dernier effacement que le disque a suivi, d'après [`Recents::effacements`].
    efface: u64,
    /// Rien de ce qui est dans ces dossiers n'y entre.
    exclus: Vec<PathBuf>,
}

/// Quand un geste a été demandé : ce qui aboutit après un effacement ne revient pas dans l'historique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment(u64);

thread_local! {
    static TENUS: RefCell<Tenus> = RefCell::new(Tenus::aucuns());
}

impl Tenus {
    fn aucuns() -> Self {
        Self {
            recents: Recents::default(),
            ecrivain: Ecrivain::aucun(),
            actif: false,
            illisible: false,
            restes: false,
            efface: 0,
            exclus: Vec::new(),
        }
    }

    /// Lit `chemin` et démarre son écrivain.
    fn lus(chemin: PathBuf, exclus: Vec<PathBuf>) -> Self {
        let Lecture { recents, constat } = lire(&chemin);
        if let Some(texte) = a_dire(&constat) {
            journal::avertissement(texte);
        }
        let illisible = matches!(constat, Constat::Illisible(_));
        let mal_lu = !matches!(constat, Constat::Bon);
        let ecrit = match constat {
            Constat::Bon => true,
            Constat::PlusRecent(_) | Constat::Illisible(_) => false,
            Constat::Pertes(_) | Constat::Abime => mettre_de_cote(&chemin)
                .inspect_err(|e| {
                    journal::avertissement(format_args!(
                        "Le fichier de l'historique n'a pas pu être mis de côté : {e} ; il ne sera pas \
                         réécrit avant la prochaine session"
                    ));
                })
                .is_ok(),
        };
        let restes = mal_lu || copies(&chemin).is_ok_and(|copies| !copies.is_empty());
        let ecrire = ecriture(chemin, ecrit);
        Self {
            ecrivain: Ecrivain::avec("l'historique", recents.clone(), ecrire, dire_la_panne),
            recents,
            actif: true,
            illisible,
            restes,
            efface: 0,
            exclus,
        }
    }

    /// Fait `f` sur l'historique ; s'il change, il s'écrit. Rend s'il a changé.
    fn changer<R>(&mut self, f: impl FnOnce(&mut Recents) -> R) -> (R, bool) {
        let avant = self.recents.clone();
        let rendu = f(&mut self.recents);
        let change = self.recents != avant;
        if change {
            self.ecrivain.ecrire(&self.recents);
        }
        (rendu, change)
    }

    fn accepte(&self, chemin: &Path) -> bool {
        let dans = |dossier: &PathBuf| rebaser(chemin, dossier, Path::new("")).is_some();
        chemin.is_absolute() && !corbeille::passe_par_elle(chemin) && !self.exclus.iter().any(dans)
    }
}

/// Ce que fait l'écrivain, sur son fil. Un effacement vaut même pour un fichier qui ne devait pas se réécrire,
/// et emporte ses copies : elles gardent des chemins. En erreur, tout est à refaire.
fn ecriture(
    chemin: PathBuf,
    mut ecrit: bool,
) -> impl FnMut(&Recents) -> io::Result<()> + Send + 'static {
    let mut effacements = 0;
    move |recents| {
        let efface = recents.effacements() != effacements;
        if ecrit || efface {
            ecrire_json(&chemin, recents)?;
        }
        if efface {
            effacer_les_copies(&chemin)?;
            effacements = recents.effacements();
            ecrit = true;
            sur_la_boucle(
                || "l'effacement de l'historique",
                move || {
                    dire_les_restes(|tenus| {
                        tenus.efface = effacements;
                        tenus.recents.effacements() != effacements
                    });
                },
            );
        }
        Ok(())
    }
}

/// Retient s'il reste, d'après `f`, des chemins à effacer du disque ; chaque fenêtre le propose, ou plus.
fn dire_les_restes(f: impl FnOnce(&mut Tenus) -> bool) {
    TENUS.with_borrow_mut(|tenus| tenus.restes = f(tenus));
    relais::recents_changes();
}

/// Ce que le journal dit du fichier lu : jamais ce qu'il contient.
fn a_dire(constat: &Constat) -> Option<String> {
    Some(match constat {
        Constat::Bon => return None,
        Constat::Pertes(nombre) => {
            format!("Lignes illisibles dans l'historique, écartées : {nombre} ; le reste est gardé")
        }
        Constat::Abime => "Le fichier de l'historique est abîmé : il repart vide".to_owned(),
        Constat::PlusRecent(version) => format!(
            "Le fichier de l'historique vient d'un Récif plus récent (version {version}) : il se montre, \
             mais ce qui y change ne sera pas retenu"
        ),
        Constat::Illisible(e) => format!(
            "Le fichier de l'historique ne se laisse pas lire : {e} ; il ne sera pas réécrit avant la \
             prochaine session"
        ),
    })
}

/// L'écrivain renonce, de son fil : aucun geste n'attend sa réponse.
fn dire_la_panne() {
    sur_la_boucle(
        || "l'avis de l'historique",
        || {
            dire_les_restes(|tenus| tenus.restes || tenus.recents.effacements() != tenus.efface);
            relais::dire(if avec(Recents::est_vide) {
                PAS_EFFACE
            } else {
                EN_PANNE
            })
        },
    );
}

/// Lit l'historique dans `chemin` et démarre son écrivain, si `voulu` ([`HISTORIQUE`], dans la seule instance).
/// À lire avant la boucle de Slint, puis à [`lacher`] après elle.
pub fn charger(chemin: Option<PathBuf>, voulu: bool) {
    charger_sans(chemin, voulu, dossiers_temporaires());
}

fn charger_sans(chemin: Option<PathBuf>, voulu: bool, exclus: Vec<PathBuf>) {
    if let Some(chemin) = chemin.filter(|_| voulu) {
        TENUS.set(Tenus::lus(chemin, exclus));
    }
}

/// Ceux où les programmes, et les essais de Récif, posent ce qui ne dure pas.
fn dossiers_temporaires() -> Vec<PathBuf> {
    let sous = |variable: &str| Some(PathBuf::from(std::env::var_os(variable)?).join("Temp"));
    let connus = ["LOCALAPPDATA", "SystemRoot"].into_iter().filter_map(sous);
    connus.chain([std::env::temp_dir()]).collect()
}

/// Lit l'historique, tel qu'il se montre.
pub fn avec<R>(f: impl FnOnce(&Recents) -> R) -> R {
    TENUS.with_borrow(|tenus| f(&tenus.recents))
}

/// Le fichier de l'historique n'a pas pu se lire, et rien n'y est encore entré.
pub fn est_illisible() -> bool {
    TENUS.with_borrow(|tenus| tenus.illisible && tenus.recents.est_vide())
}

/// Il y a de quoi effacer, ici ou sur le disque.
pub fn reste_a_effacer() -> bool {
    TENUS.with_borrow(|tenus| tenus.restes || !tenus.recents.est_vide())
}

/// Fait `f` sur l'historique ; ce qui a changé s'écrit, et chaque fenêtre le montre.
fn changer<R>(f: impl FnOnce(&mut Recents) -> R) -> R {
    let (rendu, change) = TENUS.with_borrow_mut(|tenus| tenus.changer(f));
    if change {
        relais::recents_changes();
    }
    rendu
}

/// Quelque chose peut entrer dans l'historique.
pub fn est_actif() -> bool {
    TENUS.with_borrow(|tenus| tenus.actif)
}

/// À prendre quand le geste se demande, et à rendre à [`noter`] quand il aboutit.
pub fn maintenant() -> Moment {
    Moment(avec(Recents::effacements))
}

/// Cet élément vient de s'ouvrir, ou de servir, d'après un geste demandé à ce `moment`.
pub fn noter(moment: Moment, chemin: &Path, est_dossier: bool) {
    let accepte = TENUS.with_borrow(|tenus| {
        tenus.actif && moment.0 == tenus.recents.effacements() && tenus.accepte(chemin)
    });
    if accepte {
        changer(|recents| recents.noter(chemin, est_dossier, heure()));
        journal::debug(format_args!(
            "L'historique retient un {} de plus",
            if est_dossier { "dossier" } else { "fichier" }
        ));
    }
}

/// On vient d'agir dans ce dossier.
pub fn noter_un_dossier(dossier: &Path) {
    noter(maintenant(), dossier, true);
}

/// Retire ces lignes de l'historique, sans toucher aux éléments ; `None` si aucune n'y était.
pub fn retirer(chemins: &[PathBuf]) -> Option<Retrait> {
    changer(|recents| recents.retirer(chemins))
}

/// Voir [`Recents::rendre`].
pub fn rendre(retrait: Retrait) -> bool {
    changer(|recents| recents.rendre(retrait))
}

/// Vide l'historique et son fichier, et supprime les copies du fichier. Sans retour.
pub fn effacer_tout() {
    let nombre = avec(|recents| recents.elements().len());
    changer(Recents::effacer_tout);
    journal::info(format_args!("L'historique est effacé : {nombre} éléments"));
}

/// Récif a renommé ou déplacé des éléments (R234) : ceux de l'historique suivent.
pub fn chemins_deplaces(suivis: &Deplacements) {
    changer(|recents| recents.suivre(suivis));
}

/// Attend au plus `limite` que l'historique soit écrit ; faux s'il ne l'est pas.
pub fn vider(limite: Duration) -> bool {
    TENUS.with_borrow(|tenus| tenus.ecrivain.vider(limite))
}

/// Récif s'arrête : attend la dernière écriture, retentée si le fichier était tenu.
pub fn lacher() {
    let tenus = TENUS.replace(Tenus::aucuns());
    tenus.ecrivain.ecrire(&tenus.recents);
}

#[cfg(test)]
thread_local! {
    static HEURE: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// Sur ce fil, il sera cette heure-là, en millisecondes Unix UTC.
#[cfg(test)]
pub fn fixer_l_heure(ms: i64) {
    HEURE.set(Some(ms));
}

/// L'heure qu'il est, en millisecondes Unix.
pub fn heure() -> i64 {
    #[cfg(test)]
    if let Some(ms) = HEURE.get() {
        return ms;
    }
    let depuis_1970 = SystemTime::now().duration_since(UNIX_EPOCH);
    depuis_1970.map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// L'historique d'un essai, dans `chemin` ; `exclus` remplace les dossiers temporaires, où l'essai vit.
#[cfg(test)]
pub fn charger_pour_un_essai(chemin: PathBuf, exclus: Vec<PathBuf>) {
    charger_sans(Some(chemin), true, exclus);
}

/// L'historique que montre un rendu ou un essai : rien ne le retient, et rien n'y entre.
pub fn poser(recents: Vec<Recent>) {
    TENUS.set(Tenus {
        recents: Recents::de(recents),
        ..Tenus::aucuns()
    });
}

#[cfg(test)]
mod tests;
