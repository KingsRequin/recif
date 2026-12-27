//! Un fichier écrit à la main de n'importe quelle façon, et n'importe quels changements : ce qui n'est pas la clé
//! changée reste à l'octet près.

use essais_par_regles::prelude::*;

use super::*;

/// Une ligne du fichier, et la clé dont elle parle ; les commentaires et les clés inconnues n'en ont pas.
type Ligne = (Option<&'static str>, String);

/// Une clé et ses façons de s'écrire, justes ou fausses, avant toute table.
const SEULES: [(&str, &[&str]); 9] = [
    (
        "theme",
        &[
            "theme = 'clair'",
            "theme=3",
            "\"theme\" = \"windows\"",
            " theme = [1, 2]",
            "theme = [ # au thème.\n  1 ]",
        ],
    ),
    (
        "dossier_demarrage",
        &["dossier_demarrage = 'D:\\x'", "dossier_demarrage = ''"],
    ),
    (
        "voir_caches",
        &[
            "voir_caches = true",
            "voir_caches = false",
            "voir_caches = 'x'",
        ],
    ),
    (
        "vue_par_defaut",
        &[
            "vue_par_defaut = { mini = 140, z = 1 }",
            "vue_par_defaut.genre = 'compacte'",
            "vue_par_defaut = 0",
        ],
    ),
    (
        "roles_disques",
        &[
            "roles_disques = { e = 'a', E = 'b', Q = 'c' }",
            "roles_disques.E = 'x'",
            "roles_disques = {}",
            "roles_disques = {\n  E = 'x', # au E.\n  F = 'y', # au F.\n}",
        ],
    ),
    (
        "couleurs_disques",
        &[
            "couleurs_disques = {E='jeux',F='?'}",
            "couleurs_disques.E = 'voix'",
        ],
    ),
    (
        "hotes_caches",
        &[
            "hotes_caches = ['a','b']",
            "hotes_caches = []",
            "hotes_caches = [ 1, 'b', ]",
            "hotes_caches = 'a'",
            "hotes_caches = [ # au début.\n  'a', # au a.\n  'b' # au b.\n  # au fond.\n]",
        ],
    ),
    (
        "raccourcis",
        &[
            "raccourcis = { coller = 'F2' }",
            "raccourcis.\"coller\" = 'F2'",
        ],
    ),
    (
        "favoris",
        &[
            "favoris = []",
            "favoris = [{nom='A',chemin='D:\\a',picto='x'}, 3, {nom='B',chemin='D:\\b',picto='x'}]",
            "favoris = 4",
            "favoris = [\n  # au favori A.\n  { nom = 'A', chemin = 'D:\\a', picto = 'x' }, # au favori a.\n  { nom = 'B', chemin = 'D:\\b', picto = 'x' } # au favori b.\n]",
        ],
    ),
];

/// La même, en table à en-tête : chaque ligne.
const TABLES: [(&str, &[&str]); 6] = [
    (
        "vue_par_defaut",
        &[
            "[vue_par_defaut]",
            "mini = 140",
            "colonne = 'x'",
            "decroissant = true",
        ],
    ),
    (
        "roles_disques",
        &["[roles_disques]", "E = 'x'", "ee = 'y'", "  F = 4"],
    ),
    ("couleurs_disques", &["[ couleurs_disques ]", "E = 'voix'"]),
    (
        "raccourcis",
        &["[raccourcis]", "coller = 'F2'", "'autre' = 2"],
    ),
    (
        "favoris",
        &[
            "[[favoris]]",
            "nom = 'A'",
            "chemin = 'D:\\a'",
            "picto = 'x'",
            "z = [ # au z.\n  1 ]",
            "[[favoris]]",
            "nom = 'faux'",
            "[[favoris]]",
            "chemin = 'D:\\b'",
            "nom = 'B'",
            "picto = 'x'",
            "[favoris.plus]",
            "z = 2",
        ],
    ),
    (
        "favoris",
        &[
            "[[favoris]]",
            "nom = 'A'",
            "chemin = 'D:\\a'",
            "picto = 'x'",
        ],
    ),
];

#[derive(Debug, Clone)]
struct Fichier {
    lignes: Vec<Ligne>,
    fin: &'static str,
    marque: bool,
    coupe: bool,
}

impl Fichier {
    fn texte(&self) -> String {
        let marque = if self.marque { "\u{feff}" } else { "" };
        let mut texte = marque.to_owned();
        for (_, ligne) in &self.lignes {
            texte.push_str(ligne);
            texte.push_str(self.fin);
        }
        if self.coupe {
            texte.truncate(texte.trim_end().len());
        }
        texte
    }
}

/// Ce que chaque ligne reçoit autour d'elle : rien, une ligne vide, un commentaire au-dessus, un autre au bout.
fn autour() -> impl Strategy<Value = Vec<u8>> {
    vec(0u8..10, 40)
}

fn fichier() -> impl Strategy<Value = Fichier> {
    let choix = |n: usize| vec((any::<bool>(), 0usize..12), n);
    (
        choix(SEULES.len()),
        choix(TABLES.len()),
        any::<u32>(),
        autour(),
        any::<[bool; 3]>(),
    )
        .prop_map(
            |(seules, tables, ordre, autour, [windows, marque, coupe])| {
                let mut prises = Vec::new();
                let mut haut: Vec<Ligne> = vec![(None, "inconnue = \"\"\"à\nmoi\"\"\"".into())];
                for ((la, forme), (cle, formes)) in seules.into_iter().zip(SEULES) {
                    if la {
                        prises.push(cle);
                        haut.push((Some(cle), formes[forme % formes.len()].into()));
                    }
                }
                let tour = ordre as usize % haut.len();
                haut.rotate_left(tour);
                let mut bas: Vec<Vec<Ligne>> = vec![vec![
                    (None, "[inconnue2.\"é\"]".into()),
                    (None, "x = 1".into()),
                ]];
                for ((la, _), (cle, lignes)) in tables.into_iter().zip(TABLES) {
                    if la && !prises.contains(&cle) {
                        prises.push(cle);
                        bas.push(lignes.iter().map(|l| (Some(cle), (*l).into())).collect());
                    }
                }
                let tour = ordre as usize % bas.len();
                bas.rotate_left(tour);
                let mut lignes = Vec::new();
                let mut autour = autour.into_iter().cycle();
                for (rang, (cle, ligne)) in haut
                    .into_iter()
                    .chain(bas.into_iter().flatten())
                    .enumerate()
                {
                    let quoi = autour.next().unwrap_or_default();
                    if quoi == 1 {
                        lignes.push((None, String::new()));
                    }
                    if quoi == 2 {
                        lignes.push((None, format!("# au-dessus {rang}.")));
                    }
                    match quoi {
                        3 => lignes.push((cle, format!("{ligne} # au bout {rang}."))),
                        _ => lignes.push((cle, ligne)),
                    }
                }
                let fin = if windows { "\r\n" } else { "\n" };
                for (_, ligne) in &mut lignes {
                    *ligne = ligne.replace('\n', fin);
                }
                Fichier {
                    lignes,
                    fin,
                    marque,
                    coupe,
                }
            },
        )
}

fn changement() -> impl Strategy<Value = Changement> {
    let theme = prop_oneof![
        Just(ChoixDuTheme::CommeWindows),
        Just(ChoixDuTheme::Sombre),
        Just(ChoixDuTheme::Clair)
    ];
    let texte = || {
        prop_oneof![
            Just(None),
            Just(Some(String::new())),
            Just(Some("n'\\".to_owned()))
        ]
    };
    let chemin = || {
        prop_oneof![Just(r"D:\a"), Just(r"d:\B"), Just(r"%USERPROFILE%\Music")]
            .prop_map(str::to_owned)
    };
    let geste = prop_oneof![
        chemin().prop_map(|c| GesteDeFavori::Ajouter(Favori::new("N", &c, "folder"))),
        chemin().prop_map(|c| GesteDeFavori::Retirer(c.into())),
        chemin().prop_map(|c| GesteDeFavori::Nommer(c.into(), "Neuf".into())),
        (chemin(), -2isize..3).prop_map(|(c, n)| GesteDeFavori::Avancer(c.into(), n)),
        (chemin(), prop_oneof![Just(r"F:\ailleurs"), Just(r"D:\a")])
            .prop_map(|(c, vers)| GesteDeFavori::Suivre(vec![(c.into(), vers.into())])),
        (chemin(), 0usize..3).prop_map(|(chemin, rang)| {
            GesteDeFavori::Retirer(FavoriVise {
                chemin,
                parmi: Some(rang),
            })
        }),
        (chemin(), 0usize..4).prop_map(|(c, rang)| {
            let mut favoris = vec![Favori::new("X", r"Q:\x", "folder"); rang];
            favoris.push(Favori::new("Revenu", &c, "folder"));
            GesteDeFavori::Remettre(FavoriRetire::de(&favoris, &c.into()).unwrap())
        }),
    ];
    let lettre = || prop_oneof![Just('e'), Just('E'), Just('F'), Just('Q')];
    let vue = prop_oneof![
        prop_oneof![Just(GenreVue::Details), Just(GenreVue::Compacte)].prop_map(ChampDeVue::Genre),
        (96u16..260).prop_map(ChampDeVue::Mini),
        any::<bool>().prop_map(ChampDeVue::Croissant),
        prop_oneof![Just(Colonne::Nom), Just(Colonne::Taille)].prop_map(ChampDeVue::Colonne),
    ];
    let autres = prop_oneof![
        theme.prop_map(Changement::Theme),
        texte().prop_map(|t| Changement::Depart(t.unwrap_or_default())),
        chemin().prop_map(Changement::Depart),
        vue.prop_map(Changement::Vue),
        any::<bool>().prop_map(Changement::Caches),
        (lettre(), texte()).prop_map(|(l, t)| Changement::Role(l, t)),
        (lettre(), any::<bool>())
            .prop_map(|(l, c)| Changement::CouleurDuDisque(l, c.then_some(Couleur::Ciel))),
        (prop_oneof![Just("a"), Just("b"), Just("c")], any::<bool>())
            .prop_map(|(h, c)| Changement::Hote(h.into(), c)),
        (prop_oneof![Just("coller"), Just("co ller")], texte())
            .prop_map(|(c, t)| Changement::Raccourci(c.into(), t)),
    ];
    prop_oneof![1 => geste.prop_map(Changement::Favoris), 2 => autres]
}

/// Les commentaires d'une entrée, qui peut tenir plusieurs lignes.
fn commentaires(entree: &str) -> impl Iterator<Item = &str> {
    (entree.lines()).filter_map(|ligne| ligne.find("# au").map(|ici| &ligne[ici..]))
}

proptest! {
    #![proptest_config(reglages(1500))]

    #[test]
    fn un_commentaire_et_une_cle_inconnue_survivent_a_chaque_changement(
        fichier in fichier(),
        changements in vec(changement(), 1..5),
    ) {
        let texte = fichier.texte();
        let (mut voulus, constat) = lu(&texte);
        prop_assert!(matches!(constat, Constat::Bon | Constat::Fausses(_)), "{:?}\n{}", constat, texte);
        let mut neuf = texte.clone();
        for changement in &changements {
            match reecrire(Some(neuf.as_bytes()), std::slice::from_ref(changement)) {
                Ok(octets) => neuf = String::from_utf8(octets).unwrap(),
                // Une valeur qui porte un commentaire : seules ces deux formes en ont un.
                Err(refus) => {
                    let commentee = texte.contains("# au thème.") || texte.contains("# au z.");
                    prop_assert!(commentee && matches!(refus, Constat::Fausses(_)), "{:?}\n{}", refus, texte);
                    continue;
                }
            }
            changement.appliquer(&mut voulus);
        }
        prop_assert_eq!(lu(&neuf).0, voulus, "{}\n---\n{}", texte, neuf);

        // Toutes les fins de ligne sont celles du fichier, et sa marque reste seule.
        prop_assert_eq!(neuf.matches('\r').count(), if fichier.fin == "\n" { 0 } else { neuf.matches('\n').count() });
        prop_assert_eq!(neuf.starts_with('\u{feff}'), fichier.marque);

        // Chaque commentaire, où qu'il soit.
        for (_, ligne) in &fichier.lignes {
            for commentaire in commentaires(ligne) {
                prop_assert_eq!(neuf.matches(commentaire).count(), 1, "{}\n---\n{}", texte, neuf);
            }
        }
        // Chaque ligne d'une autre clé, entière et dans le même ordre.
        let touchees = |cle: &str| changements.iter().any(|c| c.touche(cle));
        let mut reste = neuf.as_str();
        for (cle, ligne) in &fichier.lignes {
            let deplacable = cle.is_none() && ligne.starts_with("# au") && touchees("favoris");
            if ligne.is_empty() || deplacable || cle.is_some_and(&touchees) {
                continue;
            }
            let ici = reste.find(ligne.as_str());
            prop_assert!(ici.is_some(), "{:?}\n{}\n---\n{}", ligne, texte, neuf);
            reste = &reste[ici.unwrap() + ligne.len()..];
        }
        // Rien de changé : pas un octet.
        if lu(&texte) == lu(&neuf) && matches!(constat, Constat::Bon) && changements.len() == 1 {
            prop_assert_eq!(neuf, texte);
        }
    }
}
