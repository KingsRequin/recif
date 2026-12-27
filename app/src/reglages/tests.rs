use std::fs;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use recif_core::reglages::{ChoixDuTheme, GesteDeFavori};
use recif_sys::essais::{ProfilDEssai, disque_absent, fait_a_part};
use tempfile::TempDir;

use super::*;
use crate::incidents::boucle_d_essai::{self, Travail};

mod attente;
mod profil;

const LONGTEMPS: Duration = Duration::from_secs(60);
const CACHES: Changement = Changement::Caches(true);
const SOMBRE: Changement = Changement::Theme(ChoixDuTheme::Sombre);

/// Un `reglages.toml` dans un dossier temporaire, et la boucle où l'écrivain répond.
struct Banc {
    dossier: TempDir,
    boucle: Receiver<Travail>,
}

impl Drop for Banc {
    fn drop(&mut self) {
        lacher();
    }
}

impl Banc {
    fn vide() -> Self {
        Self {
            dossier: tempfile::tempdir().unwrap(),
            boucle: boucle_d_essai::tenir(),
        }
    }

    fn sur(contenu: &str) -> Self {
        let b = Self::vide();
        b.a_la_main(contenu);
        charger(Some(b.fichier()), true);
        b
    }

    fn fichier(&self) -> PathBuf {
        self.dossier.path().join("reglages.toml")
    }

    fn a_la_main(&self, contenu: &str) {
        fs::write(self.fichier(), contenu).unwrap();
    }

    fn contenu(&self) -> String {
        fs::read_to_string(self.fichier()).unwrap()
    }

    /// Fait tourner la boucle jusqu'à ce que `fini` soit vrai.
    fn attendre(&self, fini: impl Fn() -> bool) {
        let debut = Instant::now();
        while !fini() {
            let reste = LONGTEMPS.saturating_sub(debut.elapsed());
            let travail = self.boucle.recv_timeout(reste);
            travail.expect("rien ne vient de l'ouvrier")();
        }
    }

    /// L'écrivain a fini, et l'interface le sait.
    fn ecrire(&self) {
        assert!(vider(LONGTEMPS));
        while let Ok(travail) = self.boucle.try_recv() {
            travail();
        }
    }

    fn relire(&self) {
        relire();
        let travail = self.boucle.recv_timeout(LONGTEMPS);
        travail.expect("rien n'a été relu")();
        self.ecrire();
    }

    /// Un autre logiciel le tient : il ne se lit ni ne se remplace.
    fn tenir(&self) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        options
            .read(true)
            .share_mode(0)
            .open(self.fichier())
            .unwrap()
    }

    /// L'écrivain a renoncé, et l'interface le sait.
    fn renoncer(&self) {
        assert!(!vider(LONGTEMPS));
        self.attendre(en_panne);
    }

    fn autres(&self) -> usize {
        fs::read_dir(self.dossier.path()).unwrap().count() - 1
    }
}

fn theme() -> ChoixDuTheme {
    avec(|r| r.theme)
}

#[test]
fn le_fichier_nait_au_premier_changement() {
    let b = Banc::vide();
    charger(Some(b.fichier()), true);
    assert_eq!(constat(), Constat::Absent);
    changer(Changement::Caches(false));
    assert!(vider(LONGTEMPS));
    assert!(!b.fichier().exists(), "rien n'a changé");
    changer(CACHES);
    assert!(avec(|r| r.voir_caches), "il vaut sans attendre l'écriture");
    b.ecrire();
    assert_eq!(b.contenu(), "version = 1\nvoir_caches = true\n");
    assert_eq!(constat(), Constat::Bon);
    lacher();
    charger(Some(b.fichier()), true);
    assert!(avec(|r| r.voir_caches));
}

#[test]
fn modifie_a_la_main_entre_deux_changements() {
    let b = Banc::sur("# à moi\nvoir_caches = false\n");
    changer(SOMBRE);
    b.ecrire();
    b.a_la_main("# à moi, et le reste\ndossier_demarrage = 'D:\\x'\ntheme = 'sombre'\nmoi = 1\n");
    changer(CACHES);
    b.ecrire();
    assert_eq!(
        b.contenu(),
        "# à moi, et le reste\ndossier_demarrage = 'D:\\x'\ntheme = 'sombre'\nmoi = 1\nvoir_caches = true\n"
    );
    assert_eq!(avec(|r| r.dossier_demarrage.clone()), r"D:\x");
}

#[test]
fn ce_que_la_main_a_change_vaut_a_la_relecture() {
    let b = Banc::sur("");
    changer(SOMBRE);
    b.ecrire();
    b.a_la_main("theme = 'clair'\n");
    assert_eq!(theme(), ChoixDuTheme::Sombre, "aucune surveillance");
    b.relire();
    assert_eq!(theme(), ChoixDuTheme::Clair);
    // Mal écrit pendant que Récif tourne : ce qui valait vaut toujours.
    b.a_la_main("theme = \n");
    b.relire();
    assert!(matches!(constat(), Constat::Abime { ligne: 1, .. }));
    assert_eq!(theme(), ChoixDuTheme::Clair);
}

#[test]
fn une_lecture_plus_vieille_qu_un_changement_ne_le_defait_pas() {
    let b = Banc::sur("");
    let vieux = fichier::lire(Some(b""));
    changer(SOMBRE);
    b.ecrire();
    relus(0, vieux);
    assert_eq!(theme(), ChoixDuTheme::Sombre);
    b.attendre(|| TENUS.with_borrow(|t| t.constat == Constat::Bon));
    assert_eq!(theme(), ChoixDuTheme::Sombre);
}

#[test]
fn un_fichier_mal_ecrit_ne_bouge_pas_avant_qu_on_le_demande() {
    let casse = "theme = 'clair'\nvoir_caches = oui\n";
    let b = Banc::sur(casse);
    assert!(matches!(constat(), Constat::Abime { ligne: 2, .. }));
    changer(SOMBRE);
    assert_eq!(theme(), ChoixDuTheme::Sombre, "jusqu'à l'arrêt");
    assert!(vider(LONGTEMPS));
    assert_eq!((b.contenu(), b.autres()), (casse.to_owned(), 0));
    repartir_d_un_fichier_neuf();
    b.ecrire();
    assert_eq!(b.contenu(), "version = 1\ntheme = \"sombre\"\n");
    assert_eq!((constat(), b.autres()), (Constat::Bon, 1));
    // Il va bien : rien à refaire.
    repartir_d_un_fichier_neuf();
    assert!(vider(LONGTEMPS));
    assert_eq!(b.autres(), 1);
}

#[test]
fn repare_a_la_main_il_prend_ce_qui_attendait() {
    let b = Banc::sur("theme = \n");
    changer(CACHES);
    b.a_la_main("theme = 'clair'\n");
    b.relire();
    b.ecrire();
    assert_eq!(b.contenu(), "theme = 'clair'\nvoir_caches = true\n");
    assert_eq!(theme(), ChoixDuTheme::Clair);
}

#[test]
fn un_refus_garde_les_changements_et_se_dit() {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Banc::sur("theme = 'clair'\n");
    let mut options = fs::OpenOptions::new();
    let tenu = options.read(true).share_mode(1).open(b.fichier()).unwrap();
    changer(CACHES);
    assert!(!vider(LONGTEMPS));
    b.attendre(en_panne);
    assert!(avec(|r| r.voir_caches));
    drop(tenu);
    changer(SOMBRE);
    b.ecrire();
    assert!(!en_panne());
    assert_eq!(b.contenu(), "theme = \"sombre\"\nvoir_caches = true\n");
}

#[test]
fn tenu_au_lancement_il_se_relit_tout_seul() {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Banc::vide();
    b.a_la_main("theme = 'clair'\n");
    let mut options = fs::OpenOptions::new();
    let tenu = options.read(true).share_mode(0).open(b.fichier()).unwrap();
    charger(Some(b.fichier()), true);
    assert_eq!(constat(), Constat::Illisible);
    drop(tenu);
    b.attendre(|| constat() == Constat::Bon);
    assert_eq!(theme(), ChoixDuTheme::Clair);
}

/// La main a le dernier mot sur la clé qu'elle corrige : le geste refusé, plus vieux, ne revient pas.
#[test]
fn une_cle_refusee_se_dit_et_la_correction_l_emporte() {
    let b = Banc::sur("[theme]\nx = 1\n");
    changer(SOMBRE);
    b.ecrire();
    assert!(en_panne());
    assert_eq!(theme(), ChoixDuTheme::Sombre);
    assert_eq!(b.contenu(), "[theme]\nx = 1\n");
    // Une autre clé corrigée ne dit rien de celle-ci.
    b.a_la_main("voir_caches = true\n[theme]\nx = 1\n");
    b.relire();
    assert!(en_panne() && theme() == ChoixDuTheme::Sombre);
    b.a_la_main("theme = 'clair'\n");
    b.relire();
    assert!(!en_panne());
    assert_eq!(theme(), ChoixDuTheme::Clair);
    assert_eq!(b.contenu(), "theme = 'clair'\n");
}

/// Refusé, corrigé à la main, puis un autre choix sans avoir rouvert la page : c'est le dernier qui vaut, ici et au fichier.
#[test]
fn un_geste_refuse_ne_revient_pas_sur_un_plus_recent() {
    let b = Banc::sur("[theme]\nx = 1\n");
    changer(SOMBRE);
    b.ecrire();
    b.a_la_main("theme = 'windows'\n");
    changer(Changement::Theme(ChoixDuTheme::Clair));
    b.ecrire();
    assert_eq!(theme(), ChoixDuTheme::Clair);
    assert!(!en_panne());
    b.relire();
    assert_eq!(theme(), ChoixDuTheme::Clair);
    assert_eq!(b.contenu(), "theme = \"clair\"\n");
}

/// Corrigée à la main, la clé garde sa valeur même si c'est un geste sur une autre qui fait relire le fichier.
#[test]
fn une_correction_a_la_main_survit_a_un_geste_ailleurs() {
    let b = Banc::sur("[theme]\nx = 1\n");
    changer(SOMBRE);
    b.ecrire();
    b.a_la_main("theme = 'clair'\n");
    changer(CACHES);
    b.ecrire();
    assert_eq!(theme(), ChoixDuTheme::Clair);
    assert_eq!(b.contenu(), "theme = 'clair'\nvoir_caches = true\n");
}

const COMMENTE: &str =
    "favoris = [\n  { nom = 'A', chemin = 'D:\\a', picto = 'x', note = [ # à moi\n    1 ] },\n]\n";

fn chemins() -> Vec<String> {
    avec(|r| r.favoris.iter().map(|f| f.chemin.clone()).collect())
}

fn des_favoris(geste: GesteDeFavori) {
    changer(Changement::Favoris(geste));
}

#[test]
fn un_favori_dont_le_retrait_est_refuse_s_epingle_de_nouveau() {
    let b = Banc::sur(COMMENTE);
    let a = avec(|r| r.favoris[0].clone());
    des_favoris(GesteDeFavori::Retirer(r"D:\a".into()));
    b.ecrire();
    assert!(en_panne() && chemins().is_empty());
    des_favoris(GesteDeFavori::Ajouter(a));
    b.ecrire();
    assert_eq!(chemins(), [r"D:\a"]);
    assert!(!en_panne());
    b.relire();
    assert_eq!(chemins(), [r"D:\a"]);
    assert_eq!(b.contenu(), COMMENTE);
}

fn suivre_un_dossier(de: &str, vers: &str) {
    des_favoris(GesteDeFavori::Suivre(vec![(de.into(), vers.into())]));
}

/// Les deux gestes partent ensemble : le retrait, refusé, ne revient pas sur l'ajout qui le suit.
#[test]
fn retire_puis_epingle_dans_la_meme_rafale_il_reste() {
    let b = Banc::sur(COMMENTE);
    let a = avec(|r| r.favoris[0].clone());
    let tenu = b.tenir();
    des_favoris(GesteDeFavori::Retirer(r"D:\a".into()));
    des_favoris(GesteDeFavori::Ajouter(a));
    b.renoncer();
    drop(tenu);
    changer(CACHES);
    b.ecrire();
    assert_eq!(chemins(), [r"D:\a"]);
    assert!(!en_panne());
}

/// Une fois le dossier renommé, son ancien chemin est à un autre favori : ce qu'on fait à celui-ci ne touche pas au premier.
#[test]
fn un_geste_ne_remplace_pas_celui_d_un_favori_parti_ailleurs() {
    let b = Banc::sur("favoris = [{ nom = 'A', chemin = 'Q:\\a', picto = 'x' }]\n");
    let neuf = avec(|r| r.favoris[0].clone());
    let tenu = b.tenir();
    des_favoris(GesteDeFavori::Nommer(r"Q:\a".into(), "Mien".into()));
    suivre_un_dossier(r"Q:\a", r"Q:\b");
    des_favoris(GesteDeFavori::Ajouter(neuf));
    des_favoris(GesteDeFavori::Retirer(r"Q:\a".into()));
    b.renoncer();
    drop(tenu);
    changer(CACHES);
    b.ecrire();
    let favoris = avec(|r| r.favoris.clone());
    let dits: Vec<_> = favoris
        .iter()
        .map(|f| (&f.nom[..], &f.chemin[..]))
        .collect();
    assert_eq!(dits, [("Mien", r"Q:\b")]);
}

/// Un autre dossier renommé entre-temps n'y change rien ; le sien, le geste le suit.
#[test]
fn un_retrait_refuse_se_remplace_apres_un_dossier_renomme() {
    for (de, vers, voulu) in [(r"Q:\x", r"Q:\y", r"D:\a"), (r"D:\a", r"D:\b", r"D:\b")] {
        let b = Banc::sur(COMMENTE);
        let mut a = avec(|r| r.favoris[0].clone());
        des_favoris(GesteDeFavori::Retirer(r"D:\a".into()));
        b.ecrire();
        suivre_un_dossier(de, vers);
        b.ecrire();
        a.chemin = voulu.into();
        des_favoris(GesteDeFavori::Ajouter(a));
        b.ecrire();
        b.relire();
        assert_eq!(chemins(), [voulu]);
        assert!(!en_panne());
    }
}

/// Un dossier renommé emmène aussi le favori que la main vient d'ajouter, que Récif n'a pas encore lu.
#[test]
fn un_favori_ajoute_a_la_main_suit_aussi_son_dossier() {
    let b = Banc::sur("favoris = []\n");
    b.a_la_main("favoris = [{ nom = 'A', chemin = 'Q:\\a', picto = 'x' }]\n");
    suivre_un_dossier(r"Q:\a", r"Q:\b");
    b.ecrire();
    assert_eq!(chemins(), [r"Q:\b"]);
    assert!(b.contenu().contains(r"'Q:\b'"), "{}", b.contenu());
    // Sans favori à suivre, pas un octet ne bouge.
    let avant = b.contenu();
    suivre_un_dossier(r"Q:\x", r"Q:\y");
    b.ecrire();
    assert_eq!(b.contenu(), avant);
}

/// Mené ailleurs à la main avant que Récif ne l'ait relu, il ne suit plus l'ancien dossier ; renommé à la main, il le suit
/// et garde son nom.
#[test]
fn un_favori_change_a_la_main_entre_temps_n_est_pas_ecrase() {
    let ecrit = |nom: &str, chemin: &str| {
        format!("favoris = [{{ nom = '{nom}', chemin = '{chemin}', picto = 'x' }}]\n")
    };
    for (nom, chemin, voulu) in [("A", r"Q:\main", r"Q:\main"), ("Mien", r"Q:\a", r"Q:\b")] {
        let b = Banc::sur(&ecrit("A", r"Q:\a"));
        b.a_la_main(&ecrit(nom, chemin));
        suivre_un_dossier(r"Q:\a", r"Q:\b");
        b.ecrire();
        assert_eq!(b.contenu(), ecrit(nom, voulu));
        assert_eq!(chemins(), [voulu]);
    }
}

/// Demandé pour ce que la page montrait, et refusé par Windows : réparé puis cassé autrement, le fichier est à la main.
#[test]
fn un_fichier_neuf_refuse_ne_vaut_plus_ensuite() {
    let b = Banc::sur("theme = \n");
    let tenu = b.tenir();
    repartir_d_un_fichier_neuf();
    b.renoncer();
    drop(tenu);
    b.a_la_main("theme = 'clair'\n");
    b.relire();
    let casse = "theme = 'clair'\nvoir_caches = oui\n";
    b.a_la_main(casse);
    changer(SOMBRE);
    b.ecrire();
    assert_eq!((b.contenu().as_str(), b.autres()), (casse, 0));
}

/// Cassé autrement depuis que la page l'a lu, il ne part pas : la page le remontre d'abord.
#[test]
fn un_fichier_neuf_ne_remplace_que_ce_que_la_page_montrait() {
    let b = Banc::sur("theme = \n");
    let autrement = "voir_caches = oui\n";
    b.a_la_main(autrement);
    repartir_d_un_fichier_neuf();
    b.ecrire();
    assert_eq!((b.contenu().as_str(), b.autres()), (autrement, 0));
    repartir_d_un_fichier_neuf();
    b.ecrire();
    assert_eq!((b.contenu().as_str(), b.autres()), ("version = 1\n", 1));
}

/// Un « Remettre à neuf » refusé par Windows ne laisse pas son avis à un fichier réparé à la main.
#[test]
fn l_avis_de_panne_part_avec_sa_cause() {
    use std::os::windows::fs::OpenOptionsExt;
    let b = Banc::sur("theme = \n");
    let mut options = fs::OpenOptions::new();
    let tenu = options.read(true).share_mode(1).open(b.fichier()).unwrap();
    repartir_d_un_fichier_neuf();
    assert!(!vider(LONGTEMPS));
    b.attendre(en_panne);
    drop(tenu);
    b.a_la_main("theme = 'clair'\n");
    relire();
    b.boucle.recv_timeout(LONGTEMPS).unwrap()();
    assert!(!en_panne());
    assert_eq!(theme(), ChoixDuTheme::Clair);
}

/// Un fichier énorme posé là par erreur ne se lit pas en entier, et ne se réécrit pas.
#[test]
fn un_fichier_enorme_n_est_pas_des_reglages() {
    let _b = Banc::sur(&"# x\n".repeat(300_000));
    assert!(matches!(constat(), Constat::Abime { ligne: 1, .. }));
}

#[test]
fn un_essai_lit_les_reglages_et_n_ecrit_rien() {
    let b = Banc::vide();
    for contenu in ["theme = 'clair'\n", "theme = \n"] {
        b.a_la_main(contenu);
        charger(Some(b.fichier()), false);
        changer(CACHES);
        repartir_d_un_fichier_neuf();
        lacher();
        assert_eq!((b.contenu().as_str(), b.autres()), (contenu, 0));
    }
}

/// Une lecture faite pendant l'écriture a pu voir ce qui vient d'être écrit : un geste relatif ne se rejoue pas dessus.
#[test]
fn une_lecture_pendant_l_ecriture_ne_double_pas_un_geste() {
    let b = Banc::sur("");
    let depart = chemins();
    let avance = GesteDeFavori::Avancer(depart[0].clone().into(), 1);
    des_favoris(avance);
    assert!(vider(LONGTEMPS));
    let attendus = chemins();
    // Écrit, mais son compte rendu attend encore dans la boucle.
    let lus = lire_le_fichier(&b.fichier(), false).unwrap();
    relus(0, lus);
    assert_eq!(chemins(), attendus);
    b.ecrire();
    assert_eq!(chemins(), attendus);
}

/// Un fichier que Windows refuse longtemps : les renommages suivent en mémoire, sans la remplir.
#[test]
fn les_dossiers_renommes_qui_attendent_ont_un_plafond() {
    let b = Banc::sur("theme = \n");
    let suivre = |n: usize| {
        let paires = (0..n).map(|i| (format!(r"Q:\{i}").into(), format!(r"R:\{i}").into()));
        des_favoris(GesteDeFavori::Suivre(paires.collect()));
        TENUS.with_borrow(|t| t.en_attente.len())
    };
    assert_eq!(suivre(PLAFOND - 1), 1);
    assert_eq!(suivre(2), 1, "au-delà, il ne s'ajoute pas");
    assert_eq!(suivre(1), 2);
    changer(CACHES);
    assert_eq!(TENUS.with_borrow(|t| t.en_attente.len()), 3);
    assert_eq!(b.contenu(), "theme = \n");
}

/// Une opération énorme : les dossiers qu'elle nomme suffisent, ce qu'ils contiennent les suit.
#[test]
fn une_enorme_operation_se_suit() {
    let enorme = || {
        let tete = (r"Q:\d".into(), r"Q:\e".into());
        let dedans =
            (0..PLAFOND).map(|i| (format!(r"Q:\d\{i}").into(), format!(r"Q:\e\{i}").into()));
        des_favoris(GesteDeFavori::Suivre(
            [tete].into_iter().chain(dedans).collect(),
        ));
    };
    let contenu = r"favoris = [{ nom = 'D', chemin = 'Q:\d\7', picto = 'x' }]";
    for un_autre_attend in [false, true] {
        let b = Banc::sur(contenu);
        let tenu = b.tenir();
        if un_autre_attend {
            suivre_un_dossier(r"Q:\x", r"Q:\y");
        }
        enorme();
        b.renoncer();
        drop(tenu);
        changer(CACHES);
        b.ecrire();
        assert!(b.contenu().contains(r"'Q:\e\7'"), "{un_autre_attend}");
    }
}

#[test]
fn les_raccourcis_faux_se_disent_avec_les_autres() {
    let b = Banc::sur("theme = 3\nraccourcis.coller = 2\n");
    dire_les_raccourcis_faux(["copier", "coller"]);
    let toutes = ["theme", "raccourcis.coller", "raccourcis.copier"];
    assert_eq!(
        constat(),
        Constat::Fausses(toutes.map(String::from).to_vec())
    );
    drop(b);
    let _b = Banc::sur("");
    assert_eq!(constat(), Constat::Bon);
    dire_les_raccourcis_faux(["copier"]);
    assert_eq!(
        constat(),
        Constat::Fausses(vec!["raccourcis.copier".into()])
    );
    dire_les_raccourcis_faux([]);
    assert_eq!(constat(), Constat::Bon);
}

/// La faute corrigée à la main, sans rouvrir la page : le changement suivant s'écrit, avec ceux qui attendaient.
#[test]
fn repare_sans_etre_relu_il_prend_le_changement_suivant() {
    for casse in ["theme = \n", "version = 99\n"] {
        let b = Banc::sur(casse);
        changer(CACHES);
        b.ecrire();
        assert_eq!(b.contenu(), casse);
        b.a_la_main("# à moi\n");
        changer(SOMBRE);
        b.ecrire();
        assert_eq!(constat(), Constat::Bon, "{casse}");
        assert_eq!(
            b.contenu(),
            "# à moi\nvoir_caches = true\ntheme = \"sombre\"\n"
        );
    }
}

/// Réparé, puis plus aucun geste : l'arrêt de Récif et la fin de la session écrivent ce qui attendait.
#[test]
fn repare_sans_etre_relu_l_arret_ecrit_ce_qui_attendait() {
    for a_l_arret in [true, false] {
        let b = Banc::sur("theme = \n");
        changer(CACHES);
        b.ecrire();
        b.a_la_main("# à moi\n");
        match a_l_arret {
            true => lacher(),
            false => assert!(vider(LONGTEMPS)),
        }
        assert_eq!(b.contenu(), "# à moi\nvoir_caches = true\n", "{a_l_arret}");
    }
}

/// Un renommage a fait voir la faute à l'écrivain, la page jamais ouverte ; corrigée, elle n'arrête plus rien.
#[test]
fn une_faute_vue_par_un_renommage_ne_colle_pas() {
    let b = Banc::sur("theme = 'clair'\n");
    b.a_la_main("theme = \n");
    suivre_un_dossier(r"Q:\a", r"Q:\b");
    b.ecrire();
    b.a_la_main("theme = 'clair'\n");
    changer(CACHES);
    b.ecrire();
    assert_eq!(b.contenu(), "theme = 'clair'\nvoir_caches = true\n");
    assert_eq!(theme(), ChoixDuTheme::Clair);
}

/// Toujours mal écrit, il ne bouge pas, et rien ne se retente : l'arrêt est aussitôt fait.
#[test]
fn toujours_mal_ecrit_a_l_arret_il_reste_et_rien_n_attend() {
    let b = Banc::sur("theme = \n");
    changer(CACHES);
    let debut = Instant::now();
    lacher();
    assert!(debut.elapsed() < Duration::from_secs(1));
    assert_eq!(PERDUS.get(), 1);
    assert_eq!((b.contenu().as_str(), b.autres()), ("theme = \n", 0));
}

/// Une panne finie sans rien écrire est finie : la suivante se dit.
#[test]
fn une_panne_se_dit_encore_apres_une_reparation_a_la_main() {
    let b = Banc::sur("theme = \n");
    let tenu = b.tenir();
    repartir_d_un_fichier_neuf();
    b.renoncer();
    drop(tenu);
    b.a_la_main("theme = 'clair'\n");
    // Sans [`vider`], qui ferait retenter l'écrivain.
    relire();
    b.boucle.recv_timeout(LONGTEMPS).unwrap()();
    assert!(!en_panne());
    std::thread::sleep(Duration::from_millis(300));
    let tenu = b.tenir();
    changer(CACHES);
    assert!(!vider(LONGTEMPS));
    while let Ok(travail) = b.boucle.try_recv() {
        travail();
    }
    assert!(en_panne());
    drop(tenu);
}

/// Le dossier au démarrage suit le sien comme un favori, sans toucher à une liste de favoris que le fichier n'a pas.
#[test]
fn le_dossier_au_demarrage_suit_son_dossier() {
    let b = Banc::sur("dossier_demarrage = 'Q:\\a\\b'\n");
    suivre_un_dossier(r"Q:\a", r"Q:\c");
    assert_eq!(avec(|r| r.dossier_demarrage.clone()), r"Q:\c\b");
    b.ecrire();
    let ecrit = b.contenu();
    assert!(
        ecrit.contains(r"Q:\c\b") && !ecrit.contains("favoris"),
        "{ecrit}"
    );
    // Changé à la main, et pas encore relu.
    b.a_la_main("dossier_demarrage = 'Q:\\x'\n");
    suivre_un_dossier(r"Q:\x", r"Q:\y");
    b.ecrire();
    assert_eq!(avec(|r| r.dossier_demarrage.clone()), r"Q:\y");
}

/// Hors de la page aussi, le premier geste qui ne s'écrit pas se dit, une fois ; un dossier renommé, jamais.
#[test]
fn un_reglage_qui_ne_s_ecrit_pas_se_dit_une_fois() {
    let b = Banc::sur("theme = \n");
    dire_un_fichier_mal_ecrit();
    let dits = || AVERTIS.take();
    assert!(matches!(&dits()[..], [un] if un.contains("ligne 1 : tous")));
    suivre_un_dossier(r"Q:\a", r"Q:\b");
    b.ecrire();
    assert!(dits().is_empty());
    for changement in [CACHES, SOMBRE] {
        changer(changement);
        b.ecrire();
    }
    assert!(matches!(&dits()[..], [un] if un.contains("jusqu'à l'arrêt")));
    // Le fichier neuf garde l'ancien, et dit sous quel nom.
    fs::write(b.dossier.path().join("reglages.toml.bak"), "plus vieux").unwrap();
    repartir_d_un_fichier_neuf();
    b.ecrire();
    assert!(matches!(&dits()[..], [un] if un.contains("reglages.toml.2.bak")));
    lacher();
    assert_eq!(PERDUS.get(), 0);
}

/// Réparé à la main, le fichier l'emporte sur ce qui attendait : cela se dit une fois. Rien à dire s'il vaut la même chose, ni
/// d'un dossier renommé.
#[test]
fn un_reglage_que_le_fichier_repare_remplace_se_dit_une_fois() {
    let dits = || AVERTIS.take();
    let remplace =
        ["reglages.toml est réparé : ce qu'il dit remplace un réglage changé entre-temps."];
    let autres = "voir_caches = false\n";
    for (repare, attendus) in [("clair", &remplace[..]), ("sombre", &[])] {
        let b = Banc::sur("theme = \nvoir_caches = \n");
        changer(SOMBRE);
        changer(CACHES);
        suivre_un_dossier(r"Q:\a", r"Q:\b");
        b.ecrire();
        dits();
        let autres = if repare == "clair" { autres } else { "" };
        b.a_la_main(&format!("theme = '{repare}'\n{autres}"));
        b.relire();
        assert_eq!(dits(), attendus, "{repare}");
        changer(Changement::Depart(r"Q:\x".into()));
        b.ecrire();
        assert!(dits().is_empty());
    }
}

/// Des renommages sans rapport avec un réglage connu ne réveillent l'écrivain qu'une fois ; un vrai suivi part aussitôt.
#[test]
fn les_renommages_sans_rapport_partent_ensemble() {
    let b = Banc::sur("favoris = [{ nom = 'A', chemin = 'Q:\\a', picto = 'x' }]\n");
    let differe = || TENUS.with_borrow(|t| (t.differe, t.en_attente.len()));
    suivre_un_dossier(r"Q:\x", r"Q:\y");
    suivre_un_dossier(r"Q:\y", r"Q:\z");
    assert_eq!(differe(), (true, 2));
    suivre_un_dossier(r"Q:\a", r"Q:\b");
    assert!(!differe().0);
    b.ecrire();
    assert!(b.contenu().contains(r"Q:\b"));
}
