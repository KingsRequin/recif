use std::path::Path;

use super::*;
use crate::comparaison::Precision;
use crate::entree::{Entree, attr};

const HEURE: i64 = 3_600_000;
const DATE_DEUX: Difference = Difference::TailleEtDate(Precision::Seconde);

fn fichier(nom: &str, taille: u64, modifie_ms: i64) -> Vu {
    Vu {
        entree: Entree {
            nom: nom.into(),
            taille,
            modifie_ms,
            ..Entree::default()
        },
        lien: false,
    }
}

fn dossier(nom: &str) -> Vu {
    let mut vu = fichier(nom, 0, 0);
    vu.entree.est_dossier = true;
    vu.entree.attributs = attr::DOSSIER;
    vu
}

fn avec(mut vu: Vu, attributs: u32) -> Vu {
    vu.entree.attributs |= attributs;
    vu
}

fn lien(mut vu: Vu) -> Vu {
    vu.lien = true;
    vu
}

fn lue(elements: Vec<Vu>) -> Lecture {
    Lecture {
        elements,
        manque: None,
    }
}

/// Les contenus de quelques dossiers de chaque côté, par leur chemin ; les autres sont vides.
type Disque<'a> = &'a [(&'a str, [Vec<Vu>; 2])];

fn lire(disque: Disque, chemin: &Path) -> [Lecture; 2] {
    let trouve = disque.iter().find(|(d, _)| Path::new(d) == chemin);
    let [a, b] = trouve.map(|(_, lus)| lus.clone()).unwrap_or_default();
    [lue(a), lue(b)]
}

/// Lit tout ce qui reste à lister ; rend les dossiers lus, dans l'ordre.
fn lister(e: &mut Ecarts, disque: Disque) -> Vec<String> {
    let mut lus = Vec::new();
    while let Some(a_lister) = e.a_lister() {
        let [a, b] = lire(disque, &a_lister.chemins[0]);
        e.remplir(a_lister.dossier, &a, &b);
        lus.push(a_lister.chemins[0].to_string_lossy().into_owned());
    }
    lus
}

fn de(disque: Disque) -> Ecarts {
    let mut e = Ecarts::nouveaux(1_000, false);
    lister(&mut e, disque);
    e
}

/// Ce que dit le premier côté de l'élément `nom` du dossier `ici`.
fn dit(e: &Ecarts, ici: &str, nom: &str) -> Difference {
    dit_de(e, 0, ici, nom)
}

fn dit_de(e: &Ecarts, cote: usize, ici: &str, nom: &str) -> Difference {
    let niveau = e.du_niveau(Path::new(ici)).expect("un dossier commun");
    let mut trouve = niveau[cote].iter().filter(|(n, _)| n == nom);
    trouve.next().expect("son élément").1
}

fn dedans(ecarts: usize, pas_compares: usize) -> Bilan {
    Bilan {
        ecarts,
        pas_compares,
        ..Bilan::default()
    }
}

#[test]
fn un_ecart_profond_marque_chaque_parent() {
    let disque: Disque = &[
        (
            "",
            [
                vec![dossier("a"), dossier("z")],
                vec![dossier("A"), dossier("z")],
            ],
        ),
        ("a", [vec![dossier("b")], vec![dossier("b")]]),
        (
            r"a\b",
            [
                vec![fichier("x", 1, 0), fichier("seul", 1, 0), dossier("entier")],
                vec![fichier("x", 2, 90_000)],
            ],
        ),
        ("z", [vec![], vec![]]),
    ];
    let e = de(disque);
    // Un dossier seul compte pour un : ce qu'il contient ne se lit pas.
    let trois = Bilan {
        entiers: 1,
        ..dedans(3, 0)
    };
    assert_eq!(dit(&e, "", "a"), Difference::Dedans(trois));
    assert_eq!(dit_de(&e, 1, "", "A"), Difference::Dedans(trois));
    assert_eq!(dit(&e, "a", "b"), Difference::Dedans(trois));
    assert_eq!(dit(&e, r"A\B", "x"), DATE_DEUX);
    assert_eq!(dit(&e, r"a\b", "seul"), Difference::Seul);
    assert_eq!(dit(&e, r"a\b", "entier"), Difference::Seul);
    assert_eq!(dit(&e, "", "z"), Difference::Dedans(Bilan::default()));
    assert_eq!(dit(&e, "", "a").numero(), 6);
    assert_eq!(dit(&e, "", "z").numero(), 0);
    assert_eq!(e.bilan(), trois);
}

/// Tout ce qui n'a pas été vu se dit, avec sa raison, et remonte jusqu'en haut.
#[test]
fn pas_lu_n_est_pas_pareil() {
    let f = || fichier("f", 5, 0);
    let nuage = attr::HORS_LIGNE;
    let protege = attr::CACHE | attr::SYSTEME;
    let cas: Vec<(&str, [Vec<Vu>; 2], Raison)> = vec![
        ("f", [vec![avec(f(), nuage)], vec![f()]], Raison::Nuage),
        ("f", [vec![f()], vec![avec(f(), nuage)]], Raison::Nuage),
        ("f", [vec![lien(f())], vec![f()]], Raison::Lien),
        ("f", [vec![f()], vec![lien(f())]], Raison::Lien),
        (
            "f",
            [vec![avec(f(), protege)], vec![avec(f(), protege)]],
            Raison::Protege,
        ),
        // Même seul, puisqu'aucune liste ne le montre.
        ("f", [vec![avec(f(), protege)], vec![]], Raison::Protege),
        (
            "a.",
            [vec![fichier("a.", 5, 0)], vec![fichier("a.", 5, 0)]],
            Raison::NomChange,
        ),
        (
            "a.",
            [vec![dossier("a.")], vec![dossier("a.")]],
            Raison::NomChange,
        ),
        (
            "d",
            [vec![lien(dossier("d"))], vec![dossier("d")]],
            Raison::Lien,
        ),
        (
            "d",
            [vec![avec(dossier("d"), nuage)], vec![dossier("d")]],
            Raison::Nuage,
        ),
        // Un dossier qui distingue la casse : lequel des deux est en face ?
        (
            "F",
            [vec![f(), fichier("F", 5, 0)], vec![f()]],
            Raison::Homonyme,
        ),
    ];
    for (nom, [a, b], raison) in cas {
        let disque: Disque = &[
            ("", [vec![dossier("haut")], vec![dossier("haut")]]),
            ("haut", [a, b]),
        ];
        let e = de(disque);
        assert_eq!(
            dit(&e, "haut", nom),
            Difference::PasCompare(raison),
            "{raison:?}"
        );
        assert_eq!(dit(&e, "haut", nom).numero(), 7);
        let Difference::Dedans(bilan) = dit(&e, "", "haut") else {
            panic!("{raison:?}");
        };
        assert!(
            bilan.pas_compares > 0 && bilan.ecarts == 0,
            "{raison:?} {bilan:?}"
        );
        assert_eq!(dit(&e, "", "haut").numero(), 7, "{raison:?}");
    }
}

#[test]
fn un_dossier_lu_en_partie_ne_prouve_aucune_absence() {
    let mut e = Ecarts::nouveaux(1_000, false);
    let racine = e.a_lister().unwrap();
    let haut = || lue(vec![dossier("d"), dossier("vide")]);
    e.remplir(racine.dossier, &haut(), &haut());
    let coupee = |elements| Lecture {
        elements,
        manque: Some(Raison::Illisible),
    };
    let d = e.a_lister().unwrap();
    let entiere = lue(vec![fichier("absent", 1, 0), fichier("vu", 1, 0)]);
    e.remplir(
        d.dossier,
        &entiere,
        &coupee(vec![fichier("vu", 2, 0), fichier("de trop", 1, 0)]),
    );
    let illisible = Difference::PasCompare(Raison::Illisible);
    assert_eq!(dit(&e, "d", "absent"), illisible);
    assert_eq!(dit(&e, "d", "vu"), Difference::Taille);
    // Le premier côté, lui, est lu en entier.
    assert_eq!(dit_de(&e, 1, "d", "de trop"), Difference::Seul);
    let vide = e.a_lister().unwrap();
    e.remplir(vide.dossier, &coupee(vec![]), &coupee(vec![]));
    assert_eq!(dit(&e, "", "vide"), Difference::Dedans(dedans(0, 1)));
    assert_eq!(e.bilan(), dedans(2, 2));
}

/// Une clé FAT garde l'heure à 2 s près, et peut la décaler d'une heure.
#[test]
fn une_date_arrondie_se_suppose_une_heure_d_ecart_se_lit() {
    let ici = vec![fichier("arrondi", 5, 10_000), fichier("decale", 5, 10_000)];
    let cle = vec![
        fichier("arrondi", 5, 12_000),
        fichier("decale", 5, 10_000 + HEURE),
    ];
    let mut e = de(&[("", [ici, cle])]);
    assert_eq!(dit(&e, "", "arrondi"), Difference::Suppose);
    assert_eq!(dit(&e, "", "decale"), Difference::EnCours);
    assert_eq!(dit(&e, "", "decale").numero(), 8);
    let lecture = e.a_lire().unwrap();
    assert_eq!(lecture.chemins, [Path::new("decale"), Path::new("decale")]);
    assert!(e.a_lire().is_none(), "une seule à la fois");
    e.lu(lecture.numero, Ok(Lus::Pareils(Source::Windows)));
    assert_eq!(dit(&e, "", "decale"), Difference::Lu(Source::Windows));
    let bilan = Bilan {
        supposes: 1,
        lus: 1,
        ..Bilan::default()
    };
    assert_eq!(e.bilan(), bilan);
}

#[test]
fn un_contenu_lu_dit_pareil_different_ou_pas_compare() {
    let trois = |date| {
        vec![
            fichier("a", 3, date),
            fichier("b", 2, date),
            fichier("c", 1, date),
        ]
    };
    let mut e = de(&[("", [trois(0), trois(HEURE)])]);
    assert_eq!(e.bilan().en_cours, 3);
    // Les plus petits d'abord.
    for (nom, resultat, dite) in [
        (
            "c",
            Ok(Lus::Pareils(Source::Windows)),
            Difference::Lu(Source::Windows),
        ),
        ("b", Ok(Lus::Differents), Difference::Contenu),
        (
            "a",
            Err(Raison::Change),
            Difference::PasCompare(Raison::Change),
        ),
    ] {
        let lecture = e.a_lire().unwrap();
        assert_eq!(lecture.chemins[0], Path::new(nom));
        e.lu(lecture.numero, resultat);
        assert_eq!(dit(&e, "", nom), dite);
    }
    assert!(e.a_lire().is_none());
    assert_eq!(
        e.bilan(),
        Bilan {
            lus: 1,
            ..dedans(1, 1)
        }
    );
}

#[test]
fn seul_le_dossier_touche_se_relit_et_ses_contenus_lus_restent() {
    let avant = |date| vec![fichier("lu", 5, date), fichier("autre", 5, date)];
    let racine = || {
        (
            "",
            [
                vec![dossier("d"), dossier("e")],
                vec![dossier("d"), dossier("e")],
            ],
        )
    };
    let mut e = de(&[racine(), ("d", [avant(0), avant(HEURE)])]);
    while let Some(lecture) = e.a_lire() {
        e.lu(lecture.numero, Ok(Lus::Pareils(Source::Windows)));
    }
    // Le dossier « d » a changé de date : rien n'est à relire de lui ni de ses voisins.
    e.toucher(0, Path::new("d"), false);
    assert!(!e.a_refaire());
    e.toucher(0, Path::new(r"D\AUTRE"), false);
    assert!(e.a_refaire());
    e.refaire();
    let disque: Disque = &[racine(), ("d", [avant(0), avant(HEURE)])];
    assert_eq!(lister(&mut e, disque), ["d"]);
    assert_eq!(
        dit(&e, "d", "lu"),
        Difference::Lu(Source::Windows),
        "rien ne l'a touché"
    );
    assert_eq!(
        dit(&e, "d", "autre"),
        Difference::EnCours,
        "son contenu a pu changer"
    );
    // Touché pendant sa lecture : ce qu'elle dit ne compte plus.
    let lecture = e.a_lire().unwrap();
    e.toucher(0, Path::new(r"d\autre"), false);
    e.lu(lecture.numero, Ok(Lus::Pareils(Source::Windows)));
    assert_eq!(dit(&e, "d", "autre"), Difference::EnCours);
    e.refaire();
    lister(&mut e, disque);
    assert!(e.a_lire().is_some(), "elle recommence");
}

#[test]
fn un_dossier_remplace_se_refait_en_entier() {
    let d = |taille| {
        (
            "d",
            [vec![fichier("f", taille, 0)], vec![fichier("f", 1, 0)]],
        )
    };
    let racine = || ("", [vec![dossier("d")], vec![dossier("d")]]);
    let mut e = de(&[racine(), d(2)]);
    assert_eq!(e.bilan(), dedans(1, 0));
    e.toucher(0, Path::new("d"), true);
    e.refaire();
    assert_eq!(lister(&mut e, &[racine(), d(1)]), ["", "d"]);
    assert_eq!(
        e.bilan(),
        Bilan {
            supposes: 1,
            ..Bilan::default()
        }
    );
    // Parti d'un côté, il emporte ce qu'il contenait.
    e.toucher(0, Path::new("d"), true);
    e.refaire();
    lister(&mut e, &[("", [vec![], vec![dossier("d")]])]);
    let entier = Bilan {
        entiers: 1,
        ..dedans(1, 0)
    };
    assert_eq!(e.bilan(), entier);
    assert_eq!(e.trouver(Path::new("d")), Trouve::Absent);
}

#[test]
fn chaque_cote_garde_son_orthographe_et_un_dossier_seul_ne_se_suit_pas() {
    let mut e = Ecarts::nouveaux(1_000, false);
    let racine = e.a_lister().unwrap();
    assert_eq!(e.trouver(Path::new("ÉTÉ")), Trouve::PasEncore);
    let a = lue(vec![dossier("Été"), dossier("un"), dossier("seul")]);
    e.remplir(
        racine.dossier,
        &a,
        &lue(vec![dossier("ÉTÉ"), dossier("un")]),
    );
    assert_eq!(
        e.trouver(Path::new("été")),
        Trouve::Commun(["Été".into(), "ÉTÉ".into()])
    );
    assert_eq!(e.trouver(Path::new("seul")), Trouve::Absent);
    // Ce qu'on regarde se lit d'abord.
    e.presser(Path::new("un"));
    assert_eq!(e.a_lister().unwrap().chemins[0], Path::new("un"));
}

/// Présent des deux côtés mais pas comparé : le dire absent d'un côté ferait croire à une sauvegarde incomplète.
#[test]
fn un_dossier_pas_compare_ne_se_dit_pas_absent() {
    let vus = || {
        vec![
            lien(dossier("lien")),
            avec(dossier("nuage"), attr::HORS_LIGNE),
        ]
    };
    let mut a = vus();
    a.push(dossier("seul"));
    let mut e = de(&[("", [a, vus()])]);
    for nom in ["lien", "NUAGE", r"lien\dedans"] {
        assert_eq!(e.trouver(Path::new(nom)), Trouve::PasCompare, "{nom}");
    }
    for nom in ["seul", r"seul\dedans", "jamais vu"] {
        assert_eq!(e.trouver(Path::new(nom)), Trouve::Absent, "{nom}");
    }
    // Une liste incomplète ne dit pas qu'il manque.
    e.toucher(0, Path::new("seul"), true);
    e.refaire();
    let racine = e.a_lister().unwrap();
    let coupee = Lecture {
        elements: vec![],
        manque: Some(Raison::Illisible),
    };
    e.remplir(racine.dossier, &lue(vec![dossier("seul")]), &coupee);
    for nom in ["seul", "jamais vu"] {
        assert_eq!(e.trouver(Path::new(nom)), Trouve::PasCompare, "{nom}");
    }
}

/// Ce que chaque dossier montre au bord : le plus grave de ce qu'il contient.
#[test]
fn un_dossier_se_marque_du_plus_grave() {
    let numero = |ecarts, pas_compares, memes, en_cours| {
        Difference::Dedans(Bilan {
            ecarts,
            pas_compares,
            memes,
            en_cours,
            lus: 1,
            ..Bilan::default()
        })
        .numero()
    };
    assert_eq!(numero(1, 1, 1, 1), 6);
    assert_eq!(numero(0, 1, 0, 1), 7);
    assert_eq!(numero(0, 0, 1, 1), 7, "ce n'est pas une copie");
    assert_eq!(numero(0, 0, 0, 1), 8, "pas encore vu");
    assert_eq!(numero(0, 0, 0, 0), 0);
    assert_eq!(Difference::Meme.numero(), 7);
    // Un vrai dossier, tant qu'un de ses fichiers reste à lire.
    let d = |date| vec![fichier("f", 1, date)];
    let racine = || vec![dossier("d")];
    let mut e = de(&[("", [racine(), racine()]), ("d", [d(0), d(HEURE)])]);
    assert_eq!(dit(&e, "", "d").numero(), 8);
    let lecture = e.a_lire().unwrap();
    e.lu(lecture.numero, Ok(Lus::Pareils(Source::Windows)));
    assert_eq!(dit(&e, "", "d").numero(), 0);
}

#[test]
fn trop_de_fichiers_se_dit_pas_compare() {
    let beaucoup = || {
        (0..10)
            .map(|i| fichier(&i.to_string(), 1, 0))
            .collect::<Vec<_>>()
    };
    let mut e = Ecarts::nouveaux(5, false);
    lister(&mut e, &[("", [beaucoup(), beaucoup()])]);
    assert_eq!(e.bilan(), dedans(0, 1));
    assert_eq!(e.manque(Path::new("")), Some(Raison::TropDeFichiers));
}

#[test]
fn ce_que_la_liste_ne_montre_pas_se_compte() {
    let a = vec![
        avec(fichier("cache", 1, 0), attr::CACHE),
        fichier("vu", 1, 0),
    ];
    let e = de(&[("", [a, vec![]])]);
    assert_eq!(
        e.bilan(),
        Bilan {
            caches: 1,
            ..dedans(2, 0)
        }
    );
}

/// Mille arbres tirés au hasard, changés par petits bouts : le bilan tenu à jour est celui d'un arbre refait.
#[test]
fn tenu_a_jour_il_vaut_un_arbre_refait() {
    let mut graine = 7_u64;
    let mut hasard = |n: u64| {
        graine = graine
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (graine >> 33) % n
    };
    let noms = ["", "a", "b", r"a\a", r"a\b", r"b\a"];
    for _ in 0..200 {
        let mut disque: Vec<(&str, [Vec<Vu>; 2])> = noms
            .iter()
            .map(|&n| (n, [Vec::new(), Vec::new()]))
            .collect();
        let mut e = de(&disque);
        for _ in 0..12 {
            let rang = hasard(noms.len() as u64) as usize;
            let cote = hasard(2) as usize;
            let nom = ["a", "b", "f", "g"][hasard(4) as usize];
            let vus = &mut disque[rang].1[cote];
            vus.retain(|v| v.entree.nom != nom);
            if hasard(4) > 0 {
                let vu = match nom {
                    "a" | "b" => dossier(nom),
                    _ => fichier(nom, hasard(2), hasard(2) as i64 * HEURE),
                };
                vus.push(vu);
            }
            e.toucher(cote, &Path::new(noms[rang]).join(nom), true);
            if hasard(2) == 0 {
                e.refaire();
                lister(&mut e, &disque);
            }
        }
        e.refaire();
        lister(&mut e, &disque);
        assert_eq!(e.bilan(), de(&disque).bilan(), "{disque:?}");
    }
}

/// « Tout lire » demande le disque même, et le bilan ne compte que ce qui en vient des deux côtés.
#[test]
fn tout_lire_se_fait_sur_le_disque() {
    let deux = || vec![fichier("a", 1, 0), fichier("b", 2, 0)];
    for tout_lire in [false, true] {
        let mut e = Ecarts::nouveaux(1_000, tout_lire);
        let date = if tout_lire { 0 } else { HEURE };
        let mut en_face = deux();
        en_face
            .iter_mut()
            .for_each(|vu| vu.entree.modifie_ms = date);
        lister(&mut e, &[("", [deux(), en_face])]);
        for source in [Source::Disque, Source::Windows] {
            let lecture = e.a_lire().unwrap();
            assert_eq!(lecture.du_disque, tout_lire);
            e.lu(lecture.numero, Ok(Lus::Pareils(source)));
        }
        assert_eq!((e.bilan().lus, e.bilan().du_disque), (2, 1));
    }
}

/// Entre un changement et sa reprise, il n'est plus dit pareil, ni lui ni aucun dossier au-dessus.
#[test]
fn ce_qui_a_change_est_en_cours_jusqu_a_sa_reprise() {
    let disque: Disque = &[
        ("", [vec![dossier("d")], vec![dossier("d")]]),
        (
            "d",
            [
                vec![fichier("f", 1, 0), fichier("g", 1, 0)],
                vec![fichier("f", 1, 0), fichier("g", 2, 0)],
            ],
        ),
    ];
    let mut e = de(disque);
    let avant = e.bilan();
    assert_eq!((avant.supposes, avant.ecarts), (1, 1));
    for _ in 0..3 {
        e.toucher(1, Path::new(r"d\f"), false);
    }
    assert_eq!(dit(&e, "d", "f"), Difference::EnCours);
    assert_eq!(dit(&e, "d", "g"), Difference::Taille);
    let un = Bilan {
        en_cours: 1,
        ..dedans(1, 0)
    };
    assert_eq!(dit(&e, "", "d"), Difference::Dedans(un));
    assert_eq!(e.bilan(), un);
    // Né depuis : il se compte aussi.
    e.toucher(0, Path::new(r"d\neuf"), true);
    // Un dossier remplacé : ce qu'on savait de lui ne vaut plus.
    e.toucher(0, Path::new("d"), true);
    assert_eq!(e.bilan().en_cours, 3);
    assert_eq!(dit(&e, "", "d"), Difference::EnCours);
    assert!(!e.finis());
    e.refaire();
    lister(&mut e, disque);
    assert_eq!(e.bilan(), avant);
    assert!(e.finis());
}

/// Touché avant sa lecture, un fichier ne se lit qu'une fois son dossier relu.
#[test]
fn un_fichier_touche_attend_sa_reprise_pour_se_lire() {
    let disque: Disque = &[("", [vec![fichier("f", 1, 0)], vec![fichier("f", 1, HEURE)]])];
    let mut e = de(disque);
    e.toucher(0, Path::new("f"), false);
    assert!(e.a_lire().is_none());
    assert_eq!(e.bilan().en_cours, 1);
    e.refaire();
    lister(&mut e, disque);
    let lecture = e.a_lire().unwrap();
    e.lu(lecture.numero, Ok(Lus::Pareils(Source::Windows)));
    assert!(e.finis());
}

/// Un nom que l'arbre ne connaît pas se dit : c'est peut-être le nom court d'un élément connu.
#[test]
fn un_nom_inconnu_se_dit() {
    let mut e = Ecarts::nouveaux(1_000, false);
    let inconnu = |e: &Ecarts, cote, nom: &str| {
        let trouve = e.inconnu(cote, Path::new(nom));
        trouve.map(|nom| nom.to_str().unwrap().to_owned())
    };
    assert_eq!(inconnu(&e, 0, r"UNDOSS~1\f"), None, "pas encore listé");
    let disque: Disque = &[
        (
            "",
            [
                vec![dossier("un dossier"), dossier("seul")],
                vec![dossier("Un Dossier")],
            ],
        ),
        ("un dossier", [vec![fichier("f", 1, 0)], vec![]]),
    ];
    lister(&mut e, disque);
    assert_eq!(inconnu(&e, 0, r"UNDOSS~1\f").as_deref(), Some("UNDOSS~1"));
    assert_eq!(inconnu(&e, 0, r"UN DOSSIER\F"), None);
    assert_eq!(inconnu(&e, 1, r"un dossier\f").as_deref(), Some("f"));
    assert_eq!(inconnu(&e, 0, r"seul\dedans"), None, "rien n'y est suivi");
}

/// Un changement d'un côté n'oblige pas à relire l'autre, sur un disque qui dort peut-être.
#[test]
fn le_cote_intact_garde_sa_liste() {
    let mut e = Ecarts::nouveaux(1_000, false);
    let a = [
        avec(fichier("Vu", 3, 5), attr::CACHE),
        dossier("d"),
        lien(fichier("l", 1, 0)),
    ];
    let racine = e.a_lister().unwrap().dossier;
    assert!(e.garde(racine, 0).is_none(), "jamais lu");
    e.remplir(racine, &lue(a.to_vec()), &lue(vec![dossier("d")]));
    e.a_lister().unwrap();
    e.toucher(1, Path::new("x"), true);
    e.refaire();
    let racine = e.a_lister().unwrap().dossier;
    assert!(e.garde(racine, 1).is_none(), "il a changé");
    let mut garde = e.garde(racine, 0).expect("rien n'y a changé").elements;
    garde.sort_by(|x, y| x.entree.nom.cmp(&y.entree.nom));
    let dits = |vus: &[Vu]| -> Vec<(Entree, bool)> {
        vus.iter().map(|vu| (vu.entree.clone(), vu.lien)).collect()
    };
    assert_eq!(dits(&garde), dits(&a));
    e.remplir(racine, &lue(garde), &lue(vec![dossier("d")]));
    // Pas vu en entier : à relire.
    e.toucher(1, Path::new("x"), true);
    let coupee = Lecture {
        elements: vec![],
        manque: Some(Raison::Illisible),
    };
    e.remplir(racine, &coupee, &lue(vec![]));
    e.toucher(1, Path::new("x"), true);
    assert!(e.garde(racine, 0).is_none());
}

/// Supposé pareil ne suffit pas à qui va effacer l'original.
#[test]
fn tout_lire_ne_suppose_rien() {
    let ici = || vec![fichier("a", 4, 0), fichier("b", 6, 0), fichier("c", 1, 0)];
    let disque: Disque = &[("", [ici(), ici()])];
    let mut e = Ecarts::nouveaux(1_000, true);
    lister(&mut e, disque);
    assert_eq!((e.bilan().supposes, e.bilan().en_cours), (0, 3));
    let octets = |lus, total| Octets { lus, total };
    assert_eq!(e.octets(), octets(0, 11));
    for (dit, compte) in [
        (Ok(Lus::Pareils(Source::Windows)), octets(1, 11)),
        (Ok(Lus::Meme), octets(5, 11)),
        (Err(Raison::Illisible), octets(11, 11)),
    ] {
        let lecture = e.a_lire().unwrap();
        e.lu(lecture.numero, dit);
        assert_eq!(e.octets(), compte);
    }
    assert_eq!(dit(&e, "", "a"), Difference::Meme);
    let bilan = Bilan {
        lus: 1,
        memes: 1,
        ..dedans(0, 1)
    };
    assert_eq!(e.bilan(), bilan);
    assert!(e.finis());
}

/// `cargo test --release -p recif-core mesure_de_l_arbre -- --ignored --nocapture`
#[test]
#[ignore = "une mesure, pas une vérification"]
fn mesure_de_l_arbre() {
    for (dossiers, par_dossier) in [(100, 100), (1_000, 100), (1, 50_000)] {
        let noms: Vec<String> = (0..dossiers).map(|i| format!("dossier {i:04}")).collect();
        let racine = || lue(noms.iter().map(|n| dossier(n)).collect());
        let contenu = || {
            let f = |i| fichier(&format!("Photo de vacances {i:05}.jpg"), 1, 0);
            lue((0..par_dossier).map(f).collect())
        };
        let mut e = Ecarts::nouveaux(1_000_000, false);
        let (r, c) = ([racine(), racine()], [contenu(), contenu()]);
        let debut = std::time::Instant::now();
        let premier = e.a_lister().unwrap();
        e.remplir(premier.dossier, &r[0], &r[1]);
        while let Some(d) = e.a_lister() {
            e.remplir(d.dossier, &c[0], &c[1]);
        }
        let bati = debut.elapsed();
        let debut = std::time::Instant::now();
        e.toucher(
            0,
            Path::new(r"dossier 0000\Photo de vacances 00007.jpg"),
            false,
        );
        e.refaire();
        let d = e.a_lister().unwrap();
        e.remplir(d.dossier, &c[0], &c[1]);
        println!(
            "{dossiers} × {par_dossier} : bâti en {bati:?} ; un changement : {:?} ; {} octets par élément",
            debut.elapsed(),
            size_of::<Element>()
        );
    }
}
