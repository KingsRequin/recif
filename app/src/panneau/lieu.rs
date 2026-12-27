//! Le lieu où est un onglet : le dossier montré, sa recherche et son choix. Il va de lieu en lieu, et
//! son historique les retient ; le chemin du dossier et celui de son pas changent ensemble.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use recif_core::chemin;
use recif_core::historique::Lieu;
use recif_core::noms_suivis::Deplacements;
use recif_sys::liste::ErreurListe;

use super::Panneau;
use super::endroit::{Emplacement, GenreDEndroit};
use super::page::{dossier_de_l_utilisateur, lieu_qui_existe};
use super::resultats::Etat;

#[cfg(test)]
thread_local! {
    /// Combien de fois un lieu a été repris pour des déplacements (essais).
    pub(crate) static REPRIS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Le pas `lieu` d'un historique après des déplacements ; `None` si rien n'en change.
pub fn suivre_le_lieu(lieu: &Lieu, suivis: &Deplacements) -> Option<Lieu> {
    #[cfg(test)]
    REPRIS.set(REPRIS.get() + 1);
    lieu.deplace(suivis)
}

impl Panneau {
    /// Va à `chemin` (déjà normalisé) : un pas de plus dans l'historique, puis la lecture.
    /// Aller au dossier déjà montré, même autrement écrit (`e:\visuels`), le relit sans ajouter
    /// de pas, sauf depuis une recherche : ses résultats sont un autre lieu.
    #[cfg(test)]
    pub fn aller(&mut self, chemin: &Path) {
        self.aller_a(Lieu::sur(chemin.to_path_buf()));
    }

    /// Va à `lieu`, et y choisit ses éléments dès qu'ils apparaissent. Sans choix, il est celui d'où
    /// l'on vient quel qu'en soit le choix. Une page supprimée mène au dossier de l'utilisateur.
    pub fn aller_a(&mut self, lieu: Lieu) {
        let lieu = lieu_qui_existe(lieu);
        self.noter_le_lieu();
        let deja = self.historique.actuel().is_some_and(|actuel| {
            actuel.meme_endroit(&lieu)
                && actuel.recherche == lieu.recherche
                && (lieu.choix.is_empty() || actuel.choix == lieu.choix)
        });
        if deja {
            self.fermer_recherche();
            self.actualiser();
            // Le choix voulu a pu défiler hors de la vue.
            self.voir_curseur |= !lieu.choix.is_empty();
            return;
        }
        self.historique.aller(lieu.clone());
        self.ouvrir(lieu);
    }

    /// Où est l'élément choisi, s'il est seul et vient de résultats, hors du dossier montré, ou d'une
    /// page ou des Récents : son dossier, où il sera choisi (R1010). « Partout » ne montre aucun dossier.
    /// Un élément jeté n'est nulle part, et un élément distant est où l'on est.
    pub fn emplacement_du_choix(&self) -> Option<Lieu> {
        match self.genre() {
            GenreDEndroit::Dossier | GenreDEndroit::Page | GenreDEndroit::Recents => {}
            GenreDEndroit::Corbeille | GenreDEndroit::Ailleurs => return None,
        }
        if self.dossier().is_some() {
            self.resultats().filter(|r| r.actifs())?;
        }
        let contenu = self.contenu();
        let choisi = contenu.selection.seul_choisi(contenu.entrees())?;
        let entree = &contenu.entrees()[choisi];
        if self.dossier().is_some() {
            entree.sous_dossier()?;
        }
        Some(Lieu {
            choix: vec![entree.nom_seul().to_os_string()],
            ..Lieu::sur(chemin::parent(&self.chemin_de(&entree.nom)?)?)
        })
    }

    /// Recule d'un pas ; faux s'il n'y a rien avant.
    pub fn precedent(&mut self) -> bool {
        self.noter_le_lieu();
        let lieu = self.historique.precedent();
        lieu.map(|lieu| self.ouvrir(lieu)).is_some()
    }

    /// Avance d'un pas ; faux s'il n'y a rien après.
    pub fn suivant(&mut self) -> bool {
        self.noter_le_lieu();
        let lieu = self.historique.suivant();
        lieu.map(|lieu| self.ouvrir(lieu)).is_some()
    }

    /// Remonte au dossier parent et y choisit le dossier quitté, comme Windows ; faux à la
    /// racine, et sur une page.
    pub fn parent(&mut self) -> bool {
        if let Some(lieu) = self.parent_distant() {
            self.aller_a(lieu);
            return true;
        }
        let dossier = self.dossier_de_l_onglet();
        let Some((dossier, parent)) = dossier.and_then(|d| Some((d, chemin::parent(d)?))) else {
            return false;
        };
        let quitte = dossier.file_name().map(OsStr::to_os_string);
        self.aller_a(Lieu {
            choix: quitte.into_iter().collect(),
            ..Lieu::sur(parent)
        });
        true
    }

    /// Le pas actuel retient ce que l'onglet y cherche et y a choisi, avant qu'il en parte : ce qui
    /// devait s'y choisir, s'il n'est pas encore arrivé.
    fn noter_le_lieu(&mut self) {
        let Some(actuel) = self.historique.actuel() else {
            return;
        };
        let choix = if self.a_choisir.is_empty() {
            self.choix_garde()
        } else {
            self.a_choisir.clone()
        };
        let recherche = (self.resultats()).filter(|r| r.actifs());
        let lieu = Lieu {
            recherche: recherche.map(|r| r.recherche().clone()),
            choix,
            ..actuel.clone()
        };
        self.historique.remplacer_actuel(lieu);
    }

    /// `ancien` est devenu `nouveau` : voir [`Self::chemins_deplaces`].
    pub fn chemin_deplace(&mut self, ancien: &Path, nouveau: &Path) -> bool {
        self.chemins_deplaces(&Deplacements::de(&[(ancien.into(), nouveau.into())]))
    }

    /// Des éléments ont été renommés ou déplacés : l'emplacement et les pas de
    /// l'historique qui en sont, ou sont dessous, sont rebasés (comparés sans casse), et le
    /// dossier montré dont le chemin change (ne serait-ce que sa casse) se relit, sans geste :
    /// le renommage en cours reste ouvert (R166) ; endormi, il se relira au réveil. Vrai si changé.
    pub fn chemins_deplaces(&mut self, suivis: &Deplacements) -> bool {
        let pas = (self.historique).remplacer_les_pas(|lieu| suivre_le_lieu(lieu, suivis));
        let dossier = self.dossier_de_l_onglet();
        let Some(dossier) = dossier.and_then(|dossier| suivis.suivre_d_un_bloc(dossier)) else {
            return pas;
        };
        self.emplacement = Emplacement::Dossier(dossier);
        if !self.dort() {
            // Une demande porte son chemin.
            self.tailles.perimer();
            self.relire();
            // Les noms déjà rendus partent du dossier, où qu'il soit ; une demande, de son chemin.
            if self
                .resultats()
                .is_some_and(|r| !r.partout() && r.etat() != Etat::Finie)
            {
                self.demander();
            }
        }
        true
    }

    /// L'onglet neuf s'est ouvert sur le dossier de démarrage, qui n'est pas là : disparu, sur une clé absente ou un
    /// partage muet. Il montre celui de l'utilisateur à la place, et la page des réglages dit pourquoi (R2811). Déjà lu, il y
    /// reste (R2910). Demandé, il se dit (R2917). Faux s'il n'y a rien à quitter.
    pub(super) fn quitter_un_depart_perdu(&mut self, erreur: ErreurListe) -> bool {
        let absent = !matches!(erreur, ErreurListe::AccesRefuse | ErreurListe::Interne);
        let lieu = dossier_de_l_utilisateur();
        let ailleurs = self.dossier_de_l_onglet() != Some(&*lieu.chemin);
        if !absent || !ailleurs || !self.attend_le_demarrage() {
            return false;
        }
        self.historique.remplacer_actuel(lieu.clone());
        self.ouvrir(lieu);
        true
    }

    /// Le dossier montré s'écrit `chemin` : l'emplacement et le pas actuel le prennent, sans rien
    /// relire ; la recherche et le choix du pas restent.
    pub(super) fn corriger_le_chemin(&mut self, chemin: PathBuf) {
        let lieu = Lieu {
            chemin: chemin.clone(),
            ..self.historique.actuel().cloned().unwrap_or_default()
        };
        self.historique.remplacer_actuel(lieu);
        self.suivi.ecrire_le_dossier(&chemin);
        self.emplacement = Emplacement::Dossier(chemin);
    }
}
