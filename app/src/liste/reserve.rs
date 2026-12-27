//! La réserve de cellules (R801, R802) : quel élément montre chaque cellule de la liste. Une cellule
//! est un emplacement, posé par Slint une fois pour toutes ; défiler la fait passer à un autre
//! élément, et elle garde le sien tant qu'il se voit, même quand d'autres arrivent ou partent avant
//! lui : le survol et le clic en cours restent sur leur fichier.

use std::ops::Range;

use recif_core::grille::Grille;

use crate::contenu::Ecart;

/// Les cellules de la liste.
#[derive(Debug, Default)]
pub struct Reserve {
    /// Par cellule : l'élément qu'elle montre (`None` : aucun, elle est cachée).
    emplacements: Vec<Option<usize>>,
    /// Celle où un bouton de la souris est tenu.
    tenu: Option<usize>,
}

impl Reserve {
    /// La liste montre `plage` : chaque rang y a son emplacement. Un rang déjà placé garde le sien,
    /// les autres prennent ceux des rangs partis, puis de nouveaux ; ceux qui restent se cachent.
    /// L'emplacement tenu n'est jamais repris, même hors de la vue. Rend ceux dont le contenu
    /// change.
    pub fn suivre(&mut self, plage: Range<usize>) -> Vec<usize> {
        let mut places = vec![false; plage.len()];
        let mut libres = Vec::new();
        for (i, montre) in self.emplacements.iter().enumerate() {
            match montre.filter(|rang| plage.contains(rang)) {
                Some(rang) => places[rang - plage.start] = true,
                None if self.tenu != Some(i) => libres.push(i),
                None => {}
            }
        }
        // Le premier libre sert d'abord.
        libres.reverse();
        let mut changes = Vec::new();
        for rang in plage.clone().filter(|rang| !places[rang - plage.start]) {
            let i = libres.pop().unwrap_or_else(|| {
                self.emplacements.push(None);
                self.emplacements.len() - 1
            });
            self.emplacements[i] = Some(rang);
            changes.push(i);
        }
        for i in libres {
            if self.emplacements[i].take().is_some() {
                changes.push(i);
            }
        }
        changes
    }

    /// Rejoue les changements des entrées : chaque emplacement suit son élément ; celui d'un élément
    /// parti se cache.
    pub fn rejouer(&mut self, ecarts: &[Ecart]) {
        for e in &mut self.emplacements {
            *e = e.and_then(|rang| suivre_l_element(rang, ecarts));
        }
    }

    /// Tous les éléments ont changé pendant qu'un bouton est tenu : chaque emplacement est à reprendre,
    /// sauf celui qu'on tient, caché jusqu'au relâché. Slint garde la souris à sa cellule.
    pub fn vider(&mut self) {
        self.emplacements.fill(None);
    }

    /// Un bouton de la souris est tenu sur cet emplacement ; sur aucun.
    pub fn tenir(&mut self, emplacement: Option<usize>) {
        self.tenu = emplacement;
    }

    /// Celui où un bouton est tenu.
    pub fn tenu(&self) -> Option<usize> {
        self.tenu
    }

    /// L'emplacement qui montre l'élément de ce rang.
    pub fn emplacement(&self, rang: usize) -> Option<usize> {
        self.emplacements.iter().position(|e| *e == Some(rang))
    }

    /// L'élément que montre cet emplacement ; `None` s'il est caché.
    pub fn rang(&self, emplacement: usize) -> Option<usize> {
        *self.emplacements.get(emplacement)?
    }

    /// Le nombre d'emplacements : il ne diminue qu'avec une réserve neuve (autre dossier, autre vue).
    pub fn taille(&self) -> usize {
        self.emplacements.len()
    }
}

/// Le rang, après des `ecarts`, de l'élément qui était au rang `rang` ; `None` s'il est parti.
pub(super) fn suivre_l_element(rang: usize, ecarts: &[Ecart]) -> Option<usize> {
    ecarts.iter().try_fold(rang, |rang, &ecart| match ecart {
        Ecart::Ajoute(i) if i <= rang => Some(rang + 1),
        Ecart::Retire(i) if i == rang => None,
        Ecart::Retire(i) if i < rang => Some(rang - 1),
        _ => Some(rang),
    })
}

/// Le défilement `haut` après des `ecarts` qui font passer les places de `avant` à `apres` : le
/// premier élément visible, même coupé, reste où il est à l'écran quand d'autres arrivent ou
/// partent avant lui. En haut de la liste, la vue y reste, et les nouveaux s'y montrent.
pub fn garder_en_place(haut: f32, avant: &Grille, apres: &Grille, ecarts: &[Ecart]) -> f32 {
    if haut <= 0.0 {
        return haut;
    }
    // Celui qui arrive ou part au rang du premier visible se montre, ou laisse le suivant, à sa
    // place : la vue ne bouge pas.
    let premier = avant.visibles(haut, 0.0).start;
    let rang = ecarts.iter().fold(premier, |rang, &ecart| match ecart {
        Ecart::Ajoute(i) if i < rang => rang + 1,
        Ecart::Retire(i) if i < rang => rang - 1,
        _ => rang,
    });
    haut + apres.place(rang).y - avant.place(premier).y
}

#[cfg(test)]
mod tests {
    use recif_core::grille::Forme;

    use super::Ecart::{Ajoute, Change, Retire};
    use super::*;

    fn details(n: usize) -> Grille {
        Grille::nouvelle(Forme::details(784.0), n, &[])
    }

    /// Les rangs montrés, dans l'ordre.
    fn montres(r: &Reserve) -> Vec<usize> {
        let mut rangs: Vec<usize> = (0..r.taille()).filter_map(|e| r.rang(e)).collect();
        rangs.sort_unstable();
        rangs
    }

    #[test]
    fn un_rang_visible_garde_son_emplacement() {
        let mut r = Reserve::default();
        assert_eq!(r.suivre(0..5), [0, 1, 2, 3, 4]);
        let avant: Vec<_> = (2..5).map(|rang| r.emplacement(rang)).collect();
        // Défilée de deux : seuls les deux emplacements libérés changent.
        let mut changes = r.suivre(2..7);
        changes.sort_unstable();
        assert_eq!(changes, [0, 1]);
        assert_eq!(montres(&r), [2, 3, 4, 5, 6]);
        let apres: Vec<_> = (2..5).map(|rang| r.emplacement(rang)).collect();
        assert_eq!(avant, apres);
        assert!(r.suivre(2..7).is_empty());
    }

    #[test]
    fn un_emplacement_de_trop_se_cache_puis_resert() {
        let mut r = Reserve::default();
        r.suivre(0..5);
        let mut changes = r.suivre(0..3);
        changes.sort_unstable();
        assert_eq!(changes, [3, 4]);
        assert_eq!((r.taille(), montres(&r)), (5, vec![0, 1, 2]));
        // Caché, il ne change plus.
        assert!(r.suivre(0..3).is_empty());
        assert_eq!(r.suivre(0..4).len(), 1);
        assert_eq!((r.taille(), montres(&r)), (5, vec![0, 1, 2, 3]));
    }

    #[test]
    fn une_cellule_garde_son_element_quand_d_autres_arrivent() {
        let mut r = Reserve::default();
        r.suivre(10..15);
        let (douze, quatorze) = (r.emplacement(12).unwrap(), r.emplacement(14).unwrap());
        // Deux arrivent avant l'élément 12, un part ; un autre arrive après lui.
        r.rejouer(&[Ajoute(0), Ajoute(11), Retire(3), Ajoute(14), Change(13)]);
        assert_eq!(r.rang(douze), Some(13));
        // L'élément 14 est passé au rang 15, puis au 16.
        assert_eq!(r.rang(quatorze), Some(16));
        r.suivre(11..17);
        assert_eq!(r.rang(douze), Some(13));
        assert_eq!(montres(&r), [11, 12, 13, 14, 15, 16]);
    }

    #[test]
    fn un_element_parti_libere_sa_cellule() {
        let mut r = Reserve::default();
        r.suivre(0..4);
        let deux = r.emplacement(2).unwrap();
        let trois = r.emplacement(3).unwrap();
        r.rejouer(&[Retire(2)]);
        assert_eq!((r.rang(deux), r.rang(trois)), (None, Some(2)));
        assert_eq!(r.suivre(0..4), [deux]);
        assert_eq!(r.rang(deux), Some(3));
    }

    #[test]
    fn videe_la_reserve_garde_l_emplacement_tenu() {
        let mut r = Reserve::default();
        r.suivre(0..3);
        r.tenir(Some(1));
        r.vider();
        r.suivre(0..3);
        assert_eq!((r.rang(1), r.taille()), (None, 4));
        assert_eq!(montres(&r), [0, 1, 2]);
        // Relâché, il resert.
        r.tenir(None);
        assert_eq!(r.suivre(0..4), [1]);
        assert_eq!(r.rang(1), Some(3));
    }

    #[test]
    fn l_emplacement_tenu_n_est_jamais_repris() {
        let mut r = Reserve::default();
        r.suivre(0..5);
        let tenu = r.emplacement(1).unwrap();
        r.tenir(Some(tenu));
        // Loin de là : il garde son élément, et un emplacement de plus sert.
        assert!(!r.suivre(100..105).contains(&tenu));
        assert_eq!(r.rang(tenu), Some(1));
        assert_eq!(
            (r.taille(), montres(&r)),
            (6, vec![1, 100, 101, 102, 103, 104])
        );
        // Son élément parti, il n'en prend pas un autre sous le bouton.
        r.rejouer(&[Retire(1)]);
        assert_eq!(r.rang(tenu), None);
        r.suivre(200..206);
        assert_eq!((r.rang(tenu), r.taille()), (None, 7));
        // Lâché, il resert.
        r.tenir(None);
        r.suivre(300..307);
        assert!(r.rang(tenu).is_some());
        assert_eq!(r.taille(), 7);
    }

    #[test]
    fn la_reserve_ne_grandit_pas_au_defilement() {
        let g = details(10_000);
        let mut r = Reserve::default();
        let hauteur = 900.0;
        let pas = |haut: f32| (haut < g.borner(f32::INFINITY, hauteur)).then_some(haut + 8.0);
        let sauts = [150_000.0, 3_000.0, 0.0];
        for haut in std::iter::successors(Some(0.0), |&h| pas(h)).chain(sauts) {
            let plage = g.visibles(haut, hauteur);
            r.suivre(plage.clone());
            assert_eq!(montres(&r), plage.collect::<Vec<_>>());
        }
        // 900 px montrent 31 lignes au plus.
        assert_eq!(r.taille(), 31);
    }

    #[test]
    fn la_vue_suit_les_elements_arrives_ou_partis_au_dessus_d_elle() {
        let garder = |haut, ecarts: &[Ecart]| {
            let compte = |f: fn(&Ecart) -> bool| ecarts.iter().filter(|e| f(e)).count();
            let arrives = compte(|e| matches!(e, Ajoute(_)));
            let partis = compte(|e| matches!(e, Retire(_)));
            garder_en_place(
                haut,
                &details(100),
                &details(100 + arrives - partis),
                ecarts,
            )
        };
        // Vue à la ligne 50 : ce qui arrive ou part avant elle la décale d'une ligne ; ce qui
        // arrive à son rang ou après, non.
        assert_eq!(
            garder(1500.0, &[Ajoute(10), Ajoute(50), Retire(60), Change(2)]),
            1560.0
        );
        assert_eq!(garder(1500.0, &[Retire(3), Retire(50)]), 1470.0);
        // Les écarts se suivent : la deuxième arrivée au rang 50 est avant la ligne regardée,
        // descendue au rang 51 par la première.
        assert_eq!(garder(1500.0, &[Ajoute(0), Ajoute(50)]), 1560.0);
        // Une ligne coupée en haut reste la ligne regardée, avec son reste de défilement.
        assert_eq!(garder(1515.0, &[Ajoute(50), Ajoute(49)]), 1545.0);
        // En haut de la liste, rien ne bouge.
        assert_eq!(garder(0.0, &[Ajoute(0), Retire(0)]), 0.0);
        // Sans place connue, rien ne se décale.
        let vide = Grille::default();
        assert_eq!(garder_en_place(90.0, &vide, &vide, &[Ajoute(0)]), 90.0);
    }

    #[test]
    fn a_plusieurs_par_rangee_la_vue_suit_la_rangee() {
        let tuiles = |n| {
            let forme = Forme {
                largeur: 400.0,
                cellule_min: 100.0,
                hauteur: 100.0,
                ..Forme::default()
            };
            Grille::nouvelle(forme, n, &[])
        };
        // Quatre par rangée, vue à la dixième : le 40e élément reste dans sa rangée, puis passe à la
        // suivante.
        let un = garder_en_place(1000.0, &tuiles(80), &tuiles(81), &[Ajoute(0)]);
        assert_eq!(un, 1000.0);
        let quatre = garder_en_place(1000.0, &tuiles(80), &tuiles(84), &[Ajoute(0); 4]);
        assert_eq!(quatre, 1100.0);
    }
}
