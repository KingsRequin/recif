//! Les noms à choisir dès qu'ils apparaissent : le dossier quitté en remontant, les éléments collés ou
//! créés. Un choix de l'utilisateur les oublie.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::mem;
use std::time::Instant;

use recif_core::noms::{meme_nom, nom_libre};
use recif_sys::operations::Genre;

use super::Panneau;

impl Panneau {
    /// Le nom d'un nouveau dossier ou fichier texte, libre dans le dossier lu (« Nouveau
    /// dossier », « Nouveau dossier (2) »…), même pour les éléments que la recherche cache.
    pub fn nom_nouveau(&self, genre: Genre) -> OsString {
        let (base, extension) = match genre {
            Genre::Dossier => ("Nouveau dossier", None),
            Genre::FichierTexte => ("Nouveau document texte", Some("txt")),
        };
        self.dans_le_dossier(|dossier| {
            nom_libre(base, extension, |nom| {
                dossier.iter().any(|e| meme_nom(&e.nom, nom))
            })
        })
    }

    /// Un geste de l'utilisateur ailleurs que dans la liste (Ctrl+F, une frappe dans la
    /// recherche, Ctrl+L) compte comme un choix : l'utilisateur est passé à autre chose, et un
    /// élément collé ou créé qui arrive ensuite n'est ni choisi ni mis en renommage (R165).
    pub fn noter_un_geste(&mut self) {
        self.dernier_choix = Some(Instant::now());
        self.oublier_les_attendus();
    }

    /// Plus rien n'est attendu.
    pub(super) fn oublier_les_attendus(&mut self) {
        self.a_choisir.clear();
        self.arrives = 0;
        self.renommer = false;
        self.a_renommer = None;
    }

    /// Vrai une fois après que le curseur a été posé sur un nom attendu (le dossier quitté en
    /// remontant, un élément collé ou créé) : la liste le fait voir.
    pub fn prendre_voir_curseur(&mut self) -> bool {
        mem::take(&mut self.voir_curseur)
    }

    /// Choisit `noms` dès qu'ils apparaissent dans le dossier montré (les éléments qu'une
    /// opération lancée à `lancee` vient d'y mettre), ceux déjà là tout de suite ; le curseur va
    /// sur le premier arrivé dans l'ordre de `noms`. `renommer` : le premier passera en
    /// renommage à son arrivée. Remplace les noms attendus jusque-là. Rien, et faux, si l'utilisateur
    /// a choisi lui-même depuis le lancement : son choix tient (R132) ; de même pendant un renommage,
    /// même ouvert dans le même tic d'horloge que le lancement (R159).
    pub fn choisir_a_l_arrivee(
        &mut self,
        noms: Vec<OsString>,
        renommer: bool,
        lancee: Instant,
    ) -> bool {
        if self.renommage.is_some() || self.dernier_choix.is_some_and(|choix| choix > lancee) {
            return false;
        }
        let mut vus = HashSet::new();
        self.a_choisir = noms.into_iter().filter(|n| vus.insert(n.clone())).collect();
        self.arrives = 0;
        self.renommer = renommer && !self.a_choisir.is_empty();
        self.a_renommer = None;
        self.liste_changee();
        true
    }

    /// Les noms encore attendus (essais).
    #[cfg(test)]
    pub(crate) fn attendus(&self) -> Vec<OsString> {
        self.a_choisir.clone()
    }

    /// Le nom arrivé qui doit passer en renommage, une seule fois.
    pub fn prendre_renommage(&mut self) -> Option<OsString> {
        self.a_renommer.take()
    }

    /// Le seul point d'entrée « la liste montrée a changé » (R10) : lot, relecture, tri,
    /// changements du dossier, filtre de la recherche, noms attendus. La sélection se recale
    /// sur elle ; quand un nom attendu de plus est arrivé, elle devient tous ceux qui sont là,
    /// curseur sur le premier (dans l'ordre attendu).
    pub(super) fn liste_changee(&mut self) {
        let attendus = &self.a_choisir;
        let deja = self.arrives;
        let mut contenu = self.contenu.borrow_mut();
        contenu.retirer_absents();
        let (presents, premier) = contenu.choisir(|selection, entrees| {
            if attendus.is_empty() {
                return (0, None);
            }
            let ordre: HashMap<&OsStr, usize> = attendus
                .iter()
                .enumerate()
                .map(|(k, nom)| (nom.as_os_str(), k))
                .collect();
            let mut rangs: Vec<(usize, usize)> = entrees
                .iter()
                .enumerate()
                .filter_map(|(i, e)| ordre.get(e.nom.as_os_str()).map(|&k| (k, i)))
                .collect();
            if rangs.len() <= deja {
                return (rangs.len(), None);
            }
            rangs.sort_unstable();
            let rangs: Vec<usize> = rangs.into_iter().map(|(_, i)| i).collect();
            selection.choisir_ces(entrees, &rangs);
            (rangs.len(), Some(entrees[rangs[0]].nom.clone()))
        });
        drop(contenu);
        self.garder_le_renommage();
        self.arrives = presents;
        let Some(premier) = premier else {
            return;
        };
        self.voir_curseur = true;
        if self.renommer && premier == self.a_choisir[0] {
            self.renommer = false;
            self.a_renommer = Some(premier);
        }
        if presents == self.a_choisir.len() {
            // Tous là : le renommage du premier, s'il est arrivé, attend encore d'être pris.
            let a_renommer = self.a_renommer.take();
            self.oublier_les_attendus();
            self.a_renommer = a_renommer;
        }
    }
}
