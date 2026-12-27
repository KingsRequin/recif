//! L'hôte de la cible OLE d'une fenêtre : le glissé en cours, la cible du shell, le défilement,
//! et ce que le dépôt remet à la fenêtre.
//!
//! En STA, chaque appel COM sortant (vers la source : lire ses fichiers, poser la description,
//! commencer l'asynchrone ; vers la cible du shell) laisse entrer les appels d'OLE : une sortie
//! ou un dépôt peut arriver en plein survol. L'hôte ne tient donc jamais l'emprunt de son glissé
//! (`RefCell`) pendant un tel appel : il lit ce qu'il lui faut, rend l'emprunt, appelle, puis
//! range le résultat si le glissé est toujours le même (son tour n'a pas changé). Le tic du
//! défilement ne fait aucun appel COM. Une sortie ou un dépôt qui trouverait l'emprunt pris note
//! une fin en attente, faite dès sa libération.

mod contrat;
mod defilement;
mod glisse;
mod shell;

use std::cell::{Cell, RefCell};
use std::mem;
use std::rc::{Rc, Weak};

use recif_core::depot::{EffetsDepot, Touches, effets_proposes};
use recif_sys::depot::{
    DepotAsynchrone, Hote, IDataObject, Issue, commencer_asynchrone, decrire, decrire_l_ajout,
    decrire_l_attente_des_pages, decrire_le_rangement, decrire_le_refus_d_un_lieu,
    decrire_le_refus_d_une_page,
};
use recif_sys::donnees::Fichiers;
use recif_ui::CibleUi;
use slint::Timer;

use super::decision::Pointeur;
use super::page::VersUnePage;
use super::zones::{Visee, aspect_de};
use crate::liaison::ailleurs::nom_du_lieu;
use crate::navigation::nom_du_dossier;
pub(in crate::liaison) use contrat::Preparation;
pub(super) use contrat::{Envoi, Fenetre, Remise};
use glisse::{Annonce, Charge, Description, Glisse, effet_des_distants};
pub(super) use shell::{PreparerShell, Shell};

/// L'avis d'un dépôt de données du shell refusé parce que son geste a validé un renommage : le
/// shell dépose pendant le dépôt même, il ne peut pas attendre le renommage (R215).
pub(super) const DEPOSER_APRES_LE_RENOMMAGE: &str =
    "Le renommage passe d'abord : déposez à nouveau après lui.";

/// L'hôte de la cible OLE d'une fenêtre.
pub(super) struct HoteDepot {
    fenetre: Box<dyn Fenetre>,
    preparer_shell: PreparerShell,
    moi: Weak<HoteDepot>,
    /// La fenêtre de la cible, donnée à chaque entrée (aucune : les essais).
    hwnd: Cell<Option<isize>>,
    /// Le tour du glissé : chaque entrée et chaque fin le changent. Un résultat obtenu par un
    /// appel COM sortant ne se range que s'il n'a pas changé.
    tour: Cell<u64>,
    glisse: RefCell<Glisse>,
    /// Une fin arrivée pendant l'emprunt du glissé, faite à sa libération.
    fin_en_attente: Cell<bool>,
    /// Le défilement pendant un survol ([`defilement`]).
    minuterie: Timer,
}

impl HoteDepot {
    pub(super) fn nouveau(fenetre: Box<dyn Fenetre>, preparer_shell: PreparerShell) -> Rc<Self> {
        Rc::new_cyclic(|moi| HoteDepot {
            fenetre,
            preparer_shell,
            moi: moi.clone(),
            hwnd: Cell::new(None),
            tour: Cell::new(0),
            glisse: RefCell::new(Glisse::default()),
            fin_en_attente: Cell::new(false),
            minuterie: Timer::default(),
        })
    }

    /// `f` sous l'emprunt du glissé, qui ne fait aucun appel COM ; `None` s'il est déjà pris.
    /// Une fin arrivée pendant se fait à la libération.
    fn avec_glisse<R>(&self, f: impl FnOnce(&mut Glisse) -> R) -> Option<R> {
        let resultat = {
            let mut glisse = self.glisse.try_borrow_mut().ok()?;
            f(&mut glisse)
        };
        if self.fin_en_attente.replace(false) {
            self.finir();
        }
        Some(resultat)
    }

    /// Ce que porte le glissé, lu sur la source à son premier survol (hors emprunt) ; `None`
    /// si le glissé a fini entre-temps.
    fn charge(&self, donnees: &IDataObject, tour: u64) -> Option<Rc<Charge>> {
        if let Some(charge) = self.avec_glisse(|g| g.charge.clone())? {
            return Some(charge);
        }
        let charge = Rc::new(Charge::lire(donnees));
        if self.tour.get() != tour {
            return None;
        }
        self.avec_glisse(|g| g.charge.get_or_insert(charge).clone())
    }

    /// L'effet d'un dépôt au point `p`, et ce qui le montre : l'aspect de la cible, la
    /// description sous l'image du glissé, le défilement dans une bande de la liste.
    fn evaluer(&self, donnees: &IDataObject, p: Pointeur) -> EffetsDepot {
        let tour = self.tour.get();
        let Some(charge) = self.charge(donnees, tour) else {
            return EffetsDepot::AUCUN;
        };
        let Some(visee) = self.fenetre.viser(p, charge.sources()) else {
            return EffetsDepot::AUCUN;
        };
        let dossier = visee.decision.dossier.clone();
        let effet = match &*charge {
            Charge::Fichiers(_) => visee.decision.effet,
            Charge::Distants(_) => effet_des_distants(&visee, p.permis),
            Charge::Autre => self.par_le_shell(tour, donnees, dossier.as_deref(), p),
            Charge::Illisible => EffetsDepot::AUCUN,
        };
        if self.tour.get() != tour {
            return EffetsDepot::AUCUN;
        }
        let description = match (&visee.rangement, &visee.ajout) {
            _ if let Some(refus) = visee.refus => Description::PasDansUnLieu(refus),
            (Some(_), _) => Description::Ranger,
            (None, Some(vers)) if effet != EffetsDepot::AUCUN => {
                Description::Ajouter(vers.nom.clone())
            }
            (None, Some(_)) if *charge == Charge::Autre => Description::PasSurLeDisque,
            _ => {
                let la_bas = visee.envoi.as_ref().map(nom_du_lieu);
                let nom = dossier.as_deref().map(nom_du_dossier);
                let nom = nom.or(la_bas).unwrap_or_default();
                Description::Deposer(effet, nom)
            }
        };
        let nouvelle = self.avec_glisse(|g| g.description.as_ref() != Some(&description));
        if nouvelle == Some(true) {
            match &description {
                Description::Ranger => decrire_le_rangement(donnees),
                Description::Ajouter(Some(page)) => decrire_l_ajout(donnees, page),
                Description::Ajouter(None) => decrire_l_attente_des_pages(donnees),
                Description::PasSurLeDisque => decrire_le_refus_d_une_page(donnees),
                Description::PasDansUnLieu(refus) => decrire_le_refus_d_un_lieu(donnees, refus),
                Description::Deposer(effet, nom) => decrire(donnees, *effet, nom),
            }
            if self.tour.get() != tour {
                return EffetsDepot::AUCUN;
            }
            self.avec_glisse(|g| g.description = Some(description));
        }
        self.montrer(&visee, effet, p);
        effet
    }

    /// Montre ce que vise le point `p` pour un dépôt d'effet `effet` : l'aspect de la cible et
    /// le défilement ; retient le dossier où irait le dépôt. Sans appel COM.
    fn montrer(&self, visee: &Visee, effet: EffetsDepot, p: Pointeur) {
        let aspect = aspect_de(visee, effet);
        let Some((nouveau, defile)) = self.avec_glisse(|g| {
            g.pointeur = Some(p);
            g.dossier = visee
                .decision
                .dossier
                .clone()
                .filter(|_| effet != EffetsDepot::AUCUN);
            g.envoi = (visee.envoi.clone()).filter(|_| effet != EffetsDepot::AUCUN);
            g.rangement.clone_from(&visee.rangement);
            g.ajout = (visee.ajout.clone()).filter(|_| effet != EffetsDepot::AUCUN);
            g.defilement = visee.defilement;
            let nouveau = g.aspect != aspect;
            g.aspect = aspect.clone();
            (nouveau, visee.defilement.is_some())
        }) else {
            return;
        };
        if nouveau {
            self.fenetre.poser_l_aspect(aspect);
        }
        self.suivre_le_defilement(defile);
    }

    /// La fin du glissé : la cible du shell le voit sortir (sauf dépôt fait par elle), le
    /// défilement s'arrête, la cible perd son aspect. Pris, le glissé finit à sa libération.
    fn finir(&self) {
        let Ok(mut glisse) = self.glisse.try_borrow_mut() else {
            self.fin_en_attente.set(true);
            return;
        };
        let fini = mem::take(&mut *glisse);
        drop(glisse);
        self.tour.set(self.tour.get() + 1);
        self.minuterie.stop();
        if fini.aspect != CibleUi::default() {
            self.fenetre.poser_l_aspect(CibleUi::default());
        }
        if let Some(cible) = fini.shell.and_then(|s| s.entree) {
            cible.quitter();
        }
    }

    /// Ce que le dernier survol a montré, s'il était à ce point.
    fn annonce_a(&self, p: Pointeur) -> Annonce {
        let annonce = self.avec_glisse(|g| {
            let montre = g.pointeur.filter(|vu| (vu.x, vu.y) == (p.x, p.y));
            match (montre, &g.ajout) {
                (None, _) => Annonce::Aucune,
                (Some(_), None) => Annonce::Autre,
                (Some(_), Some(vers)) => Annonce::Page(vers.clone()),
            }
        });
        annonce.unwrap_or(Annonce::Aucune)
    }

    /// Ce qui est glissé s'ajoute à une page. Rien ne s'écrit : aucun menu, et rien à dire à la source, qui
    /// garde ce qu'elle a donné.
    fn ajouter_a(&self, vers: VersUnePage) {
        let charge = self.avec_glisse(|g| g.charge.clone()).flatten();
        if let Some(charge) = charge
            && let Some(preparation) = self.fenetre.preparer()
        {
            let sources = charge.sources().to_vec();
            self.fenetre.ajouter(preparation, vers.page, sources);
        }
    }

    /// Le dépôt d'effet `effet`, permis au point `p` : des fichiers vont à la fenêtre (le
    /// chantier, ou le menu du bouton droit), après le retour ; d'autres données, à la cible du
    /// shell, tout de suite.
    fn accomplir(&self, donnees: &IDataObject, p: Pointeur, effet: EffetsDepot) -> Issue {
        let refus = Issue::ParRecif(EffetsDepot::AUCUN);
        // L'ordre d'une page, du bouton droit aussi : aucun fichier n'est en jeu, donc aucun menu.
        if let Some(rangement) = self.avec_glisse(|g| g.rangement.take()).flatten() {
            return match self.fenetre.preparer() {
                Some(preparation) => {
                    self.fenetre.ranger(preparation, rangement);
                    Issue::ParRecif(effet)
                }
                None => refus,
            };
        }
        // Chez un hôte distant : une copie, qui demandera ce qu'il faut après le retour de `Drop`.
        if let Some(vers) = self.avec_glisse(|g| g.envoi.take()).flatten() {
            let charge = self.avec_glisse(|g| g.charge.clone()).flatten();
            return match (charge.as_deref(), self.fenetre.preparer()) {
                (Some(Charge::Fichiers(fichiers)), Some(preparation)) => {
                    let asynchrone = commencer_asynchrone(donnees);
                    let issue = issue(&asynchrone, EffetsDepot::COPIE);
                    let envoi = Envoi {
                        sources: fichiers.chemins.clone(),
                        vers,
                        asynchrone,
                        d_ailleurs: fichiers.d_ailleurs,
                    };
                    self.fenetre.envoyer(preparation, envoi);
                    issue
                }
                _ => refus,
            };
        }
        let Some((Some(charge), Some(dossier))) =
            self.avec_glisse(|g| (g.charge.clone(), g.dossier.clone()))
        else {
            return refus;
        };
        let Some(preparation) = self.fenetre.preparer() else {
            return refus;
        };
        match &*charge {
            Charge::Fichiers(Fichiers {
                chemins: sources,
                d_ailleurs,
                ..
            }) => {
                let asynchrone = commencer_asynchrone(donnees);
                let menu = p
                    .touches
                    .droit
                    .then(|| (effets_proposes(p.permis, sources, &dossier), (p.x, p.y)));
                // Au bouton droit, rien n'est fait avant le choix dans le menu.
                let rendu = if menu.is_some() {
                    EffetsDepot::AUCUN
                } else {
                    effet
                };
                let issue = issue(&asynchrone, rendu);
                let remise = Remise {
                    sources: sources.clone(),
                    dossier,
                    effet,
                    menu,
                    asynchrone,
                    d_ailleurs: *d_ailleurs,
                };
                self.fenetre.remettre(preparation, remise);
                issue
            }
            Charge::Distants(distants) => {
                (self.fenetre).rapporter(preparation, Rc::clone(distants), dossier);
                Issue::ParRecif(effet)
            }
            Charge::Autre if preparation.renommage.is_some() => {
                self.fenetre
                    .refuser(preparation, DEPOSER_APRES_LE_RENOMMAGE);
                refus
            }
            Charge::Autre => {
                // La cible fait le dépôt et sort du glissé : la fin n'a plus à l'en faire sortir.
                let cible = self.avec_glisse(|g| g.shell.as_mut().and_then(|s| s.entree.take()));
                match cible.flatten() {
                    Some(cible) => Issue::ParLeShell(cible.deposer(donnees, self.hwnd.get(), p)),
                    None => refus,
                }
            }
            Charge::Illisible => refus,
        }
    }
}

/// Ce que Récif fera lui-même, que sa source l'attende ou non.
fn issue(asynchrone: &Option<DepotAsynchrone>, effet: EffetsDepot) -> Issue {
    match asynchrone {
        Some(_) => Issue::Differe(effet),
        None => Issue::ParRecif(effet),
    }
}

impl Hote for HoteDepot {
    fn entree(&self, fenetre: Option<isize>) {
        self.hwnd.set(fenetre);
        self.finir();
    }

    fn survol(
        &self,
        donnees: &IDataObject,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> EffetsDepot {
        let p = Pointeur {
            x,
            y,
            touches,
            permis,
        };
        self.evaluer(donnees, p)
    }

    fn sortie(&self) {
        self.finir();
    }

    fn deposer(
        &self,
        donnees: &IDataObject,
        x: i32,
        y: i32,
        touches: Touches,
        permis: EffetsDepot,
    ) -> Issue {
        // Plus de défilement : la liste ne bouge pas pendant les appels du dépôt (la cible du
        // shell, qui écrit pendant `Drop`, pompe des messages). `evaluer` le relance dans une
        // bande : il s'arrête de nouveau avant de confier le dépôt.
        self.minuterie.stop();
        let refus = Issue::ParRecif(EffetsDepot::AUCUN);
        if self.glisse.try_borrow_mut().is_err() {
            self.fin_en_attente.set(true);
            return refus;
        }
        let p = Pointeur {
            x,
            y,
            touches,
            permis,
        };
        let tour = self.tour.get();
        let annonce = self.annonce_a(p);
        let effet = self.evaluer(donnees, p);
        self.minuterie.stop();
        let issue = if self.tour.get() != tour {
            refus
        } else {
            let vise = self.avec_glisse(|g| g.ajout.take()).flatten();
            match (annonce, vise) {
                (Annonce::Page(vers), _) | (Annonce::Aucune, Some(vers)) => {
                    self.ajouter_a(vers);
                    refus
                }
                (Annonce::Autre, Some(_)) => refus,
                (_, None) if effet == EffetsDepot::AUCUN => refus,
                (_, None) => self.accomplir(donnees, p, effet),
            }
        };
        self.finir();
        issue
    }
}

#[cfg(test)]
mod tests;
