//! L'hôte branché sur une vraie fenêtre : la fenêtre retrouvée par son numéro, ce que le dépôt
//! lui remet après le retour de `Drop`, la fin dite aux sources asynchrones, et le glissé sans
//! OLE des rendus.

use std::cell::RefCell;
use std::mem;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use recif_core::depot::{Defilement, EffetsDepot, Touches};
use recif_core::disposition::Cote;
use recif_core::pages::IdPage;
use recif_sys::depot::{DepotAsynchrone, Hote, cible_du_shell};
use recif_sys::donnees::{donnees_a_glisser, donnees_de_fichiers};
use recif_sys::glisser::Depart;
use recif_ui::{CibleUi, FenetrePrincipale};
use slint::{ComponentHandle, Timer};

use super::decision::Pointeur;
use super::hote::{Envoi, Fenetre, HoteDepot, Preparation, Remise, Shell};
use super::menu::Proposition;
use super::ordre::Rangement;
use super::zones::{Visee, poser_l_aspect, viser};
use crate::actions::chantier::{Depot, DuGlisser, FinDeDepot, agir_au_chantier};
use crate::liaison::ailleurs::rapporter::Distants;
use crate::liaison::{FENETRES, Liaison, agir, cote_ui, dire};
use crate::recents;

/// L'hôte de la cible OLE de la fenêtre `numero` (`BarreDeTitre::accepter_les_depots`). Il ne
/// la garde pas en vie : il la retrouve par son numéro.
pub(crate) fn hote(numero: u64, ui: slint::Weak<FenetrePrincipale>) -> Rc<dyn Hote> {
    HoteDepot::nouveau(
        Box::new(FenetreReelle { numero, ui }),
        Box::new(|dossier, hwnd| {
            cible_du_shell(dossier, hwnd)
                .ok()
                .map(|cible| Rc::new(cible) as Rc<dyn Shell>)
        }),
    )
}

/// La fenêtre `numero`, retrouvée à chaque appel.
struct FenetreReelle {
    numero: u64,
    ui: slint::Weak<FenetrePrincipale>,
}

/// Ce qu'on trouve de la fenêtre dans le registre.
enum Trouvee<T> {
    Oui(T),
    /// Le registre ou la fenêtre travaille : on ne l'attend pas.
    Prise,
    Partie,
}

impl FenetreReelle {
    fn avec<T>(&self, f: impl FnOnce(&mut Liaison) -> T) -> Trouvee<T> {
        let partage = match FENETRES.with(|r| r.try_borrow().map(|r| r.trouver(self.numero))) {
            Err(_) => return Trouvee::Prise,
            Ok(None) => return Trouvee::Partie,
            Ok(Some(partage)) => partage,
        };
        match partage.try_borrow_mut() {
            Ok(mut liaison) => Trouvee::Oui(f(&mut liaison)),
            Err(_) => Trouvee::Prise,
        }
    }
}

impl Fenetre for FenetreReelle {
    fn viser(&self, p: Pointeur, sources: &[PathBuf]) -> Option<Visee> {
        viser(self.numero, p, sources)
    }

    fn poser_l_aspect(&self, aspect: CibleUi) {
        poser_l_aspect(&self.ui, aspect);
    }

    fn defiler(&self, cote: Cote, sens: Defilement) -> bool {
        // La liste se place hors de l'emprunt : ses zones s'annoncent à la liaison.
        let haut = match self.avec(|liaison| liaison.defilement_suivant(cote, sens)) {
            Trouvee::Oui(Some(haut)) => haut,
            Trouvee::Oui(None) | Trouvee::Partie => return false,
            Trouvee::Prise => return true,
        };
        match self.ui.upgrade() {
            Some(ui) => {
                ui.invoke_placer_liste(cote_ui(cote), haut);
                true
            }
            None => false,
        }
    }

    fn preparer(&self) -> Option<Preparation> {
        match self.avec(Liaison::preparer_le_depot) {
            Trouvee::Oui(preparation) => preparation,
            Trouvee::Prise | Trouvee::Partie => None,
        }
    }

    fn remettre(&self, preparation: Preparation, mut remise: Remise) {
        let numero = self.numero;
        // La source asynchrone devient une fin tout de suite : si la boucle s'arrête avant la
        // minuterie, la fin de Récif la dit quand même (`finir_les_depots`).
        let fin = remise.asynchrone.take().map(fin_asynchrone);
        Timer::single_shot(Duration::ZERO, move || {
            remettre(numero, preparation, remise, fin)
        });
    }

    fn rapporter(&self, preparation: Preparation, distants: Rc<Distants>, dossier: PathBuf) {
        let numero = self.numero;
        Timer::single_shot(Duration::ZERO, move || {
            lancer_le_renommage(preparation);
            agir(numero, move |liaison| {
                liaison.rapporter(Rc::unwrap_or_clone(distants), dossier);
            });
        });
    }

    fn envoyer(&self, preparation: Preparation, envoi: Envoi) {
        let numero = self.numero;
        let Envoi {
            sources,
            vers,
            asynchrone,
            d_ailleurs,
        } = envoi;
        // Dès maintenant, comme pour `remettre`.
        let fin = asynchrone.map(fin_asynchrone);
        let glisser = DuGlisser { fin, d_ailleurs };
        Timer::single_shot(Duration::ZERO, move || {
            let origine = preparation.origine;
            lancer_le_renommage(preparation);
            agir(numero, move |liaison| {
                liaison.envoyer_un_depot(sources, vers, origine, glisser)
            });
        });
    }

    fn ranger(&self, preparation: Preparation, rangement: Rangement) {
        let numero = self.numero;
        Timer::single_shot(Duration::ZERO, move || {
            lancer_le_renommage(preparation);
            agir(numero, move |liaison| liaison.ranger_la_page(&rangement));
        });
    }

    fn ajouter(&self, preparation: Preparation, page: IdPage, sources: Vec<PathBuf>) {
        let numero = self.numero;
        Timer::single_shot(Duration::ZERO, move || {
            lancer_le_renommage(preparation);
            agir(numero, move |liaison| {
                liaison.ajouter_ces_chemins(page, sources)
            });
        });
    }

    fn refuser(&self, preparation: Preparation, avis: &'static str) {
        let numero = self.numero;
        Timer::single_shot(Duration::ZERO, move || {
            lancer_le_renommage(preparation);
            dire(numero, avis.to_owned());
        });
    }
}

/// Le renommage validé par le geste d'un dépôt, s'il y en a un.
fn lancer_le_renommage(preparation: Preparation) {
    if let Some(voulu) = preparation.renommage {
        agir_au_chantier(move |c| c.renommer_l_element(voulu));
    }
}

/// Le dépôt `remise` dans la fenêtre `numero`, hors de tout emprunt : au chantier, derrière le
/// renommage validé par son geste (une seule action : rien ne passe entre eux), ou dans son
/// menu au bouton droit. `fin` : ce qu'en apprendra sa source asynchrone.
fn remettre(numero: u64, preparation: Preparation, remise: Remise, fin: Option<FinDeDepot>) {
    let Remise {
        sources,
        dossier,
        effet,
        menu,
        asynchrone: _,
        d_ailleurs,
    } = remise;
    let origine = preparation.origine;
    match menu {
        None => {
            recents::noter_un_dossier(&dossier);
            agir_au_chantier(move |c| {
                let mut suites = match preparation.renommage {
                    Some(voulu) => c.renommer_l_element(voulu),
                    None => Vec::new(),
                };
                suites.extend(c.deposer(Depot {
                    origine,
                    sources,
                    dossier,
                    effet,
                    fin,
                    apres_le_glisse: false,
                    d_ailleurs,
                }));
                suites
            });
        }
        Some((proposes, point)) => {
            lancer_le_renommage(preparation);
            let proposition = Proposition {
                origine,
                sources,
                dossier,
                defaut: effet,
                proposes,
                point,
                fin,
                d_ailleurs,
            };
            agir(numero, move |liaison| {
                liaison.proposer_le_depot(proposition)
            });
        }
    }
}

/// Ce qui dit sa fin à une source asynchrone.
type AppelALaSource = Box<dyn FnOnce()>;

thread_local! {
    /// Les fins de dépôts à dire aux sources asynchrones, par la boucle d'événements
    /// ([`dire_les_fins`]) ; à la fin de Récif, directement ([`finir_les_depots`]).
    static A_DIRE: RefCell<Vec<AppelALaSource>> = const { RefCell::new(Vec::new()) };
}

/// La fin d'un dépôt asynchrone, dite à sa source par la boucle d'événements : hors de tout
/// emprunt (le menu d'un dépôt la dit en se fermant, sous l'emprunt de sa fenêtre), c'est un
/// appel vers elle.
fn fin_asynchrone(asynchrone: DepotAsynchrone) -> FinDeDepot {
    fin_par_la_boucle(move |effet| asynchrone.finir(effet))
}

/// Une fin dont `dire` est fait par la boucle d'événements, ou par la fin de Récif si la boucle
/// est arrêtée.
fn fin_par_la_boucle(dire: impl FnOnce(Option<EffetsDepot>) + 'static) -> FinDeDepot {
    FinDeDepot::new(move |effet| {
        A_DIRE.with(|a| a.borrow_mut().push(Box::new(move || dire(effet))));
        Timer::single_shot(Duration::ZERO, dire_les_fins);
    })
}

/// Dit aux sources les fins en attente, hors de tout emprunt (celles qu'un appel fait naître
/// aussi).
fn dire_les_fins() {
    loop {
        let fins = A_DIRE.with(|a| mem::take(&mut *a.borrow_mut()));
        if fins.is_empty() {
            return;
        }
        for dire in fins {
            dire();
        }
    }
}

/// La fin de Récif, avant qu'OLE ne soit rendu : la boucle d'événements arrêtée ne fera plus
/// ses minuteries, et une source asynchrone attendrait sa fin jusqu'au nettoyage de COM. Le
/// menu d'un dépôt encore ouvert se ferme (rien à faire : `AUCUN`) ; chaque autre fin gardée
/// (une remise pas encore faite, une opération coupée, un dépôt en file) est ratée ; puis
/// toutes sont dites directement.
pub(crate) fn finir_les_depots() {
    for numero in FENETRES.with(|r| r.borrow().numeros()) {
        if let Some(partage) = FENETRES.with(|r| r.borrow().trouver(numero))
            && let Ok(mut liaison) = partage.try_borrow_mut()
        {
            liaison.fermer_le_menu_du_depot();
        }
    }
    FinDeDepot::dire_les_restantes();
    dire_les_fins();
}

/// Où un glissé sans OLE est lâché, en pixels logiques, et ce qui est tenu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lache {
    pub x: f32,
    pub y: f32,
    pub touches: Touches,
}

/// Un glissé de fichiers sans OLE, pour les rendus : la fenêtre `numero` le voit entrer et
/// survoler le point `(x, y)` (pixels logiques), puis, avec `bouton`, s'y déposer (au bouton
/// droit si vrai). Les fichiers viennent d'un autre disque (`Z:`), sans touche : copiés. Rend
/// l'effet du survol.
pub(crate) fn essayer_un_glisse(numero: u64, x: f32, y: f32, bouton: Option<bool>) -> EffetsDepot {
    let touches = Touches {
        droit: bouton == Some(true),
        ..Touches::default()
    };
    let ailleurs = Depart {
        chemins: vec![PathBuf::from(r"Z:\Glissé\photo.jpg")],
        droit: touches.droit,
        noms: Vec::new(),
        image: None,
        permis: EffetsDepot(EffetsDepot::COPIE.0 | EffetsDepot::DEPLACEMENT.0),
    };
    glisser_sans_ole(numero, &ailleurs, Lache { x, y, touches }, bouton.is_some())
}

/// Lâche `depart` dans la fenêtre `numero`, sans OLE ; rend l'effet de son survol.
pub(crate) fn lacher(numero: u64, depart: &Depart, ou: Lache) -> EffetsDepot {
    glisser_sans_ole(numero, depart, ou, true)
}

/// Le survol de ce point, puis le dépôt si `depose` : l'hôte est le vrai, sur des données en
/// mémoire.
fn glisser_sans_ole(numero: u64, depart: &Depart, ou: Lache, depose: bool) -> EffetsDepot {
    let Some(ui) = FENETRES
        .with(|r| r.borrow().trouver(numero))
        .and_then(|partage| partage.try_borrow().ok()?.ui.upgrade())
    else {
        return EffetsDepot::AUCUN;
    };
    let echelle = ui.window().scale_factor();
    let pixels = |v: f32| (v * echelle).round() as i32;
    let (x, y, touches) = (pixels(ou.x), pixels(ou.y), ou.touches);
    let permis = depart.permis;
    let donnees = match depart.chemins.is_empty() {
        false => donnees_de_fichiers(&depart.chemins, EffetsDepot::COPIE),
        true => match donnees_a_glisser(&[], &depart.noms) {
            Ok(donnees) => donnees,
            Err(_) => return EffetsDepot::AUCUN,
        },
    };
    let hote = hote(numero, ui.as_weak());
    hote.entree(None);
    let effet = hote.survol(&donnees, x, y, touches, permis);
    if depose {
        hote.deposer(&donnees, x, y, touches, permis);
    }
    effet
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use recif_core::depot::EffetsDepot;

    use super::{fin_par_la_boucle, finir_les_depots};

    #[test]
    fn a_la_fin_de_recif_chaque_fin_en_attente_est_dite() {
        // Sans boucle d'événements (comme après `quit_event_loop`), aucune minuterie ne tire :
        // la fin de Récif dit directement les fins en attente, une fois chacune.
        let dites: Rc<RefCell<Vec<Option<EffetsDepot>>>> = Rc::default();
        let noter = || {
            let dites = dites.clone();
            move |effet| dites.borrow_mut().push(effet)
        };
        // Une fin appelée, que sa minuterie aurait dite.
        let appelee = fin_par_la_boucle(noter());
        appelee.appeler(Some(EffetsDepot::COPIE));
        // Une fin gardée par une remise que sa minuterie n'a pas faite.
        let gardee = fin_par_la_boucle(noter());
        // Une fin lâchée : la source l'a déjà apprise par sa destruction.
        drop(fin_par_la_boucle(|_| {
            panic!("une fin lâchée n'est plus dite")
        }));
        assert!(
            dites.borrow().is_empty(),
            "rien n'est dit hors de la boucle"
        );

        finir_les_depots();
        assert_eq!(*dites.borrow(), [Some(EffetsDepot::COPIE), None]);
        finir_les_depots();
        gardee.appeler(Some(EffetsDepot::DEPLACEMENT));
        drop(gardee);
        assert_eq!(dites.borrow().len(), 2, "chaque fin n'est dite qu'une fois");
    }
}
