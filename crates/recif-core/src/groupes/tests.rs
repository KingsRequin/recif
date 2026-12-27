use super::*;
use crate::tri::{Tri, trier};

fn jour(annee: u16, mois: u8, jour: u8) -> Jour {
    Jour { annee, mois, jour }
}

/// Un fichier modifié ce jour-là, à 23 h 59.
fn du(jour: Jour) -> Entree {
    Entree {
        nom: "notes.txt".into(),
        modifie: DateLocale {
            annee: jour.annee,
            mois: jour.mois,
            jour: jour.jour,
            heure: 23,
            minute: 59,
        },
        ..Entree::default()
    }
}

/// Le titre du groupe d'un fichier de cette date, vu d'`aujourd_hui`.
fn vu(aujourd_hui: Jour, date: Jour) -> &'static str {
    let g = Groupement::Date(aujourd_hui);
    titre(g, groupe_de(&du(date), g))
}

fn nomme(nom: &str, est_dossier: bool) -> Entree {
    Entree {
        nom: nom.into(),
        est_dossier,
        ..Entree::default()
    }
}

#[test]
fn un_jour_a_un_numero() {
    assert_eq!(jour(1970, 1, 1).numero(), 0);
    assert_eq!(jour(1970, 1, 31).numero(), 30);
    assert_eq!(jour(2000, 3, 1).numero() - jour(2000, 2, 28).numero(), 2);
    assert_eq!(jour(1900, 3, 1).numero() - jour(1900, 2, 28).numero(), 1);
    // Le 23 décembre 2026 : 1 797 984 000 s depuis 1970, à minuit UTC.
    assert_eq!(jour(2026, 12, 23).numero() * 86_400, 1_797_984_000);
    let date = DateLocale {
        annee: 2026,
        mois: 12,
        jour: 23,
        heure: 8,
        minute: 30,
    };
    assert_eq!(Jour::de(&date), jour(2026, 12, 23));
}

#[test]
fn les_groupes_de_date() {
    // Un mercredi.
    let aujourd_hui = jour(2026, 12, 23);
    for (date, attendu) in [
        (jour(2026, 12, 23), "Aujourd'hui"),
        (jour(2026, 12, 24), "Aujourd'hui"),
        (jour(2031, 1, 1), "Aujourd'hui"),
        (jour(2026, 12, 22), "Hier"),
        (jour(2026, 12, 21), "Cette semaine"),
        (jour(2026, 12, 20), "Ce mois-ci"),
        (jour(2026, 12, 1), "Ce mois-ci"),
        (jour(2026, 11, 30), "Cette année"),
        (jour(2026, 1, 1), "Cette année"),
        (jour(2025, 12, 31), "Plus ancien"),
        // Une date que Windows n'a pas su dire.
        (Jour::default(), "Plus ancien"),
    ] {
        assert_eq!(vu(aujourd_hui, date), attendu, "{date:?}");
    }
}

#[test]
fn hier_passe_le_mois_et_l_annee() {
    // Le 1er mars 2026, un dimanche ; le 1er mars 2028, bissextile ; le 1er janvier 2027, un vendredi.
    assert_eq!(vu(jour(2026, 3, 1), jour(2026, 2, 28)), "Hier");
    assert_eq!(vu(jour(2028, 3, 1), jour(2028, 2, 29)), "Hier");
    assert_eq!(vu(jour(2027, 1, 1), jour(2026, 12, 31)), "Hier");
    // La semaine aussi passe l'année ; le mois et l'année, non.
    assert_eq!(vu(jour(2027, 1, 1), jour(2026, 12, 28)), "Cette semaine");
    assert_eq!(vu(jour(2027, 1, 1), jour(2026, 12, 27)), "Plus ancien");
}

#[test]
fn un_lundi_n_a_pas_de_cette_semaine() {
    let lundi = jour(2026, 12, 21);
    let vus: Vec<_> = (1..=22).map(|j| vu(lundi, jour(2026, 12, j))).collect();
    assert_eq!(vus[19..], ["Hier", "Aujourd'hui", "Aujourd'hui"]);
    assert!(vus[..19].iter().all(|&v| v == "Ce mois-ci"), "{vus:?}");
    // Le dimanche, elle a cinq jours, du lundi au vendredi.
    let dimanche = jour(2026, 12, 27);
    let semaine = (1..=27).filter(|&j| vu(dimanche, jour(2026, 12, j)) == "Cette semaine");
    assert!(semaine.eq(21..=25));
}

#[test]
fn les_types_suivent_leur_ordre() {
    let elements = [
        ("Captures", true, "Dossiers"),
        ("photo.jpg", false, "Images"),
        ("film.mp4", false, "Vidéos"),
        ("chanson.mp3", false, "Sons"),
        ("bilan.pdf", false, "Documents"),
        ("main.rs", false, "Code"),
        ("sauvegarde.zip", false, "Archives"),
        ("outil.exe", false, "Programmes"),
        ("partie.sav", false, "Jeux"),
        ("piece.stl", false, "Modèles 3D"),
        ("essai.inconnu", false, "Autres"),
        // Un dossier n'est jamais que cela, quel que soit son nom.
        ("photos.jpg", true, "Dossiers"),
    ];
    let mut avant = 0;
    for (nom, est_dossier, attendu) in elements {
        let ordre = groupe_de(&nomme(nom, est_dossier), Groupement::Type);
        assert_eq!(titre(Groupement::Type, ordre), attendu, "{nom}");
        if nom != "photos.jpg" {
            assert!(ordre == 0 || ordre == avant + 1, "{nom} : {ordre}");
            avant = ordre;
        }
    }
    assert_eq!(avant, 10);
}

#[test]
fn sans_regroupement_il_n_y_a_pas_de_groupe() {
    let entrees = [nomme("a.txt", false), nomme("b", true)];
    assert_eq!(groupe_de(&entrees[0], Groupement::Aucun), 0);
    assert!(groupes(&entrees, &Tri::default()).is_empty());
    let tri = |par_endroit| Tri {
        par_endroit,
        groupe: Groupement::Type,
        ..Tri::default()
    };
    assert!(groupes(&[], &tri(false)).is_empty());
    assert!(groupes(&[], &tri(true)).is_empty());
}

/// Les groupes d'entrées de ces endroits, et leur titre s'il se montre.
fn etages(endroits: &[Endroit], groupe: Groupement) -> Vec<(Option<String>, usize)> {
    let tri = Tri {
        par_endroit: true,
        groupe,
        ..Tri::default()
    };
    let mut entrees: Vec<Entree> = (endroits.iter())
        .flat_map(|&endroit| {
            [nomme("a.jpg", false), nomme("b", true)].map(|e| Entree { endroit, ..e })
        })
        .collect();
    trier(&mut entrees, &tri);
    let groupes = groupes(&entrees, &tri);
    assert_eq!(
        groupes.iter().map(|g| g.nombre).sum::<usize>(),
        entrees.len()
    );
    (groupes.iter())
        .map(|g| {
            let dedans = &entrees[g.debut..g.debut + g.nombre];
            assert!(dedans.iter().all(|e| e.endroit == g.endroit));
            (g.entete.then(|| g.titre(groupe).into_owned()), g.nombre)
        })
        .collect()
}

#[test]
fn chaque_etage_a_son_titre_sauf_le_premier() {
    const SOUS: &str = "Dans les sous-dossiers";
    const TECHNIQUE: &str = "Windows, programmes et dossiers techniques";
    let attendus = |attendus: &[Option<&str>]| -> Vec<(Option<String>, usize)> {
        attendus.iter().map(|t| (t.map(str::to_owned), 2)).collect()
    };
    use Endroit::*;
    let aucun = Groupement::Aucun;
    // Donnés dans le désordre : les étages passent avant « Dossiers en premier ».
    assert_eq!(
        etages(&[Technique, SousDossiers, Dossier], aucun),
        attendus(&[None, Some(SOUS), Some(TECHNIQUE)])
    );
    assert_eq!(
        etages(&[Technique, Courant], aucun),
        attendus(&[None, Some(TECHNIQUE)])
    );
    assert_eq!(etages(&[Dossier], aucun), attendus(&[None]));
    // Rien dans le dossier : ce qui vient d'ailleurs le dit quand même.
    assert_eq!(etages(&[SousDossiers], aucun), attendus(&[Some(SOUS)]));
    assert_eq!(etages(&[Technique], aucun), attendus(&[Some(TECHNIQUE)]));
}

#[test]
fn un_etage_se_regroupe_a_l_interieur() {
    let titres = |endroits: &[Endroit]| -> Vec<String> {
        (etages(endroits, Groupement::Type).into_iter())
            .map(|(titre, nombre)| {
                assert_eq!(nombre, 1);
                titre.expect("un en-tête")
            })
            .collect()
    };
    assert_eq!(
        titres(&[Endroit::SousDossiers, Endroit::Dossier]),
        [
            "Dossiers",
            "Images",
            "Dans les sous-dossiers · Dossiers",
            "Dans les sous-dossiers · Images",
        ]
    );
    assert_eq!(titres(&[Endroit::Courant]), ["Dossiers", "Images"]);
}

#[test]
fn sans_recherche_l_endroit_ne_compte_pas() {
    let mut entrees = [
        Entree {
            endroit: Endroit::Technique,
            ..nomme("a", false)
        },
        nomme("b", false),
    ];
    trier(&mut entrees, &Tri::default());
    assert_eq!(entrees[0].nom, "a");
    assert!(groupes(&entrees, &Tri::default()).is_empty());
}

#[test]
fn les_frontieres_trouvees_par_dichotomie() {
    // Des entrées tirées par un générateur à graine fixe.
    let mut etat: u64 = 0x2545_F491_4F6C_DD1D;
    let mut tirer = |n: u64| {
        etat = etat
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (etat >> 33) % n
    };
    let extensions = ["jpg", "mp3", "txt", "zip", "xyz"];
    let mut entrees: Vec<Entree> = (0..10_000)
        .map(|i| Entree {
            nom: format!("f{i}.{}", extensions[tirer(5) as usize]).into(),
            est_dossier: tirer(10) == 0,
            ..du(jour(2026, 11 + tirer(2) as u8, 1 + tirer(28) as u8))
        })
        .collect();
    for groupe in [Groupement::Type, Groupement::Date(jour(2026, 12, 23))] {
        let tri = Tri {
            groupe,
            ..Tri::default()
        };
        trier(&mut entrees, &tri);
        let mut simple: Vec<Groupe> = Vec::new();
        for (rang, e) in entrees.iter().enumerate() {
            let ordre = groupe_de(e, groupe);
            match simple.last_mut().filter(|g| g.ordre == ordre) {
                Some(g) => g.nombre += 1,
                None => simple.push(Groupe {
                    endroit: Endroit::Dossier,
                    ordre,
                    debut: rang,
                    nombre: 1,
                    entete: true,
                }),
            }
        }
        assert!(simple.len() >= 5, "{simple:?}");
        assert_eq!(groupes(&entrees, &tri), simple);
        // Un seul groupe, au milieu.
        let g = simple[2];
        let seul = &entrees[g.debut..g.debut + g.nombre];
        assert_eq!(groupes(seul, &tri), [Groupe { debut: 0, ..g }]);
    }
}
