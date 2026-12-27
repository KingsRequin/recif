//! `Options::corbeille_ou_rien` : ni confirmation, ni effacement. Aucun essai d'ici ne touche la corbeille : les drapeaux
//! que Windows donnerait au puits lui sont donnés à la main, ou viennent d'un vrai effacement qu'il refuse.

use windows::Win32::Foundation::S_OK;
use windows::Win32::UI::Shell::{
    TSF_COPY_WRITE_TIME, TSF_DELETE_RECYCLE_IF_POSSIBLE, TSF_USE_FULL_ACCESS,
};

use super::arret_en_route::mener;
use super::*;

const A_LA_CORBEILLE: u32 = (TSF_DELETE_RECYCLE_IF_POSSIBLE.0 | TSF_USE_FULL_ACCESS.0) as u32;
const POUR_DE_BON: u32 = (TSF_COPY_WRITE_TIME.0 | TSF_USE_FULL_ACCESS.0) as u32;

fn puits(strict: bool) -> ComObject<Puits> {
    let rappel = Rc::new(Rappel::new(Box::new(|_| {})));
    let puits = Puits::new(Recolte::new(Sorte::Corbeille), Annulation::new(), rappel);
    ComObject::new(puits.corbeille_ou_rien(strict))
}

fn refus(nom: &str) -> String {
    format!(
        "{} ne peut pas aller à la corbeille : Windows l'aurait effacé pour de bon. L'opération s'est arrêtée là.",
        citer(nom)
    )
}

#[test]
fn ce_que_windows_effacerait_pour_de_bon_est_refuse() {
    let t = essai();
    let _com = ComSta::initialiser();
    let [a, b] = ["a.txt", "b.txt"].map(|nom| t.fichier(nom, nom));
    let elements = [&a, &b].map(|chemin| element_du_shell(chemin).unwrap());
    // SAFETY: le puits et l'élément sont valides pendant l'appel.
    let avant = |puits: &ComObject<Puits>, drapeaux, element: usize| unsafe {
        let interface: IFileOperationProgressSink = puits.to_interface();
        interface.PreDeleteItem(drapeaux, &elements[element])
    };

    let strict = puits(true);
    assert!(avant(&strict, A_LA_CORBEILLE, 0).is_ok());
    assert!(!strict.a_refuse());
    assert!(avant(&strict, POUR_DE_BON, 1).is_err());
    assert!(strict.a_refuse() && strict.a_arrete());
    // Et plus rien ne passe après lui.
    assert!(avant(&strict, A_LA_CORBEILLE, 0).is_err());
    let bilan = strict.prendre().bilan();
    assert_eq!(bilan.erreurs, [refus("b.txt")]);
    assert!(!bilan.annulee, "ce n'est pas un arrêt voulu");

    // Sans l'option, Windows pose sa question.
    let ordinaire = puits(false);
    assert!(avant(&ordinaire, POUR_DE_BON, 1).is_ok());
    assert!(!ordinaire.a_refuse());
}

/// Windows a promis la corbeille et a effacé quand même : le suivant est sauvé.
#[test]
fn apres_un_effacement_plus_rien_ne_part() {
    let t = essai();
    let _com = ComSta::initialiser();
    let [a, b] = ["a.txt", "b.txt"].map(|nom| t.fichier(nom, nom));
    let elements = [&a, &b].map(|chemin| element_du_shell(chemin).unwrap());
    for strict in [true, false] {
        let puits = puits(strict);
        puits.ajouter_sommet(&a, &a);
        fs::write(&a, "a").unwrap();
        let interface: IFileOperationProgressSink = puits.to_interface();
        // SAFETY: le puits et l'élément sont valides pendant l'appel.
        let suivant = unsafe {
            interface
                .PreDeleteItem(A_LA_CORBEILLE, &elements[0])
                .unwrap();
            fs::remove_file(&a).unwrap();
            interface
                .PostDeleteItem(A_LA_CORBEILLE, &elements[0], S_OK, None)
                .unwrap();
            interface.PreDeleteItem(A_LA_CORBEILLE, &elements[1])
        };
        assert_eq!((suivant.is_err(), puits.a_refuse()), (strict, strict));
        let bilan = puits.prendre().bilan();
        assert_eq!(bilan.effaces, std::slice::from_ref(&a));
        assert_eq!(bilan.erreurs.len(), usize::from(strict), "{bilan:?}");
    }
}

/// Le vrai moteur de Windows, avec un vrai effacement : ses drapeaux le disent, et tout reste.
#[test]
fn windows_dit_ce_qu_il_efface_et_le_refus_garde_tout() {
    let t = essai();
    let cibles = vec![t.fichier("a.txt", "a"), t.fichier("b.txt", "b")];
    let demande = Demande::Supprimer {
        cibles: cibles.clone(),
    };
    let options = Options {
        corbeille_ou_rien: true,
        ..t.options()
    };
    let bilan = mener(demande, options, Reglages::default());
    assert_eq!(noms(&t.racine), ["a.txt", "b.txt"].map(Into::into).into());
    assert_eq!((bilan.annulee, &bilan.restes), (false, &cibles));
    assert_eq!(bilan.erreurs, [refus("a.txt")]);
}

#[test]
fn seule_la_question_d_un_effacement_reste() {
    let stricte = Options {
        corbeille_ou_rien: true,
        ..Options::default()
    };
    for confirmation in [
        ConfirmationCorbeille::Demandee,
        ConfirmationCorbeille::Omise,
    ] {
        let d = drapeaux(
            &Demande::Corbeille { cibles: vec![] },
            &stricte,
            confirmation,
        );
        let voulus =
            FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING;
        assert!(d.contains(voulus), "{confirmation:?}");
    }
}

/// `chemin` tel qu'il est, à garder.
fn garant(chemin: &Path) -> Arc<Garant> {
    let etat = crate::contenu::etat(chemin).unwrap();
    Arc::new(Garant {
        chemin: chemin.to_owned(),
        identite: etat.identite.unwrap(),
        taille: etat.taille,
        modifie: etat.modifie,
        change: etat.change,
    })
}

/// Efface `cible`, avec un seul garant, celui de `pour`.
fn effacer_le_double(t: &Essai, cible: &Path, (pour, garant): (&Path, Arc<Garant>)) -> Bilan {
    let demande = Demande::Supprimer {
        cibles: vec![cible.to_owned()],
    };
    let options = Options {
        garants: [(pour.to_owned(), garant)].into_iter().collect(),
        ..t.options()
    };
    mener(demande, options, Reglages::default())
}

/// L'exemplaire gardé disparaît, ou change, pendant l'envoi : le double qui suit reste.
#[test]
fn un_doublon_ne_part_pas_sans_celui_qui_reste() {
    let supprimer = |chemin: &Path| fs::remove_file(chemin).unwrap();
    let changer = |chemin: &Path| fs::write(chemin, "autre chose").unwrap();
    for toucher in [&supprimer as &dyn Fn(&Path), &changer] {
        let t = essai();
        let _com = ComSta::initialiser();
        let [a, b, reste] = ["a.txt", "b.txt", "reste.txt"].map(|nom| t.fichier(nom, "pareil"));
        let elements = [&a, &b].map(|chemin| element_du_shell(chemin).unwrap());
        let garant = garant(&reste);
        let garants = [&a, &b].map(|chemin| (chemin.clone(), Arc::clone(&garant)));
        let rappel = Rc::new(Rappel::new(Box::new(|_| {})));
        let puits = Puits::new(Recolte::new(Sorte::Corbeille), Annulation::new(), rappel);
        let puits = ComObject::new(puits.garants(garants.into_iter().collect()));
        // SAFETY: le puits et l'élément sont valides pendant l'appel.
        let avant = |element: usize| unsafe {
            let interface: IFileOperationProgressSink = puits.to_interface();
            interface.PreDeleteItem(A_LA_CORBEILLE, &elements[element])
        };
        assert!(avant(0).is_ok());
        toucher(&reste);
        assert!(avant(1).is_err());
        assert!(puits.a_refuse());
        let bilan = puits.prendre().bilan();
        let attendu = format!(
            "{} reste : {}, à garder à sa place, a changé ou n'existe plus. L'opération s'est arrêtée là.",
            citer("b.txt"),
            citer("reste.txt")
        );
        assert_eq!((bilan.erreurs, bilan.annulee), (vec![attendu], false));
    }
}

/// Le vrai moteur de Windows voit le refus, et rien ne part.
#[test]
fn sans_celui_qui_reste_windows_ne_prend_rien() {
    let t = essai();
    let [a, reste] = ["a.txt", "reste.txt"].map(|nom| t.fichier(nom, "pareil"));
    let garant = garant(&reste);
    fs::remove_file(&reste).unwrap();
    let bilan = effacer_le_double(&t, &a, (&a, garant));
    assert_eq!((a.exists(), bilan.restes), (true, vec![a]));
    assert_eq!(bilan.erreurs.len(), 1);
}

/// Demandé sous son nom court, Windows le nomme par le long.
#[test]
fn un_doublon_que_windows_nomme_autrement_garde_son_garant() {
    let t = essai();
    let long = t.fichier("un nom bien trop long.txt", "pareil");
    let reste = t.fichier("reste.txt", "pareil");
    let Some(court) = crate::essais::nom_court(&long).filter(|court| *court != long) else {
        eprintln!("pas de nom court sur ce disque : rien à essayer");
        return;
    };
    let garant = garant(&reste);
    let bilan = effacer_le_double(&t, &court, (&court, Arc::clone(&garant)));
    assert_eq!((bilan.erreurs, long.exists()), (vec![], false));

    t.fichier("un nom bien trop long.txt", "pareil");
    fs::remove_file(&reste).unwrap();
    let bilan = effacer_le_double(&t, &court, (&court, garant));
    assert_eq!((bilan.erreurs.len(), long.exists()), (1, true));
}

#[test]
fn un_doublon_sans_garant_reste() {
    let t = essai();
    let [a, reste] = ["a.txt", "reste.txt"].map(|nom| t.fichier(nom, "pareil"));
    let bilan = effacer_le_double(&t, &a, (&t.chemin("autre.txt"), garant(&reste)));
    assert_eq!((bilan.erreurs.len(), a.exists()), (1, true), "{bilan:?}");
}

/// Un programme récrit celui qui reste, sans changer sa taille, puis lui rend sa date.
#[test]
fn un_garant_recrit_sous_la_meme_date_ne_tient_plus() {
    let t = essai();
    let [a, reste] = ["a.txt", "reste.txt"].map(|nom| t.fichier(nom, "pareil"));
    let garant = garant(&reste);
    let date = fs::metadata(&reste).unwrap().modified().unwrap();
    // Windows note ses heures par battements : dans le même, rien ne dirait que le fichier a changé.
    let change = || crate::contenu::etat(&reste).unwrap().change;
    while change() == garant.change {
        fs::write(&reste, "change").unwrap();
    }
    let fichier = fs::File::options().write(true).open(&reste).unwrap();
    fichier.set_modified(date).unwrap();
    drop(fichier);
    let bilan = effacer_le_double(&t, &a, (&a, garant));
    assert_eq!((bilan.erreurs.len(), a.exists()), (1, true), "{bilan:?}");
}

/// Windows lie « page_files » à « page.html » : seul le fichier coché part.
#[test]
fn le_dossier_d_une_page_ne_part_pas_avec_elle() {
    let t = essai();
    let page = t.fichier("page.html", "<html>");
    let reste = t.fichier("reste.html", "<html>");
    let image = t.fichier(r"page_files\image.png", "image");
    let bilan = effacer_le_double(&t, &page, (&page, garant(&reste)));
    assert_eq!((bilan.erreurs, page.exists()), (vec![], false));
    assert!(image.exists());
}
