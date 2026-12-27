//! Renommer en lot : de vrais fichiers, chacun son contenu, et aucun nom provisoire à la fin.

use recif_core::lot::{Paire, est_provisoire};

use super::super::reglages_d_essai::{Conflit, Moment, a_chaque_moment};
use super::*;

impl Essai {
    /// Un fichier par nom, dont le contenu est le nom ; rend les paires du lot.
    fn lot(&self, paires: &[(&str, &str)]) -> Vec<Paire> {
        for (avant, _) in paires {
            self.fichier(avant, avant);
        }
        self.paires(paires)
    }

    fn paires(&self, paires: &[(&str, &str)]) -> Vec<Paire> {
        let paire = |(avant, apres): &(&str, &str)| (self.chemin(avant), self.chemin(apres));
        paires.iter().map(paire).collect()
    }

    fn renommer_en_lot(&self, paires: Vec<Paire>) -> Bilan {
        self.faire(Demande::RenommerEnLot { paires })
    }

    /// Chaque fichier de la racine, avec son contenu.
    fn contenus(&self) -> Vec<(String, String)> {
        let lire = |nom: OsString| {
            let contenu = fs::read_to_string(self.racine.join(&nom)).unwrap();
            (nom.into_string().unwrap(), contenu)
        };
        noms(&self.racine).into_iter().map(lire).collect()
    }

    fn verifier(&self, attendus: &[(&str, &str)]) {
        let attendus: Vec<_> = (attendus.iter())
            .map(|(nom, contenu)| ((*nom).to_owned(), (*contenu).to_owned()))
            .collect();
        assert_eq!(self.contenus(), attendus);
    }

    /// Mène `demande` ; `moment` est appelé à chaque passe, avec de quoi l'arrêter.
    fn mener(
        &self,
        demande: Demande,
        reglages: Reglages,
        moment: impl FnMut(Moment, &Annulation) + Send + 'static,
    ) -> Bilan {
        mener_avec(self.options(), demande, reglages, moment)
    }
}

pub(super) fn mener_avec(
    options: Options,
    demande: Demande,
    reglages: Reglages,
    mut moment: impl FnMut(Moment, &Annulation) + Send + 'static,
) -> Bilan {
    let fil = std::thread::spawn(move || {
        let _com = ComSta::initialiser();
        let drapeaux = drapeaux(&demande, &options, ConfirmationCorbeille::Omise);
        let drapeaux = reglages.conflit.appliquer(drapeaux);
        assert!(drapeaux.contains(FOF_NO_UI));
        let annulation = Annulation::new();
        let pour_le_moment = annulation.clone();
        a_chaque_moment(Box::new(move |quand| moment(quand, &pour_le_moment)));
        reglages_d_essai::pendant(reglages, || {
            let rappel = Rc::new(Rappel::new(Box::new(|_| {})));
            executer(&demande, &options, drapeaux, annulation, rappel)
        })
    });
    let bilan = fil.join().unwrap();
    crate::essais::jamais_au_premier_plan("renommage en lot");
    bilan
}

/// Les erreurs de `bilan`, sans les marques invisibles qui isolent chaque nom cité.
fn erreurs(bilan: &Bilan) -> Vec<String> {
    let sans_marques = |erreur: &String| erreur.replace(['\u{2068}', '\u{2069}'], "");
    bilan.erreurs.iter().map(sans_marques).collect()
}

/// Tout s'est fait, sans rien d'autre à dire.
fn verifier_fait(bilan: &Bilan, paires: &[Paire]) {
    let attendu = Bilan {
        faite: Some(Faite::RenommageEnLot {
            paires: paires.to_vec(),
        }),
        crees: paires.iter().map(|(_, apres)| apres.clone()).collect(),
        avance: true,
        ..Bilan::default()
    };
    assert_eq!(*bilan, attendu);
}

#[test]
fn une_permutation_se_fait_et_se_defait_en_un_seul_ctrl_z() {
    for lot in [
        &[("a.txt", "b.txt"), ("b.txt", "a.txt")][..],
        &[("a", "b"), ("b", "c"), ("c", "a")],
        // Une chaîne, dans les deux sens.
        &[("1", "2"), ("2", "3"), ("3", "4")],
        &[("4", "3"), ("3", "2"), ("2", "1")],
        // À la casse près.
        &[("a", "B"), ("b", "A")],
        &[("photo.JPG", "photo.jpg")],
        &[(".gitignore", ".gitattributes")],
    ] {
        let t = essai();
        let paires = t.lot(lot);
        let avant = t.contenus();
        let bilan = t.renommer_en_lot(paires.clone());
        verifier_fait(&bilan, &paires);
        let mut attendus: Vec<_> = lot.iter().map(|(avant, apres)| (*apres, *avant)).collect();
        attendus.sort();
        t.verifier(&attendus);

        let retour = inverse(&bilan.faite.unwrap());
        let Inverse::RenommerEnLot { paires: a_rendre } = retour.clone() else {
            panic!("{retour:?}");
        };
        verifier_fait(&t.faire(Demande::Inverse(retour)), &a_rendre);
        assert_eq!(t.contenus(), avant, "{lot:?}");
    }
}

/// Rien ne promet l'ordre où Windows mène une même opération : celui de la mise en file ne compte pas.
#[test]
fn l_ordre_de_la_mise_en_file_ne_compte_pas() {
    let t = essai();
    let lot = [("a", "b"), ("b", "a"), ("c", "d"), ("d", "e"), ("f", "F")];
    let paires = t.lot(&lot);
    let a_l_envers = Reglages {
        a_l_envers: true,
        ..Reglages::default()
    };
    let demande = Demande::RenommerEnLot {
        paires: paires.clone(),
    };
    verifier_fait(&t.mener(demande, a_l_envers, |_, _| {}), &paires);
    t.verifier(&[("F", "f"), ("a", "b"), ("b", "a"), ("d", "c"), ("e", "d")]);
}

#[test]
fn des_dossiers_s_echangent_avec_leur_contenu() {
    let t = essai();
    t.fichier(r"v1.0\x.txt", "un");
    t.fichier(r"v2.0\x.txt", "deux");
    let paires = t.paires(&[("v1.0", "v2.0"), ("v2.0", "v1.0")]);
    verifier_fait(&t.renommer_en_lot(paires.clone()), &paires);
    let lire = |chemin: &str| fs::read_to_string(t.chemin(chemin)).unwrap();
    assert_eq!([lire(r"v1.0\x.txt"), lire(r"v2.0\x.txt")], ["deux", "un"]);
}

#[test]
fn un_nom_sans_unicode_valide_change_aussi() {
    use std::os::windows::ffi::OsStringExt;
    let t = essai();
    let casse = |lettre: u16| {
        t.racine
            .join(OsString::from_wide(&[lettre, 0xD800, 0x2E, 0x74]))
    };
    let [a, b] = [0x61, 0x62].map(casse);
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    let paires = vec![(a.clone(), b.clone()), (b.clone(), a.clone())];
    verifier_fait(&t.renommer_en_lot(paires.clone()), &paires);
    let lire = |chemin: &Path| fs::read_to_string(chemin).unwrap();
    assert_eq!([lire(&a), lire(&b)], ["b", "a"]);
}

#[test]
fn un_refus_ne_laisse_rien_partir() {
    let t = essai();
    let lot = t.lot(&[("a", "pris"), ("c", "d")]);
    t.fichier("pris", "autre");
    let intact = [("a", "a"), ("c", "c"), ("pris", "autre")];
    let refuse = |paires: Vec<Paire>, attendus: &[&str]| {
        let departs: Vec<_> = paires.iter().map(|(avant, _)| avant.clone()).collect();
        let bilan = t.renommer_en_lot(paires);
        assert_eq!(erreurs(&bilan), attendus);
        assert_eq!((bilan.faite, bilan.avance), (None, false));
        assert_eq!(bilan.restes, departs);
        t.verifier(&intact);
    };
    refuse(lot, &["« a » : un élément porte déjà le nom « pris »."]);
    refuse(
        t.paires(&[("a", "x"), ("c", "X")]),
        &["« c » : un autre élément du lot prend déjà le nom « X »."],
    );
    // Il garde son nom : un autre du lot ne peut pas le prendre.
    refuse(
        t.paires(&[("a", "c"), ("c", "pris")]),
        &["« c » : un élément porte déjà le nom « pris »."],
    );
    refuse(
        t.paires(&[("a", r"sous\a")]),
        &["« a » : un renommage ne change pas de dossier."],
    );
}

#[test]
fn un_dossier_et_ce_qu_il_contient_ne_se_renomment_pas_ensemble() {
    let t = essai();
    let dedans = t.fichier(r"d\x.txt", "x");
    let lot = t.paires(&[("d", "e"), (r"d\x.txt", r"d\y.txt")]);
    let bilan = t.renommer_en_lot(lot);
    assert_eq!(
        erreurs(&bilan),
        ["« x.txt » : un dossier qui le contient est dans le même lot."]
    );
    assert!(dedans.exists());
}

#[test]
fn ce_qui_n_existe_plus_ou_garde_son_nom_ne_retient_pas_les_autres() {
    let t = essai();
    t.fichier("a", "a");
    t.fichier("m", "m");
    let bilan = t.renommer_en_lot(t.paires(&[("parti", "z"), ("m", "m"), ("a", "parti")]));
    assert_eq!(erreurs(&bilan), ["« parti » n'existe plus."]);
    let faite = Faite::RenommageEnLot {
        paires: t.paires(&[("a", "parti")]),
    };
    assert_eq!(bilan.faite, Some(faite));
    assert_eq!(bilan.restes, Vec::<PathBuf>::new());
    t.verifier(&[("m", "m"), ("parti", "a")]);
}

/// La limite de Windows vaut aussi pour le nom provisoire, refusé avant que rien ne parte.
#[test]
fn les_chemins_les_plus_longs_s_echangent_ou_se_refusent() {
    let long = |dossier: &Path, unites: usize, lettre: &str| {
        let ici = dossier.as_os_str().encode_wide().count() + 1;
        dossier.join(lettre.repeat(unites - ici))
    };
    let echange = |a: PathBuf, b: PathBuf| vec![(a.clone(), b.clone()), (b, a)];
    let t = essai();
    let [a, b] = ["a", "b"].map(|lettre| long(&t.racine, 259, lettre));
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    let paires = echange(a.clone(), b.clone());
    verifier_fait(&t.renommer_en_lot(paires.clone()), &paires);
    assert_eq!(fs::read_to_string(&a).unwrap(), "b");
    let trop = long(&t.racine, 260, "c");
    let bilan = t.renommer_en_lot(vec![(a.clone(), trop)]);
    assert!(
        bilan.erreurs[0].starts_with("Chemin trop long"),
        "{bilan:?}"
    );

    // Un dossier si profond que seuls des noms d'une lettre y tiennent.
    let t = essai();
    let mut profond = t.racine.clone();
    while profond.as_os_str().encode_wide().count() < 200 {
        profond.push("d".repeat(40));
    }
    let profond = long(&profond.join("e"), 256, "f");
    let etendu = PathBuf::from(format!(r"\\?\{}", profond.display()));
    fs::create_dir_all(&etendu).unwrap();
    for nom in ["a", "b"] {
        fs::write(etendu.join(nom), nom).unwrap();
    }
    let paires = echange(profond.join("a"), profond.join("b"));
    let bilan = t.renommer_en_lot(paires);
    assert_eq!(bilan.erreurs.len(), 2, "{bilan:?}");
    assert_eq!(bilan.faite, None);
    assert_eq!(fs::read_to_string(etendu.join("a")).unwrap(), "a");
}

#[test]
fn arrete_entre_les_deux_etages_rien_ne_garde_un_nom_provisoire() {
    let t = essai();
    let lot = [("a", "b"), ("b", "a"), ("c", "d"), ("d", "e")];
    let paires = t.lot(&lot);
    let racine = t.racine.clone();
    let demande = Demande::RenommerEnLot {
        paires: paires.clone(),
    };
    let bilan = t.mener(demande, Reglages::default(), move |quand, annulation| {
        if quand == Moment::AvantDeVoir(1) {
            let provisoires = noms(&racine).iter().filter(|n| est_provisoire(n)).count();
            assert_eq!(provisoires, 3, "a, b et c attendent leur nom");
            annulation.annuler();
        }
    });
    // Ce qui était allé tout droit est fait, et se défait.
    t.verifier(&[("a", "a"), ("b", "b"), ("c", "c"), ("e", "d")]);
    let attendu = Bilan {
        annulee: true,
        avance: true,
        faite: Some(Faite::RenommageEnLot {
            paires: vec![paires[3].clone()],
        }),
        crees: vec![t.chemin("e")],
        restes: ["a", "b", "c"].map(|nom| t.chemin(nom)).into(),
        ..Bilan::default()
    };
    assert_eq!(bilan, attendu);
}

/// Arrêté après n'importe quel élément, de l'un ou l'autre étage.
#[test]
fn arrete_n_importe_ou_aucun_nom_provisoire_ne_reste() {
    for apres in 1..=3 {
        let t = essai();
        let paires = t.lot(&[("a", "b"), ("b", "c"), ("c", "a")]);
        let reglages = Reglages {
            arreter_apres: Some(apres),
            ..Reglages::default()
        };
        let bilan = t.mener(Demande::RenommerEnLot { paires }, reglages, |_, _| {});
        let mut contenus: Vec<_> = t.contenus().into_iter().map(|(_, c)| c).collect();
        contenus.sort();
        assert_eq!(contenus, ["a", "b", "c"]);
        assert_eq!(noms(&t.racine), ensemble(["a", "b", "c"]), "{apres}");
        assert_eq!(bilan.provisoires, [], "{bilan:?}");
        verifier_le_dit(&t, &bilan);
    }
}

/// Le bilan dit le disque : chaque paire faite est là, et rien d'autre n'a bougé.
fn verifier_le_dit(t: &Essai, bilan: &Bilan) {
    let paires = match &bilan.faite {
        Some(Faite::RenommageEnLot { paires }) => paires.as_slice(),
        None => &[],
        autre => panic!("{autre:?}"),
    };
    for (nom, contenu) in t.contenus() {
        let faite = paires
            .iter()
            .find(|(avant, _)| *avant == t.chemin(&contenu));
        let attendu = faite.map_or(t.chemin(&contenu), |(_, apres)| apres.clone());
        assert_eq!(attendu, t.chemin(&nom), "{bilan:?}");
    }
}

/// Un autre programme prend un nom pendant que le lot se fait : rien n'est écrasé, et aucun « x (2) » ne reste.
#[test]
fn un_nom_pris_en_route_rend_l_ancien() {
    for moment in [Moment::AvantDeVoir(1), Moment::AvantDAgir(1)] {
        let t = essai();
        let paires = t.lot(&[("a", "b"), ("b", "c"), ("m", "n")]);
        let intrus = t.chemin("b");
        let demande = Demande::RenommerEnLot {
            paires: paires.clone(),
        };
        let bilan = t.mener(demande, Reglages::default(), move |quand, _| {
            if quand == moment {
                fs::write(&intrus, "intrus").unwrap();
            }
        });
        t.verifier(&[("a", "a"), ("b", "intrus"), ("c", "b"), ("n", "m")]);
        assert_eq!(
            erreurs(&bilan),
            ["« a » : un élément porte déjà le nom « b »."],
            "{moment:?}"
        );
        let faite = Faite::RenommageEnLot {
            paires: paires[1..].to_vec(),
        };
        assert_eq!(bilan.faite, Some(faite));
        assert_eq!(bilan.crees, [t.chemin("c"), t.chemin("n")]);
        assert_eq!(bilan.restes, [t.chemin("a")]);
        assert_eq!(bilan.provisoires, []);
    }
}

/// De même au premier étage, d'où un nom va tout droit.
#[test]
fn un_nom_pris_au_premier_etage_rend_l_ancien() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "c")]);
    let intrus = t.chemin("c");
    let demande = Demande::RenommerEnLot { paires };
    let bilan = t.mener(demande, Reglages::default(), move |quand, _| {
        if quand == Moment::AvantDAgir(0) {
            fs::write(&intrus, "intrus").unwrap();
        }
    });
    t.verifier(&[("a", "a"), ("b", "b"), ("c", "intrus")]);
    assert_eq!(bilan.erreurs.len(), 2, "{bilan:?}");
    assert_eq!((bilan.faite, bilan.provisoires), (None, vec![]));
}

#[test]
fn un_fichier_tenu_au_second_etage_dit_son_nom_provisoire() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "a")]);
    let racine = t.racine.clone();
    let demande = Demande::RenommerEnLot {
        paires: paires.clone(),
    };
    let tenu = std::sync::Arc::new(std::sync::Mutex::new(None));
    let garde = tenu.clone();
    let bilan = t.mener(demande, Reglages::default(), move |quand, _| {
        if quand == Moment::AvantDeVoir(1) {
            *garde.lock().unwrap() = Some(tenir(&celui_de(&racine, "a")));
        }
    });
    drop(tenu.lock().unwrap().take());
    // « b » a pris sa place ; « a » n'a pas pu, et le bilan dit comment il s'appelle.
    let [(origine, ici)] = &bilan.provisoires[..] else {
        panic!("{bilan:?}");
    };
    assert_eq!(*origine, t.chemin("a"));
    assert!(est_provisoire(ici.file_name().unwrap()));
    assert_eq!(fs::read_to_string(ici).unwrap(), "a");
    assert_eq!(fs::read_to_string(t.chemin("a")).unwrap(), "b");
    assert_eq!(bilan.erreurs.len(), 1, "{bilan:?}");
    assert!(erreurs(&bilan)[0].starts_with("« a » : "), "{bilan:?}");
    let faite = Faite::RenommageEnLot {
        paires: paires[1..].to_vec(),
    };
    assert_eq!(bilan.faite, Some(faite));
    // `provisoires` dit où est passé « a » : son nom, que « b » a pris, n'est pas repris par un autre.
    assert_eq!(bilan.repris, Vec::<PathBuf>::new());
}

/// Un antivirus tient « a » le temps du second étage : le répit suffit, et rien ne reste à dire.
#[test]
fn un_verrou_bref_se_laisse_attendre() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "a")]);
    let demande = Demande::RenommerEnLot {
        paires: paires.clone(),
    };
    let (racine, mut tenus) = (t.racine.clone(), Vec::new());
    let bilan = t.mener(demande, Reglages::default(), move |quand, _| match quand {
        Moment::AvantDeVoir(1) => tenus.push(tenir(&celui_de(&racine, "a"))),
        Moment::Repit(rang) => {
            assert_eq!(rang, 2, "rien n'attend avant le second étage");
            tenus.clear();
        }
        _ => {}
    });
    verifier_fait(&bilan, &paires);
}

/// Supprimé entre les deux étages, « a » n'a plus de nom du tout.
#[test]
fn un_fichier_supprime_entre_les_etages_n_a_pas_de_nom_provisoire() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "a")]);
    let racine = t.racine.clone();
    let demande = Demande::RenommerEnLot {
        paires: paires.clone(),
    };
    let bilan = t.mener(demande, Reglages::default(), move |quand, _| {
        if quand == Moment::AvantDeVoir(1) {
            fs::remove_file(celui_de(&racine, "a")).unwrap();
        }
    });
    t.verifier(&[("a", "b")]);
    assert_eq!(erreurs(&bilan), ["« a » n'existe plus."]);
    assert_eq!((&*bilan.provisoires, &*bilan.restes), (&[][..], &[][..]));
    assert_eq!(bilan.repris, [t.chemin("a")]);
}

/// Un dossier arrive sous le nom voulu une fois le lot en file : même si Windows demandait et qu'on répondait « Oui
/// pour tout », les deux ne se fondent pas.
#[test]
fn un_dossier_ne_se_fond_pas_dans_un_nouveau_venu() {
    let t = essai();
    t.fichier(r"d\x", "x");
    t.fichier("m", "m");
    let paires = t.paires(&[("d", "e"), ("m", "n")]);
    let intrus = t.chemin("e");
    let reglages = Reglages {
        conflit: Conflit::Fusionner,
        ..Reglages::default()
    };
    let demande = Demande::RenommerEnLot { paires };
    let bilan = t.mener(demande, reglages, move |quand, _| {
        if quand == Moment::AvantDAgir(0) {
            fs::create_dir(&intrus).unwrap();
            fs::write(intrus.join("y"), "y").unwrap();
        }
    });
    assert_eq!(noms(&t.chemin("d")), ensemble(["x"]));
    assert_eq!(noms(&t.chemin("e")), ensemble(["y"]));
    assert_eq!(
        erreurs(&bilan)[0],
        "« d » : un élément porte déjà le nom « e »."
    );
    // Ce que l'arrêt a retenu se compte aussi.
    assert_eq!(bilan.erreurs.len(), bilan.restes.len(), "{bilan:?}");
    assert!(!bilan.annulee);
}

/// Un nom échangé dans le lot n'est pas repris ; un nom quitté qu'un autre programme prend l'est.
#[test]
fn seul_un_nom_pris_par_un_autre_est_repris() {
    let t = essai();
    let echange = t.lot(&[("a", "b"), ("b", "a"), ("x", "X")]);
    assert_eq!(t.renommer_en_lot(echange).repris, Vec::<PathBuf>::new());
    let paires = t.lot(&[("m", "n"), ("n", "o")]);
    let intrus = t.chemin("m");
    let demande = Demande::RenommerEnLot { paires };
    let bilan = t.mener(demande, Reglages::default(), move |quand, _| {
        if quand == Moment::AvantDeVoir(1) {
            let _ = fs::write(&intrus, "intrus");
        }
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(bilan.repris, [t.chemin("m")]);
}

/// Tenu avant de partir, il garde son nom ; celui qui le voulait garde le sien.
#[test]
fn un_fichier_tenu_retient_celui_qui_veut_son_nom() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "c"), ("m", "n")]);
    let tenue = tenir(&t.chemin("b"));
    let bilan = t.renommer_en_lot(paires);
    drop(tenue);
    t.verifier(&[("a", "a"), ("b", "b"), ("n", "m")]);
    assert_eq!(bilan.erreurs.len(), 2, "{bilan:?}");
    assert_eq!(bilan.restes, [t.chemin("a"), t.chemin("b")]);
    assert_eq!(bilan.provisoires, []);
}

/// Le fichier dont c'est le contenu, quel que soit son nom.
pub(super) fn celui_de(racine: &Path, contenu: &str) -> PathBuf {
    let mut chemins = noms(racine).into_iter().map(|nom| racine.join(nom));
    let trouve = chemins.find(|chemin| fs::read_to_string(chemin).is_ok_and(|lu| lu == contenu));
    trouve.unwrap()
}

pub(super) fn tenir(chemin: &Path) -> fs::File {
    let mut options = fs::File::options();
    options.read(true).share_mode(0).open(chemin).unwrap()
}

/// Un Ctrl+Z défait ce qu'il peut : un nom repris entre-temps ne retient que ceux qui en dépendent.
#[test]
fn un_retour_en_partie_impossible_rend_les_autres() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "c"), ("m", "n")]);
    let faite = t.renommer_en_lot(paires).faite.unwrap();
    t.fichier("a", "neuf");
    let bilan = t.faire(Demande::Inverse(inverse(&faite)));
    // « a » est pris : « b » ne se libère pas, et « c » reste.
    t.verifier(&[("a", "neuf"), ("b", "a"), ("c", "b"), ("m", "m")]);
    assert_eq!(
        erreurs(&bilan),
        [
            "« b » : un élément porte déjà le nom « a ».",
            "« c » : un élément porte déjà le nom « b »."
        ]
    );
    assert_eq!(bilan.restes, [t.chemin("b"), t.chemin("c")]);
    let reste = faite.reste(&bilan.restes).unwrap();
    fs::remove_file(t.chemin("a")).unwrap();
    let bilan = t.faire(Demande::Inverse(inverse(&reste)));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    t.verifier(&[("a", "a"), ("b", "b"), ("m", "m")]);
}

/// Un nom provisoire déjà porté par un fichier (une coupure de courant) se saute.
#[test]
fn les_noms_provisoires_ne_prennent_la_place_de_personne() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "a")]);
    let processus = std::process::id();
    let restes: Vec<String> = (0..2_000)
        .map(|rang| recif_core::lot::nom_provisoire(processus, rang))
        .collect();
    for reste in &restes {
        t.fichier(reste, "reste");
    }
    verifier_fait(&t.renommer_en_lot(paires.clone()), &paires);
    let intacts = restes.iter().map(|nom| fs::read_to_string(t.chemin(nom)));
    assert!(intacts.into_iter().all(|c| c.unwrap() == "reste"));
}

/// Une panique du moteur entre les deux étages ne laisse aucun nom provisoire.
#[test]
fn une_panique_entre_les_deux_etages_rend_les_anciens_noms() {
    let t = essai();
    let paires = t.lot(&[("a", "b"), ("b", "a")]);
    let demande = Demande::RenommerEnLot { paires };
    let bilan = t.mener(demande, Reglages::default(), |quand, _| {
        assert!(quand != Moment::AvantDAgir(1), "panique d'essai 5c1f");
    });
    t.verifier(&[("a", "a"), ("b", "b")]);
    assert!(
        bilan.erreurs[0].contains("panique d'essai 5c1f"),
        "{bilan:?}"
    );
    assert_eq!((bilan.faite, bilan.provisoires), (None, vec![]));
}

mod regles {
    use essais_par_regles::prelude::*;

    use super::*;

    proptest! {
        #![proptest_config(reglages(24))]

        /// Toute bijection sur dix fichiers : aucun contenu perdu, aucun provisoire, et Ctrl+Z rend tout.
        #[test]
        fn toute_bijection_se_fait_et_se_defait(
            voulus in Just((0..10_usize).collect::<Vec<_>>()).prop_shuffle(),
            arret in 0..30_usize,
        ) {
            let t = essai();
            let nom = |i: usize| format!("{i}.txt");
            for i in 0..10 {
                t.fichier(&nom(i), &nom(i));
            }
            let avant = t.contenus();
            let paires: Vec<Paire> = (voulus.iter().enumerate())
                .map(|(i, &voulu)| (t.chemin(&nom(i)), t.chemin(&nom(voulu))))
                .collect();
            let changent: Vec<Paire> = paires.iter().filter(|(a, b)| a != b).cloned().collect();

            // Arrêtée en route, rien n'est perdu et le bilan dit vrai.
            let reglages = Reglages { arreter_apres: Some(arret), ..Reglages::default() };
            let demande = Demande::RenommerEnLot { paires };
            let bilan = t.mener(demande.clone(), reglages, |_, _| {});
            prop_assert_eq!(noms(&t.racine).len(), 10);
            prop_assert!(!noms(&t.racine).iter().any(|n| est_provisoire(n)));
            verifier_le_dit(&t, &bilan);
            if let Some(faite) = bilan.faite {
                let bilan = t.faire(Demande::Inverse(inverse(&faite)));
                prop_assert_eq!(bilan.erreurs, Vec::<String>::new());
            }
            prop_assert_eq!(t.contenus(), avant.clone());

            let bilan = t.faire(demande);
            if changent.is_empty() {
                prop_assert_eq!(bilan, Bilan::default());
                return Ok(());
            }
            verifier_fait(&bilan, &changent);
            verifier_le_dit(&t, &bilan);
            t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
            prop_assert_eq!(t.contenus(), avant);
        }
    }
}

/// À lancer à la main : mille fichiers qui échangent tous leurs noms, en moins de cinq secondes.
#[test]
#[ignore = "une mesure, pas une vérification"]
fn mille_fichiers_permutes() {
    let t = essai();
    let noms: Vec<String> = (0..1_000).map(|i| format!("{i}.txt")).collect();
    let lot: Vec<(&str, &str)> = (0..1_000)
        .map(|i| (noms[i].as_str(), noms[(i + 1) % 1_000].as_str()))
        .collect();
    let paires = t.lot(&lot);
    let debut = Instant::now();
    verifier_fait(&t.renommer_en_lot(paires.clone()), &paires);
    println!("1 000 fichiers permutés : {:?}", debut.elapsed());
}
