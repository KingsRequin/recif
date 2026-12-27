//! La souris entre un lieu distant et les autres programmes : rien n'en sort, et n'y entrent que de vrais fichiers.

use recif_core::depot::{EffetsDepot, Touches};
use recif_core::distant::Panne;
use recif_sys::depot::Issue;
use recif_sys::depot::source::source_qui_attend;
use recif_sys::donnees::{donnees_de_texte, fichiers_d_un_autre};
use slint::ComponentHandle;

use super::rapporter::{Copie, contient};
use super::*;
use crate::liaison::depot::hote;
use crate::liaison::essais::vide_de;

/// Un glisser depuis un autre programme, au-dessus du lieu distant.
struct Glisse {
    hote: Rc<dyn recif_sys::depot::Hote>,
    donnees: recif_sys::depot::IDataObject,
    ou: (i32, i32),
}

impl Glisse {
    fn sur(c: &Copie, donnees: recif_sys::depot::IDataObject) -> Self {
        let (x, y) = vide_de(c.e.numero, Cote::Premier);
        let echelle = c.e.ui.window().scale_factor();
        let hote = hote(c.e.numero, c.e.ui.as_weak());
        hote.entree(None);
        Self {
            hote,
            donnees,
            ou: ((x * echelle) as i32, (y * echelle) as i32),
        }
    }

    fn survoler(&self) -> EffetsDepot {
        let (x, y) = self.ou;
        (self.hote).survol(&self.donnees, x, y, Touches::default(), EffetsDepot::TOUS)
    }

    fn deposer(&self) -> Issue {
        let (x, y) = self.ou;
        (self.hote).deposer(&self.donnees, x, y, Touches::default(), EffetsDepot::TOUS)
    }

    /// Entre, survole, dépose.
    fn refaire(&self) -> Issue {
        self.hote.entree(None);
        self.survoler();
        self.deposer()
    }
}

impl Copie {
    /// Au prochain regard, la session se coupe, et personne ne rouvre.
    fn perdre_l_hote(&self) {
        let lieux = &self.e.fictif.lieux;
        lieux.fermer(&app().hote, Some(Panne::Injoignable));
        lieux.rater(&app().hote, Geste::Etat, Panne::Coupee);
    }

    /// Un fichier que rien ne montre, dans le dossier `a` de l'essai.
    fn d_ailleurs(&self, nom: &str) -> PathBuf {
        let chemin = self.e.banc.chemin("a").join(nom);
        std::fs::write(&chemin, "d'une autre appli").unwrap();
        chemin
    }
}

#[test]
fn un_fichier_d_une_autre_appli_s_envoie() {
    let c = Copie::nouvelle();
    let photo = c.d_ailleurs("photo.jpg");
    let glisse = Glisse::sur(&c, fichiers_d_un_autre(std::slice::from_ref(&photo)));
    assert_eq!(glisse.survoler(), EffetsDepot::COPIE);
    glisse.deposer();
    c.tourner();
    assert_eq!(
        c.contenu("/srv/app/photo.jpg"),
        "d'une autre appli",
        "{}",
        c.dits()
    );
    assert!(photo.exists());
}

/// Une archive ouverte garde les fichiers qu'elle a sortis jusqu'à la fin de leur copie là-bas, réussie ou non.
#[test]
fn une_source_qui_sait_attendre_attend_la_fin_de_l_envoi() {
    let c = Copie::nouvelle();
    let photo = c.d_ailleurs("photo.jpg");
    let deposer = |chemin: &PathBuf| {
        let (donnees, vu) = source_qui_attend(std::slice::from_ref(chemin));
        let issue = Glisse::sur(&c, donnees).refaire();
        assert_eq!(issue, Issue::Differe(EffetsDepot::COPIE));
        assert!(vu.a_commence());
        match c.e.fictif.retenir.get() {
            true => c.e.tourner(),
            false => c.tourner(),
        }
        vu
    };
    c.e.fictif.retenir.set(true);
    let vu = deposer(&photo);
    assert_eq!(vu.reussie(), None, "la copie n'est pas finie");
    c.e.fictif.retenir.set(false);
    c.e.fictif.finir();
    c.tourner();
    assert_eq!(c.contenu("/srv/app/photo.jpg"), "d'une autre appli");
    assert_eq!(vu.reussie(), Some(true));

    // Rien ne part : elle l'apprend, raté.
    let pris = c.d_ailleurs("Cargo.toml");
    let vu = deposer(&pris);
    assert!(c.question().is_some());
    assert_eq!(vu.reussie(), None, "la question attend sa réponse");
    c.repondre("Annuler");
    c.tourner();
    assert_eq!(vu.reussie(), Some(false));

    // « Arrêter », dès que le geste se prépare.
    let (donnees, vu) = source_qui_attend(std::slice::from_ref(&pris));
    Glisse::sur(&c, donnees).refaire();
    c.e.banc.vivre(Duration::from_millis(1));
    assert_eq!(vu.reussie(), None);
    c.arreter();
    c.tourner();
    c.e.banc.vivre(Duration::from_millis(1));
    assert_eq!(vu.reussie(), Some(false), "{}", c.dits());
    assert!(
        c.dits().contains("Arrêté : rien n'a été copié."),
        "{}",
        c.dits()
    );

    c.perdre_l_hote();
    let vu = deposer(&pris);
    c.e.banc.vivre(Duration::from_millis(1));
    assert_eq!(vu.reussie(), Some(false), "{}", c.dits());
}

/// Une appli qui n'attend pas reprend ses fichiers avant la copie : ce qui manque se dit, et attend d'être lu.
#[test]
fn ce_que_l_autre_appli_a_repris_se_dit() {
    let c = Copie::nouvelle();
    let [un, deux] = ["un.jpg", "deux.jpg"].map(|nom| c.d_ailleurs(nom));
    let deposer = |chemins: &[PathBuf], repris: &PathBuf| {
        let issue = Glisse::sur(&c, fichiers_d_un_autre(chemins)).refaire();
        assert_eq!(issue, Issue::ParRecif(EffetsDepot::COPIE));
        std::fs::remove_file(repris).unwrap();
        c.tourner();
        c.garde()
    };
    let dit = deposer(&[un.clone(), deux.clone()], &deux);
    assert_eq!(c.contenu("/srv/app/un.jpg"), "d'une autre appli");
    assert!(
        dit.contains("L'autre appli a retiré « deux.jpg » avant sa copie."),
        "{}",
        c.dits()
    );

    // Plusieurs : la liste de l'avis les nomme.
    let trois = ["a.jpg", "b.jpg", "c.jpg"].map(|nom| c.d_ailleurs(nom));
    std::fs::remove_file(&trois[0]).unwrap();
    let dit = deposer(&trois, &trois[1]);
    assert!(
        dit.contains("L'autre appli a retiré 2 éléments avant leur copie."),
        "{}",
        c.dits()
    );
    assert_eq!(c.manquants(), ["a.jpg", "b.jpg"]);

    let avant = c.chez();
    let dit = deposer(std::slice::from_ref(&un), &un);
    assert_eq!(
        dit,
        "Rien n'a été copié : l'autre appli a retiré ses fichiers.",
        "{}",
        c.dits()
    );
    assert_eq!(c.chez(), avant);
}

/// Sorti de la fenêtre, abandonné, refusé à la question, ou l'hôte perdu : rien n'arrive là-bas.
#[test]
fn un_depot_annule_n_envoie_rien() {
    let c = Copie::nouvelle();
    let pris = c.d_ailleurs("Cargo.toml");
    let avant = c.chez();
    let envoye = || c.e.fictif.lieux.compte(Geste::EcrireProvisoire);
    let glisse = Glisse::sur(&c, fichiers_d_un_autre(&[pris]));
    assert_eq!(glisse.survoler(), EffetsDepot::COPIE);
    glisse.hote.sortie();
    c.tourner();
    assert_eq!((c.chez(), c.question(), envoye()), (avant.clone(), None, 0));

    glisse.hote.entree(None);
    glisse.survoler();
    glisse.deposer();
    c.tourner();
    assert!(c.question().is_some());
    c.repondre("Annuler");
    assert_eq!((c.chez(), envoye()), (avant.clone(), 0));
    assert_eq!(c.contenu("/srv/app/Cargo.toml"), "abc");

    c.perdre_l_hote();
    glisse.hote.entree(None);
    glisse.survoler();
    glisse.deposer();
    c.tourner();
    assert_eq!((c.chez(), c.question(), envoye()), (avant, None, 0));
    assert!(
        c.passager().starts_with("Rien n'a été copié"),
        "{}",
        c.dits()
    );
}

/// Une image tirée d'un navigateur, un texte, un nom sans dossier, un élément de la corbeille : pas de vrais fichiers.
#[test]
fn ce_qui_n_est_pas_un_fichier_se_refuse() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    for donnees in [
        donnees_de_texte("https://exemple.invalid/image.png"),
        fichiers_d_un_autre(&["Cargo.toml".into()]),
        fichiers_d_un_autre(&[r"C:\$Recycle.Bin\S-1-5-21-1\$RABCDEF.txt".into()]),
    ] {
        let glisse = Glisse::sur(&c, donnees);
        assert_eq!(glisse.survoler(), EffetsDepot::AUCUN);
        glisse.deposer();
        c.tourner();
        assert_eq!((c.chez(), c.question()), (avant.clone(), None));
    }
}

/// Lâché sur une autre appli, un élément distant ne part pas ; la barre d'état dit comment faire. Abandonné, elle se tait.
#[test]
fn hors_de_recif_rien_ne_sort_et_cela_se_dit() {
    let c = Copie::nouvelle();
    let glisser = |dehors| {
        c.e.fictif.lache_dehors.set(dehors);
        c.e.geste(|p| p.invoke_glisser_ligne(UN, FICHIER as i32, false));
        c.passager()
    };
    assert_eq!(glisser(false), "");
    // Même si l'autre appli dit l'avoir pris : elle n'a rien reçu.
    for effet in [EffetsDepot::AUCUN, EffetsDepot::COPIE] {
        c.e.fictif.effet_du_glisser.set(effet);
        c.agir(Action::Copier);
        assert!(!c.passager().starts_with("Rien ne sort"));
        let dit = glisser(true);
        assert!(
            dit.starts_with("Rien ne sort d'un lieu distant"),
            "{effet:?} : {dit}"
        );
    }
    let glisses = c.e.fictif.glisses.borrow();
    assert!(glisses.iter().all(|depart| depart.chemins.is_empty()));
    drop(glisses);
    // De ce PC, un glisser refusé dehors n'a rien à dire.
    c.poser("z.txt", "zzz");
    c.e.fictif.lache_dehors.set(true);
    c.e.geste(|p| p.invoke_glisser_ligne(CoteUi::Second, 0, false));
    c.tourner();
    assert!(
        !c.passager().starts_with("Rien ne sort"),
        "{}",
        c.passager()
    );
    assert_eq!(c.arrives(), contient([("z.txt", "zzz")]));
}
