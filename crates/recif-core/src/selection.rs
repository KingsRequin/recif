//! Sélection de la liste : repérée par nom, donc stable quand la liste est retriée
//! ou qu'un dossier change pendant qu'on le regarde.

use crate::entree::Entree;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::{OsStr, OsString};
use std::sync::atomic::{AtomicU64, Ordering};

mod rectangle;

/// Touches enfoncées pendant un clic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modificateurs {
    pub ctrl: bool,
    pub maj: bool,
}

/// Un repère dans la liste : le nom, et le dernier rang connu (pour retomber sur ses pieds
/// quand le nom disparaît).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Repere {
    nom: OsString,
    rang: usize,
}

/// Ce qu'un élément choisi est, et ce qu'il pèse dans le bilan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Poids {
    dossier: bool,
    /// `None` : elle n'est pas connue ([`Entree::taille_connue`]).
    taille: Option<u64>,
}

impl Poids {
    fn de(e: &Entree) -> Self {
        Self {
            dossier: e.est_dossier,
            taille: e.taille_connue(),
        }
    }

    fn fichier_inconnu(self) -> bool {
        !self.dossier && self.taille.is_none()
    }
}

/// Les dossiers choisis et la taille cumulée de ce qui en a une, tenus à jour à chaque choix pour que
/// la barre d'état ne reparcoure pas la liste à chaque mouvement du curseur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Somme {
    dossiers: usize,
    dossiers_mesures: usize,
    /// Les fichiers dont le disque n'a rien dit (des Récents).
    fichiers_inconnus: usize,
    octets: u128,
}

impl Somme {
    fn ajouter(&mut self, poids: Poids) {
        self.dossiers += usize::from(poids.dossier);
        self.fichiers_inconnus += usize::from(poids.fichier_inconnu());
        if let Some(taille) = poids.taille {
            self.dossiers_mesures += usize::from(poids.dossier);
            self.octets += u128::from(taille);
        }
    }

    /// Retire un poids ajouté avant. Saturant : une somme fausse ne doit ni paniquer ni
    /// déborder dans l'appli ; les tests, eux, la voient.
    fn retirer(&mut self, poids: Poids) {
        let dossier = usize::from(poids.dossier);
        let mesure = if poids.taille.is_some() { dossier } else { 0 };
        let inconnu = usize::from(poids.fichier_inconnu());
        let octets = u128::from(poids.taille.unwrap_or_default());
        debug_assert!(
            self.dossiers >= dossier
                && self.dossiers_mesures >= mesure
                && self.fichiers_inconnus >= inconnu
                && self.octets >= octets,
            "somme de la sélection incohérente"
        );
        self.dossiers = self.dossiers.saturating_sub(dossier);
        self.dossiers_mesures = self.dossiers_mesures.saturating_sub(mesure);
        self.fichiers_inconnus = self.fichiers_inconnus.saturating_sub(inconnu);
        self.octets = self.octets.saturating_sub(octets);
    }
}

/// Un numéro de révision neuf, unique dans tout le processus.
fn nouvelle_revision() -> u64 {
    static DERNIERE: AtomicU64 = AtomicU64::new(0);
    DERNIERE.fetch_add(1, Ordering::Relaxed) + 1
}

#[derive(Debug, Clone, Default)]
pub struct Selection {
    /// Les noms choisis, et le poids de chacun dans `somme`.
    choisis: HashMap<OsString, Poids>,
    somme: Somme,
    ancre: Option<Repere>,
    curseur: Option<Repere>,
    /// Voir [`Selection::revision`].
    revision: u64,
}

fn repere(liste: &[Entree], i: usize) -> Repere {
    Repere {
        nom: liste[i].nom.clone(),
        rang: i,
    }
}

fn position(liste: &[Entree], r: &Option<Repere>) -> Option<usize> {
    let r = r.as_ref()?;
    liste.iter().position(|e| e.nom == r.nom)
}

impl Selection {
    pub fn new() -> Self {
        Self::default()
    }

    /// La sélection de ces noms, le curseur et l'ancre sur le premier (voir [`Self::noms`]). Ce
    /// que chacun est ne se sait qu'une fois la liste lue : [`Self::retirer_absents`] le reprend.
    pub fn de_noms(noms: impl IntoIterator<Item = OsString>) -> Self {
        let inconnu = Poids {
            dossier: true,
            taille: None,
        };
        let mut selection = Self::new();
        for nom in noms {
            selection.curseur.get_or_insert_with(|| Repere {
                nom: nom.clone(),
                rang: 0,
            });
            selection.choisis.insert(nom, inconnu);
            selection.somme.ajouter(inconnu);
        }
        if !selection.choisis.is_empty() {
            selection.ancre.clone_from(&selection.curseur);
            selection.changer();
        }
        selection
    }

    /// Les noms choisis : celui du curseur d'abord, s'il l'est, puis les autres triés.
    pub fn noms(&self) -> Vec<OsString> {
        let mut noms: Vec<OsString> = self.choisis.keys().cloned().collect();
        noms.sort_by(|a, b| (!self.est_curseur(a), a).cmp(&(!self.est_curseur(b), b)));
        noms
    }

    /// Les bornes de la plage qui va de l'ancre (ou de `i` sans ancre) à `i`.
    fn plage(&self, liste: &[Entree], i: usize) -> (usize, usize) {
        let a = position(liste, &self.ancre).unwrap_or(i);
        (a.min(i), a.max(i))
    }

    /// Le choix a changé : ses noms, ou ce que l'un d'eux est (fichier ou dossier).
    fn changer(&mut self) {
        self.revision = nouvelle_revision();
    }

    /// Ajoute `e` au choix ; déjà choisie, son poids est remis à jour.
    fn choisir(&mut self, e: &Entree) {
        let p = Poids::de(e);
        match self.choisis.insert(e.nom.clone(), p) {
            Some(ancien) => {
                if ancien.dossier != p.dossier {
                    self.changer();
                }
                self.somme.retirer(ancien);
            }
            None => self.changer(),
        }
        self.somme.ajouter(p);
    }

    /// Retire `nom` du choix ; rend `false` s'il n'y était pas.
    fn oublier(&mut self, nom: &OsStr) -> bool {
        match self.choisis.remove(nom) {
            Some(p) => {
                self.somme.retirer(p);
                self.changer();
                true
            }
            None => false,
        }
    }

    /// Ces noms ne sont plus choisis ; le curseur et l'ancre restent où ils sont.
    pub fn oublier_ces(&mut self, noms: &[OsString]) {
        for nom in noms {
            self.oublier(nom);
        }
    }

    /// Rien n'est plus choisi ; le curseur et l'ancre restent où ils sont, et les flèches en repartent.
    pub fn vider(&mut self) {
        if !self.choisis.is_empty() {
            self.changer();
        }
        self.choisis.clear();
        self.somme = Somme::default();
    }

    /// Pour les tests : la somme tenue à jour égale celle des poids choisis.
    #[cfg(test)]
    fn somme_coherente(&self) -> bool {
        let mut somme = Somme::default();
        for &p in self.choisis.values() {
            somme.ajouter(p);
        }
        somme == self.somme
    }

    /// Recale les rangs mémorisés sur la liste affichée (elle a pu être retriée).
    fn recaler(&mut self, liste: &[Entree]) {
        for r in [&mut self.ancre, &mut self.curseur].into_iter().flatten() {
            if let Some(rang) = liste.iter().position(|e| e.nom == r.nom) {
                r.rang = rang;
            }
        }
    }

    pub fn cliquer(&mut self, liste: &[Entree], i: usize, m: Modificateurs) {
        if i >= liste.len() {
            return;
        }
        self.recaler(liste);
        match (m.ctrl, m.maj) {
            (false, false) => {
                self.vider();
                self.choisir(&liste[i]);
                self.ancre = Some(repere(liste, i));
            }
            (true, false) => {
                if !self.oublier(liste[i].nom.as_os_str()) {
                    self.choisir(&liste[i]);
                }
                self.ancre = Some(repere(liste, i));
            }
            (ctrl, true) => {
                let (debut, fin) = self.plage(liste, i);
                if !ctrl {
                    self.vider();
                }
                for e in &liste[debut..=fin] {
                    self.choisir(e);
                }
                self.ancre.get_or_insert_with(|| repere(liste, i));
            }
        }
        self.curseur = Some(repere(liste, i));
    }

    /// Ctrl+A.
    pub fn tout(&mut self, liste: &[Entree]) {
        if liste.is_empty() {
            return;
        }
        self.vider();
        for e in liste {
            self.choisir(e);
        }
        self.ancre = Some(repere(liste, 0));
        self.curseur = Some(repere(liste, liste.len() - 1));
    }

    /// Choisit exactement les entrées de rangs `rangs` (des éléments collés ou créés qui
    /// arrivent) ; l'ancre et le curseur vont sur la première. Les rangs hors de la liste sont
    /// ignorés ; sans rang valable, rien ne change.
    pub fn choisir_ces(&mut self, liste: &[Entree], rangs: &[usize]) {
        let mut valables = rangs.iter().copied().filter(|&i| i < liste.len());
        let Some(premier) = valables.next() else {
            return;
        };
        self.vider();
        self.choisir(&liste[premier]);
        for i in valables {
            self.choisir(&liste[i]);
        }
        self.ancre = Some(repere(liste, premier));
        self.curseur = Some(repere(liste, premier));
    }

    /// Flèches, pages, Début, Fin : le curseur va sur un rang ; Maj étend depuis l'ancre.
    pub fn aller_a(&mut self, liste: &[Entree], i: usize, maj: bool) {
        if liste.is_empty() {
            return;
        }
        let i = i.min(liste.len() - 1);
        self.cliquer(liste, i, Modificateurs { ctrl: false, maj });
    }

    pub fn est_choisi(&self, nom: &OsStr) -> bool {
        self.choisis.contains_key(nom)
    }

    pub fn curseur(&self, liste: &[Entree]) -> Option<usize> {
        position(liste, &self.curseur)
    }

    /// Le curseur est-il sur `nom` ? Sans parcourir la liste : une ligne le demande pour elle.
    pub fn est_curseur(&self, nom: &OsStr) -> bool {
        self.curseur.as_ref().is_some_and(|r| r.nom == nom)
    }

    /// Le même choix que `autre` : les mêmes noms choisis et le curseur sur le même nom
    /// (l'ancre et les rangs ne comptent pas).
    pub fn meme_choix(&self, autre: &Selection) -> bool {
        self.choisis.len() == autre.choisis.len()
            && self
                .choisis
                .keys()
                .all(|nom| autre.choisis.contains_key(nom))
            && self.curseur.as_ref().map(|r| &r.nom) == autre.curseur.as_ref().map(|r| &r.nom)
    }

    /// Les entrées choisies, dans l'ordre de `liste` (la liste affichée, que
    /// [`Selection::retirer_absents`] tient d'accord avec le choix).
    pub fn choisies<'a>(&self, liste: &'a [Entree]) -> impl Iterator<Item = &'a Entree> {
        liste.iter().filter(|e| self.choisis.contains_key(&e.nom))
    }

    /// Le rang dans `liste` de l'élément choisi s'il est seul (« Ouvrir » agit sur lui, et non
    /// sur le curseur, qui peut être ailleurs après un Ctrl+clic) ; `None` sinon.
    pub fn seul_choisi(&self, liste: &[Entree]) -> Option<usize> {
        if self.choisis.len() != 1 {
            return None;
        }
        liste.iter().position(|e| self.choisis.contains_key(&e.nom))
    }

    /// Le rang de ce qu'Entrée ouvre : l'élément du curseur s'il est choisi, sinon le seul choisi, comme
    /// « Ouvrir ». Le curseur reste sur son élément quand le choix se vide (R907) : il n'agit pas pour
    /// autant sur lui.
    pub fn a_ouvrir(&self, liste: &[Entree]) -> Option<usize> {
        (self.curseur(liste))
            .filter(|&i| self.est_choisi(&liste[i].nom))
            .or_else(|| self.seul_choisi(liste))
    }

    /// Ce que la barre d'état dit de la sélection : le nombre d'éléments choisis, et la taille
    /// de ses fichiers et de ses dossiers mesurés (`None` quand aucun n'en a, ou que celle d'un fichier
    /// n'est pas connue : le total serait faux). Tenu à jour à chaque choix, sans parcourir la liste ;
    /// les tailles sont relues sur la liste par [`Selection::retirer_absents`] après chacun de ses
    /// changements.
    pub fn bilan(&self) -> (usize, Option<u64>) {
        let nombre = self.choisis.len();
        let inconnus = self.somme.dossiers - self.somme.dossiers_mesures;
        let octets = u64::try_from(self.somme.octets).unwrap_or(u64::MAX);
        let connue = self.somme.fichiers_inconnus == 0 && nombre > inconnus;
        (nombre, connue.then_some(octets))
    }

    /// Combien des éléments choisis sont des dossiers, sans parcourir la liste (les actions disponibles
    /// en dépendent).
    pub fn dossiers_choisis(&self) -> usize {
        self.somme.dossiers
    }

    /// Combien de ces dossiers la taille du bilan compte.
    pub fn dossiers_mesures(&self) -> usize {
        match self.bilan() {
            (_, Some(_)) => self.somme.dossiers_mesures,
            (_, None) => 0,
        }
    }

    /// Change avec les noms choisis et ce que chacun est (fichier ou dossier), et avec eux
    /// seuls : ni le curseur, ni l'ancre, ni les tailles reprises de la liste. Unique dans tout
    /// le processus (0 pour une sélection jamais choisie) : deux sélections de même révision ont
    /// le même choix, sans comparer leurs noms (le sujet de l'aperçu, R307).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Après tout changement de la liste affichée : oublie les noms disparus et reprend la
    /// taille des autres (un fichier choisi a pu grandir). Un curseur ou une ancre perdus
    /// passent à l'élément qui occupe maintenant leur place.
    ///
    /// R10 : la liste affichée change par un lot lu, une relecture, un tri, les changements du
    /// dossier surveillé ou le filtre de la recherche ; tous passent par un seul point d'entrée
    /// (`Panneau::liste_changee` dans l'appli), qui appelle cette méthode. Un chemin qui
    /// changerait la liste sans elle laisserait la sélection sur des noms cachés ou disparus.
    pub fn retirer_absents(&mut self, liste: &[Entree]) {
        let mut anciens = std::mem::take(&mut self.choisis);
        self.somme = Somme::default();
        let mut change = false;
        for e in liste {
            if anciens.is_empty() {
                break;
            }
            if let Some((nom, ancien)) = anciens.remove_entry(e.nom.as_os_str()) {
                let p = Poids::de(e);
                // Un fichier devenu dossier sous le même nom, ou l'inverse.
                change |= ancien.dossier != p.dossier;
                self.choisis.insert(nom, p);
                self.somme.ajouter(p);
            }
        }
        if change || !anciens.is_empty() {
            self.changer();
        }
        for r in [&mut self.ancre, &mut self.curseur] {
            let Some(courant) = r.as_mut() else { continue };
            match liste.iter().position(|e| e.nom == courant.nom) {
                // Toujours là : on recale le rang sur la liste affichée (après un tri).
                Some(rang) => courant.rang = rang,
                None => {
                    let place = courant.rang;
                    *r = liste
                        .len()
                        .checked_sub(1)
                        .map(|dernier| repere(liste, place.min(dernier)));
                }
            }
        }
    }

    /// Un fichier a changé de nom : le choix, l'ancre et le curseur le suivent.
    /// Un nom d'arrivée déjà choisi (le fichier qu'il désignait a été remplacé) le reste, avec
    /// son poids : `retirer_absents` reprend la taille de la liste juste après.
    pub fn renommer(&mut self, ancien: &OsStr, nouveau: &OsStr) {
        if let Some(p) = self.choisis.remove(ancien) {
            self.somme.retirer(p);
            self.changer();
            if let Entry::Vacant(place) = self.choisis.entry(nouveau.to_os_string()) {
                place.insert(p);
                self.somme.ajouter(p);
            }
        }
        for r in [&mut self.ancre, &mut self.curseur].into_iter().flatten() {
            if r.nom == *ancien {
                r.nom = nouveau.to_os_string();
            }
        }
    }
}

#[cfg(test)]
mod regles;

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn liste(noms: &[&str]) -> Vec<Entree> {
        noms.iter()
            .map(|n| Entree {
                nom: OsString::from(*n),
                ..Entree::default()
            })
            .collect()
    }

    pub(super) const RIEN: Modificateurs = Modificateurs {
        ctrl: false,
        maj: false,
    };
    pub(super) const CTRL: Modificateurs = Modificateurs {
        ctrl: true,
        maj: false,
    };
    const CTRL_MAJ: Modificateurs = Modificateurs {
        ctrl: true,
        maj: true,
    };
    const MAJ: Modificateurs = Modificateurs {
        ctrl: false,
        maj: true,
    };

    /// Les noms choisis, dans l'ordre alphabétique (sans dépendre d'une liste).
    pub(super) fn choisis(s: &Selection) -> Vec<String> {
        let mut v: Vec<String> = s
            .choisis
            .keys()
            .map(|n| n.to_str().unwrap().to_string())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn entree_n_ouvre_que_le_choix() {
        let l = liste(&["a", "b", "c"]);
        let ctrl = Modificateurs {
            ctrl: true,
            maj: false,
        };
        let mut s = Selection::new();
        assert_eq!(s.a_ouvrir(&l), None);
        s.cliquer(&l, 0, Modificateurs::default());
        s.cliquer(&l, 2, ctrl);
        // L'élément du curseur, parmi deux ; puis le seul qui reste, le curseur sur un autre.
        assert_eq!(s.a_ouvrir(&l), Some(2));
        s.cliquer(&l, 2, ctrl);
        assert_eq!((s.curseur(&l), s.a_ouvrir(&l)), (Some(2), Some(0)));
        s.vider();
        assert_eq!((s.curseur(&l), s.a_ouvrir(&l)), (Some(2), None));
    }

    #[test]
    fn clic_simple_remplace_la_selection() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        s.cliquer(&l, 2, RIEN);
        assert_eq!(choisis(&s), ["c"]);
        assert_eq!(s.curseur(&l), Some(2));
    }

    #[test]
    fn choisir_ces_remplace_et_pose_le_curseur_sur_le_premier() {
        let l = liste(&["a", "b", "c", "d"]);
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        s.choisir_ces(&l, &[3, 1, 9]);
        assert_eq!(choisis(&s), ["b", "d"]);
        assert_eq!(
            s.curseur(&l),
            Some(3),
            "le premier donné, pas le premier de la liste"
        );
        assert!(s.somme_coherente());
        // Maj+clic étend depuis l'ancre, posée sur le premier.
        s.cliquer(&l, 2, MAJ);
        assert_eq!(choisis(&s), ["c", "d"]);

        s.choisir_ces(&l, &[7]);
        assert_eq!(choisis(&s), ["c", "d"], "sans rang valable, rien ne change");
    }

    #[test]
    fn ctrl_clic_ajoute_puis_retire() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        s.cliquer(&l, 2, CTRL);
        assert_eq!(choisis(&s), ["a", "c"]);
        s.cliquer(&l, 0, CTRL);
        assert_eq!(choisis(&s), ["c"]);
        assert!(!s.est_choisi(OsStr::new("a")));
    }

    #[test]
    fn maj_clic_etend_depuis_l_ancre() {
        let l = liste(&["a", "b", "c", "d", "e"]);
        let mut s = Selection::new();
        s.cliquer(&l, 1, RIEN);
        s.cliquer(&l, 3, MAJ);
        assert_eq!(choisis(&s), ["b", "c", "d"]);
        s.cliquer(&l, 0, MAJ);
        assert_eq!(choisis(&s), ["a", "b"], "l'ancre reste en b");
    }

    #[test]
    fn ctrl_a_choisit_tout() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        s.tout(&l);
        assert_eq!(choisis(&s), ["a", "b", "c"]);
        s.vider();
        assert_eq!(choisis(&s), Vec::<String>::new());
        // Le curseur et l'ancre restent : les flèches repartent de là.
        assert_eq!(s.curseur(&l), Some(2));
        s.aller_a(&l, 1, true);
        assert_eq!(choisis(&s), ["a", "b"]);
    }

    #[test]
    fn le_choix_suit_les_noms_apres_un_nouveau_tri() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        s.cliquer(&l, 1, RIEN);
        let retriee = liste(&["c", "b", "a"]);
        assert!(s.est_choisi(OsStr::new("b")));
        assert_eq!(s.curseur(&retriee), Some(1));
        s.cliquer(&l, 0, CTRL);
        assert_eq!(s.curseur(&retriee), Some(2));
    }

    #[test]
    fn un_fichier_supprime_n_est_plus_choisi_et_le_curseur_passe_au_voisin() {
        let l = liste(&["a", "b", "c", "d"]);
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        s.cliquer(&l, 2, CTRL);
        let apres = liste(&["a", "b", "d"]);
        s.retirer_absents(&apres);
        assert_eq!(choisis(&s), ["a"]);
        assert_eq!(s.curseur(&apres), Some(2), "d occupe la place de c");
        let fin = liste(&["a"]);
        s.retirer_absents(&fin);
        assert_eq!(s.curseur(&fin), Some(0), "borné à la fin");
        s.retirer_absents(&[]);
        assert_eq!(s.curseur(&[]), None);
        assert_eq!(choisis(&s), Vec::<String>::new());
    }

    #[test]
    fn les_entrees_choisies_viennent_dans_l_ordre_de_la_liste() {
        let l = liste(&["a", "b", "c", "d", "e"]);
        let mut s = Selection::new();
        for i in [3, 0, 4, 1] {
            s.cliquer(&l, i, CTRL);
        }
        assert_eq!(noms_choisis(&s, &l), ["a", "b", "d", "e"]);
        let retriee = liste(&["e", "d", "c", "b", "a"]);
        assert_eq!(noms_choisis(&s, &retriee), ["e", "d", "b", "a"]);
        assert_eq!(s.choisies(&[]).count(), 0);
    }

    /// Les noms des entrées choisies de `l`, dans leur ordre.
    fn noms_choisis(s: &Selection, l: &[Entree]) -> Vec<OsString> {
        s.choisies(l).map(|e| e.nom.clone()).collect()
    }

    #[test]
    fn liste_vide_et_rang_hors_bornes_ne_font_rien() {
        let vide: Vec<Entree> = Vec::new();
        let mut s = Selection::new();
        s.cliquer(&vide, 0, RIEN);
        s.tout(&vide);
        s.aller_a(&vide, 3, false);
        s.retirer_absents(&vide);
        assert_eq!(s.bilan(), (0, None));
        assert_eq!(s.curseur(&vide), None);

        let l = liste(&["a", "b"]);
        s.cliquer(&l, 0, RIEN);
        // Un clic hors de la liste ne change rien, avec ou sans modificateur.
        for m in [RIEN, CTRL, MAJ] {
            s.cliquer(&l, 2, m);
            s.cliquer(&l, usize::MAX, m);
        }
        assert_eq!(choisis(&s), ["a"]);
        assert_eq!(s.curseur(&l), Some(0));
        // Aller au-delà de la fin s'arrête au dernier.
        s.aller_a(&l, usize::MAX, false);
        assert_eq!(s.curseur(&l), Some(1));
    }

    #[test]
    fn renommer_garde_le_choix_sur_le_nouveau_nom() {
        let l = liste(&["a", "b"]);
        let mut s = Selection::new();
        s.cliquer(&l, 1, RIEN);
        s.renommer(OsStr::new("b"), OsStr::new("z"));
        assert!(s.est_choisi(OsStr::new("z")) && !s.est_choisi(OsStr::new("b")));
        let apres = liste(&["a", "z"]);
        assert_eq!(s.curseur(&apres), Some(1));
    }

    #[test]
    fn maj_fleche_et_aller_a_etendent_depuis_l_ancre() {
        let l = liste(&["a", "b", "c", "d"]);
        let mut s = Selection::new();
        s.cliquer(&l, 1, RIEN);
        s.aller_a(&l, 2, true);
        s.aller_a(&l, 3, true);
        assert_eq!(choisis(&s), ["b", "c", "d"]);
        s.aller_a(&l, 0, true);
        assert_eq!(choisis(&s), ["a", "b"]);
        s.aller_a(&l, 3, false);
        assert_eq!(choisis(&s), ["d"]);
    }

    #[test]
    fn tri_puis_suppression_retombe_sur_la_place_actuelle() {
        let l = liste(&["a", "b", "c", "d", "e"]);
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        s.cliquer(&l, 4, MAJ);
        // Ancre en a, curseur en e ; la liste est retriée à l'envers.
        let inversee = liste(&["e", "d", "c", "b", "a"]);
        s.retirer_absents(&inversee);
        // Puis e (curseur, rang 0) et a (ancre, rang 4) disparaissent.
        let apres = liste(&["d", "c", "b"]);
        s.retirer_absents(&apres);
        assert_eq!(s.curseur(&apres), Some(0), "d occupe la place de e");
        let ancre = s.ancre.as_ref().expect("ancre");
        assert_eq!(ancre.nom, "b", "b occupe la place de a, borné à la fin");
    }

    #[test]
    fn bilan_compte_les_choisis_et_la_taille_des_seuls_fichiers() {
        let mut l = liste(&["a", "b", "dossier", "c", "vide"]);
        l[0].taille = 1000;
        l[1].taille = 24;
        l[2].est_dossier = true;
        l[3].taille = 7;
        let mut s = Selection::new();
        assert_eq!(s.bilan(), (0, None));
        s.cliquer(&l, 2, RIEN);
        assert_eq!(s.bilan(), (1, None), "un dossier seul n'a pas de taille");
        s.cliquer(&l, 0, CTRL);
        s.cliquer(&l, 1, CTRL);
        assert_eq!(s.bilan(), (3, Some(1024)), "le dossier ne compte pas");
        s.tout(&l);
        assert_eq!(s.bilan(), (5, Some(1031)));
        s.cliquer(&l, 4, RIEN);
        assert_eq!(s.bilan(), (1, Some(0)), "un fichier vide pèse 0 o");
    }

    #[test]
    fn dossiers_choisis_comptes_sans_la_liste() {
        let mut l = liste(&["a", "dossier", "b", "autre dossier"]);
        l[1].est_dossier = true;
        l[3].est_dossier = true;
        let mut s = Selection::new();
        assert_eq!(s.dossiers_choisis(), 0);
        s.cliquer(&l, 1, RIEN);
        assert_eq!(s.dossiers_choisis(), 1, "un dossier seul");
        s.cliquer(&l, 0, CTRL);
        assert_eq!(s.dossiers_choisis(), 1);
        s.tout(&l);
        assert_eq!(s.dossiers_choisis(), 2);
        s.cliquer(&l, 2, RIEN);
        assert_eq!(s.dossiers_choisis(), 0, "un fichier seul");
    }

    /// La taille d'un dossier arrive après son choix : le bilan la prend, et rien d'autre ne bouge.
    #[test]
    fn la_taille_connue_d_un_dossier_entre_dans_le_bilan_sans_changer_le_choix() {
        let mut l = liste(&["dossier", "autre", "a"]);
        l[0].est_dossier = true;
        l[1].est_dossier = true;
        l[2].taille = 24;
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        s.cliquer(&l, 1, CTRL);
        let revision = s.revision();
        l[0].taille = 1000;
        s.retirer_absents(&l);
        assert_eq!(s.bilan(), (2, Some(1000)));
        assert_eq!(s.dossiers_choisis(), 2, "jamais pris pour un fichier");
        assert_eq!(s.revision(), revision, "le choix est le même");
        s.cliquer(&l, 2, CTRL);
        assert_eq!(s.bilan(), (3, Some(1024)));
        assert_eq!(s.dossiers_choisis(), 2);
        // Elle se perd : le bilan aussi.
        let revision = s.revision();
        l[0].taille = 0;
        s.retirer_absents(&l);
        assert_eq!(s.bilan(), (3, Some(24)));
        assert_eq!(s.revision(), revision);
        s.cliquer(&l, 2, CTRL);
        assert_eq!(s.bilan(), (2, None));
        assert!(s.somme_coherente());
    }

    /// Un récent dont le disque dort n'a pas de taille : ni « 0 o », ni un total où il manque.
    #[test]
    fn un_fichier_de_taille_inconnue_tait_le_total() {
        let mut l = liste(&["dort", "la", "dossier"]);
        l[0].recent = Some(Box::default());
        l[1].taille = 24;
        (l[2].est_dossier, l[2].taille) = (true, 1000);
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        assert_eq!(s.bilan(), (1, None));
        s.tout(&l);
        assert_eq!(s.bilan(), (3, None));
        assert_eq!(s.dossiers_mesures(), 0, "aucun total ne le compte");
        // Son disque répond, puis il quitte le choix : le total se dit.
        l[0].recent.as_mut().unwrap().lu = true;
        l[0].taille = 6;
        s.retirer_absents(&l);
        assert_eq!((s.bilan(), s.dossiers_mesures()), ((3, Some(1030)), 1));
        l[0].recent.as_mut().unwrap().lu = false;
        l[0].taille = 0;
        s.retirer_absents(&l);
        assert_eq!(s.bilan(), (3, None));
        s.cliquer(&l, 0, CTRL);
        assert_eq!((s.bilan(), s.dossiers_mesures()), ((2, Some(1024)), 1));
        assert!(s.somme_coherente());
    }

    #[test]
    fn le_seul_choisi_et_non_le_curseur() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        assert_eq!(s.seul_choisi(&l), None, "rien de choisi");
        s.cliquer(&l, 1, RIEN);
        assert_eq!(s.seul_choisi(&l), Some(1));
        // Ctrl+clic sur « b » : il n'est plus choisi, mais le curseur y reste.
        s.cliquer(&l, 2, RIEN);
        s.cliquer(&l, 0, CTRL);
        s.cliquer(&l, 0, CTRL);
        assert_eq!(s.curseur(&l), Some(0));
        assert_eq!(s.seul_choisi(&l), Some(2), "le choisi, pas le curseur");
        s.cliquer(&l, 1, CTRL);
        assert_eq!(s.seul_choisi(&l), None, "deux choisis");
    }

    /// Le bilan recalculé de zéro, en parcourant toute la liste.
    fn recompte(s: &Selection, liste: &[Entree]) -> (usize, Option<u64>) {
        let choisis: Vec<&Entree> = liste.iter().filter(|e| s.est_choisi(&e.nom)).collect();
        let connues: Vec<u64> = choisis
            .iter()
            .filter(|e| !e.est_dossier || e.taille > 0)
            .map(|e| e.taille)
            .collect();
        (
            choisis.len(),
            (!connues.is_empty()).then(|| connues.iter().sum()),
        )
    }

    /// Des nombres pseudo-aléatoires reproductibles (générateur congruentiel).
    struct Hasard(u64);

    impl Hasard {
        fn sous(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) % n as u64) as usize
        }
    }

    #[test]
    fn bilan_tenu_a_jour_egal_au_recompte_sur_des_operations_melees() {
        let mut l: Vec<Entree> = (0..40)
            .map(|i| Entree {
                nom: format!("e{i:02}").into(),
                est_dossier: i % 7 == 3,
                taille: (i as u64 * 37) % 1000,
                ..Entree::default()
            })
            .collect();
        let mut s = Selection::new();
        let mut h = Hasard(15);
        let mut nouveaux = 0;
        for pas in 0..4000 {
            let n = l.len();
            match h.sous(13) {
                0 | 1 => s.cliquer(&l, h.sous(n), RIEN),
                2 | 3 => s.cliquer(&l, h.sous(n), CTRL),
                4 => s.cliquer(&l, h.sous(n), MAJ),
                5 => s.cliquer(
                    &l,
                    h.sous(n),
                    Modificateurs {
                        ctrl: true,
                        maj: true,
                    },
                ),
                6 => {
                    let curseur = s.curseur(&l).unwrap_or_default();
                    s.aller_a(&l, (curseur + h.sous(7)).saturating_sub(3), h.sous(2) == 0);
                }
                7 => match h.sous(3) {
                    0 => s.tout(&l),
                    1 => s.vider(),
                    _ => s.aller_a(&l, h.sous(n + 3), h.sous(2) == 0),
                },
                8 => {
                    // La surveillance : un fichier grossit, puis la liste se recale (R10).
                    let i = h.sous(n);
                    l[i].taille += 1 + h.sous(5000) as u64;
                    s.retirer_absents(&l);
                }
                9 if n > 5 => {
                    let i = h.sous(n);
                    l.remove(i);
                    s.retirer_absents(&l);
                }
                10 => {
                    nouveaux += 1;
                    l.push(Entree {
                        nom: format!("n{nouveaux}").into(),
                        taille: h.sous(900) as u64,
                        ..Entree::default()
                    });
                    s.retirer_absents(&l);
                }
                12 if n > 2 => {
                    // Renommé par-dessus un autre, qui est remplacé : choisi ou non, le nom
                    // d'arrivée existait déjà.
                    let i = h.sous(n);
                    let j = (i + 1 + h.sous(n - 1)) % n;
                    let ancien = l[i].nom.clone();
                    let nouveau = l[j].nom.clone();
                    l[i].nom = nouveau.clone();
                    l.remove(j);
                    s.renommer(&ancien, &nouveau);
                    assert!(s.somme_coherente(), "pas {pas} : après le renommage");
                    s.retirer_absents(&l);
                }
                _ => {
                    let i = h.sous(n);
                    let ancien = l[i].nom.clone();
                    nouveaux += 1;
                    let nouveau = OsString::from(format!("r{nouveaux}"));
                    l[i].nom = nouveau.clone();
                    s.renommer(&ancien, &nouveau);
                    assert!(s.somme_coherente(), "pas {pas} : après le renommage");
                    s.retirer_absents(&l);
                }
            }
            assert!(s.somme_coherente(), "pas {pas}");
            assert_eq!(s.bilan(), recompte(&s, &l), "pas {pas}");
            let dossiers = l
                .iter()
                .filter(|e| e.est_dossier && s.est_choisi(&e.nom))
                .count();
            assert_eq!(s.dossiers_choisis(), dossiers, "pas {pas}");
        }
    }

    #[test]
    fn renommer_vers_un_nom_deja_choisi() {
        let mut l = liste(&["a", "b"]);
        l[0].taille = 10;
        l[1].taille = 20;
        let mut s = Selection::new();
        s.tout(&l);
        assert_eq!(s.bilan(), (2, Some(30)));
        // « a » renommé en « b » remplace l'ancien « b ».
        s.renommer(OsStr::new("a"), OsStr::new("b"));
        assert!(s.somme_coherente());
        assert_eq!(
            s.bilan(),
            (1, Some(20)),
            "« b » garde son poids jusqu'à la relecture"
        );
        let mut l = liste(&["b"]);
        l[0].taille = 10;
        s.retirer_absents(&l);
        assert_eq!(s.bilan(), (1, Some(10)));
    }

    #[test]
    fn est_curseur_suit_le_nom() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        assert!(!s.est_curseur(OsStr::new("a")));
        s.cliquer(&l, 1, RIEN);
        assert!(s.est_curseur(OsStr::new("b")));
        assert!(!s.est_curseur(OsStr::new("a")));
        s.renommer(OsStr::new("b"), OsStr::new("z"));
        assert!(s.est_curseur(OsStr::new("z")));
        s.vider();
        assert!(s.est_curseur(OsStr::new("z")));
    }

    #[test]
    fn meme_choix_compare_les_noms_et_le_curseur() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        assert!(s.meme_choix(&Selection::new()));
        s.cliquer(&l, 1, RIEN);
        let avant = s.clone();
        assert!(!s.meme_choix(&Selection::new()));
        // La liste retriée change les rangs, pas le choix.
        s.retirer_absents(&liste(&["c", "b", "a"]));
        assert!(s.meme_choix(&avant));
        s.cliquer(&l, 2, RIEN);
        assert!(!s.meme_choix(&avant), "un autre nom");
        let mut deux = avant.clone();
        deux.cliquer(
            &l,
            2,
            Modificateurs {
                ctrl: true,
                maj: false,
            },
        );
        assert!(!deux.meme_choix(&avant), "un nom de plus");
        let mut autre_sens = Selection::new();
        autre_sens.cliquer(&l, 2, RIEN);
        autre_sens.cliquer(&l, 1, CTRL);
        assert_eq!(choisis(&autre_sens), choisis(&deux));
        assert!(!autre_sens.meme_choix(&deux), "un autre curseur");
    }

    #[test]
    fn la_revision_suit_le_choix_et_lui_seul() {
        let l = liste(&["a", "b", "c"]);
        let mut s = Selection::new();
        assert_eq!(s.revision(), 0, "jamais choisie");
        s.vider();
        assert_eq!(s.revision(), 0, "rien n'a changé");
        s.tout(&l);
        let toute = s.revision();
        assert_ne!(toute, 0);
        assert_eq!(s.clone().revision(), toute, "une copie a le même choix");
        // Retriée, des tailles reprises, le curseur déplacé sans changer de choix : rien.
        let mut autre_ordre = liste(&["c", "b", "a"]);
        autre_ordre[0].taille = 42;
        s.retirer_absents(&autre_ordre);
        assert_eq!(s.revision(), toute);
        s.tout(&l);
        let toute = s.revision();
        // Un nom disparu, puis un fichier devenu dossier sous le même nom.
        s.retirer_absents(&liste(&["a", "b"]));
        let sans_c = s.revision();
        assert_ne!(sans_c, toute);
        let mut b_dossier = liste(&["a", "b"]);
        b_dossier[1].est_dossier = true;
        s.retirer_absents(&b_dossier);
        let b_est_dossier = s.revision();
        assert_ne!(b_est_dossier, sans_c);
        // Un nom renommé, un nom retiré, un autre choix : chaque fois une autre.
        s.renommer(OsStr::new("a"), OsStr::new("z"));
        let renommee = s.revision();
        assert_ne!(renommee, b_est_dossier);
        s.cliquer(&b_dossier, 1, CTRL);
        assert_ne!(s.revision(), renommee);
        let avant = s.revision();
        s.cliquer(&l, 2, RIEN);
        assert_ne!(s.revision(), avant);
    }

    #[cfg(windows)]
    #[test]
    fn deux_noms_casses_ne_se_confondent_pas() {
        use std::os::windows::ffi::OsStringExt;
        // `a` + D800 et `a` + D801 s'affichent tous deux « a\u{FFFD} » : seul le nom réel compte.
        let nom = |unite: u16| OsString::from_wide(&[0x61, unite]);
        let l: Vec<Entree> = [0xD800, 0xD801]
            .map(|u| Entree {
                nom: nom(u),
                ..Entree::default()
            })
            .into();
        assert_eq!(l[0].nom_affiche(), l[1].nom_affiche());
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        assert!(s.est_choisi(&nom(0xD800)));
        assert!(!s.est_choisi(&nom(0xD801)));
        assert!(s.est_curseur(&nom(0xD800)) && !s.est_curseur(&nom(0xD801)));
        assert_eq!(noms_choisis(&s, &l), [nom(0xD800)]);
        s.renommer(&nom(0xD800), &nom(0xD801));
        assert!(s.est_choisi(&nom(0xD801)) && !s.est_choisi(&nom(0xD800)));
    }

    #[test]
    fn une_selection_refaite_par_ses_noms() {
        let l = liste(&["a", "b", "c", "d"]);
        let mut s = Selection::new();
        s.cliquer(&l, 3, RIEN);
        s.cliquer(&l, 0, CTRL);
        s.cliquer(&l, 2, CTRL);
        // Le curseur d'abord, puis les autres.
        assert_eq!(s.noms(), ["c", "a", "d"]);
        let mut refaite = Selection::de_noms(s.noms());
        // Relue sur une liste où « d » n'est plus : le reste tient, le bilan aussi.
        refaite.retirer_absents(&l[..3]);
        assert_eq!(choisis(&refaite), ["a", "c"]);
        assert_eq!(refaite.curseur(&l), Some(2));
        assert_eq!(refaite.bilan(), (2, Some(0)));
        assert!(Selection::de_noms(Vec::new()).meme_choix(&Selection::new()));
    }

    #[test]
    fn maj_clic_part_du_curseur_d_une_selection_refaite() {
        let l = liste(&["a", "b", "c", "d"]);
        let mut s = Selection::de_noms(["b".into()]);
        s.cliquer(&l, 3, MAJ);
        assert_eq!(choisis(&s), ["b", "c", "d"]);
    }

    #[test]
    fn l_ancre_disparue_laisse_sa_place_dans_la_liste_retriee() {
        let mut s = Selection::new();
        s.cliquer(&liste(&["a", "b", "c", "d"]), 3, RIEN);
        s.cliquer(&liste(&["d", "c", "b", "a"]), 1, MAJ);
        let sans_d = liste(&["c", "b", "a"]);
        s.retirer_absents(&sans_d);
        s.cliquer(&sans_d, 1, MAJ);
        assert_eq!(
            choisis(&s),
            ["b", "c"],
            "depuis la première place, celle de « d »"
        );
    }

    #[test]
    fn choisi_de_nouveau_un_fichier_devenu_dossier_change_la_revision() {
        let mut l = liste(&["a", "b"]);
        let mut s = Selection::new();
        s.cliquer(&l, 0, RIEN);
        let fichier = s.revision();
        s.cliquer(&l, 0, CTRL_MAJ);
        assert_eq!(s.revision(), fichier, "rien n'a changé");
        l[0].est_dossier = true;
        s.cliquer(&l, 0, CTRL_MAJ);
        assert_ne!(s.revision(), fichier);
    }
}
