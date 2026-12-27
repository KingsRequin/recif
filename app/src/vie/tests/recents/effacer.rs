//! « Tout effacer… » : ce qu'il laisse à Ctrl+Z, et quand il se propose.

use super::gestes::{Trois, photo};
use super::*;

impl Essai {
    #[track_caller]
    fn effacer(&self) {
        self.action(Action::EffacerLesRecents);
        assert!(self.boite().get_ouverte());
        self.boite().invoke_confirmer();
        self.tourner();
    }
}

impl Trois {
    /// Une vraie opération : `un.txt` passe de `a` à `c`.
    fn deplacer_un(&self) {
        self.aller(&self.chemin("a"));
        self.choisir(&[&self.un]);
        self.texte("x", true, false);
        self.aller(&self.chemin("c"));
        self.texte("v", true, false);
        assert!(!self.un.exists() && self.chemin(r"c\un.txt").exists());
        self.aux_recents();
    }

    fn annuler(&self) {
        self.texte("z", true, false);
    }
}

/// Ctrl+Z juste après l'effacement ne défait pas ce qui le précède : il le dit, et le suivant s'en charge.
#[test]
fn apres_l_effacement_ctrl_z_previent_avant_de_defaire_ce_qui_precede() {
    let e = Trois::nouveaux();
    let avant = photo(&e.racine);
    e.deplacer_un();
    e.effacer();
    let deplace = photo(&e.racine);
    e.annuler();
    assert_eq!(photo(&e.racine), deplace, "le disque n'a pas bougé");
    assert_eq!(
        e.avis(),
        "L'effacement des Récents ne se défait pas. Un autre Ctrl+Z annulera le déplacement de 1 élément."
    );
    assert!(retenus().is_empty());
    e.annuler();
    assert_eq!(photo(&e.racine), avant);
}

/// Le retrait d'avant ne se défait plus, et rien n'en garde les chemins.
#[test]
fn l_effacement_oublie_aussi_ce_que_ctrl_z_aurait_rendu() {
    let e = Trois::nouveaux();
    e.choisir(&[&e.un]);
    e.suppr(false);
    let annulable = || avec_chantier(|c| c.annulable()).unwrap();
    assert!(annulable().is_some());
    e.effacer();
    assert_eq!(annulable(), None);
}

/// Une liste vide peut laisser une copie pleine de chemins sur le disque : elle s'efface aussi, puis il n'y a
/// plus rien à effacer.
#[test]
fn une_liste_vide_s_efface_tant_qu_une_copie_reste() {
    let e = Essai::avec(|racine| {
        recents::lacher();
        fs::write(racine.join("recents.json.bak"), "des chemins").unwrap();
        recents::charger_pour_un_essai(racine.join("recents.json"), Vec::new());
    });
    e.aller(Path::new("récents"));
    assert!(retenus().is_empty());
    e.effacer();
    assert!(recents::vider(GARDE_FOU));
    e.tourner();
    assert!(!e.chemin("recents.json.bak").exists());
    e.action(Action::EffacerLesRecents);
    assert!(!e.boite().get_ouverte(), "plus rien à effacer");
}

/// Le fichier était tenu par un autre programme : l'effacement raté se redemande, la liste vide.
#[test]
fn un_effacement_rate_se_redemande() {
    use std::os::windows::fs::OpenOptionsExt;
    let e = Trois::nouveaux();
    assert!(recents::vider(GARDE_FOU));
    let fichier = e.chemin("recents.json");
    let tenu = (fs::OpenOptions::new().read(true).share_mode(0))
        .open(&fichier)
        .unwrap();
    e.effacer();
    assert!(!recents::vider(GARDE_FOU));
    e.tourner();
    assert!(e.avis().contains("n'a pas encore pu"), "{}", e.avis());
    drop(tenu);
    e.effacer();
    assert!(recents::vider(GARDE_FOU));
    e.tourner();
    assert!(!fs::read_to_string(&fichier).unwrap().contains("txt"));
    e.action(Action::EffacerLesRecents);
    assert!(!e.boite().get_ouverte(), "plus rien à effacer");
}

/// Une opération faite après l'effacement se défait d'abord ; le menu, qui nomme ce qu'il défait, n'attend pas.
#[test]
fn l_effacement_garde_son_rang_parmi_ce_qui_se_defait() {
    let e = Trois::nouveaux();
    let avant = photo(&e.racine);
    e.effacer();
    e.deplacer_un();
    e.annuler();
    assert_eq!(photo(&e.racine), avant);
    e.annuler();
    assert_eq!(e.avis(), "L'effacement des Récents ne se défait pas.");

    e.deplacer_un();
    e.effacer();
    e.action(Action::Annuler);
    assert_eq!(photo(&e.racine), avant);
}
