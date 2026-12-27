//! L'extérieur du fil, et son fictif.

use super::*;

#[test]
fn le_reel_ne_se_pose_que_sur_son_fil() {
    poser(Exterieur::Reel);
    assert!(avec(Exterieur::fictif).is_none());
    let ailleurs = std::thread::spawn(|| avec(|e| e.fictif().is_some()));
    assert!(ailleurs.join().unwrap(), "un autre fil reste fictif");
    // Reposé depuis `f` : la copie reçue n'est pas retenue.
    avec(|_| poser(Exterieur::Fictif(Rc::default())));
    assert!(avec(Exterieur::fictif).is_some());
}

/// Une image à publier montre un chemin inventé : ce qui est dans le dossier d'essai seulement, et à l'écran seulement.
#[test]
fn le_chemin_montre_remplace_celui_du_dossier_d_essai() {
    let montre = |chemin: &str| {
        let chemin = Path::new(chemin);
        avec(|e| e.chemin_montre(chemin).to_string_lossy().into_owned())
    };
    assert_eq!(montre(r"D:\essai\Photos"), r"D:\essai\Photos");
    let fictif = avec(Exterieur::fictif).unwrap();
    (fictif.montre).replace(Some((r"D:\essai".into(), r"C:\".into())));
    for (chemin, dit) in [
        (r"D:\essai", r"C:\"),
        (r"D:\essai\Photos\été", r"C:\Photos\été"),
        (r"D:\essais\Photos", r"D:\essais\Photos"),
        ("Photos", "Photos"),
    ] {
        assert_eq!(montre(chemin), dit);
    }
    let segments = crate::sous_dossiers::segments(Path::new(r"D:\essai\Photos"));
    let noms: Vec<_> = segments.iter().map(|s| s.nom.as_str()).collect();
    assert_eq!(noms, ["C:", "Photos"]);
    assert_eq!(segments[0].lieu.chemin, Path::new(r"D:\essai"));
    assert_eq!(segments[1].lieu.chemin, Path::new(r"D:\essai\Photos"));
    (fictif.montre).replace(Some((r"D:\essai".into(), r"C:\Voyages".into())));
    let segments = crate::sous_dossiers::segments(Path::new(r"D:\essai\Photos"));
    assert_eq!(segments[0].lieu.chemin, Path::new(r"D:\essai"));
    assert_eq!(segments[1].lieu.chemin, Path::new(r"D:\essai"));
    assert_eq!(segments[2].lieu.chemin, Path::new(r"D:\essai\Photos"));
    fictif.montre.take();
}

#[test]
fn le_glisser_du_fictif_est_note_sans_rien_glisser() {
    let fictif = Rc::new(Fictif::default());
    let exterieur = Exterieur::Fictif(fictif.clone());
    let issues = Rc::new(RefCell::new(Vec::new()));
    let noter = || -> Box<dyn FnOnce(IssueDuGlisser)> {
        let issues = issues.clone();
        Box::new(move |issue| issues.borrow_mut().push(issue.map_err(|e| e.to_string())))
    };
    let depart = |droit| Depart {
        chemins: vec![PathBuf::from(r"C:\Essai\a.txt")],
        droit,
        noms: Vec::new(),
        image: None,
        permis: EffetsDepot::TOUS,
    };
    exterieur.glisser(1, depart(false), noter());
    fictif.lancements_en_panne.set(true);
    exterieur.glisser(1, depart(true), noter());
    assert_eq!(*fictif.glisses.borrow(), [depart(false), depart(true)]);
    assert_eq!(
        *issues.borrow(),
        [
            Ok(Some(EffetsDepot::AUCUN)),
            Err("panne simulée".to_owned())
        ],
        "aussitôt, sans effet ; en panne, l'échec"
    );
    // Ni son seuil ni ses animations ne dépendent de la machine.
    assert_eq!(exterieur.seuil_de_glisser(1.5), SEUIL_FICTIF);
    assert!(exterieur.animations_voulues());
}
