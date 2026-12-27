//! La vue à plat d'un onglet : les fichiers du dossier montré et de tous ses sous-dossiers, nommés
//! par leur chemin depuis lui (R840 à R847). Elle finit quand l'onglet change de dossier.
//!
//! Ce que lui font les salves de la surveillance : [`salve`]. Deux relectures qu'elles demandent sont
//! espacées de [`ENTRE_DEUX_RELECTURES`] au moins ; un onglet caché ne se relit qu'à son retour.

mod destins;
mod salve;

pub(super) use destins::Emportes;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use recif_core::chemin::{CleDeChemin, meme_chemin};
use recif_sys::liste::BilanAPlat;
use slint::{Timer, TimerMode};

use super::Panneau;
use super::composition::Apport;
use crate::ouvriers::Lecture;
#[cfg(test)]
pub(super) use destins::REGARDS;

const ENTRE_DEUX_RELECTURES: Duration = Duration::from_secs(2);
/// Au plus : une lecture coupée par la veille du PC paraît durer des heures.
const AU_PLUS: Duration = Duration::from_secs(60);

/// L'état d'une vue à plat.
#[derive(Default)]
pub(super) struct APlat {
    /// Celui de la dernière lecture finie, tenu à jour par les salves.
    bilan: Option<BilanAPlat>,
    /// La fin de cette lecture, et combien elle a duré.
    derniere_lecture: Option<Instant>,
    duree: Duration,
    /// Une relecture attend son heure ; `minuterie` n'est armée qu'alors.
    a_relire: bool,
    /// Cette heure est passée pendant que l'onglet était caché : il se relira à son retour.
    en_retard: bool,
    minuterie: Timer,
}

/// Combien attendre avant de relire, `depuis` la fin d'une lecture qui a pris `duree` : autant, entre
/// [`ENTRE_DEUX_RELECTURES`] et [`AU_PLUS`].
pub(super) fn attente(depuis: Duration, duree: Duration) -> Duration {
    duree
        .clamp(ENTRE_DEUX_RELECTURES, AU_PLUS)
        .saturating_sub(depuis)
}

impl APlat {
    /// Une lecture part, ou plus rien ne se lira : la relecture attendue n'a plus lieu d'être.
    pub(super) fn ne_plus_relire(&mut self) {
        self.a_relire = false;
        self.en_retard = false;
        self.minuterie.stop();
    }

    /// Une lecture finit, après `duree`.
    pub(super) fn lu(&mut self, bilan: Option<BilanAPlat>, duree: Duration) {
        self.bilan = bilan;
        self.duree = duree;
        self.derniere_lecture = Some(Instant::now());
    }
}

/// Le nom qu'aurait un élément dans la liste.
enum NomCherche {
    Sur(OsString),
    /// Seulement si la liste le montre, écrit comme elle.
    SiMontre(PathBuf),
}

impl Panneau {
    pub fn a_plat(&self) -> bool {
        self.a_plat.is_some()
    }

    /// Ce que la dernière lecture à plat a donné ; `None` hors d'une vue à plat, ou avant sa fin.
    pub fn bilan_a_plat(&self) -> Option<&BilanAPlat> {
        self.a_plat.as_ref()?.bilan.as_ref()
    }

    /// Le nom qu'a chacun de ces éléments dans la liste, montré ou non : le sien dans le dossier montré ; à
    /// plat, son chemin depuis lui. Rien pour ceux qui sont ailleurs. Un résultat venu d'ailleurs que du
    /// dossier même n'a de nom que montré : rien ne dit qu'il arrivera.
    pub fn noms_ici(&self, chemins: &[PathBuf]) -> Vec<OsString> {
        let noms = chemins.iter().filter_map(|chemin| self.nom_cherche(chemin));
        let noms: Vec<NomCherche> = noms.collect();
        let montres = self.montres_parmi(&noms);
        (noms.into_iter())
            .filter_map(|nom| match nom {
                NomCherche::Sur(nom) => Some(nom),
                NomCherche::SiMontre(nom) => montres.get(&CleDeChemin::de(nom)).cloned(),
            })
            .collect()
    }

    fn nom_cherche(&self, chemin: &Path) -> Option<NomCherche> {
        let Some(ici) = self.dossier() else {
            return Some(NomCherche::SiMontre(chemin.to_path_buf()));
        };
        let dossiers = chemin.ancestors().skip(1);
        let dessous = (dossiers.enumerate())
            .find(|(_, dossier)| meme_chemin(dossier, ici))?
            .0;
        let mut nom: Vec<_> = chemin.components().rev().take(dessous + 1).collect();
        nom.reverse();
        let nom = nom.iter().collect::<PathBuf>();
        Some(match dessous > 0 && !self.a_plat() {
            true => NomCherche::SiMontre(nom),
            false => NomCherche::Sur(nom.into_os_string()),
        })
    }

    /// Les noms de la liste qui s'écrivent comme l'un de `noms`, à la casse près. La liste ne se parcourt
    /// qu'une fois.
    fn montres_parmi(&self, noms: &[NomCherche]) -> HashMap<CleDeChemin, OsString> {
        // Bâtir la clé d'un chemin coûte bien plus que lire sa longueur.
        let longueurs: HashSet<usize> = (noms.iter())
            .filter_map(|nom| match nom {
                NomCherche::Sur(_) => None,
                NomCherche::SiMontre(nom) => Some(nom.as_os_str().len()),
            })
            .collect();
        let mut montres = HashMap::new();
        if longueurs.is_empty() {
            return montres;
        }
        #[cfg(test)]
        super::tests::PARCOURS.set(super::tests::PARCOURS.get() + 1);
        for entree in self.contenu().entrees() {
            if longueurs.contains(&entree.nom.len()) {
                let cle = CleDeChemin::de(&entree.nom);
                montres.entry(cle).or_insert_with(|| entree.nom.clone());
            }
        }
        montres
    }

    #[cfg(test)]
    pub fn nom_ici(&self, chemin: &Path) -> Option<OsString> {
        self.noms_ici(&[chemin.to_path_buf()]).pop()
    }

    /// Met le dossier montré à plat, ou l'en sort : il se lit, la recherche reste, et le choix aussi
    /// pour les fichiers que les deux vues montrent, ceux du dossier même. Le renommage en cours se
    /// ferme (la liaison l'a validé avant). Seul un dossier a des sous-dossiers.
    pub fn mettre_a_plat(&mut self, a_plat: bool) {
        if self.a_plat() == a_plat || self.dossier_de_l_onglet().is_none() {
            return;
        }
        self.noter_un_geste();
        self.a_plat = a_plat.then(APlat::default);
        // Une confirmation ou un avis d'avant parlait d'une autre liste.
        self.ouvertures += 1;
        self.renommage = None;
        self.erreur = None;
        self.sommeil.oublier();
        self.tailles.oublier();
        let gardes = {
            let contenu = self.contenu.borrow();
            let choisies = contenu.selection.choisies(contenu.entrees());
            let gardees = choisies.filter(|e| !e.est_dossier && e.sous_dossier().is_none());
            gardees.map(|e| e.nom.clone()).collect()
        };
        if let Some(resultats) = self.resultats.as_mut().filter(|r| !r.partout()) {
            // La liste se refait plus bas.
            let _ = resultats.vider();
        }
        self.contenu.borrow_mut().recommencer();
        self.composer(Apport::Dossier(Vec::new()));
        // « Partout » n'est pas du dossier : ses résultats se remontrent.
        self.composer(Apport::Recherche);
        self.a_choisir = gardes;
        self.lire(false, true);
        self.liste_changee();
        self.demander();
    }

    /// Fait relire la vue à plat, une seule fois quoi qu'on le demande, et pas avant
    /// [`ENTRE_DEUX_RELECTURES`] depuis la dernière lecture, ni moins qu'elle n'a duré, une minute au plus
    /// ([`Lecture::RelireAPlat`]) : un gros dossier où tout bouge se lirait sans arrêt.
    pub(super) fn relire_a_plat_bientot(&mut self) {
        let Some(a_plat) = self.a_plat.as_mut().filter(|a_plat| !a_plat.a_relire) else {
            return;
        };
        a_plat.a_relire = true;
        let depuis = a_plat.derniere_lecture.map(|lue| lue.elapsed());
        let attente = attente(depuis.unwrap_or_default(), a_plat.duree);
        let (retour, generation) = (self.retour.clone(), self.generation);
        a_plat
            .minuterie
            .start(TimerMode::SingleShot, attente, move || {
                retour(Lecture::RelireAPlat { generation });
            });
    }

    #[cfg(test)]
    pub fn relecture_attendue(&self) -> bool {
        self.a_plat.as_ref().is_some_and(|a_plat| a_plat.a_relire)
    }

    /// L'heure de la relecture attendue est venue.
    pub(super) fn relire_a_plat(&mut self) {
        if self.a_plat.as_ref().is_some_and(|a_plat| a_plat.a_relire) {
            self.relire_pour_la_surveillance();
        }
    }

    /// Cette heure est venue pendant que l'onglet est caché : rien ne se lit avant son retour
    /// ([`Self::rattraper_la_relecture`]).
    pub fn relire_au_retour(&mut self, generation: u64) {
        if let Some(a_plat) = self
            .a_plat
            .as_mut()
            .filter(|_| generation == self.generation)
        {
            a_plat.en_retard = a_plat.a_relire;
        }
    }

    /// L'onglet se montre : la relecture dont l'heure est passée se fait.
    pub fn rattraper_la_relecture(&mut self) {
        if self.a_plat.as_ref().is_some_and(|a_plat| a_plat.en_retard) {
            self.relire_a_plat();
        }
    }

    /// Longue à lire, une vue à plat encore vide (un réveil) montre ses lots à mesure, à travers sa
    /// recherche : vrai si c'est le cas, la liste prête à les recevoir.
    pub(super) fn se_relit_a_mesure(&mut self) -> bool {
        let a_mesure = self.a_plat() && self.dans_le_dossier(<[_]>::is_empty);
        if a_mesure {
            self.composer(Apport::Dossier(Vec::new()));
        }
        a_mesure
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_longue_lecture_laisse_reposer_le_disque_autant_qu_elle_a_dure() {
        let secondes = Duration::from_secs;
        let attendre = |depuis, duree| attente(secondes(depuis), secondes(duree)).as_secs();
        assert_eq!(attendre(0, 0), 2);
        assert_eq!(attendre(0, 30), 30);
        assert_eq!(attendre(12, 30), 18);
        assert_eq!(attendre(1, 1), 1);
        assert_eq!(attendre(40, 30), 0);
        // Le PC s'est mis en veille au milieu.
        assert_eq!(attendre(0, 8 * 3600), 60);
    }
}
