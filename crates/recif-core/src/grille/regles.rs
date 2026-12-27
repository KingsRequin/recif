//! Des grilles tirées au sort, comparées à un modèle : chaque élément posé l'un après l'autre comme on
//! remplit une page, puis cherché en les regardant tous.
//!
//! Le calcul se fait en `f32` : à moins de [`FLOU`] d'un bord, l'un ou l'autre côté se vaut.

use essais_par_regles::prelude::*;

use super::*;
use crate::requete::Endroit;

const FLOU: f32 = 0.05;

/// Ce que demande la vue : la forme, et le nombre d'éléments de chaque groupe (un seul, sans en-tête,
/// quand rien n'est regroupé), avec ou sans en-tête (le premier étage d'une recherche n'en a pas).
#[derive(Clone, Debug)]
struct Page {
    forme: Forme,
    groupes: Vec<(usize, bool)>,
    regroupee: bool,
}

fn page() -> impl Strategy<Value = Page> {
    // Des quarts de pixel : les largeurs d'une fenêtre à 1,25 ou 1,5.
    let largeur = (4..8000_u16).prop_map(|quarts| f32::from(quarts) / 4.0);
    let forme = prop_oneof![
        largeur.clone().prop_map(Forme::details),
        largeur.clone().prop_map(Forme::compacte),
        largeur.clone().prop_map(Forme::fiches),
        (largeur, 96..=260_u16).prop_map(|(largeur, mini)| Forme::miniatures(largeur, mini)),
    ];
    let groupes = prop_oneof![
        (0..60_usize).prop_map(|nombre| (vec![(nombre, false)], false)),
        proptest::collection::vec((1..20_usize, any::<bool>()), 1..6)
            .prop_map(|groupes| (groupes, true)),
    ];
    (forme, groupes).prop_map(|(forme, (groupes, regroupee))| Page {
        forme,
        groupes,
        regroupee,
    })
}

/// Un élément posé : son rang est sa place dans [`Modele::poses`].
#[derive(Clone, Copy, Debug)]
struct Pose {
    rangee: usize,
    colonne: usize,
    /// Le premier rang de son groupe est dans sa rangée.
    sous_un_entete: bool,
    place: RectLogique,
}

struct Modele {
    colonnes: usize,
    poses: Vec<Pose>,
    entetes: Vec<f32>,
}

impl Modele {
    fn de(page: &Page) -> Self {
        let forme = page.forme;
        // Autant de cellules que la largeur en contient, une au moins.
        let tient = |n: usize| {
            let n = n as f32;
            n * forme.cellule_min + (n - 1.0) * forme.ecart_x <= forme.largeur
        };
        let colonnes = match forme.une_colonne {
            true => 1,
            false => (2..).find(|&n| !tient(n)).unwrap_or(2) - 1,
        };
        let ecarts = (colonnes - 1) as f32 * forme.ecart_x;
        let largeur = (forme.largeur - ecarts) / colonnes as f32;
        let mut modele = Self {
            colonnes,
            poses: Vec::new(),
            entetes: Vec::new(),
        };
        let (mut y, mut rangee) = (0.0, 0);
        for (i, &(nombre, entete)) in page.groupes.iter().enumerate() {
            // 8 px après le groupe d'avant, puis 32 px d'en-tête.
            y += if i == 0 { 0.0 } else { 8.0 };
            if entete {
                modele.entetes.push(y);
                y += 32.0;
            }
            for dedans in 0..nombre {
                let colonne = dedans % colonnes;
                if dedans > 0 && colonne == 0 {
                    y += forme.hauteur + forme.ecart_y;
                    rangee += 1;
                }
                modele.poses.push(Pose {
                    rangee,
                    colonne,
                    sous_un_entete: entete && dedans < colonnes,
                    place: RectLogique {
                        x: colonne as f32 * (largeur + forme.ecart_x),
                        y,
                        largeur,
                        hauteur: forme.hauteur,
                    },
                });
            }
            y += forme.hauteur;
            rangee += 1;
        }
        modele
    }

    /// Les rangs dont la place, élargie de `marge` de chaque côté, vérifie `touche`.
    fn rangs(&self, marge: f32, touche: impl Fn(Cotes) -> bool) -> Vec<usize> {
        let touche = |pose: &Pose| {
            let p = pose.place;
            touche(Cotes {
                gauche: p.x - marge,
                droite: p.x + p.largeur + marge,
                haut: p.y - marge,
                bas: p.y + p.hauteur + marge,
            })
        };
        (0..self.poses.len())
            .filter(|&rang| touche(&self.poses[rang]))
            .collect()
    }

    /// Dans cette rangée, l'élément de cette colonne, ou le dernier si elle est plus courte.
    fn dans_la_rangee(&self, rangee: usize, colonne: usize) -> Option<usize> {
        let ici = |p: &Pose| p.rangee == rangee && p.colonne <= colonne;
        self.poses.iter().rposition(ici)
    }
}

struct Cotes {
    gauche: f32,
    droite: f32,
    haut: f32,
    bas: f32,
}

fn grille(page: &Page) -> Grille {
    let mut debut = 0;
    let groupes: Vec<Groupe> = (page.groupes.iter().enumerate())
        .map(|(ordre, &(nombre, entete))| {
            debut += nombre;
            Groupe {
                endroit: Endroit::Dossier,
                ordre: ordre as u8,
                debut: debut - nombre,
                nombre,
                entete,
            }
        })
        .collect();
    let groupes = if page.regroupee { &groupes[..] } else { &[] };
    Grille::nouvelle(page.forme, debut, groupes)
}

fn proche(a: f32, b: f32) -> bool {
    (a - b).abs() < FLOU
}

/// `sur` ⊆ `trouves` ⊆ `peut_etre` : ce qui est franchement touché, trouvé, et tout juste touché.
fn encadre(sur: &[usize], trouves: &[usize], peut_etre: &[usize]) -> bool {
    sur.iter().all(|rang| trouves.contains(rang)) && trouves.iter().all(|r| peut_etre.contains(r))
}

proptest! {
    #![proptest_config(reglages(1000))]

    #[test]
    fn chaque_element_est_a_sa_place_et_s_y_retrouve(page in page()) {
        let (grille, modele) = (grille(&page), Modele::de(&page));
        prop_assert_eq!(grille.nombre(), modele.poses.len());
        if modele.poses.is_empty() {
            prop_assert_eq!((grille.hauteur(), grille.rang_au_point(1.0, 1.0)), (0.0, None));
            return Ok(());
        }
        prop_assert_eq!(grille.colonnes(), modele.colonnes);
        for (rang, pose) in modele.poses.iter().enumerate() {
            let (p, attendue) = (grille.place(rang), pose.place);
            prop_assert!(
                proche(p.x, attendue.x) && proche(p.y, attendue.y)
                    && proche(p.largeur, attendue.largeur) && p.hauteur == attendue.hauteur,
                "{} : {:?} au lieu de {:?}", rang, p, attendue
            );
            // Du rang à la place, et retour, jusque dans les coins.
            for (dx, dy) in [(0.5, 0.5), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let au_bord = |debut: f32, taille: f32, part: f32| {
                    debut + FLOU + part * (taille - 2.0 * FLOU)
                };
                let (x, y) = (au_bord(p.x, p.largeur, dx), au_bord(p.y, p.hauteur, dy));
                prop_assert_eq!(grille.rang_au_point(x, y), Some(rang), "en {}, {}", x, y);
            }
        }
        let dernier = modele.poses.last().unwrap().place;
        prop_assert!(proche(grille.hauteur(), dernier.y + dernier.hauteur));
        let entetes: Vec<f32> = grille.entetes().map(|(_, place)| place.y).collect();
        prop_assert_eq!(entetes.len(), modele.entetes.len());
        prop_assert!(entetes.iter().zip(&modele.entetes).all(|(&a, &b)| proche(a, b)));
    }

    #[test]
    fn un_point_et_un_rectangle_touchent_ce_qui_est_dessous(
        page in page(),
        (x, y) in (-0.2..1.2_f32, -0.2..1.2_f32),
        (largeur, hauteur) in (0.0..1.2_f32, 0.0..1.2_f32),
    ) {
        let (grille, modele) = (grille(&page), Modele::de(&page));
        let etendue = grille.hauteur().max(50.0);
        let (x, y) = (x * page.forme.largeur, y * etendue);

        let au_point = |marge| {
            modele.rangs(marge, |c| c.gauche <= x && x < c.droite && c.haut <= y && y < c.bas)
        };
        let trouve: Vec<usize> = grille.rang_au_point(x, y).into_iter().collect();
        prop_assert!(encadre(&au_point(-FLOU), &trouve, &au_point(FLOU)), "au point : {:?}", trouve);

        let zone = RectLogique {
            x,
            y,
            largeur: largeur * page.forme.largeur,
            hauteur: hauteur * etendue,
        };
        let (droite, bas) = (x + zone.largeur, y + zone.hauteur);
        let vide = zone.largeur <= 0.0 || zone.hauteur <= 0.0;
        let touches = |marge| {
            modele.rangs(marge, |c| {
                !vide && c.gauche < droite && x < c.droite && c.haut < bas && y < c.bas
            })
        };
        let plages = grille.dans(&zone);
        let trouves: Vec<usize> = plages.iter().cloned().flatten().collect();
        prop_assert!(trouves.is_sorted_by(|a, b| a < b), "dans l'ordre, une fois : {:?}", plages);
        prop_assert!(plages.iter().all(|plage| !plage.is_empty()));
        prop_assert!(
            encadre(&touches(-FLOU), &trouves, &touches(FLOU)),
            "{:?} touche {:?}, pas {:?}", zone, touches(0.0), plages
        );
    }

    #[test]
    fn ce_qui_se_voit_et_ou_defiler(
        page in page(),
        rang in 0..100_usize,
        haut in 0.0..1.3_f32,
        hauteur in 1..1500_u16,
        vers_le_bas: bool,
    ) {
        let (grille, modele) = (grille(&page), Modele::de(&page));
        let nombre = modele.poses.len();
        let (haut, hauteur) = (haut * grille.hauteur(), f32::from(hauteur));
        let visibles = |haut: f32, marge| modele.rangs(marge, |c| c.haut < haut + hauteur && haut < c.bas);
        let vus: Vec<usize> = grille.visibles(haut, hauteur).collect();
        prop_assert!(encadre(&visibles(haut, -FLOU), &vus, &visibles(haut, FLOU)), "vus : {:?}", vus);
        if nombre == 0 {
            return Ok(());
        }

        // L'élément du curseur se voit tout entier, et la liste ne défile que s'il le faut.
        let rang = rang % nombre;
        let place = modele.poses[rang].place;
        let entier = |haut: f32| haut - FLOU <= place.y && place.y + place.hauteur <= haut + hauteur + FLOU;
        let apres = grille.ramener(rang, haut, hauteur);
        if hauteur >= place.hauteur {
            prop_assert!(entier(apres), "{} n'est pas entier, défilé de {}", rang, apres);
        } else {
            prop_assert!(proche(apres, place.y), "le haut de {} n'est pas en haut : {}", rang, apres);
        }
        if entier(haut) && place.y >= haut {
            prop_assert!(proche(apres, haut), "défilé de {} sans besoin", apres);
        }
        // Vers le haut, l'en-tête vient avec la première rangée de son groupe, s'il a la place.
        if modele.poses[rang].sous_un_entete && place.y < haut && place.hauteur + 32.0 <= hauteur {
            prop_assert!(proche(apres, place.y - 32.0), "l'en-tête reste caché : {}", apres);
        }

        // Un rang perdu, au-delà du dernier, part du dernier.
        let perdu = grille.page(nombre + rang, vers_le_bas, hauteur);
        prop_assert_eq!(perdu, grille.page(nombre - 1, vers_le_bas, hauteur));

        // Une page va à la rangée la plus loin qu'une vue montre avec celle d'où l'on part.
        let depart = modele.poses[rang];
        let ensemble = |p: &Pose, marge: f32| {
            let (premier, dernier) = if vers_le_bas { (place, p.place) } else { (p.place, place) };
            premier.y <= dernier.y && dernier.y + dernier.hauteur - premier.y <= hauteur + marge
        };
        let au_bord = |p: &Pose| ensemble(p, 2.0 * FLOU) != ensemble(p, -2.0 * FLOU);
        if !modele.poses.iter().any(au_bord) {
            let rangees = modele.poses.iter().filter(|p| ensemble(p, 0.0)).map(|p| p.rangee);
            let derniere = modele.poses[nombre - 1].rangee;
            let loin = if vers_le_bas {
                rangees.max().unwrap_or(0).max(depart.rangee + 1).min(derniere)
            } else {
                rangees.min().unwrap_or(derniere).min(depart.rangee.saturating_sub(1))
            };
            let attendu = if loin == depart.rangee {
                rang
            } else {
                modele.dans_la_rangee(loin, depart.colonne).unwrap()
            };
            prop_assert_eq!(grille.page(rang, vers_le_bas, hauteur), attendu, "une page");
        }
    }

    #[test]
    fn les_fleches_vont_au_voisin(page in page()) {
        let (grille, modele) = (grille(&page), Modele::de(&page));
        let nombre = modele.poses.len();
        for (rang, pose) in modele.poses.iter().enumerate() {
            let cote = |voisin: Option<usize>| voisin.filter(|&r| modele.colonnes > 1 && r < nombre);
            prop_assert_eq!(grille.voisin(rang, Sens::Gauche), cote(rang.checked_sub(1)));
            prop_assert_eq!(grille.voisin(rang, Sens::Droite), cote(Some(rang + 1)));
            let dessus = pose.rangee.checked_sub(1);
            let dessus = dessus.and_then(|r| modele.dans_la_rangee(r, pose.colonne));
            prop_assert_eq!(grille.voisin(rang, Sens::Haut), dessus, "au-dessus de {}", rang);
            let dessous = modele.dans_la_rangee(pose.rangee + 1, pose.colonne);
            prop_assert_eq!(grille.voisin(rang, Sens::Bas), dessous, "sous {}", rang);
        }
        prop_assert_eq!(grille.voisin(nombre, Sens::Haut), None);
    }
}
