use super::*;

fn paires(paires: &[(&str, &str)]) -> Vec<Paire> {
    paires.iter().map(|(a, n)| (a.into(), n.into())).collect()
}

#[test]
fn le_panneau_du_dossier_renomme_et_celui_de_son_parent_se_reconnaissent() {
    let renomme = paires(&[(r"D:\p\site", r"D:\p\vieux")]);
    let dedans = paires(&[(r"D:\p\site\src", r"D:\p\vieux\src")]);
    // Chacun à son tour le premier ; la casse où l'onglet s'écrit reste la sienne.
    let parent = Ecoute::de(Path::new(r"D:\p"), false);
    let site = Ecoute::de(Path::new(r"D:\p\site"), false);
    let src = Ecoute::de(Path::new(r"D:\p\site\src"), false);
    assert_eq!(parent.neufs(renomme.clone()), renomme);
    assert!(site.neufs(renomme.clone()).is_empty());
    assert!(src.neufs(dedans).is_empty());
    assert_eq!(site.neufs(renomme.clone()), renomme);
    assert!(parent.neufs(renomme).is_empty());
    let autrement = Ecoute::de(Path::new(r"d:\P"), false);
    parent.neufs(paires(&[(r"D:\p\a", r"D:\p\b")]));
    assert!(
        autrement
            .neufs(paires(&[(r"d:\P\a", r"d:\P\b")]))
            .is_empty()
    );
}

/// Le dossier d'un onglet se corrige après l'armement : ce qu'il attendait déjà suit, et ce qu'il écrirait
/// encore autrement se reconnaît.
#[test]
fn un_dossier_mieux_ecrit_garde_ce_qu_il_attend() {
    let un = Ecoute::de(Path::new(r"D:\Chantiers"), false);
    let deux = Ecoute::de(Path::new(r"d:\chantiers"), false);
    let court = Ecoute::de(Path::new(r"D:\CHANTI~1"), false);
    let premier = paires(&[(r"D:\Chantiers\a", r"D:\Chantiers\b")]);
    let second = paires(&[(r"D:\Chantiers\b", r"D:\Chantiers\B")]);
    un.neufs(premier.clone());
    for autre in [&deux, &court] {
        autre.ecrire(Path::new(r"D:\Chantiers"));
    }
    un.neufs(second.clone());
    assert!(deux.neufs(premier).is_empty());
    let retour = paires(&[(r"D:\Chantiers\B", r"D:\Chantiers\b")]);
    assert_eq!(
        court.neufs(retour.clone()),
        retour,
        "la casse d'un nom compte"
    );
    // Sans correction, l'écriture du dossier ne compte pas ; ce qui était passé s'oublie de même.
    un.neufs(second);
    assert_eq!(
        deux.neufs(paires(&[(r"d:\chantiers\x", r"d:\chantiers\y")]))
            .len(),
        1
    );
    assert_eq!(deux.attendus(), 0);
}

#[test]
fn une_vue_a_plat_et_le_panneau_d_un_sous_dossier_se_reconnaissent_dans_tout_ordre() {
    let a_plat = Ecoute::de(Path::new(r"D:\p"), true);
    let sous = Ecoute::de(Path::new(r"D:\p\s"), false);
    let ici = paires(&[(r"D:\p\s\a", r"D:\p\s\b"), (r"D:\p\s\c", r"D:\p\s\a")]);
    let ailleurs = paires(&[(r"D:\p\x", r"D:\p\y")]);
    assert_eq!(sous.neufs(ici.clone()), ici);
    // Ce qui vient d'un autre dossier ne fait rien oublier.
    let tout = [ailleurs.clone(), ici.clone()].concat();
    assert_eq!(a_plat.neufs(tout), ailleurs);
    assert_eq!(a_plat.neufs(ici.clone()), ici);
    assert!(sous.neufs(ici).is_empty());
}

#[test]
fn ce_qui_ne_viendra_plus_s_oublie() {
    let un = Ecoute::de(Path::new(r"D:\p"), false);
    let deux = Ecoute::de(Path::new(r"D:\p"), false);
    let aller = paires(&[(r"D:\p\a", r"D:\p\b")]);
    let retour = paires(&[(r"D:\p\b", r"D:\p\a")]);
    // Le détail perdu : le prochain renommage pareil est un autre.
    un.neufs(aller.clone());
    deux.oublier();
    assert_eq!(deux.neufs(aller.clone()), aller);
    assert!(un.neufs(aller.clone()).is_empty());
    // La suite est déjà là : ce qui la précédait a été manqué.
    un.neufs(aller.clone());
    assert_eq!(deux.neufs(retour.clone()), retour);
    assert_eq!(deux.neufs(aller.clone()), aller);
    // Une surveillance lâchée ne laisse rien.
    drop((un, deux));
    assert!(ECOUTES.with_borrow(HashMap::is_empty));
}
