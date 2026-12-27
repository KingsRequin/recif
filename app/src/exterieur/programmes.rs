//! Les programmes que Récif lance : un fichier ouvert avec son appli (double-clic, Entrée,
//! « Ouvrir »), Claude Code, Codex, un terminal, VS Code, la feuille des propriétés et « Ouvrir
//! avec ». Ils n'entrent pas dans Ctrl+Z, n'occupent pas le chantier et ne retiennent ni
//! `--quit` ni la fin de la session. Le menu de Windows (« Plus d'options ») est l'un d'eux
//! pour le fictif, qui le note, et pour l'avis de son échec ; il se montre par
//! `Exterieur::menu_windows`.
//!
//! Le réel les lance hors du fil de l'interface : le fichier et les trois programmes sur un
//! ouvrier (`recif_sys::ouvrir`), les deux fenêtres de Windows par la coquille
//! (`recif_sys::coquille`).
//! Un échec rend son avis au rappel de l'appelant, qui le dit dans la barre d'état de la fenêtre
//! qui agit (R169, R172) ; le journal le garde avec sa cible.

use std::io;
use std::ops::Deref;
use std::path::PathBuf;

use recif_apercu::office::un_fichier_s_ouvre;
use recif_core::assistants::Assistant;
use recif_core::citation::citer;
use recif_core::distant::Alias;
use recif_core::distant::commande::CommandeDeTerminal;
use recif_core::noms::raison_du_nom_change;
use recif_core::sans_nom;
use recif_sys::coquille;
use recif_sys::ouvrir::{
    Introuvable, ajouter_a_la_soundboard, chemin_absent, lancer_un_jeu, nom_change, ouvrir,
    ouvrir_adresse, ouvrir_chez_un_serveur, ouvrir_comme_un_texte, ouvrir_l_assistant,
    ouvrir_terminal, ouvrir_vscode, programme_introuvable,
};

use super::JeuALancer;
use crate::incidents::signaler;
use crate::ouvriers::{Retour, lancer};
use crate::{choix, journal, lien};

/// Ce qui reçoit l'avis d'un lancement raté, en français, depuis n'importe quel fil.
pub type SiEchec = Retour<String>;

/// Ce que devient un lancement, rendu de n'importe quel fil.
#[derive(Clone)]
pub struct Issue {
    pub ratee: SiEchec,
    /// Le programme est parti. « Ouvrir avec » fermé sans rien choisir compte pour parti.
    pub reussie: Option<Retour<()>>,
}

impl From<SiEchec> for Issue {
    fn from(ratee: SiEchec) -> Self {
        Self {
            ratee,
            reussie: None,
        }
    }
}

impl Issue {
    pub(super) fn reussir(&self) {
        if let Some(reussie) = &self.reussie {
            reussie(());
        }
    }

    /// L'échec de `quoi` : son avis va à l'appelant (voir [`noter_l_echec`]).
    fn rater(&self, quoi: &Programme, erreur: &io::Error, au_journal: bool) {
        (self.ratee)(noter_l_echec(quoi, erreur, au_journal));
    }
}

/// Un programme que Récif lance, avec sa cible (`actions::programme_pour` la choisit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Programme {
    /// Ce fichier, avec son appli (ShellExecute, comme un double-clic dans l'Explorateur).
    Ouvrir(PathBuf),
    /// Ce fichier sans type, avec l'appli des textes.
    OuvrirTexte(PathBuf),
    /// Cette adresse web ou de courriel, avec l'appli de Windows pour elle : `http`, `https` ou
    /// `mailto` seulement, triées par `recif_core::apercu::lien` (R387).
    Adresse(String),
    /// Ce jeu, par son magasin ou son programme. À part d'[`Self::Adresse`], qu'un document peut demander.
    Jeu(JeuALancer),
    /// Claude Code dans ce dossier, dans Windows Terminal.
    ClaudeCode(PathBuf),
    /// Codex, de même.
    Codex(PathBuf),
    /// Windows Terminal dans ce dossier.
    Terminal(PathBuf),
    /// Windows Terminal, connecté à ce serveur.
    Distant {
        alias: Alias,
        quoi: CommandeDeTerminal,
    },
    /// VS Code sur ce fichier ou ce dossier.
    VsCode(PathBuf),
    /// La feuille des propriétés de ces éléments.
    Proprietes(Vec<PathBuf>),
    /// La boîte « Ouvrir avec » de ce fichier.
    OuvrirAvec(PathBuf),
    /// L'appli de soundboard, à qui ce son se donne.
    Soundboard(PathBuf),
    /// Le menu de Windows de ces éléments, ou du fond de ce dossier seul (« Plus d'options ») :
    /// montré par `Exterieur::menu_windows`, jamais par `Exterieur::lancer`.
    MenuWindows(Vec<PathBuf>),
}

impl Programme {
    /// Ce qui n'a pas marché, au début d'un avis.
    fn rate(&self) -> &'static str {
        match self {
            Programme::Ouvrir(_) | Programme::OuvrirTexte(_) => "Le fichier ne s'est pas ouvert",
            Programme::Adresse(_) => "Le lien ne s'est pas ouvert",
            Programme::Jeu(_) => "Le jeu ne s'est pas lancé",
            Programme::ClaudeCode(_) => "Claude Code ne s'est pas ouvert",
            Programme::Codex(_) => "Codex ne s'est pas ouvert",
            Programme::Terminal(_) => "Le terminal ne s'est pas ouvert",
            Programme::Distant { quoi, .. } => match quoi.assistant() {
                Some(Assistant::ClaudeCode) => "Claude Code ne s'est pas ouvert",
                Some(Assistant::Codex) => "Codex ne s'est pas ouvert",
                None => "Le terminal ne s'est pas ouvert",
            },
            Programme::VsCode(_) => "VS Code ne s'est pas ouvert",
            Programme::Proprietes(_) => "Les propriétés ne se sont pas ouvertes",
            Programme::OuvrirAvec(_) => "« Ouvrir avec » ne s'est pas ouvert",
            Programme::Soundboard(_) => "Le son n'est pas parti vers la soundboard",
            Programme::MenuWindows(_) => "Le menu de Windows ne s'est pas ouvert",
        }
    }

    /// La cible, pour le journal, sans la nommer.
    fn cible(&self) -> String {
        match self {
            Programme::Adresse(_) => "une adresse".to_owned(),
            Programme::Distant { .. } => "un serveur".to_owned(),
            Programme::Ouvrir(fichier)
            | Programme::OuvrirTexte(fichier)
            | Programme::OuvrirAvec(fichier)
            | Programme::Soundboard(fichier) => sans_nom::fichier(fichier),
            Programme::Jeu(JeuALancer {
                dossier: chemin, ..
            })
            | Programme::ClaudeCode(chemin)
            | Programme::Codex(chemin)
            | Programme::Terminal(chemin)
            | Programme::VsCode(chemin) => sans_nom::dossier(chemin),
            Programme::Proprietes(chemins) | Programme::MenuWindows(chemins) => {
                sans_nom::elements(chemins)
            }
        }
    }
}

/// Ouvre cet assistant ; qu'il demande ou non ses permissions, la page de réglages le dit (R3022).
fn ouvrir_dans(assistant: Assistant, dossier: PathBuf, quoi: Programme, issue: Issue) {
    let ici = (!lien::permis()).then(|| choix::lus().permissions);
    let cible = Box::new((assistant, ici, dossier));
    let lanceur = |(assistant, ici, dossier): &(_, _, PathBuf)| {
        ouvrir_l_assistant(*assistant, choix::permissions_a_l_ouverture(*ici), dossier)
    };
    sur_un_ouvrier(cible, lanceur, quoi, issue);
}

/// Lance `quoi` pour de bon ; la fenêtre Windows `proprietaire` porte les boîtes de Windows.
/// Rien n'attend sur le fil appelant ; ce qu'il devient va à `issue`.
pub(super) fn lancer_pour_de_bon(quoi: Programme, proprietaire: Option<isize>, issue: Issue) {
    // `MenuWindows` est un programme pour le fictif (qui le note) et pour l'avis de son échec ;
    // le réel le montre par `Exterieur::menu_windows`, modal, sur le fil de l'interface, jamais
    // d'ici. L'y envoyer est une erreur de programmation : arrêtée en version d'essai, dite
    // sinon (R197).
    debug_assert!(
        !matches!(quoi, Programme::MenuWindows(_)),
        "le menu de Windows se montre par Exterieur::menu_windows"
    );
    match &quoi {
        Programme::Ouvrir(fichier) => {
            un_fichier_s_ouvre(fichier);
            sur_un_ouvrier(fichier.clone(), ouvrir, quoi, issue);
        }
        Programme::OuvrirTexte(fichier) => {
            un_fichier_s_ouvre(fichier);
            sur_un_ouvrier(fichier.clone(), ouvrir_comme_un_texte, quoi, issue);
        }
        Programme::Adresse(adresse) => {
            sur_un_ouvrier(adresse.clone(), ouvrir_adresse, quoi, issue);
        }
        Programme::Jeu(jeu) => {
            let lanceur = |jeu: &JeuALancer| lancer_un_jeu(&jeu.dossier, &jeu.jeu);
            sur_un_ouvrier(Box::new(jeu.clone()), lanceur, quoi, issue);
        }
        Programme::ClaudeCode(dossier) => {
            ouvrir_dans(Assistant::ClaudeCode, dossier.clone(), quoi, issue);
        }
        Programme::Codex(dossier) => {
            ouvrir_dans(Assistant::Codex, dossier.clone(), quoi, issue);
        }
        Programme::Terminal(dossier) => {
            sur_un_ouvrier(dossier.clone(), ouvrir_terminal, quoi, issue);
        }
        Programme::Distant {
            alias,
            quoi: commande,
        } => {
            let cible = Box::new((alias.clone(), commande.clone()));
            let lanceur = |(alias, quoi): &_| ouvrir_chez_un_serveur(alias, quoi);
            sur_un_ouvrier(cible, lanceur, quoi, issue);
        }
        Programme::VsCode(chemin) => {
            sur_un_ouvrier(chemin.clone(), ouvrir_vscode, quoi, issue);
        }
        Programme::Soundboard(son) => {
            sur_un_ouvrier(son.clone(), ajouter_a_la_soundboard, quoi, issue);
        }
        Programme::Proprietes(chemins) => {
            coquille::proprietes(chemins.clone(), proprietaire, reponse(quoi, issue));
        }
        Programme::OuvrirAvec(chemin) => {
            // Et de nouveau à sa réponse : la boîte a pu rester ouverte longtemps.
            un_fichier_s_ouvre(chemin);
            coquille::ouvrir_avec(chemin.clone(), proprietaire, reponse(quoi, issue));
        }
        // Modal, sur le fil de l'interface : il ne part pas d'un ouvrier (voir plus haut).
        Programme::MenuWindows(_) => {
            let erreur = io::Error::new(
                io::ErrorKind::InvalidInput,
                "le menu de Windows se montre par Exterieur::menu_windows",
            );
            issue.rater(&quoi, &erreur, true);
        }
    }
}

/// Lance `lanceur(cible)` sur un ouvrier ; un échec rend son avis et, s'il n'est ni un élément
/// parti ni un programme introuvable, va au journal en erreur.
fn sur_un_ouvrier<C, V>(cible: C, lanceur: fn(&V) -> io::Result<()>, quoi: Programme, issue: Issue)
where
    C: Deref<Target = V> + Send + 'static,
    V: ?Sized + 'static,
{
    let (pour_l_ouvrier, son_issue) = (quoi.clone(), issue.clone());
    let lancement = lancer("recif-lancement", move || match lanceur(&cible) {
        Ok(()) => son_issue.reussir(),
        Err(e) => son_issue.rater(&pour_l_ouvrier, &e, true),
    });
    if let Err(e) = lancement {
        issue.rater(&quoi, &e, true);
    }
}

/// L'issue d'une demande à la coquille : un échec rend son avis. La coquille a déjà écrit
/// l'erreur au journal, avec sa cible ; « Ouvrir avec » fermé sans rien choisir rend `Ok`, sans
/// avis.
fn reponse(quoi: Programme, issue: Issue) -> coquille::Reponse {
    Box::new(move |rendue| {
        if let Programme::OuvrirAvec(chemin) = &quoi {
            un_fichier_s_ouvre(chemin);
        }
        match rendue {
            Ok(()) => issue.reussir(),
            Err(e) => issue.rater(&quoi, &e, false),
        }
    })
}

/// L'échec de `quoi`, au journal, sans nommer sa cible : en information pour un élément parti ou un
/// programme introuvable, en erreur pour un incident si `au_journal` (la coquille écrit
/// elle-même les siens). Rend son avis.
pub(crate) fn noter_l_echec(quoi: &Programme, erreur: &io::Error, au_journal: bool) -> String {
    let incident = chemin_absent(erreur).is_none()
        && programme_introuvable(erreur).is_none()
        && nom_change(erreur).is_none();
    let ligne = format!("{} ({}) : {erreur}", quoi.rate(), quoi.cible());
    if !incident {
        journal::info(ligne);
    } else if au_journal {
        signaler(ligne);
    }
    avis_d_echec(quoi, erreur)
}

/// L'avis d'un lancement raté, qui dit quoi faire quand on le sait : un élément parti, un nom que
/// Windows changerait, un programme introuvable (son texte, puis le remède), ou l'erreur de Windows.
pub(crate) fn avis_d_echec(quoi: &Programme, erreur: &io::Error) -> String {
    if let Some(chemin) = chemin_absent(erreur) {
        let nom = chemin
            .file_name()
            .unwrap_or(chemin.as_os_str())
            .to_string_lossy();
        return format!(
            "{} n'existe plus : {}.",
            citer(&nom),
            minuscule(quoi.rate())
        );
    }
    if let Some(raison) = nom_change(erreur).and_then(raison_du_nom_change) {
        return format!("{} : {raison}.", quoi.rate());
    }
    match programme_introuvable(erreur) {
        Some(introuvable @ Introuvable::Terminal) => {
            format!("{introuvable} Installez Windows Terminal depuis le Microsoft Store.")
        }
        Some(introuvable @ Introuvable::Ssh) => {
            format!("{introuvable} Ajoutez-le par les fonctionnalités facultatives de Windows.")
        }
        Some(introuvable @ Introuvable::VsCode) => {
            format!("{introuvable} Installez VS Code, ou ajoutez son dossier « bin » au PATH.")
        }
        Some(introuvable @ Introuvable::Assistant(assistant)) => format!(
            "{introuvable} Installez {}, ou éteignez-le dans les réglages de Récif.",
            assistant.nom()
        ),
        Some(introuvable @ (Introuvable::Everything | Introuvable::Soundboard)) => {
            introuvable.to_string()
        }
        None => format!("{} ({erreur}).", quoi.rate()),
    }
}

/// L'avis d'une entrée du menu de Windows que Windows n'a pas pu exécuter : son libellé s'il
/// se lit, et l'erreur (R193). Le menu s'est ouvert : ce n'est pas l'avis de son échec.
pub(crate) fn avis_d_entree_ratee(entree: Option<&str>, erreur: &str) -> String {
    match entree {
        Some(entree) => format!("{} n'a pas abouti ({erreur}).", citer(entree)),
        None => format!("L'entrée choisie dans le menu de Windows n'a pas abouti ({erreur})."),
    }
}

/// Une entrée du menu de Windows de `chemins` a échoué : au journal en erreur (une annulation n'arrive pas
/// jusqu'ici). Rend son avis, qui seul la nomme : son libellé peut citer un fichier (« Ajouter à "nom.7z" »).
pub(crate) fn noter_l_entree_ratee(
    chemins: &[PathBuf],
    entree: Option<&str>,
    erreur: &str,
) -> String {
    let cible = Programme::MenuWindows(chemins.to_vec()).cible();
    signaler(format!(
        "Menu de Windows ({cible}) : l'entrée choisie n'a pas abouti : {erreur}"
    ));
    avis_d_entree_ratee(entree, erreur)
}

/// `texte` avec sa première lettre en minuscule, pour le citer après deux-points ; « Le » et
/// « Les » deviennent « le » et « les », un nom propre (« Codex », « VS Code ») et
/// « « Ouvrir avec » » restent tels quels.
fn minuscule(texte: &str) -> String {
    for article in ["Les ", "Le "] {
        if let Some(reste) = texte.strip_prefix(article) {
            return format!("{}{reste}", article.to_lowercase());
        }
    }
    texte.to_owned()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use recif_core::distant::CheminDistant;
    use recif_sys::ouvrir::{Absent, NomChange};

    use super::*;
    use crate::journal::essai::lignes_avec;

    fn chez_alpha(quoi: CommandeDeTerminal) -> Programme {
        let alias = Alias::new("alpha").unwrap();
        Programme::Distant { alias, quoi }
    }

    /// L'avis dit ce qui ne s'est pas ouvert ; ni lui ni le journal ne nomment le serveur ou son dossier.
    #[test]
    fn avis_d_un_terminal_chez_un_serveur() {
        let dossier = || CheminDistant::new("/srv/secret-5d2c").unwrap();
        let refus = || io::Error::other("refus-5d2c");
        for (quoi, nom) in [
            (CommandeDeTerminal::Connexion, "Le terminal"),
            (CommandeDeTerminal::Shell(dossier()), "Le terminal"),
            (CommandeDeTerminal::Claude(dossier()), "Claude Code"),
            (CommandeDeTerminal::Codex(dossier()), "Codex"),
        ] {
            let quoi = chez_alpha(quoi);
            let avis = noter_l_echec(&quoi, &refus(), true);
            assert_eq!(avis, format!("{nom} ne s'est pas ouvert (refus-5d2c)."));
            let dite = format!("{quoi:?}");
            assert!(
                !dite.contains("alpha") && !dite.contains("secret"),
                "{dite}"
            );
        }
        assert_eq!(lignes_avec("refus-5d2c").len(), 4, "dits, eux");
        assert_eq!(lignes_avec("secret-5d2c"), Vec::<String>::new());
        let absent = io::Error::new(io::ErrorKind::NotFound, Introuvable::Ssh);
        assert_eq!(
            avis_d_echec(&chez_alpha(CommandeDeTerminal::Connexion), &absent),
            "Le client OpenSSH de Windows n'est pas installé. Ajoutez-le par les fonctionnalités \
             facultatives de Windows."
        );
    }

    #[test]
    fn avis_d_un_nom_que_windows_change() {
        let erreur = io::Error::new(io::ErrorKind::InvalidFilename, NomChange(r"D:\d.".into()));
        assert_eq!(
            avis_d_echec(&Programme::Terminal(r"D:\d.".into()), &erreur),
            format!(
                "Le terminal ne s'est pas ouvert : Windows ne sait pas nommer {}.",
                citer("d.")
            )
        );
    }

    #[test]
    fn avis_des_lancements_rates() {
        let parti = io::Error::new(
            io::ErrorKind::NotFound,
            Absent(PathBuf::from(r"D:\Chantiers\Récif")),
        );
        assert_eq!(
            avis_d_echec(&Programme::ClaudeCode(r"D:\Chantiers\Récif".into()), &parti),
            format!(
                "{} n'existe plus : Claude Code ne s'est pas ouvert.",
                citer("Récif")
            )
        );
        assert_eq!(
            avis_d_echec(&Programme::Terminal(r"D:\Chantiers\Récif".into()), &parti),
            format!(
                "{} n'existe plus : le terminal ne s'est pas ouvert.",
                citer("Récif")
            )
        );
        assert_eq!(
            avis_d_echec(
                &Programme::Proprietes(vec![r"D:\Chantiers\Récif".into()]),
                &parti
            ),
            format!(
                "{} n'existe plus : les propriétés ne se sont pas ouvertes.",
                citer("Récif")
            )
        );
        // La racine d'un disque n'a pas de nom de fichier : le chemin entier.
        let racine = io::Error::new(io::ErrorKind::NotFound, Absent(PathBuf::from(r"E:\")));
        assert!(
            avis_d_echec(&Programme::Terminal(r"E:\".into()), &racine).starts_with(&citer(r"E:\"))
        );

        let introuvable = io::Error::new(io::ErrorKind::NotFound, Introuvable::VsCode);
        assert_eq!(
            avis_d_echec(&Programme::VsCode(r"D:\a.txt".into()), &introuvable),
            "VS Code est introuvable (code.cmd n'est pas dans le PATH). Installez VS Code, ou \
             ajoutez son dossier « bin » au PATH."
        );
        let introuvable = io::Error::new(io::ErrorKind::NotFound, Introuvable::Terminal);
        assert_eq!(
            avis_d_echec(&Programme::ClaudeCode(r"D:\a".into()), &introuvable),
            "Windows Terminal est introuvable (wt.exe n'est pas dans le PATH). Installez \
             Windows Terminal depuis le Microsoft Store."
        );

        let son = Programme::Soundboard(r"D:\a.mp3".into());
        let introuvable = io::Error::new(io::ErrorKind::NotFound, Introuvable::Soundboard);
        assert_eq!(
            avis_d_echec(&son, &introuvable),
            "L'appli de soundboard n'est plus installée."
        );
        let parti = io::Error::new(io::ErrorKind::NotFound, Absent(r"D:\a.mp3".into()));
        assert_eq!(
            avis_d_echec(&son, &parti),
            format!(
                "{} n'existe plus : le son n'est pas parti vers la soundboard.",
                citer("a.mp3")
            )
        );

        let refuse = io::Error::other("Accès refusé");
        assert_eq!(
            avis_d_echec(&son, &refuse),
            "Le son n'est pas parti vers la soundboard (Accès refusé)."
        );
        assert_eq!(
            avis_d_echec(&Programme::OuvrirAvec(r"D:\a.txt".into()), &refuse),
            "« Ouvrir avec » ne s'est pas ouvert (Accès refusé)."
        );
        // Un fichier ouvert par double-clic dit son échec de la même façon, comme le menu de
        // Windows.
        assert_eq!(
            avis_d_echec(&Programme::Ouvrir(r"D:\a.txt".into()), &refuse),
            "Le fichier ne s'est pas ouvert (Accès refusé)."
        );
        assert_eq!(
            avis_d_echec(&Programme::Adresse("https://exemple.fr".into()), &refuse),
            "Le lien ne s'est pas ouvert (Accès refusé)."
        );
        assert_eq!(
            avis_d_echec(&Programme::MenuWindows(vec![r"D:\a.txt".into()]), &refuse),
            "Le menu de Windows ne s'est pas ouvert (Accès refusé)."
        );
        let parti = io::Error::new(io::ErrorKind::NotFound, Absent(PathBuf::from(r"D:\a.txt")));
        assert_eq!(
            avis_d_echec(&Programme::Ouvrir(r"D:\a.txt".into()), &parti),
            format!(
                "{} n'existe plus : le fichier ne s'est pas ouvert.",
                citer("a.txt")
            )
        );
    }

    #[test]
    fn la_cible_d_un_programme_ne_se_nomme_pas_au_journal() {
        let dossier = PathBuf::from(r"D:\Chantiers\Jean.Dupont");
        for (quoi, attendue) in [
            (Programme::ClaudeCode(dossier.clone()), r"D:\…"),
            (Programme::Codex(dossier.clone()), r"D:\…"),
            (Programme::VsCode(dossier), r"D:\…"),
            (Programme::Ouvrir(r"D:\a.txt".into()), r"D:\…\*.txt"),
            (Programme::Soundboard(r"D:\a.mp3".into()), r"D:\…\*.mp3"),
            (
                Programme::Proprietes(vec![r"D:\a.txt".into(), r"D:\b".into()]),
                r"2 × D:\…",
            ),
            (
                Programme::Adresse("https://a.fr/jeton".into()),
                "une adresse",
            ),
            (chez_alpha(CommandeDeTerminal::Connexion), "un serveur"),
        ] {
            assert_eq!(quoi.cible(), attendue);
        }
    }

    #[test]
    fn un_echec_rend_son_avis_au_rappel() {
        let (envoi, reception) = std::sync::mpsc::channel();
        let si_echec: SiEchec = Arc::new(move |avis| envoi.send(avis).unwrap());
        let parti = io::Error::new(io::ErrorKind::NotFound, Absent(PathBuf::from(r"D:\x")));
        let issue = Issue::from(si_echec);
        issue.rater(&Programme::Terminal(r"D:\x".into()), &parti, true);
        assert_eq!(
            reception.try_recv().unwrap(),
            format!(
                "{} n'existe plus : le terminal ne s'est pas ouvert.",
                citer("x")
            )
        );
        // Par la coquille : la même issue, le même avis.
        reponse(Programme::OuvrirAvec(r"D:\x".into()), issue.clone())(Err(parti));
        assert_eq!(
            reception.try_recv().unwrap(),
            format!(
                "{} n'existe plus : « Ouvrir avec » ne s'est pas ouvert.",
                citer("x")
            )
        );
        // Une boîte fermée sans choix : ni erreur, ni avis.
        reponse(Programme::OuvrirAvec(r"D:\x".into()), issue.clone())(Ok(()));
        assert!(reception.try_recv().is_err());
        // Le menu de Windows ne se lance pas ainsi : hors version d'essai, son avis le dit,
        // rien ne part.
        #[cfg(not(debug_assertions))]
        {
            lancer_pour_de_bon(Programme::MenuWindows(vec![r"D:\x".into()]), None, issue);
            assert!(
                reception
                    .try_recv()
                    .unwrap()
                    .starts_with("Le menu de Windows ne s'est pas ouvert (")
            );
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "Exterieur::menu_windows")]
    fn le_menu_de_windows_ne_se_lance_pas_comme_un_programme() {
        // Une erreur de programmation, arrêtée en version d'essai (R197).
        let sans_suite: SiEchec = Arc::new(|_| {});
        lancer_pour_de_bon(
            Programme::MenuWindows(vec![r"D:\x".into()]),
            None,
            sans_suite.into(),
        );
    }

    /// Ce qui rate ne se nomme pas au journal, élément parti compris.
    #[test]
    fn un_echec_ne_nomme_pas_sa_cible() {
        let cible = PathBuf::from(r"D:\secret-3f1a\lettre.txt");
        let quoi = Programme::Ouvrir(cible.clone());
        let parti = io::Error::new(io::ErrorKind::NotFound, Absent(cible.clone()));
        for erreur in [parti, io::Error::other("refus-3f1a")] {
            let avis = noter_l_echec(&quoi, &erreur, true);
            assert_eq!(avis, avis_d_echec(&quoi, &erreur));
        }
        assert_eq!(lignes_avec("refus-3f1a").len(), 1, "dit, lui");
        assert_eq!(lignes_avec("secret-3f1a"), Vec::<String>::new());
    }

    /// 7-Zip et WinRAR écrivent le nom du fichier dans leur entrée.
    #[test]
    fn une_entree_ratee_ne_se_nomme_qu_a_l_ecran() {
        let chemins = [PathBuf::from(r"D:\secret-7e2b\bilan.txt")];
        let entree = "Ajouter à \"secret-7e2b.7z\"";
        let avis = noter_l_entree_ratee(&chemins, Some(entree), "refus-7e2b");
        assert!(avis.contains(entree), "{avis}");
        assert_eq!(lignes_avec("refus-7e2b").len(), 1, "dite, elle");
        assert_eq!(lignes_avec("secret-7e2b"), Vec::<String>::new());
    }

    #[test]
    fn un_lancement_reussi_se_dit_et_un_rate_non() {
        let (envoi, reception) = std::sync::mpsc::channel();
        let issue = Issue {
            reussie: Some(Arc::new(move |()| envoi.send(()).unwrap())),
            ..Issue::from(Arc::new(|_| {}) as SiEchec)
        };
        let quoi = Programme::Terminal(r"D:\x".into());
        reponse(quoi.clone(), issue.clone())(Err(io::Error::other("refus")));
        assert!(reception.try_recv().is_err());
        reponse(quoi, issue)(Ok(()));
        assert!(reception.try_recv().is_ok());
    }

    #[test]
    fn une_entree_ratee_du_menu_de_windows_dit_laquelle() {
        // Le menu s'est ouvert, l'entrée choisie a échoué : l'avis nomme l'entrée (R193).
        assert_eq!(
            avis_d_entree_ratee(Some("Analyser"), "Accès refusé"),
            format!("{} n'a pas abouti (Accès refusé).", citer("Analyser"))
        );
        assert_eq!(
            avis_d_entree_ratee(None, "Accès refusé"),
            "L'entrée choisie dans le menu de Windows n'a pas abouti (Accès refusé)."
        );
    }
}
