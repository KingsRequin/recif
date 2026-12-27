//! Ce qu'un onglet montre : ses entrées triées et sa sélection, partagées entre le panneau qui
//! les change et le modèle de la liste qui les dessine (rien n'est recopié). Chaque changement
//! des entrées laisse un [`Ecart`] ; la liste les rejoue pour ne refaire que les lignes
//! touchées, sans recréer les autres (le survol, un clic en cours et le défilement restent).

mod avant;
mod fiche;

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::rc::Rc;

use recif_core::entree::Entree;
use recif_core::grille::Forme;
use recif_core::selection::Selection;
use recif_core::tri::{Tri, comparer, fusionner, trier};

pub use fiche::{EtatDeFiche, Fiche, Fiches, acces_refuse, disque_muet};

/// Au-delà de ces écarts en attente, ou d'une salve de cette taille, toute la liste se refait :
/// la rejouer ligne à ligne coûterait plus.
pub const PLAFOND_ECARTS: usize = 256;

/// Un changement des entrées, à rejouer dans l'ordre sur les lignes de la liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ecart {
    /// Toute la liste a changé (lecture, tri, filtre, autre dossier).
    Tout,
    /// La ligne de ce rang est partie ; celles d'après remontent.
    Retire(usize),
    /// Une ligne est arrivée à ce rang ; celles d'après descendent.
    Ajoute(usize),
    /// La ligne de ce rang a changé sans bouger.
    Change(usize),
}

/// Le défilement d'un onglet, et la vue où il vaut : ailleurs, le même nombre de pixels montre
/// d'autres éléments (R873).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Defilement {
    /// En pixels, vers le bas.
    pub haut: f32,
    /// `None` : pas encore montré, en haut.
    pub forme: Option<Forme>,
    /// La hauteur de la vue.
    pub hauteur: f32,
}

/// Ce qu'un onglet montre.
#[derive(Debug, Default)]
pub struct Contenu {
    entrees: Vec<Entree>,
    /// Celles d'une page, quand la liste en montre une.
    fiches: Option<Rc<Fiches>>,
    /// Les disques dont une de ces fiches attend la réponse.
    disques_attendus: HashSet<OsString>,
    /// Ceux dont on attend la réponse, qui ne portent que des images de ses jeux.
    disques_d_images_attendus: HashSet<OsString>,
    /// Ceux qui ont répondu depuis un F5 : leurs images de jeux se relisent.
    disques_a_revoir: HashSet<OsString>,
    pub selection: Selection,
    /// Celle d'avant l'appui, tant qu'un bouton de la souris est tenu sur la liste.
    avant: Option<Selection>,
    /// Il revient avec l'onglet.
    pub defilement: Defilement,
    ecarts: Vec<Ecart>,
    /// Le nombre de changements des entrées : la liaison sait ainsi, sans les comparer, qu'elles
    /// n'ont pas changé depuis le sujet de l'aperçu.
    version: u64,
    /// Le même, de ce que disent les fiches et les disques de leurs images.
    version_des_fiches: u64,
    /// Combien de fois des images de jeux ont été à relire.
    relecture_des_images: u64,
}

impl Contenu {
    /// Les entrées montrées, triées (et filtrées par la recherche).
    pub fn entrees(&self) -> &[Entree] {
        &self.entrees
    }

    /// Change à chaque changement des entrées (lot lu, relecture, tri, filtre, salve de la
    /// surveillance), et seulement alors.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Change quand une fiche, ou un disque de ses images, a pu changer.
    pub fn version_des_fiches(&self) -> u64 {
        self.version_des_fiches
    }

    /// Le rang du curseur dans les entrées montrées.
    pub fn curseur(&self) -> Option<usize> {
        self.selection.curseur(&self.entrees)
    }

    /// Change les entrées d'un bloc (lot lu, tri) : toute la liste se refait.
    pub fn refaire(&mut self, changer: impl FnOnce(&mut Vec<Entree>)) {
        changer(&mut self.entrees);
        noter(&mut self.ecarts, Ecart::Tout);
        self.version += 1;
    }

    /// Change des entrées sans changer leur nom ; `changer` dit le rang de chacune qui change. Seules leurs
    /// lignes se refont, sauf si la liste doit se ranger de nouveau, selon `tri`. Vrai s'il y en a.
    pub fn changer_sur_place(
        &mut self,
        changer: impl FnOnce(&mut [Entree], &mut dyn FnMut(usize)),
        tri: Option<&Tri>,
    ) -> bool {
        let mut change = false;
        let ecarts = &mut self.ecarts;
        changer(&mut self.entrees, &mut |rang| {
            change = true;
            if tri.is_none() {
                noter(ecarts, Ecart::Change(rang));
            }
        });
        if change {
            if let Some(tri) = tri {
                trier(&mut self.entrees, tri);
                noter(ecarts, Ecart::Tout);
            }
            self.version += 1;
        }
        change
    }

    /// Remplace les entrées (autre dossier, relecture, filtre) et rend les anciennes : toute la
    /// liste se refait.
    pub fn remplacer(&mut self, entrees: Vec<Entree>) -> Vec<Entree> {
        noter(&mut self.ecarts, Ecart::Tout);
        self.version += 1;
        std::mem::replace(&mut self.entrees, entrees)
    }

    /// Voir [`Selection::a_ouvrir`].
    pub fn a_ouvrir(&self) -> Option<usize> {
        self.selection.a_ouvrir(&self.entrees)
    }

    /// Fait `action` sur la sélection, avec les entrées qu'elle désigne.
    pub fn choisir<R>(&mut self, action: impl FnOnce(&mut Selection, &[Entree]) -> R) -> R {
        action(&mut self.selection, &self.entrees)
    }

    /// Un autre dossier : rien n'y est encore lu, ni choisi, ni défilé.
    pub fn recommencer(&mut self) {
        self.remplacer(Vec::new());
        self.poser_les_fiches(None);
        self.selection = Selection::new();
        self.avant = None;
        self.defilement = Defilement::default();
    }

    /// Reporte une salve de la surveillance : voir [`reporter`].
    pub fn reporter(
        &mut self,
        partis: &HashSet<OsString>,
        arrivees: Vec<Entree>,
        tri: &Tri,
        anciens: &HashMap<OsString, OsString>,
    ) {
        let ecarts = &mut self.ecarts;
        reporter(
            &mut self.entrees,
            partis,
            arrivees,
            tri,
            anciens,
            &mut |e| {
                noter(ecarts, e);
            },
        );
        self.version += 1;
    }

    /// Les écarts depuis le dernier appel, dans l'ordre.
    pub fn prendre_ecarts(&mut self) -> Vec<Ecart> {
        std::mem::take(&mut self.ecarts)
    }
}

/// Ajoute un écart. Après un `Tout`, les autres ne comptent plus ; au-delà du plafond (un onglet
/// caché qui change beaucoup), ils deviennent un `Tout`.
fn noter(ecarts: &mut Vec<Ecart>, ecart: Ecart) {
    if ecarts.first() == Some(&Ecart::Tout) {
        return;
    }
    if ecart == Ecart::Tout || ecarts.len() >= PLAFOND_ECARTS {
        ecarts.clear();
        ecarts.push(Ecart::Tout);
    } else {
        ecarts.push(ecart);
    }
}

/// Reporte sur `liste`, triée selon `tri`, une salve de la surveillance : les lignes des noms
/// `partis` s'en vont, et les `arrivees` (triées) prennent leur place. Une arrivée dont la ligne
/// d'avant (même nom, ou celui qu'elle avait avant un renommage, d'après `anciens`) garde son
/// rang la remplace sur place ; les autres se fondent dans la liste en un seul parcours. Chaque
/// changement est remis à `noter`, dans l'ordre où le rejouer : sur place, puis retraits du bas
/// vers le haut, puis insertions du haut vers le bas. Une très grosse salve se fond d'un bloc.
pub fn reporter(
    liste: &mut Vec<Entree>,
    partis: &HashSet<OsString>,
    arrivees: Vec<Entree>,
    tri: &Tri,
    anciens: &HashMap<OsString, OsString>,
    noter: &mut dyn FnMut(Ecart),
) {
    if partis.len() + arrivees.len() > PLAFOND_ECARTS {
        liste.retain(|e| !partis.contains(&e.nom));
        fusionner(liste, arrivees, tri);
        noter(Ecart::Tout);
        return;
    }
    // Le rang de chaque ligne qui part, en un seul parcours.
    let mut rangs: HashMap<OsString, usize> = liste
        .iter()
        .enumerate()
        .filter(|(_, e)| partis.contains(&e.nom))
        .map(|(i, e)| (e.nom.clone(), i))
        .collect();

    // Sur place : l'arrivée tient entre les voisins de son ancienne ligne.
    let mut restantes = Vec::new();
    for arrivee in arrivees {
        let ancien = anciens.get(&arrivee.nom).unwrap_or(&arrivee.nom);
        let sur_place = rangs
            .get(ancien)
            .copied()
            .filter(|&p| tient_a(liste, p, &arrivee, tri));
        match sur_place {
            Some(p) => {
                rangs.remove(ancien);
                liste[p] = arrivee;
                noter(Ecart::Change(p));
            }
            None => restantes.push(arrivee),
        }
    }

    // Les départs, du bas vers le haut : chaque rang reste juste pour ceux d'au-dessus.
    let mut retraits: Vec<usize> = rangs.into_values().collect();
    retraits.sort_unstable();
    for &i in retraits.iter().rev() {
        noter(Ecart::Retire(i));
    }
    let mut rang = 0;
    let mut suivant = retraits.iter().peekable();
    liste.retain(|_| {
        let part = suivant.next_if_eq(&&rang).is_some();
        rang += 1;
        !part
    });

    // Les arrivées, triées, fondues en un seul parcours : chacune prend le rang qu'elle aurait
    // en s'insérant après les précédentes, avant la première ligne qui ne la précède pas.
    if restantes.is_empty() {
        return;
    }
    let anciennes = std::mem::take(liste);
    liste.reserve(anciennes.len() + restantes.len());
    let mut anciennes = anciennes.into_iter().peekable();
    for arrivee in restantes {
        while let Some(e) = anciennes.next_if(|e| comparer(e, &arrivee, tri) == Ordering::Less) {
            liste.push(e);
        }
        noter(Ecart::Ajoute(liste.len()));
        liste.push(arrivee);
    }
    liste.extend(anciennes);
}

/// `entree` peut-elle prendre le rang `p` sans défaire le tri ?
fn tient_a(liste: &[Entree], p: usize, entree: &Entree, tri: &Tri) -> bool {
    let apres_le_precedent = p == 0 || comparer(&liste[p - 1], entree, tri) != Ordering::Greater;
    let avant_le_suivant = liste
        .get(p + 1)
        .is_none_or(|suivant| comparer(entree, suivant, tri) != Ordering::Greater);
    apres_le_precedent && avant_le_suivant
}

#[cfg(test)]
mod tests {
    use super::*;
    use recif_core::tri::Colonne;

    fn entree(nom: &str, taille: u64) -> Entree {
        Entree {
            nom: nom.into(),
            taille,
            ..Entree::default()
        }
    }

    fn par_nom() -> Tri {
        Tri::default()
    }

    fn par_taille() -> Tri {
        Tri {
            colonne: Colonne::Taille,
            ..Tri::default()
        }
    }

    fn noms(liste: &[Entree]) -> Vec<&str> {
        liste.iter().map(|e| e.nom.to_str().unwrap()).collect()
    }

    fn ensemble(noms: &[&str]) -> HashSet<OsString> {
        noms.iter().map(|&n| OsString::from(n)).collect()
    }

    /// Reporte la salve, puis vérifie que rejouer les écarts sur l'ancienne liste redonne la
    /// nouvelle : chaque ligne qui n'a reçu aucun écart garde exactement son entrée.
    fn reporter_et_rejouer(
        liste: &mut Vec<Entree>,
        partis: &[&str],
        arrivees: Vec<Entree>,
        tri: &Tri,
        anciens: &[(&str, &str)],
    ) -> Vec<Ecart> {
        let avant = liste.clone();
        let anciens = anciens
            .iter()
            .map(|&(n, a)| (OsString::from(n), OsString::from(a)))
            .collect();
        let mut ecarts = Vec::new();
        reporter(
            liste,
            &ensemble(partis),
            arrivees,
            tri,
            &anciens,
            &mut |e| ecarts.push(e),
        );
        let mut attendu = liste.clone();
        trier(&mut attendu, tri);
        assert_eq!(noms(liste), noms(&attendu), "la liste reste triée");
        if ecarts.contains(&Ecart::Tout) {
            return ecarts;
        }
        let mut miroir: Vec<Option<Entree>> = avant.into_iter().map(Some).collect();
        for &ecart in &ecarts {
            match ecart {
                Ecart::Retire(i) => {
                    miroir.remove(i);
                }
                Ecart::Ajoute(i) => miroir.insert(i, None),
                Ecart::Change(i) => miroir[i] = None,
                Ecart::Tout => unreachable!(),
            }
        }
        assert_eq!(miroir.len(), liste.len(), "{ecarts:?}");
        for (i, (vue, vraie)) in miroir.iter().zip(liste.iter()).enumerate() {
            if let Some(vue) = vue {
                assert_eq!(vue, vraie, "ligne {i} sans écart : {ecarts:?}");
            }
        }
        ecarts
    }

    #[test]
    fn modifie_sans_bouger_ne_change_que_sa_ligne() {
        let mut liste = vec![entree("a", 1), entree("b", 2), entree("c", 3)];
        let ecarts = reporter_et_rejouer(&mut liste, &["b"], vec![entree("b", 9)], &par_nom(), &[]);
        assert_eq!(ecarts, [Ecart::Change(1)]);
        assert_eq!(liste[1].taille, 9);
    }

    #[test]
    fn modifie_qui_bouge_part_puis_arrive() {
        let mut liste = vec![entree("a", 1), entree("b", 2), entree("c", 3)];
        let ecarts =
            reporter_et_rejouer(&mut liste, &["b"], vec![entree("b", 9)], &par_taille(), &[]);
        assert_eq!(ecarts, [Ecart::Retire(1), Ecart::Ajoute(2)]);
        assert_eq!(noms(&liste), ["a", "c", "b"]);
    }

    #[test]
    fn ajout_range_a_sa_place() {
        let mut liste = vec![entree("a", 1), entree("c", 1), entree("e", 1)];
        let ecarts = reporter_et_rejouer(
            &mut liste,
            &["b", "d"],
            vec![entree("b", 1), entree("d", 1)],
            &par_nom(),
            &[],
        );
        assert_eq!(ecarts, [Ecart::Ajoute(1), Ecart::Ajoute(3)]);
        assert_eq!(noms(&liste), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn retraits_du_bas_vers_le_haut() {
        let mut liste = vec![entree("a", 1), entree("b", 1), entree("c", 1)];
        let ecarts = reporter_et_rejouer(&mut liste, &["a", "c", "x"], vec![], &par_nom(), &[]);
        assert_eq!(ecarts, [Ecart::Retire(2), Ecart::Retire(0)]);
        assert_eq!(noms(&liste), ["b"]);
    }

    #[test]
    fn renommage_qui_garde_son_rang_change_sur_place() {
        let mut liste = vec![entree("a", 1), entree("b", 1), entree("d", 1)];
        let ecarts = reporter_et_rejouer(
            &mut liste,
            &["b", "c"],
            vec![entree("c", 1)],
            &par_nom(),
            &[("c", "b")],
        );
        assert_eq!(ecarts, [Ecart::Change(1)]);
        assert_eq!(noms(&liste), ["a", "c", "d"]);
    }

    #[test]
    fn arrivees_dispersees_prennent_le_rang_d_une_insertion_une_a_une() {
        // b d f h, et a c g i j qui arrivent : chacune prend le rang qu'elle aurait en
        // s'insérant après les précédentes.
        let mut liste = vec![
            entree("b", 1),
            entree("d", 1),
            entree("f", 1),
            entree("h", 1),
        ];
        let arrivees = ["a", "c", "g", "i", "j"].map(|n| entree(n, 1)).to_vec();
        let ecarts = reporter_et_rejouer(&mut liste, &[], arrivees, &par_nom(), &[]);
        assert_eq!(
            ecarts,
            [
                Ecart::Ajoute(0),
                Ecart::Ajoute(2),
                Ecart::Ajoute(5),
                Ecart::Ajoute(7),
                Ecart::Ajoute(8)
            ]
        );
        assert_eq!(noms(&liste), ["a", "b", "c", "d", "f", "g", "h", "i", "j"]);

        // Les mêmes rangs qu'une insertion une à une, sur une salve plus grande et mêlée de
        // départs, triée par taille.
        let mut liste: Vec<Entree> = (0..60)
            .map(|i| entree(&format!("f{i:02}"), i * 3))
            .collect();
        let mut arrivees: Vec<Entree> = (0..40)
            .map(|i| entree(&format!("n{i:02}"), (i * 37) % 200))
            .collect();
        trier(&mut arrivees, &par_taille());
        let partis = ["f01", "f17", "f30", "f59"];
        let mut attendu = liste.clone();
        attendu.retain(|e| !partis.contains(&e.nom.to_str().unwrap()));
        let mut rangs_attendus = Vec::new();
        for arrivee in arrivees.clone() {
            let j = attendu.partition_point(|e| comparer(e, &arrivee, &par_taille()).is_lt());
            attendu.insert(j, arrivee);
            rangs_attendus.push(Ecart::Ajoute(j));
        }
        let ecarts = reporter_et_rejouer(&mut liste, &partis, arrivees, &par_taille(), &[]);
        let ajouts: Vec<Ecart> = ecarts
            .into_iter()
            .filter(|e| matches!(e, Ecart::Ajoute(_)))
            .collect();
        assert_eq!(ajouts, rangs_attendus);
        assert_eq!(noms(&liste), noms(&attendu));
    }

    #[test]
    fn renommage_vers_un_nom_existant_ne_laisse_qu_une_ligne() {
        let mut liste = vec![entree("a", 1), entree("b", 1), entree("c", 1)];
        reporter_et_rejouer(
            &mut liste,
            &["a", "b"],
            vec![entree("b", 7)],
            &par_nom(),
            &[("b", "a")],
        );
        assert_eq!(noms(&liste), ["b", "c"]);
        assert_eq!(liste[0].taille, 7);
    }

    #[test]
    fn salve_melee_se_rejoue() {
        // Tri par taille : des lignes bougent, d'autres restent, certaines partent ou arrivent.
        let mut liste: Vec<Entree> = (0..20).map(|i| entree(&format!("f{i:02}"), i)).collect();
        let arrivees = vec![
            entree("f03", 3),   // touchée, ne bouge pas
            entree("f05", 100), // part en bas
            entree("f18", 0),   // remonte en haut
            entree("neuf", 7),  // arrive au milieu
            entree("g10", 10),  // f10 renommé, même rang
        ];
        let mut arrivees = arrivees;
        trier(&mut arrivees, &par_taille());
        let ecarts = reporter_et_rejouer(
            &mut liste,
            &["f03", "f05", "f18", "neuf", "f10", "g10", "f12"],
            arrivees,
            &par_taille(),
            &[("g10", "f10")],
        );
        assert!(ecarts.contains(&Ecart::Change(3)), "{ecarts:?}");
        assert!(!noms(&liste).contains(&"f12"));
        assert!(!noms(&liste).contains(&"f10"));
        assert_eq!(liste.len(), 20);
    }

    #[test]
    fn grosse_salve_refait_tout() {
        let mut liste: Vec<Entree> = (0..10).map(|i| entree(&format!("a{i}"), 1)).collect();
        let mut arrivees: Vec<Entree> = (0..PLAFOND_ECARTS + 1)
            .map(|i| entree(&format!("b{i:04}"), 1))
            .collect();
        trier(&mut arrivees, &par_nom());
        let partis: Vec<String> = arrivees
            .iter()
            .map(|e| e.nom.to_str().unwrap().to_owned())
            .collect();
        let partis: Vec<&str> = partis.iter().map(String::as_str).collect();
        let ecarts = reporter_et_rejouer(&mut liste, &partis, arrivees, &par_nom(), &[]);
        assert_eq!(ecarts, [Ecart::Tout]);
        assert_eq!(liste.len(), 10 + PLAFOND_ECARTS + 1);
    }

    #[test]
    fn ecarts_regroupes_apres_un_tout_ou_au_plafond() {
        let mut ecarts = Vec::new();
        noter(&mut ecarts, Ecart::Ajoute(0));
        noter(&mut ecarts, Ecart::Tout);
        noter(&mut ecarts, Ecart::Retire(3));
        assert_eq!(ecarts, [Ecart::Tout]);

        let mut ecarts = Vec::new();
        for i in 0..PLAFOND_ECARTS {
            noter(&mut ecarts, Ecart::Change(i));
        }
        assert_eq!(ecarts.len(), PLAFOND_ECARTS);
        noter(&mut ecarts, Ecart::Change(0));
        assert_eq!(ecarts, [Ecart::Tout]);
    }

    #[test]
    fn contenu_note_ses_ecarts_et_les_rend_une_fois() {
        let mut contenu = Contenu::default();
        contenu.refaire(|v| v.extend([entree("a", 1), entree("c", 1)]));
        assert_eq!(contenu.prendre_ecarts(), [Ecart::Tout]);
        contenu.reporter(
            &ensemble(&["b"]),
            vec![entree("b", 1)],
            &par_nom(),
            &HashMap::new(),
        );
        assert_eq!(contenu.prendre_ecarts(), [Ecart::Ajoute(1)]);
        assert!(contenu.prendre_ecarts().is_empty());
        assert_eq!(noms(contenu.entrees()), ["a", "b", "c"]);
    }

    #[test]
    fn version_suit_chaque_changement_des_entrees_et_eux_seuls() {
        let mut contenu = Contenu::default();
        let mut avant = contenu.version();
        let mut changee = |contenu: &Contenu| {
            let oui = contenu.version() != avant;
            avant = contenu.version();
            oui
        };
        contenu.refaire(|v| v.push(entree("a", 1)));
        assert!(changee(&contenu), "lot");
        contenu.reporter(
            &ensemble(&["b"]),
            vec![entree("b", 1)],
            &par_nom(),
            &HashMap::new(),
        );
        assert!(changee(&contenu), "salve");
        contenu.remplacer(Vec::new());
        assert!(changee(&contenu), "relecture");
        // Choisir, défiler ou rejouer les écarts ne change pas les entrées.
        contenu.choisir(|s, _| s.vider());
        contenu.defilement.haut = 30.0;
        contenu.prendre_ecarts();
        assert!(!changee(&contenu));
    }
}
