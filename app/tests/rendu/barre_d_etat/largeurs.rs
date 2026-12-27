//! La barre du bas à toute largeur (R142, R167) : ce qui cède, dans quel ordre, et l'état qui
//! reste entier.

use super::balayage::{Fenetre, mesurer, photographier};
use super::mesures::{Textes, assert_une_bascule, rangees, textes_coupes};
use super::*;

/// Ce que le balayage d'une opération a vu.
#[derive(Default)]
struct Bilan {
    fautes: Vec<String>,
    avec_libelles: u32,
    libelles_partis: u32,
    etat_entier: u32,
    etat_cede: u32,
    /// Le nombre de rangées de la barre, par opération (puis sans opération) et par largeur.
    rangees: Vec<(usize, u32, u32)>,
}

impl Bilan {
    fn ajouter(&mut self, autre: Self) {
        self.fautes.extend(autre.fautes);
        self.avec_libelles += autre.avec_libelles;
        self.libelles_partis += autre.libelles_partis;
        self.etat_entier += autre.etat_entier;
        self.etat_cede += autre.etat_cede;
        self.rangees.extend(autre.rangees);
    }
}

#[test]
fn la_ligne_de_l_operation_cede_avant_l_etat_a_toute_largeur() {
    // R142, de 640 à 1920 px par pas de 20 px, de 2 px autour des bascules (la barre sur deux
    // rangées sous 980 px, l'état sur deux lignes sous 988 px), avec une opération au long
    // libellé (sans nom, ou citant un long nom), ou au court libellé à côté d'un avis qui cite
    // un long nom, et deux autres en cours. La barre cède dans cet ordre : le nom cité s'abrège,
    // les libellés des actions partent, le libellé se coupe à sa fin, le nom cité dans un avis
    // s'abrège, l'état passe sur deux lignes en petit, puis la barre passe sur deux rangées. À
    // chaque largeur :
    // - les éléments et l'espace libre ne sont jamais coupés, ni la sélection sans avis, à
    //   l'échelle 1 comme à 1,5 (sans avis, puis avec le long avis) : ils se retrouvent tels que
    //   l'état les dessine entiers, sur une ligne ou sur deux en petit ;
    // - le choix de la vue reste à sa place dans la carte, comme sans opération : avant le bouton
    //   des options sur une rangée, au bord sur la seconde de deux. Le ✕ et le
    //   « +2 », rangés avant lui dans la même disposition, y restent donc aussi ;
    // - tant que les actions gardent leurs libellés (leur part de la barre est celle d'une barre
    //   sans opération à 1920 px), l'état est entier et le libellé n'est pas coupé à sa fin : le
    //   même libellé dont la dernière lettre change se lit autrement. Entier, l'état est, contre
    //   le choix de la vue, celui d'une barre sans opération à 1920 px, avec le même avis ; sous
    //   760 px de carte, où il passe sur deux lignes, celui d'une barre sans opération à la même
    //   largeur (sans libellés d'actions elle non plus). Une barre sans opération à la même
    //   largeur ne suffit pas au-dessus : ses actions gardent leurs libellés, et un long avis y
    //   est abrégé quand la barre d'une opération le montre entier ;
    // - sinon, l'état reste entier tant que le libellé montre une lettre. Réduit à « … » (ou
    //   absent, sous 900 px de carte), le libellé se lit pareil quelle que soit sa première
    //   lettre : sinon, il pouvait encore céder ;
    // - les libellés des actions et le nombre de rangées sont les mêmes au début d'une opération
    //   seule (0 %) et à sa fin avec douze autres (100 %, « +12 ») : rien ne bascule en pleine
    //   opération.
    // Plus large, la barre ne repasse jamais sur deux rangées, avec chaque opération comme sans
    // opération.
    let avis_long = format!("Annulé : le renommage de {}.", cite(NOM_LONG));
    let libelles = [
        (
            "Mise à la corbeille de 12 345 éléments".to_owned(),
            "suppression",
            "",
        ),
        (
            "Annulation du déplacement de 12 345 éléments".to_owned(),
            "deplacement",
            "",
        ),
        (
            format!("Renommage de {}", cite(NOM_LONG)),
            "deplacement",
            "",
        ),
        // L'écart entre l'avis entier et son nom abrégé dépasse ce libellé tout entier.
        (
            "Copie de 12 345 éléments".to_owned(),
            "copie",
            avis_long.as_str(),
        ),
    ];
    // Le même libellé, sa première ou sa dernière lettre changée.
    let changee = |libelle: &str, derniere: bool| {
        let mut lettres: Vec<char> = libelle.chars().collect();
        let lettre = if derniere {
            lettres.last_mut()
        } else {
            lettres.first_mut()
        }
        .unwrap();
        *lettre = if *lettre == 'W' { 'M' } else { 'W' };
        lettres.into_iter().collect::<String>()
    };
    // Une fenêtre où `notes.txt` est choisi, avec cet avis, puis cette opération (`suite`).
    let fenetre = |echelle, avis: &str, suite: &str| {
        let mut gestes = r#"{ choisir = "notes.txt" }"#.to_owned();
        if !avis.is_empty() {
            gestes += &format!(r#", {{ avis = "{avis}" }}"#);
        }
        Fenetre {
            hauteur: 200,
            echelle,
            fichiers: r#""Photos/", "notes.txt:2048""#.to_owned(),
            hotes: "",
            gestes: gestes + suite,
        }
    };
    let operation = |echelle, libelle: &str, (genre, avis): (&str, &str), part, autres| {
        let suite = format!(
            r#", {{ operation = "{libelle}", genre = "{genre}", part = {part}, autres = {autres} }}"#
        );
        fenetre(echelle, avis, &suite)
    };
    let mut largeurs: Vec<u32> = (640..=1920)
        .step_by(20)
        .chain((972..=998).step_by(2))
        .collect();
    largeurs.sort_unstable();
    largeurs.dedup();
    // Sans opération ; au début d'une opération seule, puis à sa fin avec douze autres.
    let (premier, genre, _) = &libelles[0];
    let mut fenetres = vec![
        fenetre("1", "", ""),
        fenetre("1", &avis_long, ""),
        operation("1", premier, (genre, ""), "0", 0),
        operation("1", premier, (genre, ""), "1", 12),
    ];
    // À 1,5, sans avis puis avec le long avis.
    let agrandis = [&libelles[0], &libelles[3]];
    for (libelle, genre, avis) in agrandis {
        fenetres.push(operation("1.5", libelle, (genre, avis), "0.45", 2));
    }
    for (libelle, genre, avis) in &libelles {
        let quoi = (*genre, *avis);
        fenetres.push(operation("1", libelle, quoi, "0.45", 2));
        fenetres.push(operation("1", &changee(libelle, true), quoi, "0.45", 2));
        // La place se compte sur la ligne la plus large, « 100 % » et « +99 » : plus courte, elle
        // laisse encore une lettre sur quelques pixels.
        fenetres.push(operation("1", libelle, quoi, "1", 99));
        fenetres.push(operation("1", &changee(libelle, false), quoi, "1", 99));
    }
    let photos = photographier(&fenetres, &largeurs);
    let ([sans, avec_avis, seule, finie, agrandies @ ..], par_libelle) = photos.split_at(6) else {
        unreachable!("six fenêtres avant celles des libellés");
    };
    // Les actions avec leurs libellés, jusqu'au bout de « Plus » : une barre sans opération, à
    // 1920 px. Rangées à gauche, elles sont les mêmes à toute largeur où elles les gardent (une
    // image plus étroite qu'elles ne les a pas).
    let large = sans.a(1920);
    let fin_des_actions = large.derniere_colonne_dessinee_avant(large.debut_avant_la_vue());
    let actions = |image: &Image| {
        if image.largeur <= fin_des_actions {
            return Vec::new();
        }
        image.zone(image.hauteur - 40, image.hauteur, 0, fin_des_actions + 1)
    };
    let actions_libellees = actions(&large);
    // Les `largeur` dernières colonnes de la barre du bas. L'état entier, sur une ligne, rangé
    // contre le choix de la vue, d'après une barre sans opération à 1920 px (sans avis, puis avec
    // le long avis) : ces colonnes, de 2 px avant l'état jusqu'au bord, et leur nombre.
    let droite = |image: &Image, largeur: u32| {
        image.zone(
            image.hauteur - 40,
            image.hauteur,
            image.largeur - largeur,
            image.largeur,
        )
    };
    let entier = |image: &Image| {
        let largeur = image.largeur - (image.debut_avant_la_vue() - 2);
        (droite(image, largeur), largeur)
    };
    let etats_entiers = [entier(&large), entier(&avec_avis.a(1920))];
    // Les textes de l'état, entiers, tels qu'ils se dessinent sur une ligne (une barre sans
    // opération à 1920 px) et sur deux en petit (à 900 px : 672 px de carte), à 1 puis à 1,5.
    let references = [("1", 1.0), ("1.5", 1.5)].map(|(option, echelle)| {
        let photos = photographier(&[fenetre(option, "", "")], &[900, 1920]);
        [
            Textes::sur_une_ligne(&photos[0].a(1920), echelle),
            Textes::sur_deux_lignes(&photos[0].a(900), echelle),
        ]
    });
    // Le bas de la fenêtre jusqu'au premier bouton d'action, sur la hauteur de deux rangées : il
    // change avec les libellés des actions (la marge des boutons) et le nombre de rangées, pas
    // avec la part faite (quand la ligne de l'opération ouvre la seconde rangée, seul son picto y
    // entre, avant la jauge).
    let disposition = |image: &Image| image.zone(image.hauteur - 90, image.hauteur, 0, 245);
    let vue = |image: &Image| {
        let apres = if rangees(image) == 2 {
            0
        } else {
            BOUTON_DES_OPTIONS
        };
        // Sans le bord de la carte, 14 px avant celui de la fenêtre.
        let bord = image.largeur - apres;
        image.colonnes_dessinees(bord - CHOIX_DE_LA_VUE, bord - 14)
    };
    let bilans = mesurer(&largeurs, |&largeur| {
        let mut bilan = Bilan::default();
        let (temoin, temoin_avis) = (sans.a(largeur), avec_avis.a(largeur));
        (bilan.rangees).push((libelles.len(), largeur, rangees(&temoin)));
        if disposition(&seule.a(largeur)) != disposition(&finie.a(largeur)) {
            bilan.fautes.push(format!(
                "{largeur} px : les libellés des actions ou le nombre de rangées changent avec la \
                 part faite ou le « +N »"
            ));
        }
        for (n, ((libelle, _, avis), photos)) in
            (libelles.iter().zip(par_libelle.chunks(4))).enumerate()
        {
            let (sans, (etat_large, droite_large)) = if avis.is_empty() {
                (&temoin, &etats_entiers[0])
            } else {
                (&temoin_avis, &etats_entiers[1])
            };
            let etat = sans.debut_avant_la_vue() - 2;
            // La carte fait la fenêtre moins 228 px.
            let etat_entier = |image: &Image| {
                if largeur - 228 >= 760 {
                    droite(image, *droite_large) == *etat_large
                } else {
                    image.barre_depuis(etat) == sans.barre_depuis(etat)
                }
            };
            let image = photos[0].a(largeur);
            bilan.rangees.push((n, largeur, rangees(&image)));
            let mut faute = |texte: &str| {
                (bilan.fautes).push(format!("{largeur} px, « {libelle} » : {texte}"));
            };
            for texte in textes_coupes(&image, &references[0], !avis.is_empty(), 1.0) {
                faute(&format!("{texte} coupé"));
            }
            if vue(&image) != vue(sans) {
                faute("le choix de la vue a bougé, ou un autre dessin le touche");
            } else if actions(&image) == actions_libellees {
                // Les actions gardent leurs libellés : rien d'autre ne cède.
                if !etat_entier(&image) {
                    faute("les actions gardent leurs libellés, l'état cède");
                }
                if image.barre_d_etat() == photos[1].a(largeur).barre_d_etat() {
                    faute("les actions gardent leurs libellés, le libellé est coupé à sa fin");
                }
                bilan.avec_libelles += 1;
            } else {
                bilan.libelles_partis += u32::from(actions(sans) == actions_libellees);
                if etat_entier(&image) {
                    bilan.etat_entier += 1;
                } else {
                    // L'état cède, ou passe sur la seconde rangée (le libellé y est caché, sous
                    // 900 px de carte).
                    let (pleine, autre) = (photos[2].a(largeur), photos[3].a(largeur));
                    if pleine.barre_d_etat() != autre.barre_d_etat() {
                        faute("l'état cède, le libellé montre encore une lettre");
                    }
                    bilan.etat_cede += 1;
                }
            }
        }
        for ((libelle, _, avis), photos) in agrandis.into_iter().zip(agrandies) {
            let image = photos.a(largeur);
            for texte in textes_coupes(&image, &references[1], !avis.is_empty(), 1.5) {
                (bilan.fautes).push(format!("{largeur} px à 1,5, « {libelle} » : {texte} coupé"));
            }
        }
        bilan
    });
    let mut bilan = Bilan::default();
    for de_la_largeur in bilans {
        bilan.ajouter(de_la_largeur);
    }
    assert!(bilan.fautes.is_empty(), "{}", bilan.fautes.join("\n"));
    bilan.rangees.sort_unstable();
    for n in 0..=libelles.len() {
        let suite: Vec<(u32, u32)> = bilan
            .rangees
            .iter()
            .filter(|r| r.0 == n)
            .map(|r| (r.1, r.2))
            .collect();
        let nom = libelles.get(n).map_or("sans opération", |l| l.0.as_str());
        assert_une_bascule(&suite, nom);
    }
    // Le balayage passe par chaque cas : les libellés des actions gardés, puis partis pour
    // l'opération, l'état entier sans eux, puis cédant faute de place.
    assert!(
        bilan.avec_libelles > 0
            && bilan.libelles_partis > 0
            && bilan.etat_entier > 0
            && bilan.etat_cede > 0,
        "{} avec libellés, {} libellés partis, {} états entiers, {} cédant",
        bilan.avec_libelles,
        bilan.libelles_partis,
        bilan.etat_entier,
        bilan.etat_cede
    );
}

#[test]
fn sans_operation_un_long_etat_reste_entier_juste_au_dessus_de_500_px_de_carte() {
    // R142, sans opération, de longs textes d'état : 120 éléments choisis avec leur taille, la
    // recherche ouverte (« 120 sélectionnés (12,6 Mo) », « 120 résultats sur 420 »). De 640 à
    // 1000 px par pas de 4 px, autour de 728 px (500 px de carte, sous lesquels la barre passe
    // sur deux rangées) et de 988 px (760 px de carte, sous lesquels l'état passe sur deux
    // lignes en petit) :
    // - la sélection, les éléments et l'espace libre ne sont jamais coupés, à l'échelle 1 comme
    //   à 1,5 : ils se retrouvent tels que l'état les dessine entiers, sur une ligne ou sur deux
    //   en petit ;
    // - plus large, la barre ne repasse jamais sur deux rangées.
    let mut fichiers: Vec<String> = (1..=120)
        .map(|i| format!(r#""rapport-{i:03}.pdf:110000""#))
        .collect();
    fichiers.extend((1..=300).map(|i| format!(r#""note-{i:03}.txt""#)));
    let fenetre = |echelle| Fenetre {
        hauteur: 200,
        echelle,
        fichiers: fichiers.join(", "),
        hotes: "",
        gestes: r#"{ choisir = "rapport-001.pdf" }, { touche = "a", ctrl = true },
  { touche = "f", ctrl = true }, { saisie = "rapport" }"#
            .to_owned(),
    };
    let echelles = [(1.0, "1"), (1.5, "1.5")];
    let largeurs: Vec<u32> = (640..=1000).step_by(4).chain([1920]).collect();
    let photos = photographier(&echelles.map(|(_, option)| fenetre(option)), &largeurs);
    // L'état entier sur une ligne (à 1920 px) et sur deux en petit (à 900 px : 672 px de carte).
    let references = [0, 1].map(|i| {
        let (echelle, _) = echelles[i];
        [
            Textes::sur_une_ligne(&photos[i].a(1920), echelle),
            Textes::sur_deux_lignes(&photos[i].a(900), echelle),
        ]
    });
    let (_, balayees) = largeurs.split_last().expect("des largeurs");
    let coupes = mesurer(balayees, |&largeur| {
        let textes = (echelles.iter().zip(&photos)).zip(&references).flat_map(
            |((&(echelle, option), photos), references)| {
                let coupes = textes_coupes(&photos.a(largeur), references, false, echelle);
                (coupes.into_iter())
                    .map(move |texte| format!("{largeur} px à {option} : {texte} coupé"))
            },
        );
        textes.collect::<Vec<String>>()
    });
    let fautes = coupes.concat();
    assert!(fautes.is_empty(), "{}", fautes.join("\n"));
    let suite = mesurer(balayees, |&largeur| {
        (largeur, rangees(&photos[0].a(largeur)))
    });
    assert_une_bascule(&suite, "sans opération, un long état");
}

#[test]
fn pendant_une_operation_un_long_etat_garde_son_plancher_lisible() {
    // R142, les mêmes longs textes d'état à côté de la plus large des opérations (« 100 % », « +99 ») :
    // dans les fenêtres les plus étroites, tout a déjà cédé, jusqu'à la jauge. L'état ne descend
    // pas sous sa largeur lisible pour autant.
    let mut fichiers: Vec<String> = (1..=120)
        .map(|i| format!(r#""rapport-{i:03}.pdf:110000""#))
        .collect();
    fichiers.extend((1..=300).map(|i| format!(r#""note-{i:03}.txt""#)));
    let choix = r#"{ choisir = "rapport-001.pdf" }, { touche = "a", ctrl = true },
  { touche = "f", ctrl = true }, { saisie = "rapport" }"#;
    let operation =
        r#", { operation = "Copie de 12 345 éléments", genre = "copie", part = 1, autres = 99 }"#;
    let fenetre = |suite: &str| Fenetre {
        hauteur: 200,
        echelle: "1",
        fichiers: fichiers.join(", "),
        hotes: "",
        gestes: format!("{choix}{suite}"),
    };
    let temoin = photographier(&[fenetre("")], &[900, 1920]);
    let references = [
        Textes::sur_une_ligne(&temoin[0].a(1920), 1.0),
        Textes::sur_deux_lignes(&temoin[0].a(900), 1.0),
    ];
    let largeurs: Vec<u32> = (640..=1000).step_by(4).collect();
    let photos = photographier(&[fenetre(operation)], &largeurs);
    let coupes = mesurer(&largeurs, |&largeur| {
        let coupes = textes_coupes(&photos[0].a(largeur), &references, false, 1.0);
        (coupes.into_iter())
            .map(|texte| format!("{largeur} px : {texte} coupé"))
            .collect::<Vec<String>>()
    });
    let fautes = coupes.concat();
    assert!(fautes.is_empty(), "{}", fautes.join("\n"));
}

#[test]
fn chez_un_hote_une_operation_ne_pousse_pas_le_choix_de_la_vue() {
    // L'heure de la lecture allonge la ligne des éléments : au plus étroit, l'espace libre lui cède (R2370), et ce qui suit
    // reste dans la carte.
    let fenetre = |suite: &str| Fenetre {
        hauteur: 200,
        echelle: "1",
        fichiers: String::new(),
        hotes: r#"{ nom = "alpha", libre = 192415789056, fichiers = ["srv/a.txt:12", "srv/b.txt:12"] }"#,
        gestes: format!(
            r#"{{ touche = "l", ctrl = true }}, {{ saisie = "alpha:/srv" }}, {{ touche = "Entree" }}, {{ attendre = 300 }}{suite}"#
        ),
    };
    let operation =
        r#", { operation = "Copie de 214 éléments", genre = "copie", part = 1, autres = 12 }"#;
    let largeurs: Vec<u32> = (640..=760).step_by(20).collect();
    let photos = photographier(&[fenetre(""), fenetre(operation)], &largeurs);
    for largeur in largeurs {
        let vue = |image: &Image| {
            let bord = image.largeur;
            image.colonnes_dessinees(bord - CHOIX_DE_LA_VUE, bord - 14)
        };
        let (sans, avec) = (photos[0].a(largeur), photos[1].a(largeur));
        assert_eq!(rangees(&sans), 2, "{largeur} px");
        assert_eq!(rangees(&avec), 2, "{largeur} px");
        assert_eq!(
            vue(&avec),
            vue(&sans),
            "{largeur} px : le choix de la vue a bougé"
        );
    }
}
