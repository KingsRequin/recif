//! L'état du dossier montré, à droite de la barre du bas de la carte. Les actions qui la
//! précèdent, et la ligne de l'opération en cours, sont tenues par la liaison
//! (`liaison/actions.rs`).

use recif_core::citation::{abreges, abreges_par_le_milieu, sans_delimiteurs};
use recif_core::format::{
    HorsDeLaVueAPlat, a_plat_lisible, contenu_lisible, etat_selection, illisibles_a_la_suite,
    premiers_trouves, resultats_lisibles, taille_lisible, trouves_lisibles, trouves_parmi,
};
use recif_ui::Citation;
use slint::{ModelRc, SharedString, VecModel};

use crate::ouvriers::parcours::{Arret, BilanDuParcours};

/// Les trois textes de la barre d'état ; un texte vide ne se montre pas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Etat {
    /// « 1 sélectionné (1,1 Mo) », « Rien de sélectionné ».
    pub selection: String,
    /// « 54 éléments », ou « 3 résultats sur 54 » quand la recherche cache une partie du dossier.
    /// À plat, « 1 234 fichiers, sous-dossiers compris ».
    pub elements: String,
    /// Le même, quand la barre n'a pas la place d'une seule ligne.
    pub elements_courts: String,
    /// Le dossier du seul résultat choisi de « Partout », que la barre montre à la place de la sélection ; vide sinon.
    pub chemin: String,
    /// Ce qu'un lieu distant a à dire, à la place de la sélection aussi, et le bouton à côté ; vides sinon.
    pub note: String,
    pub bouton: &'static str,
    /// La taille de ce résultat, que la barre montre à côté si la place suffit ; vide sans taille.
    pub taille: String,
    /// L'espace du disque du dossier : « 313 Go libres », « Lecture seule ».
    pub libre: String,
    /// Un lieu distant : son heure de lecture passe avant l'espace libre, si les deux ne tiennent pas.
    pub ailleurs: bool,
}

/// Ce que la recherche doit encore, pour la barre d'état.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attente {
    /// Rien n'est cherché : pas de texte, ni de filtre.
    SansDemande,
    /// Tout est là.
    Finie,
    /// La suite ne viendra pas : ce qui est trouvé n'est pas tout.
    Echouee,
    /// Depuis trop peu pour le dire (R820).
    Courte,
    Longue,
}

/// `texte` (un avis, le libellé d'une opération) tel que la barre du bas le montre : entier, et
/// ses formes abrégées, de la plus courte à la plus longue, où seul le nom cité
/// ([`recif_core::citation::citer`]) raccourcit, au milieu (R167). Vide : rien.
pub fn citation(texte: &str) -> Citation {
    Citation {
        texte: sans_delimiteurs(texte).into(),
        abreges: ModelRc::new(VecModel::from(
            abreges(texte)
                .into_iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        )),
    }
}

/// Le dossier d'un résultat, entier, et ses formes où seul le milieu raccourcit. Vide : rien.
pub fn citation_d_un_dossier(chemin: &str) -> Citation {
    if chemin.is_empty() {
        return Citation::default();
    }
    let formes = abreges_par_le_milieu(chemin).into_iter();
    Citation {
        texte: chemin.into(),
        abreges: ModelRc::new(VecModel::from_iter(formes.map(SharedString::from))),
    }
}

impl Etat {
    /// `choisis` : le nombre d'éléments choisis et la taille des fichiers et des
    /// dossiers mesurés parmi eux ([`recif_core::selection::Selection::bilan`]) ; `montres` : les
    /// entrées de la liste ;
    /// `total` : tout le dossier, quand la recherche en cache une partie ; `lisible` : faux
    /// quand une erreur remplace la liste (seul l'espace libre reste) ; `libre` : ce que
    /// [`recif_core::disque::espace_lisible`] dit du disque du dossier, s'il est connu.
    pub fn new(
        choisis: (usize, Option<u64>),
        montres: usize,
        total: Option<usize>,
        lisible: bool,
        libre: Option<String>,
    ) -> Self {
        let libre = libre.unwrap_or_default();
        if !lisible {
            return Self {
                selection: String::new(),
                elements: String::new(),
                elements_courts: String::new(),
                chemin: String::new(),
                note: String::new(),
                bouton: "",
                taille: String::new(),
                libre,
                ailleurs: false,
            };
        }
        let elements = match total {
            Some(total) => resultats_lisibles(montres, total),
            None => contenu_lisible(montres as u64),
        };
        Self {
            selection: etat_selection(choisis.0, choisis.1),
            elements_courts: elements.clone(),
            elements,
            chemin: String::new(),
            note: String::new(),
            bouton: "",
            taille: String::new(),
            libre,
            ailleurs: false,
        }
    }

    /// Le même pour une recherche qui montre `montres` éléments, dont `restants` ne sont pas rendus.
    /// `total` : tout le dossier, quand lui seul est filtré.
    pub fn trouves(
        self,
        montres: usize,
        total: Option<usize>,
        restants: u64,
        attente: Attente,
    ) -> Self {
        // Une erreur remplace la liste : rien à compter.
        if self.elements.is_empty() {
            return self;
        }
        let elements = match attente {
            Attente::SansDemande => String::new(),
            Attente::Longue => "Recherche…".to_owned(),
            Attente::Courte | Attente::Echouee if montres == 0 => String::new(),
            Attente::Echouee => format!("{} au moins", trouves_lisibles(montres, restants)),
            Attente::Courte | Attente::Finie => match total {
                Some(total) => resultats_lisibles(montres, total),
                None => trouves_lisibles(montres, restants),
            },
        };
        Self {
            elements_courts: elements.clone(),
            elements,
            ..self
        }
    }

    /// Le même pour une recherche finie sans Everything : ce que son parcours n'a pas vu.
    pub fn parcouru(self, montres: usize, bilan: BilanDuParcours) -> Self {
        if self.elements.is_empty() {
            return self;
        }
        let dire = |texte, court| {
            let mut texte = match bilan.arret {
                None => texte,
                Some(Arret::Resultats) => premiers_trouves(montres),
                Some(Arret::Regardes(regardes)) => trouves_parmi(montres, regardes, court),
            };
            texte.push_str(&illisibles_a_la_suite(bilan.illisibles));
            texte
        };
        Self {
            elements: dire(self.elements, false),
            elements_courts: dire(self.elements_courts, true),
            ..self
        }
    }

    /// Le même, avec le dossier du seul résultat choisi, s'il y en a un, et la `taille` de ce résultat.
    pub fn situe(self, dossier: Option<String>, taille: Option<u64>) -> Self {
        let Some(chemin) = dossier else {
            return self;
        };
        Self {
            chemin,
            taille: taille.map(taille_lisible).unwrap_or_default(),
            ..self
        }
    }

    /// Le même pour un lieu distant : quand sa liste s'est lue pour de bon, `lu_a`, et la `note` sur ce qui l'empêche de se
    /// relire, avec son `bouton`. Elle passe avant la sélection : elle ne se dit nulle part ailleurs.
    pub fn ailleurs(
        mut self,
        lu_a: Option<&str>,
        note: Option<String>,
        bouton: &'static str,
    ) -> Self {
        if self.elements.is_empty() {
            return self;
        }
        self.ailleurs = true;
        match lu_a {
            Some(heure) => {
                let lu = format!(" · Lu à {heure}");
                self.elements.push_str(&lu);
                self.elements_courts.push_str(&lu);
            }
            // Rien n'a encore tout lu, et la lecture a échoué : la suite ne viendra pas.
            None if note.is_some() => {
                self.elements.push_str(" au moins");
                self.elements_courts.push_str(" au moins");
            }
            None => {}
        }
        if let Some(note) = note {
            (self.note, self.bouton) = (note, bouton);
        }
        self
    }

    /// Les conteneurs d'un serveur se comptent dans leur vue : ici, seulement ce qui empêche de les relire.
    pub fn des_conteneurs(self, note: Option<String>, bouton: &'static str) -> Self {
        Self {
            bouton: if note.is_some() { bouton } else { "" },
            note: note.unwrap_or_default(),
            selection: String::new(),
            elements: String::new(),
            elements_courts: String::new(),
            ..self
        }
    }

    /// Le même pour un dossier dont le partage ne répond plus : sa liste est celle de `lu_a`, ou n'est que son début.
    pub fn muet(mut self, lu_a: Option<&str>) -> Self {
        self.note = match lu_a {
            Some(heure) => format!("Ne répond plus · lu à {heure}"),
            None => "Ne répond plus".to_owned(),
        };
        self.bouton = "";
        if lu_a.is_none() && !self.elements.is_empty() {
            self.elements.push_str(" au moins");
            self.elements_courts.push_str(" au moins");
        }
        self
    }

    /// Le même pour une vue à plat, dont `dehors` ne se montre pas. Tant qu'elle `lit` sans avoir rien
    /// trouvé, elle ne dit pas qu'il n'y a rien.
    pub fn a_plat(
        self,
        montres: usize,
        total: Option<usize>,
        dehors: HorsDeLaVueAPlat,
        lit: bool,
    ) -> Self {
        // Un dossier illisible n'a pas d'éléments à compter.
        if self.elements.is_empty() {
            return self;
        }
        let dire = |court| {
            if lit && total.unwrap_or(montres) == 0 {
                return String::new();
            }
            a_plat_lisible(montres, total, dehors, court)
        };
        Self {
            elements: dire(false),
            elements_courts: dire(true),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use recif_core::format::libre_lisible;

    const GO: u64 = 1 << 30;

    #[test]
    fn selection_elements_et_espace_libre_comme_la_maquette() {
        let e = Etat::new(
            (1, Some(1_153_434)),
            54,
            None,
            true,
            Some(libre_lisible(313 * GO)),
        );
        assert_eq!(e.selection, "1 sélectionné (1,1 Mo)");
        assert_eq!(e.elements, "54 éléments");
        assert_eq!(e.libre, "313 Go libres");
    }

    #[test]
    fn rien_de_selectionne_dossier_vide_disque_inconnu() {
        let e = Etat::new((0, None), 0, None, true, None);
        assert_eq!(e.selection, "Rien de sélectionné");
        assert_eq!(e.elements, "Vide");
        assert_eq!(e.libre, "", "un partage réseau n'a pas de lettre");
    }

    #[test]
    fn dossiers_seuls_sans_taille() {
        let e = Etat::new((3, None), 10, None, true, None);
        assert_eq!(e.selection, "3 sélectionnés");
    }

    #[test]
    fn recherche_qui_cache_une_partie_du_dossier() {
        let e = Etat::new((0, None), 2, Some(54), true, None);
        assert_eq!(e.elements, "2 résultats sur 54");
    }

    #[test]
    fn la_recherche_compte_ce_qu_elle_trouve() {
        use Attente::{Courte, Echouee, Finie, Longue, SansDemande};
        let elements = |montres, total, restants, attente| {
            let e = Etat::new((0, None), montres, total, true, None);
            let e = e.trouves(montres, total, restants, attente);
            assert_eq!(e.elements, e.elements_courts);
            e.elements
        };
        assert_eq!(elements(12, None, 0, Finie), "12 résultats");
        assert_eq!(elements(12, Some(54), 0, Finie), "12 résultats sur 54");
        assert_eq!(elements(0, None, 0, Finie), "Aucun résultat");
        assert_eq!(elements(0, Some(54), 0, Finie), "Aucun résultat sur 54");
        assert_eq!(
            elements(10_000, None, 9_240, Finie),
            "10 000 premiers résultats sur 19 240"
        );
        // En cours : ce qui est déjà là se compte, mais « aucun » serait faux.
        assert_eq!(elements(3, None, 0, Courte), "3 résultats");
        assert_eq!(elements(0, None, 0, Courte), "");
        assert_eq!(elements(0, Some(54), 0, Courte), "");
        assert_eq!(elements(3, Some(54), 0, Longue), "Recherche…");
        // Un échec ne dit pas qu'il n'y a rien, ni que tout est là.
        assert_eq!(elements(0, None, 0, Echouee), "");
        assert_eq!(elements(0, Some(54), 0, Echouee), "");
        assert_eq!(elements(1, None, 0, Echouee), "1 résultat au moins");
        assert_eq!(elements(3, Some(54), 0, Echouee), "3 résultats au moins");
        assert_eq!(
            elements(10_000, None, 9_240, Echouee),
            "10 000 premiers résultats sur 19 240 au moins"
        );
        // « Partout » qui attend un nom n'est pas un dossier vide.
        assert_eq!(elements(0, None, 0, SansDemande), "");
        // La liste remplacée par une erreur : rien.
        let e = Etat::new((0, None), 0, None, false, None).trouves(0, None, 0, Longue);
        assert_eq!(e.elements, "");
    }

    #[test]
    fn un_parcours_dit_ce_qu_il_n_a_pas_vu() {
        let etat = |montres, total, arret, illisibles| {
            let bilan = BilanDuParcours { arret, illisibles };
            let e = Etat::new((0, None), montres, total, true, None);
            let e = e.trouves(montres, total, 0, Attente::Finie);
            let e = e.parcouru(montres, bilan);
            (e.elements, e.elements_courts)
        };
        let deux = |texte: &str| (texte.to_owned(), texte.to_owned());
        assert_eq!(etat(3, Some(54), None, 0), deux("3 résultats sur 54"));
        let texte = "3 résultats (1 dossier illisible)";
        assert_eq!(etat(3, None, None, 1), deux(texte));
        let texte = "10 000 premiers résultats (2 dossiers illisibles)";
        assert_eq!(etat(10_000, None, Some(Arret::Resultats), 2), deux(texte));
        let regardes = Some(Arret::Regardes(100_000));
        assert_eq!(
            etat(12, None, regardes, 0),
            (
                "12 résultats sur 100 000 éléments regardés".to_owned(),
                "12 résultats sur 100 000 regardés".to_owned()
            )
        );
        assert_eq!(
            etat(0, Some(54), regardes, 0).0,
            "Aucun résultat sur 100 000 éléments regardés"
        );
    }

    #[test]
    fn le_resultat_choisi_se_situe_avec_sa_taille() {
        let etat = |taille| Etat::new((1, taille), 7, None, true, None);
        let dossier = || Some(r"C:\Images".to_owned());
        let situe = |taille| etat(taille).situe(dossier(), taille);
        assert_eq!(situe(Some(1_153_434)).chemin, r"C:\Images");
        assert_eq!(situe(Some(1_153_434)).taille, "1,1 Mo");
        assert_eq!(situe(None).taille, "", "un dossier");
        // Sans dossier à montrer, la sélection la dit déjà.
        assert_eq!(etat(Some(5)).situe(None, Some(5)).taille, "");
    }

    #[test]
    fn un_lieu_distant_dit_quand_il_s_est_lu() {
        let etat = |choisis, lu_a, note: Option<&str>| {
            let e = Etat::new((choisis, None), 54, None, true, None);
            e.ailleurs(lu_a, note.map(str::to_owned), "Arrêter")
        };
        let lu = etat(0, Some("14:32"), None);
        assert_eq!(lu.elements, "54 éléments · Lu à 14:32");
        assert_eq!(lu.elements_courts, lu.elements);
        assert_eq!((&*lu.note, lu.bouton), ("", ""));
        assert!(lu.ailleurs && !Etat::new((0, None), 54, None, true, None).ailleurs);
        // La liste d'avant reste, avec son heure.
        let garde = etat(0, Some("14:32"), Some("Coupé."));
        assert_eq!(
            (&*garde.elements, &*garde.note, garde.bouton),
            ("54 éléments · Lu à 14:32", "Coupé.", "Arrêter")
        );
        // Lue à demi : ce n'est pas tout.
        let demi = etat(0, None, Some("Coupé."));
        assert_eq!(demi.elements, "54 éléments au moins");
        assert_eq!(demi.elements_courts, "54 éléments au moins");
        // Un choix ne la fait pas taire : elle ne se dit que là.
        assert_eq!(etat(2, None, Some("Coupé.")).note, "Coupé.");
        assert_eq!(etat(2, Some("14:32"), None).note, "");
        let vide = Etat::new((0, None), 0, None, false, None).ailleurs(Some("14:32"), None, "");
        assert_eq!(vide.elements, "");
    }

    #[test]
    fn un_partage_muet_dit_de_quand_est_sa_liste() {
        let etat = |lu_a| Etat::new((0, None), 54, None, true, None).muet(lu_a);
        let garde = etat(Some("14:32"));
        assert_eq!(garde.note, "Ne répond plus · lu à 14:32");
        assert_eq!(garde.elements, "54 éléments");
        let demi = etat(None);
        assert_eq!(demi.note, "Ne répond plus");
        assert_eq!(demi.elements, "54 éléments au moins");
        assert_eq!(demi.elements_courts, demi.elements);
    }

    #[test]
    fn a_plat_les_fichiers_se_comptent_sous_dossiers_compris() {
        let etat = |montres, total, dehors, lit| {
            let e = Etat::new((0, None), montres, total, true, None);
            let e = e.a_plat(montres, total, dehors, lit);
            (e.elements, e.elements_courts)
        };
        let tout = HorsDeLaVueAPlat::default();
        let (long, court) = etat(1234, None, tout, true);
        assert_eq!(long, "1 234 fichiers, sous-dossiers compris");
        assert_eq!(court, "1 234 fichiers, à plat");
        assert_eq!(etat(1, None, tout, false).1, "1 fichier, à plat");
        assert_eq!(etat(0, None, tout, false).1, "Aucun fichier, à plat");
        assert_eq!(etat(0, None, tout, true).0, "", "rien n'est encore trouvé");
        assert_eq!(
            etat(3, Some(1234), tout, false).0,
            "3 résultats sur 1 234, sous-dossiers compris"
        );

        let illisibles = HorsDeLaVueAPlat {
            illisibles: 3,
            ..tout
        };
        assert_eq!(
            etat(1234, None, illisibles, false).0,
            "1 234 fichiers, sous-dossiers compris (3 dossiers illisibles)"
        );
        let limite = HorsDeLaVueAPlat {
            illisibles: 1,
            limite: Some(100_000),
        };
        assert_eq!(
            etat(100_000, None, limite, false).1,
            "100 000 premiers fichiers, à plat (1 dossier illisible)"
        );
        assert_eq!(
            etat(0, Some(100_000), limite, false).0,
            "Aucun résultat sur les 100 000 premiers fichiers, sous-dossiers compris (1 dossier \
             illisible)"
        );
        // Des fichiers arrivent dans une liste déjà pleine : elle ne montre plus « les premiers ».
        let limite = HorsDeLaVueAPlat {
            illisibles: 0,
            ..limite
        };
        assert_eq!(
            etat(100_003, None, limite, false),
            (
                "Plus de 100 000 fichiers, sous-dossiers compris".to_owned(),
                "Plus de 100 000 fichiers, à plat".to_owned()
            )
        );
        assert_eq!(
            etat(3, Some(100_003), limite, false).1,
            "3 résultats sur plus de 100 000 fichiers, à plat"
        );
        assert_eq!(
            etat(99_998, None, limite, false).1,
            "99 998 premiers fichiers, à plat"
        );
        // La liste remplacée par une erreur : rien.
        let e = Etat::new((0, None), 0, None, false, None).a_plat(0, None, tout, false);
        assert_eq!(e.elements, "");
    }

    #[test]
    fn dossier_illisible_seul_l_espace_libre_reste() {
        let e = Etat::new((0, None), 0, None, false, Some(libre_lisible(313 * GO)));
        assert_eq!(e.selection, "");
        assert_eq!(e.elements, "");
        assert_eq!(e.libre, "313 Go libres");
    }
}
