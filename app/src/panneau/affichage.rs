//! L'affichage d'un onglet : sa vue et son tri. Il part de ce que son dossier retient, et ce que
//! l'utilisateur y règle, le dossier le retient (`crate::vues`, R807 à R810). « Partout » a le sien, que
//! personne ne retient (R1007).

use std::collections::HashSet;
use std::path::Path;

use recif_core::entree::{Entree, attr};
use recif_core::groupes::Jour;
use recif_core::pages::LieuSansPage;
use recif_core::tri::{Colonne, Tri, trier};
use recif_core::vues::{Affichage, Vue};
use recif_sys::surveillance::Changement;

use super::en_place::EnPlace;
use super::{Panneau, Resultats};
use crate::caches;
use crate::jour;
use crate::{pages, reglages, vues};

impl Panneau {
    /// Ce que montre l'onglet : l'affichage de son dossier, ou celui de « Partout ».
    pub fn affichage(&self) -> Affichage {
        self.affichage_de_partout().unwrap_or(self.du_dossier)
    }

    fn affichage_de_partout(&self) -> Option<Affichage> {
        let partout = self.resultats.as_ref().filter(|r| r.partout())?;
        Some(partout.affichage_de_partout())
    }

    pub fn vue(&self) -> Vue {
        self.affichage().vue
    }

    pub fn tri(&self) -> Tri {
        self.affichage().tri
    }

    /// L'ordre de la liste : celui du tri, étage par étage quand la recherche en montre. Une page, la
    /// corbeille et les Récents gardent le leur, même filtrés.
    pub fn tri_montre(&self) -> Tri {
        let etages = self.resultats().is_some_and(Resultats::actifs)
            && (self.en_partout() || self.dossier_de_l_onglet().is_some());
        Tri {
            par_endroit: etages,
            ..self.tri()
        }
    }

    /// L'utilisateur règle l'affichage : la sélection reste, et le dossier le retient, sauf en
    /// « Partout ». Une page n'en change pas (R1204) ; la corbeille et les Récents ne changent que de colonne
    /// et de sens, le temps de l'onglet. Un lieu distant change de tout, et personne ne le retient.
    pub fn poser_affichage(&mut self, affichage: Affichage) {
        let lieu = match (self.montre_la_corbeille(), self.montre_les_recents()) {
            (true, _) => Some(LieuSansPage::Corbeille),
            (_, true) => Some(LieuSansPage::Recents),
            _ => None,
        };
        if let Some(lieu) = lieu {
            self.tris.retenir(lieu, &affichage.tri);
            let mut neuf = self.du_dossier;
            (neuf.tri.colonne, neuf.tri.croissant) =
                (affichage.tri.colonne, affichage.tri.croissant);
            self.ranger(neuf, None);
            return;
        }
        let avant = self.tri();
        let neuf = affichage.vu_de(jour::aujourd_hui());
        if self.en_partout() {
            self.ranger(self.du_dossier, Some(neuf));
        } else if let Some(dossier) = self.dossier_de_l_onglet() {
            vues::retenir(dossier, &affichage);
            self.ranger(neuf, None);
        } else if self.ailleurs().is_some() {
            self.ranger(neuf, None);
        } else {
            return;
        }
        self.redemander_dans_l_ordre(avant);
    }

    /// La vue par défaut a changé : le dossier de l'onglet la prend, si personne ne l'a réglé. Ce qui est choisi et ce
    /// qu'on regardait restent. Vrai si l'affichage montré a changé (« Partout » garde le sien).
    pub fn suivre_la_vue_par_defaut(&mut self) -> bool {
        let avant = self.affichage();
        let Some(dossier) = self.dossier_de_l_onglet() else {
            return false;
        };
        let defaut =
            vues::avec_retenues(|vues| (!vues.est_regle(dossier)).then(|| vues.de(dossier)));
        if let Some(defaut) = defaut {
            self.ranger(defaut.vu_de(jour::aujourd_hui()), None);
            self.redemander_dans_l_ordre(avant.tri);
        }
        self.affichage() != avant
    }

    /// Everything a choisi les premiers résultats dans l'ordre d'`avant` ; un parcours, lui, n'en suit aucun.
    fn redemander_dans_l_ordre(&mut self, avant: Tri) {
        let neuf = self.tri();
        let autre_ordre = (avant.colonne, avant.croissant) != (neuf.colonne, neuf.croissant);
        let en_reste = |r: &Resultats| !r.close() && !r.se_parcourt() || r.a_la_limite();
        if autre_ordre && self.resultats().is_some_and(en_reste) {
            self.demander();
        }
    }

    /// Les groupes par date se voient de ce jour. Vrai si ceux que l'onglet montre étaient vus d'un autre
    /// (R825).
    pub fn poser_le_jour(&mut self, jour: Jour) -> bool {
        self.ranger(
            self.du_dossier.vu_de(jour),
            self.affichage_de_partout().map(|a| a.vu_de(jour)),
        )
    }

    /// Les éléments cachés se montrent, ou non : le dossier se relit, sauf chez un hôte distant, qu'un réglage ne joint
    /// pas (R2630). Le renommage d'un élément que la liste
    /// ne montrera plus se ferme avant : il n'a pas changé sur le disque, il n'y a rien à en dire (R900).
    pub fn suivre_les_caches(&mut self) {
        let voir = caches::montres();
        let part = self.renommage().is_some_and(|nom| {
            let masque = |e: &Entree| e.nom == nom && !attr::est_montre(e.attributs, voir);
            self.dans_le_dossier(|dossier| dossier.iter().any(masque))
                || self.contenu().entrees().iter().any(masque)
        });
        if part {
            self.abandonner_nom();
        }
        // La relecture ne touche pas « Partout », et une réponse égale aux étages ne refait rien.
        if (self.resultats.as_mut()).is_some_and(|r| r.trier_ce_qui_reste(voir)) {
            self.recomposer();
        }
        match self.ailleurs() {
            Some(_) => self.retrier_les_caches(),
            None => self.relire(),
        }
        self.demander();
    }

    /// Trie par `colonne` ; la colonne déjà triée change de sens.
    pub fn trier_par(&mut self, colonne: Colonne) {
        let tri = self.tri().par(colonne);
        self.poser_affichage(Affichage {
            tri,
            ..self.affichage()
        });
    }

    /// Le dossier prend cet affichage, et « Partout » le sien ; tout ce qui est lu se range. Faux si la
    /// liste montrée garde son ordre. Hors d'un tri par une autre colonne ou dans l'autre sens, ce qu'on
    /// regardait reste en place.
    fn ranger(&mut self, du_dossier: Affichage, partout: Option<Affichage>) -> bool {
        let ancien = self.tri_montre();
        let dossier_range = self.du_dossier.tri == du_dossier.tri;
        self.du_dossier = du_dossier;
        if let (Some(resultats), Some(partout)) = (&mut self.resultats, partout) {
            resultats.poser_l_affichage_de_partout(partout);
        }
        if !dossier_range {
            let lus = self.chargement.as_mut().and_then(|c| c.lus.as_mut());
            for entrees in self.tout.iter_mut().chain(lus) {
                trier(entrees, &du_dossier.tri);
            }
        }
        let tri = self.tri_montre();
        if tri == ancien {
            return false;
        }
        if let Some(resultats) = &mut self.resultats {
            resultats.ranger(&tri);
        }
        {
            let mut contenu = self.contenu.borrow_mut();
            let meme_colonne = (ancien.colonne, ancien.croissant) == (tri.colonne, tri.croissant);
            let en_place =
                (meme_colonne.then(|| EnPlace::au_rangement(&contenu, &ancien))).flatten();
            contenu.refaire(|v| trier(v, &tri));
            if let Some(en_place) = en_place {
                en_place.reposer(&mut contenu, &tri);
            }
        }
        self.liste_changee();
        true
    }

    /// Ce dossier s'ouvre : l'onglet prend l'affichage qu'il retient.
    pub(super) fn prendre_l_affichage(&mut self, dossier: &Path) {
        let retenu = vues::avec_retenues(|vues| vues.ouvrir(dossier));
        self.du_dossier = retenu.vu_de(jour::aujourd_hui());
    }

    /// Des éléments du dossier montré ont été renommés, par n'importe quel programme : l'affichage
    /// d'un sous-dossier, les pages et les favoris les suivent, une seule fois pour tous les panneaux (R1231).
    pub(super) fn suivre_les_renommes(&self, changements: &[Changement]) {
        let mut renommes = Vec::new();
        // Un élément créé sous le nom d'un parti prend sa place (R1226).
        let mut partis = HashSet::new();
        let mut crees = HashSet::new();
        for changement in changements {
            match changement {
                Changement::Renomme { ancien, nouveau } => {
                    renommes.extend(self.chemin_de(ancien).zip(self.chemin_de(nouveau)));
                    partis.insert(ancien);
                    crees.remove(ancien);
                }
                Changement::Ajoute(nom) if partis.contains(nom) => {
                    crees.insert(nom);
                }
                Changement::Supprime(nom) => {
                    crees.remove(nom);
                }
                Changement::ARelire => self.suivi.detail_perdu(),
                Changement::Ajoute(_) | Changement::Modifie(_) | Changement::Deplace(_) => {}
            }
        }
        if renommes.is_empty() {
            return;
        }
        let renommes = self.suivi.neufs(renommes);
        if !renommes.is_empty() {
            vues::chemins_deplaces(&renommes);
            let crees = crees.into_iter();
            let crees: Vec<_> = crees.filter_map(|nom| self.chemin_de(nom)).collect();
            reglages::chemins_vus_bouger(&renommes, &crees);
            pages::chemins_vus_bouger(renommes, crees);
        }
    }
}
