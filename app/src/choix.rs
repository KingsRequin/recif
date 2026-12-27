//! Les choix de la page de réglages (`recif_lien::reglages`), vus de l'appli : les assistants qui se proposent, s'ils demandent leurs
//! permissions, et Win+E. Un seul état pour toutes les fenêtres, sur le fil de l'interface ; le registre, où le clic droit de Windows et l'écoute du
//! clavier lisent les mêmes, ne se touche que sur un ouvrier.
//!
//! L'appli de soundboard, VS Code et Windows Terminal, dont la présence se cherche avec celle des assistants, n'ont pas de réglage : installés, ils se
//! proposent. Sans Windows Terminal, où ils s'ouvrent, aucun assistant ne compte pour installé.
//!
//! Une instance d'essai n'écrit rien : ses choix ne valent que pour elle, tant qu'elle tourne.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use recif_core::assistants::{Assistant, Assistants, Permissions};
use recif_lien::clic_droit::ClicDroit;
use recif_lien::lieu;
use recif_lien::registre::RegistreDeWindows;
use recif_lien::reglages::{Lus, Reglages};
use recif_sys::ouvrir::{assistants_et_terminal, soundboard_installee, vscode_installe};

use crate::incidents::sur_la_boucle;
use crate::liaison::{a_chaque_fenetre, agir};
use crate::ouvriers::{Retour, lancer};
use crate::{exterieur, journal, lien, win_e};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geste {
    /// Cet assistant se propose, ou non.
    Assistant(Assistant, bool),
    WinE(bool),
    /// Un assistant demande ses permissions, ou non.
    Permissions(Permissions),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demande {
    /// Cherche les assistants, l'appli de soundboard et VS Code sur ce PC, et relit les choix.
    Relire,
    Faire(Geste),
}

/// Ce que rend un ouvrier.
#[derive(Clone, Debug, Default)]
pub struct Reponse {
    /// Ce que dit le registre, le geste fait ; `None` s'il ne se lit pas, ou n'est pas à cette instance.
    pub ecrits: Option<Lus>,
    /// Ceux qu'il a trouvés, s'il les a cherchés.
    pub installes: Option<Assistants>,
    /// Vrai si l'appli de soundboard est sur ce PC, s'il l'a cherchée.
    pub soundboard: Option<bool>,
    /// De même pour VS Code.
    pub vscode: Option<bool>,
    /// Et pour Windows Terminal.
    pub terminal: Option<bool>,
    /// Pour le journal.
    pub echec: Option<String>,
}

thread_local! {
    /// Avant la première lecture, le départ : tout est allumé.
    static LUS: Cell<Lus> = Cell::new(Lus::default());
    /// L'appli de soundboard est sur ce PC, à la dernière recherche.
    static SOUNDBOARD: Cell<bool> = const { Cell::new(false) };
    /// De même pour VS Code ; avant elle, il se propose, comme les assistants.
    static VSCODE: Cell<bool> = const { Cell::new(true) };
    /// Et pour Windows Terminal.
    static TERMINAL: Cell<bool> = const { Cell::new(true) };
    static MESSAGE: RefCell<Message> = const { RefCell::new(Message::Aucun) };
}

/// Ce qui n'a pas marché, que la page montre jusqu'au geste suivant.
#[derive(Default)]
enum Message {
    #[default]
    Aucun,
    /// Un geste refusé : le texte dit lequel.
    Refus(String),
    /// Le registre ne se lit pas : cela ne regarde que ce qui en vient.
    PasRelus,
}

pub fn lus() -> Lus {
    LUS.get()
}

/// Ceux qui se proposent sur ce PC : allumés, et installés.
pub fn assistants() -> Assistants {
    let lus = lus();
    lus.voulus.et(lus.installes)
}

/// Ceux qui se proposent chez un serveur : allumés, qu'ils soient ou non sur ce PC, s'il y a où les ouvrir.
pub fn assistants_d_un_serveur() -> Assistants {
    match terminal() {
        true => lus().voulus,
        false => Assistants::AUCUN,
    }
}

/// Vrai si l'appli de soundboard est sur ce PC, à la dernière recherche : la demander ne lit aucun disque.
pub fn soundboard() -> bool {
    SOUNDBOARD.get()
}

/// De même pour VS Code.
pub fn vscode() -> bool {
    VSCODE.get()
}

/// Et pour Windows Terminal.
pub fn terminal() -> bool {
    TERMINAL.get()
}

/// Si l'assistant qui s'ouvre demande ses permissions : relu à ce moment, sur un ouvrier, comme le fait la porte. Un registre qui
/// ne se lit plus ne dispense de rien. `ici` : ce que sait une instance qui n'est pas l'installée.
pub fn permissions_a_l_ouverture(ici: Option<Permissions>) -> Permissions {
    ou_demander(ici, || Reglages(&RegistreDeWindows::a_nous()).permissions())
}

fn ou_demander(
    ici: Option<Permissions>,
    lire: impl FnOnce() -> io::Result<Permissions>,
) -> Permissions {
    ici.unwrap_or_else(|| lire().unwrap_or_default())
}

/// Ce que dit la page ; `du_registre` : ce qu'elle montre en vient.
pub fn message(du_registre: bool) -> String {
    MESSAGE.with_borrow(|message| match message {
        Message::Refus(texte) => texte.clone(),
        Message::PasRelus if du_registre => "Windows ne dit pas où en sont ces choix".to_owned(),
        Message::PasRelus | Message::Aucun => String::new(),
    })
}

/// Un geste commence, ou la page s'ouvre.
pub fn oublier_le_message() {
    MESSAGE.take();
}

/// Ce qui n'a pas marché, demandé dans la fenêtre `numero` : la page le montre ; fermée depuis, l'avis de la fenêtre.
pub fn dire_l_echec(numero: u64, texte: &str) {
    let texte = texte.to_owned();
    MESSAGE.set(Message::Refus(texte.clone()));
    agir(numero, move |liaison| {
        if !liaison.montre_les_reglages() {
            liaison.dire(texte);
        }
    });
    a_chaque_fenetre(|liaison| liaison.poser_les_reglages());
}

/// Ce que montreront les fenêtres à venir.
pub fn poser(lus: Lus) {
    LUS.set(lus);
}

/// De même, pour l'appli de soundboard.
pub fn poser_soundboard(installe: bool) {
    SOUNDBOARD.set(installe);
}

pub fn poser_vscode(installe: bool) {
    VSCODE.set(installe);
}

pub fn poser_terminal(installe: bool) {
    TERMINAL.set(installe);
}

/// Avant la première fenêtre, qui montre ainsi tout de suite les bons boutons : deux ou trois valeurs du registre.
pub fn charger() {
    if !lien::permis() {
        return;
    }
    match Reglages(&RegistreDeWindows::a_nous()).lire() {
        Ok(lus) => poser(lus),
        Err(e) => journal::avertissement(format_args!(
            "Les choix des réglages ne se lisent pas : {e}"
        )),
    }
}

/// Relit tout, et cherche les assistants, l'appli de soundboard et VS Code sur ce PC.
pub fn relire() {
    demander(Demande::Relire, |echec| {
        if echec {
            MESSAGE.with_borrow_mut(|message| {
                if !matches!(message, Message::Refus(_)) {
                    *message = Message::PasRelus;
                }
            });
        }
    });
}

/// Un clic dans la page de la fenêtre `numero`. Il vaut une fois fait : refusé, rien n'a changé, et il se dit.
pub fn faire(numero: u64, geste: Geste) {
    oublier_le_message();
    demander(Demande::Faire(geste), move |echec| {
        if echec {
            dire_l_echec(numero, &refus(geste));
        }
    });
}

fn refus(geste: Geste) -> String {
    match geste {
        Geste::Assistant(assistant, _) => {
            let nom = assistant.nom();
            format!("Windows a refusé ce changement : {nom} reste comme avant")
        }
        Geste::WinE(_) => "Windows a refusé ce changement : Win+E reste comme avant".to_owned(),
        Geste::Permissions(_) => {
            "Windows a refusé ce changement : les permissions restent comme avant".to_owned()
        }
    }
}

/// `suite` sait si quelque chose a manqué. Les réponses arrivent dans l'ordre des lectures (voir [`demander_a_windows`]) : la
/// dernière dit vrai.
fn demander(quoi: Demande, suite: impl Fn(bool) + Clone + Send + Sync + 'static) {
    let retour: Retour<Reponse> = Arc::new(move |reponse: Reponse| {
        let suite = suite.clone();
        sur_la_boucle(
            || "les choix des réglages",
            move || {
                LUS.set(apres(lus(), quoi, &reponse));
                if let Some(installe) = reponse.soundboard {
                    poser_soundboard(installe);
                }
                if let Some(installe) = reponse.vscode {
                    poser_vscode(installe);
                }
                if let Some(installe) = reponse.terminal {
                    poser_terminal(installe);
                }
                if let Some(echec) = &reponse.echec {
                    journal::avertissement(format_args!("Réglages, {quoi:?} : {echec}"));
                }
                win_e::suivre();
                suite(reponse.echec.is_some());
                a_chaque_fenetre(|liaison| {
                    liaison.montrer_actions();
                    liaison.poser_les_reglages();
                });
            },
        );
    });
    exterieur::avec(|e| e.demander_aux_reglages(quoi, retour));
}

/// Les choix, une fois `quoi` répondu.
fn apres(avant: Lus, quoi: Demande, reponse: &Reponse) -> Lus {
    let mut lus = match (reponse.ecrits, quoi) {
        (Some(ecrits), _) => ecrits,
        // Cette instance n'écrit rien : le choix ne vaut que pour elle.
        (None, Demande::Faire(geste)) if reponse.echec.is_none() => fait(avant, geste),
        _ => avant,
    };
    if let Some(installes) = reponse.installes {
        lus.installes = installes;
    }
    lus
}

/// `lus`, ce geste fait.
pub fn fait(mut lus: Lus, geste: Geste) -> Lus {
    match geste {
        Geste::Assistant(assistant, oui) => lus.voulus = lus.voulus.avec(assistant, oui),
        Geste::WinE(oui) => lus.win_e = oui,
        Geste::Permissions(voulues) => lus.permissions = voulues,
    }
    lus
}

/// Un ouvrier à la fois touche au registre, et rend sa réponse avant de le laisser au suivant.
static TOUR: Mutex<()> = Mutex::new(());
/// Les gestes, dans l'ordre des clics : chaque ouvrier fait le premier, quel que soit celui qui passe d'abord.
static GESTES: Mutex<VecDeque<Geste>> = Mutex::new(VecDeque::new());

/// Le vrai. Hors de l'instance installée, rien ne se lit ni ne s'écrit : les programmes se cherchent, c'est tout.
pub fn demander_a_windows(quoi: Demande, retour: Retour<Reponse>) {
    let permis = lien::permis();
    if let Demande::Faire(geste) = quoi {
        if !permis {
            return retour(Reponse::default());
        }
        GESTES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(geste);
    }
    let reponse = retour.clone();
    let lance = lancer("recif-reglages", move || {
        // Hors du tour : un disque du PATH qui dort ne retient aucun geste. Ni l'appli de soundboard, un seul fichier, qui se dit
        // d'abord.
        let trouves = (quoi == Demande::Relire).then(|| {
            reponse(Reponse {
                soundboard: Some(soundboard_installee()),
                ..Reponse::default()
            });
            assistants_et_terminal()
        });
        let (installes, terminal) = trouves.unzip();
        let vscode = (quoi == Demande::Relire).then(vscode_installe);
        if !permis {
            return reponse(Reponse {
                installes,
                vscode,
                terminal,
                ..Reponse::default()
            });
        }
        let _tour = TOUR.lock().unwrap_or_else(PoisonError::into_inner);
        let fait = accorder(installes);
        let ecrits = Reglages(&RegistreDeWindows::a_nous()).lire();
        let echec = fait.err().or_else(|| {
            ecrits
                .as_ref()
                .err()
                .map(|e| io::Error::other(e.to_string()))
        });
        reponse(Reponse {
            ecrits: ecrits.ok(),
            installes,
            soundboard: None,
            vscode,
            terminal,
            echec: echec.map(|e| e.to_string()),
        });
    });
    if let Err(e) = lance {
        if let Demande::Faire(_) = quoi {
            GESTES
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_back();
        }
        retour(Reponse {
            echec: Some(e.to_string()),
            ..Reponse::default()
        });
    }
}

/// Le registre suit : ce qui vient d'être trouvé sur ce PC, ou le premier geste qui attend.
fn accorder(installes: Option<Assistants>) -> io::Result<()> {
    let (classes, a_nous) = (
        RegistreDeWindows::des_classes(),
        RegistreDeWindows::a_nous(),
    );
    let clic_droit = ClicDroit {
        classes: &classes,
        reglages: Reglages(&a_nous),
        dossier: &lieu::dossier_de_la_porte()?,
    };
    if let Some(installes) = installes {
        // L'un ne dépend pas de l'autre.
        let faits = Assistant::TOUS
            .map(|assistant| clic_droit.constater(assistant, installes.a(assistant)));
        return faits.into_iter().collect();
    }
    let geste = (GESTES.lock())
        .unwrap_or_else(PoisonError::into_inner)
        .pop_front();
    match geste {
        Some(Geste::Assistant(assistant, oui)) => clic_droit.choisir(assistant, oui),
        Some(Geste::WinE(oui)) => clic_droit.reglages.regler_win_e(oui),
        Some(Geste::Permissions(voulues)) => clic_droit.reglages.regler_les_permissions(voulues),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::exterieur::Exterieur;

    /// Une fenêtre d'essai a l'extérieur réel : ses choix ne vont pas au registre.
    #[test]
    fn hors_de_l_instance_installee_un_choix_reste_en_memoire() {
        let codex = Geste::Assistant(Assistant::Codex, false);
        let permissions = Geste::Permissions(Permissions::SansDemande);
        for geste in [codex, Geste::WinE(false), permissions] {
            let (envoi, recue) = mpsc::channel();
            let envoi = Mutex::new(envoi);
            let retour: Retour<Reponse> =
                Arc::new(move |reponse| envoi.lock().unwrap().send(reponse).unwrap());
            Exterieur::Reel.demander_aux_reglages(Demande::Faire(geste), retour);
            // Répondu ici même, avant tout ouvrier : rien n'a pu se lire ni s'écrire.
            let reponse = recue.try_recv().unwrap();
            assert_eq!((reponse.ecrits, &reponse.echec), (None, &None));
            let lus = apres(Lus::default(), Demande::Faire(geste), &reponse);
            assert_eq!(lus, fait(Lus::default(), geste));
            assert_ne!(lus, Lus::default());
        }
        assert!(GESTES.lock().unwrap().is_empty());
    }

    /// Récif ouvert, « sans demande » était lu : le registre muet depuis, l'assistant demande quand même.
    #[test]
    fn un_registre_muet_ne_dispense_de_rien() {
        use Permissions::{Demandees, SansDemande};
        let muet = || Err(io::Error::other("illisible"));
        assert_eq!(ou_demander(None, muet), Demandees);
        assert_eq!(ou_demander(None, || Ok(SansDemande)), SansDemande);
        let jamais = || panic!("une instance d'essai ne lit pas le registre");
        assert_eq!(ou_demander(Some(SansDemande), jamais), SansDemande);
    }

    #[test]
    fn un_echec_ne_change_rien_et_ce_que_dit_le_registre_l_emporte() {
        let geste = Demande::Faire(Geste::WinE(false));
        let rate = Reponse {
            echec: Some("refusé".to_owned()),
            ..Reponse::default()
        };
        assert_eq!(apres(Lus::default(), geste, &rate), Lus::default());
        let sans_codex = Assistants::TOUS.avec(Assistant::Codex, false);
        let ecrits = Lus {
            voulus: sans_codex,
            ..Lus::default()
        };
        let reponse = Reponse {
            ecrits: Some(ecrits),
            installes: Some(sans_codex),
            ..Reponse::default()
        };
        let lus = apres(Lus::default(), Demande::Relire, &reponse);
        assert_eq!(
            (lus.voulus, lus.installes, lus.win_e),
            (sans_codex, sans_codex, true)
        );
    }
}
