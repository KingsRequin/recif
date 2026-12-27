use super::*;
use crate::requete::Endroit;

const LARGEUR: f32 = 784.0;

/// Les Détails : `n` lignes de 30 px dans une vue large de 784 px.
pub(super) fn details(n: usize) -> Grille {
    Grille::nouvelle(Forme::details(LARGEUR), n, &[])
}

/// Des tuiles d'au moins 120 px sur 150, à 6 px l'une de l'autre, dans 510 px : quatre par rangée,
/// de 123 px.
pub(super) fn tuiles(n: usize) -> Grille {
    let forme = Forme {
        largeur: 510.0,
        cellule_min: 120.0,
        hauteur: 150.0,
        ecart_x: 6.0,
        ecart_y: 6.0,
        une_colonne: false,
    };
    Grille::nouvelle(forme, n, &[])
}

pub(super) fn rect(x: f32, y: f32, largeur: f32, hauteur: f32) -> RectLogique {
    RectLogique {
        x,
        y,
        largeur,
        hauteur,
    }
}

/// 280 px au moins, sur 96, à 8 px l'une de l'autre ; dans une vue plus étroite, toute sa largeur.
#[test]
fn les_fiches_se_partagent_la_largeur() {
    let g = Grille::nouvelle(Forme::fiches(944.0), 7, &[]);
    assert_eq!(g.colonnes(), 3);
    assert_eq!(g.place(4), rect(952.0 / 3.0, 104.0, 928.0 / 3.0, 96.0));
    assert_eq!(g.hauteur(), 304.0);
    let etroite = Grille::nouvelle(Forme::fiches(200.0), 3, &[]);
    assert_eq!(etroite.place(1), rect(0.0, 104.0, 200.0, 96.0));
}

/// 184 px au moins : une jaquette de 168 px et 8 px de chaque côté. La hauteur ne suit pas la largeur.
#[test]
fn les_jeux_se_partagent_la_largeur() {
    let g = Grille::nouvelle(Forme::jeux(944.0), 7, &[]);
    assert_eq!(g.colonnes(), 5);
    assert_eq!(g.place(6), rect(189.6, 352.0, 185.6, 344.0));
    let etroite = Grille::nouvelle(Forme::jeux(150.0), 2, &[]);
    assert_eq!(etroite.place(1), rect(0.0, 352.0, 150.0, 344.0));
}

#[test]
fn details_place_trente_pixels_par_rang() {
    let g = details(54);
    assert_eq!((g.nombre(), g.colonnes()), (54, 1));
    assert_eq!(g.hauteur(), 1620.0);
    assert_eq!(g.place(0), rect(0.0, 0.0, LARGEUR, 30.0));
    assert_eq!(g.place(53), rect(0.0, 1590.0, LARGEUR, 30.0));
}

#[test]
fn des_tuiles_se_partagent_la_largeur() {
    let g = tuiles(9);
    assert_eq!(g.colonnes(), 4);
    assert_eq!(g.place(0), rect(0.0, 0.0, 123.0, 150.0));
    assert_eq!(g.place(6), rect(258.0, 156.0, 123.0, 150.0));
    // Trois rangées, la dernière d'une tuile ; aucun écart après elle.
    assert_eq!(g.hauteur(), 462.0);
    // Une vue plus étroite qu'une tuile en garde une par rangée.
    let etroite = Forme {
        largeur: 80.0,
        cellule_min: 120.0,
        ..Forme::details(80.0)
    };
    assert_eq!(Grille::nouvelle(etroite, 3, &[]).colonnes(), 1);
}

#[test]
fn rang_au_point_dit_none_sous_la_derniere() {
    let g = details(12);
    assert_eq!(g.rang_au_point(0.0, 0.0), Some(0));
    assert_eq!(g.rang_au_point(400.0, 29.9), Some(0));
    assert_eq!(g.rang_au_point(400.0, 30.0), Some(1));
    assert_eq!(g.rang_au_point(783.9, 359.9), Some(11));
    assert_eq!(g.rang_au_point(400.0, 360.0), None);
    // Au-dessus, à gauche, à droite.
    assert_eq!(g.rang_au_point(400.0, -0.1), None);
    assert_eq!(g.rang_au_point(-0.1, 10.0), None);
    assert_eq!(g.rang_au_point(LARGEUR, 10.0), None);
}

#[test]
fn rang_au_point_dit_none_dans_un_ecart() {
    let g = tuiles(6);
    assert_eq!(g.rang_au_point(122.0, 149.0), Some(0));
    assert_eq!(g.rang_au_point(125.0, 10.0), None);
    assert_eq!(g.rang_au_point(10.0, 152.0), None);
    assert_eq!(g.rang_au_point(130.0, 157.0), Some(5));
    // La place vide au bout de la dernière rangée.
    assert_eq!(g.rang_au_point(300.0, 157.0), None);
}

#[test]
fn visibles_du_haut_du_milieu_et_de_la_fin() {
    // 30 lignes de 30 px tiennent dans 900 px.
    assert_eq!(details(54).visibles(0.0, 900.0), 0..30);
    // Défilée de 50 lignes : il n'en reste que 4.
    assert_eq!(details(54).visibles(1500.0, 900.0), 50..54);
    // Tout en bas d'une très longue liste : la plage s'arrête à la dernière ligne.
    assert_eq!(details(10_000).visibles(299_970.0, 900.0), 9_999..10_000);
}

#[test]
fn visibles_compte_les_elements_coupes() {
    // Une ligne coupée en haut compte, comme en bas.
    assert_eq!(details(54).visibles(15.0, 900.0), 0..31);
    // Dans l'écart sous la première rangée, elle ne se voit plus ; la troisième commence à 312.
    assert_eq!(tuiles(20).visibles(152.0, 160.0), 4..8);
    assert_eq!(tuiles(20).visibles(149.0, 164.0), 0..12);
}

#[test]
fn visibles_bornes_aux_extremites() {
    assert_eq!(details(0).visibles(0.0, 900.0), 0..0);
    assert_eq!(details(54).visibles(9_000.0, 900.0), 54..54);
    assert_eq!(details(54).visibles(-40.0, 900.0), 0..30);
    // Une vue sans hauteur ne montre rien, même au milieu d'une ligne.
    for (haut, hauteur) in [(0.0, 0.0), (45.0, 0.0), (45.0, -10.0)] {
        assert!(details(54).visibles(haut, hauteur).is_empty());
    }
}

#[test]
fn ramener_ne_bouge_que_si_besoin() {
    // Vue de 300 px défilée de 600 px : lignes 20 à 29, toutes entières.
    let g = details(54);
    let ramener = |rang| g.ramener(rang, 600.0, 300.0);
    assert_eq!((ramener(20), ramener(29)), (600.0, 600.0));
    // Juste assez : celle d'avant au ras du haut, celle d'après au ras du bas.
    assert_eq!((ramener(19), ramener(30)), (570.0, 630.0));
    // Un pixel de défilement en plus ou en moins coupe la première ou la dernière.
    assert_eq!(g.ramener(20, 601.0, 300.0), 600.0);
    assert_eq!(g.ramener(29, 599.0, 300.0), 600.0);
}

#[test]
fn une_vue_plus_basse_qu_un_element() {
    let g = details(54);
    // Elle n'en montre aucun tout entier : son haut.
    assert_eq!(g.ramener(0, 0.0, 20.0), 0.0);
    assert_eq!(g.ramener(5, 0.0, 29.9), 150.0);
    assert_eq!(g.ramener(5, 170.0, 20.0), 150.0);
    // Ramené, il ne bouge plus : un défilement n'en appelle pas un autre.
    assert_eq!(g.ramener(5, 150.0, 29.9), 150.0);
    // Une vue d'un élément tout juste.
    assert_eq!(g.ramener(5, 0.0, 30.0), 150.0);
    assert_eq!(g.ramener(5, 150.0, 30.0), 150.0);
    // Une vue qui n'a pas de hauteur garde sa place.
    assert_eq!(g.ramener(5, 40.0, 0.0), 40.0);
}

#[test]
fn borner_reste_dans_le_contenu() {
    let g = details(54);
    assert_eq!(g.borner(-10.0, 300.0), 0.0);
    assert_eq!(g.borner(400.0, 300.0), 400.0);
    assert_eq!(g.borner(5_000.0, 300.0), 1320.0);
    // Tout tient : rien à défiler.
    assert_eq!(g.borner(40.0, 2_000.0), 0.0);
}

#[test]
fn une_page_compte_les_rangees_entieres() {
    // Une de moins que la vue n'en montre.
    assert_eq!(details(54).page(0, true, 900.0), 29);
    assert_eq!(details(54).page(0, true, 929.9), 29);
    // Trois rangées de 150 px et leurs écarts font 462 px.
    assert_eq!(tuiles(40).page(0, true, 462.0), 8);
    assert_eq!(tuiles(40).page(0, true, 461.0), 4);
}

#[test]
fn valeurs_absurdes() {
    let absurdes = [
        Grille::default(),
        details(0),
        Grille::nouvelle(Forme::details(0.0), 54, &[]),
        Grille::nouvelle(Forme::details(f32::NAN), 54, &[]),
        Grille::nouvelle(Forme::details(-18.0), 54, &[]),
        Grille::nouvelle(
            Forme {
                hauteur: 0.0,
                ..Forme::details(LARGEUR)
            },
            54,
            &[],
        ),
        Grille::nouvelle(
            Forme {
                ecart_y: f32::INFINITY,
                ..Forme::details(LARGEUR)
            },
            54,
            &[],
        ),
    ];
    for g in absurdes {
        assert_eq!(g.hauteur(), 0.0, "{g:?}");
        assert_eq!(g.visibles(0.0, 900.0), 0..0, "{g:?}");
        assert_eq!(g.rang_au_point(1.0, 1.0), None, "{g:?}");
        assert_eq!(g.place(3), RectLogique::default(), "{g:?}");
        assert_eq!(g.ramener(3, 0.0, 900.0), 0.0, "{g:?}");
        assert_eq!(g.borner(90.0, 900.0), 0.0, "{g:?}");
        assert_eq!(g.page(3, true, 900.0), 0, "{g:?}");
    }
    // Un défilement ou une hauteur qui ne sont pas des nombres.
    let g = details(54);
    for (haut, hauteur) in [(f32::NAN, 900.0), (0.0, f32::NAN), (f32::INFINITY, 900.0)] {
        assert!(g.visibles(haut, hauteur).is_empty());
        assert!(g.borner(haut, hauteur).is_finite());
        assert!(g.ramener(5, haut, hauteur).is_finite());
        assert!(g.page(5, true, hauteur) >= 5);
        assert!(g.page(5, false, hauteur) <= 5);
    }
    assert_eq!(g.rang_au_point(f32::NAN, 1.0), None);
    assert_eq!(g.rang_au_point(1.0, f32::NAN), None);
}

/// La liste compacte de `n` éléments, à cette largeur.
fn compacte(largeur: f32, n: usize) -> Grille {
    Grille::nouvelle(Forme::compacte(largeur), n, &[])
}

#[test]
fn compacte_compte_ses_colonnes() {
    for (largeur, colonnes) in [(237.0, 1), (467.0, 1), (468.0, 2), (944.0, 4)] {
        assert_eq!(compacte(largeur, 10).colonnes(), colonnes, "{largeur} px");
    }
    // 944 px : quatre colonnes de 230, à 8 px l'une de l'autre, sans écart entre les rangées.
    let g = compacte(944.0, 10);
    assert_eq!(g.place(1), rect(238.0, 0.0, 230.0, 26.0));
    assert_eq!(g.place(5), rect(238.0, 26.0, 230.0, 26.0));
    assert_eq!(g.hauteur(), 78.0);
    // Ce qui reste se partage.
    assert_eq!(compacte(700.0, 3).place(1), rect(354.0, 0.0, 346.0, 26.0));
}

#[test]
fn place_et_rang_au_point_se_repondent() {
    for largeur in [237.0, 787.5, 1853.0] {
        let g = compacte(largeur, 501);
        for rang in 0..=500 {
            let p = g.place(rang);
            let (droite, bas) = (p.x + p.largeur - 0.5, p.y + p.hauteur - 0.5);
            for (x, y) in [(p.x + 0.5, p.y), (droite, bas)] {
                assert_eq!(g.rang_au_point(x, y), Some(rang), "{largeur} px, {rang}");
            }
        }
    }
}

#[test]
fn un_ecart_n_est_a_personne() {
    let g = compacte(944.0, 6);
    assert_eq!(g.rang_au_point(229.0, 10.0), Some(0));
    assert_eq!(g.rang_au_point(234.0, 10.0), None, "entre deux colonnes");
    assert_eq!(g.rang_au_point(238.0, 10.0), Some(1));
    // Les rangées se touchent.
    assert_eq!(g.rang_au_point(10.0, 25.9), Some(0));
    assert_eq!(g.rang_au_point(10.0, 26.0), Some(4));
    // La fin de la dernière rangée, et le bord droit.
    assert_eq!(g.rang_au_point(500.0, 30.0), None);
    assert_eq!(g.rang_au_point(944.0, 10.0), None);
}

#[test]
fn voisin_dans_une_grille() {
    // Quatre colonnes, deux rangées et demie.
    let g = compacte(944.0, 10);
    let vers = |rang, sens| g.voisin(rang, sens);
    assert_eq!(vers(5, Sens::Gauche), Some(4));
    assert_eq!(vers(4, Sens::Gauche), Some(3), "la rangée d'avant");
    assert_eq!(vers(3, Sens::Droite), Some(4), "la rangée d'après");
    assert_eq!(vers(0, Sens::Gauche), None);
    assert_eq!(vers(9, Sens::Droite), None);
    assert_eq!(vers(6, Sens::Haut), Some(2));
    assert_eq!(vers(2, Sens::Haut), None);
    assert_eq!(vers(1, Sens::Bas), Some(5));
    assert_eq!(vers(5, Sens::Bas), Some(9));
    assert_eq!(vers(7, Sens::Bas), Some(9), "la dernière rangée est courte");
    assert_eq!(vers(8, Sens::Bas), None);
    assert_eq!(vers(12, Sens::Haut), None, "hors de la liste");
    assert_eq!(Grille::default().voisin(0, Sens::Bas), None);
}

#[test]
fn voisin_en_details() {
    let g = details(3);
    assert_eq!(g.voisin(1, Sens::Haut), Some(0));
    assert_eq!(g.voisin(1, Sens::Bas), Some(2));
    assert_eq!(g.voisin(0, Sens::Haut), None);
    assert_eq!(g.voisin(2, Sens::Bas), None);
    assert_eq!(g.voisin(1, Sens::Gauche), None);
    assert_eq!(g.voisin(1, Sens::Droite), None);
}

#[test]
fn la_page_garde_la_colonne() {
    // Quatre colonnes, 25 rangées et deux éléments ; une vue de dix rangées avance de neuf.
    let g = compacte(944.0, 102);
    assert_eq!(g.page(6, true, 260.0), 42);
    assert_eq!(g.page(42, false, 260.0), 6);
    assert_eq!(g.page(6, false, 260.0), 2, "la première rangée");
    assert_eq!(g.page(69, true, 260.0), 101, "la dernière rangée");
    assert_eq!(
        g.page(71, true, 260.0),
        101,
        "la dernière rangée est courte"
    );
    // En Détails, une page de vingt lignes en avance de dix-neuf.
    let d = details(50);
    assert_eq!(d.page(0, true, 600.0), 19);
    assert_eq!(d.page(40, true, 600.0), 49);
    assert_eq!(d.page(5, false, 600.0), 0);
    // Une vue plus basse que deux rangées avance quand même.
    assert_eq!(d.page(5, true, 20.0), 6);
    assert_eq!(Grille::default().page(3, true, 600.0), 0);
}

#[test]
fn miniatures_comptent_leurs_colonnes() {
    let g = Grille::nouvelle(Forme::miniatures(944.0, 132), 20, &[]);
    assert_eq!(g.colonnes(), 6);
    assert_eq!(g.place(0), rect(0.0, 0.0, 914.0 / 6.0, 170.0));
    assert_eq!((g.place(7).x, g.place(7).y), (914.0 / 6.0 + 6.0, 176.0));
    // Quatre rangées, sans écart après la dernière.
    assert_eq!(g.hauteur(), 4.0 * 176.0 - 6.0);
}

#[test]
fn une_colonne_dans_un_panneau_etroit() {
    let g = Grille::nouvelle(Forme::miniatures(240.0, 260), 3, &[]);
    assert_eq!(
        (g.colonnes(), g.place(1)),
        (1, rect(0.0, 284.0, 240.0, 278.0))
    );
    assert_eq!(cote_de_l_image(240.0, 260), 228.0);
    // Avant que la vue ait une largeur.
    assert_eq!(cote_de_l_image(0.0, 132), 0.0);
}

#[test]
fn la_taille_de_l_image_ne_depend_pas_de_la_largeur() {
    for largeur in [260.0, 944.0, 951.5, 1880.0] {
        assert_eq!(cote_de_l_image(largeur, 132), 120.0, "{largeur}");
        let forme = Forme::miniatures(largeur, 132);
        assert_eq!(Grille::nouvelle(forme, 9, &[]).place(0).hauteur, 170.0);
    }
}

/// Trois groupes, de 3, 1 et 6 éléments.
const GROUPES: [Groupe; 3] = [groupe(0, 0, 3), groupe(2, 3, 1), groupe(5, 4, 6)];

const fn groupe(ordre: u8, debut: usize, nombre: usize) -> Groupe {
    Groupe {
        endroit: Endroit::Dossier,
        ordre,
        debut,
        nombre,
        entete: true,
    }
}

/// Les dix éléments de [`GROUPES`] en liste compacte : quatre colonnes de 230 px et des rangées de 26 px.
/// Les en-têtes sont à 0, 66 et 132 px ; les rangées à 32, 98, 164 et 190.
pub(super) fn groupee() -> Grille {
    Grille::nouvelle(Forme::compacte(944.0), 10, &GROUPES)
}

/// Les mêmes en Détails : en-têtes à 0, 130 et 200 px, lignes à partir de 32, 162 et 232.
pub(super) fn details_groupes() -> Grille {
    Grille::nouvelle(Forme::details(LARGEUR), 10, &GROUPES)
}

#[test]
fn un_en_tete_decale_ce_qui_suit() {
    let entetes = |g: &Grille| -> Vec<(usize, RectLogique)> { g.entetes().collect() };
    let g = details_groupes();
    assert_eq!(g.place(0), rect(0.0, 32.0, LARGEUR, 30.0));
    assert_eq!(g.place(2).y, 92.0);
    // 8 px sous le groupe d'avant, son en-tête de 32 px, puis ses lignes.
    assert_eq!(g.place(3).y, 162.0);
    assert_eq!(g.place(4).y, 232.0);
    assert_eq!(g.hauteur(), 412.0);
    let tous = [
        (0, rect(0.0, 0.0, LARGEUR, 32.0)),
        (1, rect(0.0, 130.0, LARGEUR, 32.0)),
        (2, rect(0.0, 200.0, LARGEUR, 32.0)),
    ];
    assert_eq!(entetes(&g), tous);
    assert_eq!(entetes(&details(54)), []);

    // Chaque groupe commence une rangée ; la largeur reste celle de la vue.
    let g = groupee();
    assert_eq!(g.place(2), rect(476.0, 32.0, 230.0, 26.0));
    assert_eq!(g.place(3), rect(0.0, 98.0, 230.0, 26.0));
    assert_eq!(g.place(9), rect(238.0, 190.0, 230.0, 26.0));
    assert_eq!(g.hauteur(), 216.0);
    assert_eq!(entetes(&g)[1], (1, rect(0.0, 66.0, 944.0, 32.0)));

    // Ce qui se voit s'arrête aux en-têtes.
    let g = details_groupes();
    assert_eq!(g.visibles(0.0, 32.0), 0..0);
    assert_eq!(g.visibles(0.0, 162.0), 0..3);
    assert_eq!(g.visibles(122.0, 41.0), 3..4);
    assert_eq!(g.visibles(130.0, 0.0), 3..3);
    assert_eq!(g.visibles(192.0, 900.0), 4..10);
    assert_eq!(g.visibles(900.0, 900.0), 10..10);
    assert_eq!(groupee().visibles(58.0, 133.0), 3..10);
}

#[test]
fn ramener_en_haut_montre_l_en_tete() {
    let g = details_groupes();
    // Vers le haut, le premier d'un groupe vient avec son titre ; vers le bas, juste assez.
    assert_eq!(g.ramener(4, 300.0, 200.0), 200.0);
    assert_eq!(g.ramener(5, 300.0, 200.0), 262.0);
    assert_eq!(g.ramener(4, 0.0, 200.0), 62.0);
    // Déjà entier, il ne fait rien bouger, même son titre caché.
    assert_eq!(g.ramener(4, 232.0, 200.0), 232.0);
    // Une vue trop basse pour les deux montre l'élément.
    let haut = g.ramener(4, 300.0, 40.0);
    assert_eq!((haut, g.ramener(4, haut, 40.0)), (222.0, 222.0));
}

#[test]
fn un_point_dans_un_en_tete_n_est_a_personne() {
    let g = details_groupes();
    for y in [0.0, 31.9, 122.0, 130.0, 161.9, 195.0, 231.9, 412.0] {
        assert_eq!(g.rang_au_point(10.0, y), None, "{y}");
    }
    for (y, rang) in [(32.0, 0), (121.9, 2), (162.0, 3), (191.9, 3), (232.0, 4)] {
        assert_eq!(g.rang_au_point(10.0, y), Some(rang), "{y}");
    }
    let g = groupee();
    for rang in 0..10 {
        let p = g.place(rang);
        assert_eq!(g.rang_au_point(p.x + 1.0, p.y + 25.0), Some(rang));
    }
    // La place vide au bout du premier groupe, puis du deuxième.
    assert_eq!(g.rang_au_point(720.0, 40.0), None);
    assert_eq!(g.rang_au_point(250.0, 100.0), None);
}

#[test]
fn le_premier_groupe_sans_en_tete_ne_bouge_pas_quand_un_autre_arrive() {
    let forme = Forme::details(LARGEUR);
    let seul = Groupe {
        entete: false,
        ..groupe(0, 0, 3)
    };
    let avant = Grille::nouvelle(forme, 3, &[seul]);
    assert_eq!(avant, Grille::nouvelle(forme, 3, &[]));
    assert_eq!(avant.entetes().count(), 0);

    let apres = Grille::nouvelle(forme, 5, &[seul, groupe(1, 3, 2)]);
    for rang in 0..3 {
        assert_eq!(apres.place(rang), avant.place(rang));
    }
    // 90 px de lignes, 8 px, puis l'en-tête du second groupe.
    let entetes: Vec<(usize, f32)> = apres.entetes().map(|(i, place)| (i, place.y)).collect();
    assert_eq!(entetes, [(1, 98.0)]);
    assert_eq!(apres.place(3).y, 130.0);
    // Vers le haut, seul un groupe qui a un en-tête vient avec lui.
    assert_eq!(apres.ramener(0, 50.0, 60.0), 0.0);
    assert_eq!(apres.ramener(3, 150.0, 90.0), 98.0);
}

#[test]
fn bas_passe_au_groupe_suivant() {
    // 0 1 2 | 3 | 4 5 6 7 / 8 9
    let g = groupee();
    assert_eq!(g.voisin(0, Sens::Bas), Some(3));
    assert_eq!(g.voisin(2, Sens::Bas), Some(3), "la seule du groupe");
    assert_eq!(g.voisin(3, Sens::Bas), Some(4), "la même colonne");
    assert_eq!(g.voisin(5, Sens::Bas), Some(9));
    assert_eq!(
        g.voisin(7, Sens::Bas),
        Some(9),
        "la dernière rangée est courte"
    );
    assert_eq!(g.voisin(8, Sens::Bas), None);
    assert_eq!(g.voisin(8, Sens::Haut), Some(4));
    assert_eq!(g.voisin(6, Sens::Haut), Some(3));
    assert_eq!(g.voisin(3, Sens::Haut), Some(0));
    assert_eq!(g.voisin(1, Sens::Haut), None);
    // À gauche et à droite, celui d'avant et d'après.
    assert_eq!(g.voisin(3, Sens::Gauche), Some(2));
    assert_eq!(g.voisin(3, Sens::Droite), Some(4));
    // La même colonne d'un groupe à l'autre.
    let deux = [groupe(0, 0, 3), groupe(3, 3, 4)];
    let g = Grille::nouvelle(Forme::compacte(944.0), 7, &deux);
    assert_eq!(g.voisin(2, Sens::Bas), Some(5));
    assert_eq!(g.voisin(5, Sens::Haut), Some(2));
    assert_eq!(
        g.voisin(6, Sens::Haut),
        Some(2),
        "la rangée d'avant est courte"
    );
}

#[test]
fn une_page_compte_les_en_tetes() {
    // La page mène au plus loin qui tienne avec le départ dans la vue.
    let g = details_groupes();
    assert_eq!(g.page(0, true, 160.0), 3);
    assert_eq!(g.page(0, true, 159.0), 2);
    assert_eq!(g.page(2, true, 60.0), 3, "un pas au moins");
    assert_eq!(g.page(0, true, 5_000.0), 9);
    assert_eq!(g.page(9, false, 180.0), 4);
    assert_eq!(g.page(4, false, 100.0), 3);
    assert_eq!(g.page(3, false, 60.0), 2);
    assert_eq!(g.page(1, false, 5_000.0), 0);
    // En grille, elle garde la colonne.
    let g = groupee();
    assert_eq!(g.page(1, true, 400.0), 9);
    assert_eq!(g.page(9, false, 400.0), 1);
}
