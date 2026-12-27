//! Renommer en lot : sa boîte (R1713 à R1717). Ce qu'elle montre est la prévision d'une règle (`prevision.rs`) ; elle
//! ne laisse partir que ce que sa liste montre, et seulement quand c'est bien ce que disent ses champs.

mod modele;
mod prevision;

use std::any::Any;
use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use recif_core::chemin::{CleDeChemin, memes_composants};
use recif_core::entree::attr;
use recif_core::format::elements;
use recif_core::lot::{AVoir, Regle};
use recif_sys::liste::{ErreurListe, noms_tenus};
use recif_sys::operations::CHEMIN_MAX;
use recif_ui::{FenetrePrincipale, GenreBoite, RenommageEnLot};
use slint::{ComponentHandle, ModelRc, VecModel};

use self::modele::ModeleDuLot;
use self::prevision::{Dossier, Lot, Prevision, Saisie, depart_pour};
use crate::actions::chantier::agir_au_chantier;
use crate::actions::{Contexte, Montre, PAS_A_PLAT, ailleurs};
use crate::caches;
use crate::incidents::{signaler, sur_la_boucle};
use crate::liaison::boites::Boite;
use crate::liaison::boites::outil::BoiteDOutil;
use crate::liaison::{Liaison, agir};
use crate::ouvriers::{lancer, nouvelle_generation};

const DANS_LEUR_DOSSIER: &str = "Seulement dans un dossier : ouvre d'abord le leur";
const PLUSIEURS: &str = "Choisis d'abord plusieurs éléments";
const DU_MEME_DOSSIER: &str = "Seulement des éléments du même dossier.";
const LECTURE: &str = "Lecture du dossier…";
const ILLISIBLE: &str = "Renommage abandonné : le dossier ne se lit plus.";

/// Au-delà de tant de noms à regarder, un ouvrier les prévoit. Il en faut 1 à 2 ms au fil de l'interface pour
/// mille.
const SUR_LE_FIL: usize = 2_000;

/// Dans un dossier seulement (R1717), sur plusieurs éléments.
pub(super) fn refus(c: &Contexte) -> Option<&'static str> {
    match c.montre {
        Montre::Dossier if c.a_plat => Some(PAS_A_PLAT),
        Montre::Dossier if c.choisis < 2 => Some(PLUSIEURS),
        Montre::Dossier => None,
        Montre::Partout | Montre::Page | Montre::Corbeille | Montre::Recents => {
            Some(DANS_LEUR_DOSSIER)
        }
        Montre::Ailleurs | Montre::Docker => Some(ailleurs::SEULEMENT_SUR_CE_PC),
    }
}

/// La boîte ouverte.
struct BoiteLot {
    /// L'onglet, et combien de dossiers il a ouverts : la boîte est celle de ce dossier-là.
    sujet: (u64, u64),
    /// La version du dossier à la dernière lecture partie.
    version: u64,
    lot: Arc<Lot>,
    /// La lecture du dossier qu'un ouvrier mène, seule à voir les fichiers cachés : une à la fois, la suivante part à
    /// son retour.
    lecture: Option<u64>,
    /// Vrai dès la première : `lot` est celui de la dernière, bonne tant que les noms ne changent pas.
    lu: bool,
    /// « Renommer » est pressé, et attend une lecture : il part si elle laisse la liste telle quelle.
    presse: bool,
    /// La prévision montrée.
    modele: Rc<ModeleDuLot>,
    /// Celle qu'un ouvrier prépare : une à la fois, la suivante part à son retour.
    en_cours: Option<u64>,
}

/// L'onglet montré, et le dossier où il en est.
pub(super) fn sujet(liaison: &Liaison) -> (u64, u64) {
    (
        liaison.nav.numero_onglet(),
        liaison.nav.panneau().ouvertures(),
    )
}

/// Lit `chemin` ; `lot`, tel qu'il y est maintenant.
fn relire(chemin: &Path, voir_caches: bool, lot: &Lot) -> Result<Lot, ErreurListe> {
    let tenus = noms_tenus(chemin)?;
    let caches: HashSet<CleDeChemin> = (tenus.iter())
        .filter(|(_, attributs)| !attr::est_montre(*attributs, voir_caches))
        .map(|(nom, _)| CleDeChemin::de(nom))
        .collect();
    // Le chemin d'un élément, moins son nom.
    let devant = chemin.join("x").as_os_str().encode_wide().count() - 1;
    Ok(lot.dans(Dossier {
        pris: tenus.into_iter().map(|(nom, _)| nom).collect(),
        caches,
        place: CHEMIN_MAX.saturating_sub(devant),
    }))
}

/// Ouvre la boîte sur les éléments choisis, dans l'ordre de la liste : celui de leurs numéros, qui ne change plus.
/// Des résultats se relisent avant : si l'onglet a quitté le dossier entre-temps, rien ne s'ouvre.
pub(super) fn ouvrir(liaison: &mut Liaison) {
    let voulu = sujet(liaison);
    liaison.relire_les_choisis_puis(move |liaison, choisis| {
        if liaison.boite.is_some() || sujet(liaison) != voulu {
            return;
        }
        let Some(ui) = liaison.ui.upgrade() else {
            return;
        };
        let panneau = liaison.nav.panneau();
        let Some(dossier) = panneau.dossier() else {
            return;
        };
        // Une recherche montre aussi ce qui est dans les sous-dossiers.
        let dedans = |chemin: &Path| {
            (chemin.parent()).is_some_and(|parent| {
                parent.as_os_str() == dossier.as_os_str() || memes_composants(parent, dossier)
            })
        };
        if !choisis.iter().all(|(chemin, _)| dedans(chemin)) {
            return liaison.dire(DU_MEME_DOSSIER.to_owned());
        }
        let a_voir = |(chemin, est_dossier): &(std::path::PathBuf, bool)| {
            let nom = chemin.file_name()?.to_owned();
            Some(AVoir {
                nom,
                est_dossier: *est_dossier,
            })
        };
        let lot = Lot {
            elements: choisis.iter().filter_map(a_voir).collect(),
            // Rien n'y est refusé avant sa lecture, et rien ne part.
            dossier: Dossier {
                place: usize::MAX,
                ..Dossier::default()
            },
        };
        if lot.elements.is_empty() {
            return;
        }
        let boite = BoiteLot {
            sujet: sujet(liaison),
            version: panneau.version_du_dossier(),
            lot: Arc::new(lot),
            lecture: None,
            lu: false,
            presse: false,
            modele: Rc::default(),
            en_cours: None,
        };
        boite.preparer(&ui);
        if liaison.ouvrir_la_boite(GenreBoite::Lot, Box::new(boite)) {
            liaison.dans_la_boite::<BoiteLot>(|boite, liaison| {
                boite.prevoir(liaison);
                boite.lire(liaison)
            });
        }
    });
}

/// La règle que disent les champs.
fn regle_des_champs(ui: &FenetrePrincipale) -> Regle {
    let champs = ui.global::<RenommageEnLot>();
    let saisie = Saisie {
        modele: champs.get_modele().into(),
        depart: champs.get_depart().into(),
        cherche: champs.get_cherche().into(),
        par: champs.get_par().into(),
        casse: champs.get_casse(),
    };
    saisie.regle()
}

impl BoiteLot {
    /// Les champs d'une boîte neuve, avant qu'elle ne se montre.
    fn preparer(&self, ui: &FenetrePrincipale) {
        let champs = ui.global::<RenommageEnLot>();
        champs.set_modele(Default::default());
        champs.set_depart(depart_pour(self.lot.elements.len()).into());
        champs.set_cherche(Default::default());
        champs.set_par(Default::default());
        champs.set_casse(0);
        champs.set_lignes(ModelRc::from(Rc::clone(&self.modele)));
        self.montrer_la_prevision(ui);
        self.montrer_le_lot(ui);
    }

    fn montrer_le_lot(&self, ui: &FenetrePrincipale) {
        let champs = ui.global::<RenommageEnLot>();
        let combien = self.lot.elements.len();
        champs.set_titre(format!("Renommer {}", elements(combien)).into());
        champs.set_nombre(i32::try_from(combien).unwrap_or(i32::MAX));
        champs.set_extensions(self.lot.extensions().into());
    }

    fn montrer_la_prevision(&self, ui: &FenetrePrincipale) {
        let champs = ui.global::<RenommageEnLot>();
        let prevision = self.modele.prevision();
        let refuses = prevision.refuses.iter();
        let refusees: Vec<i32> = refuses.filter_map(|&i| i32::try_from(i).ok()).collect();
        champs.set_refusees(ModelRc::new(VecModel::from(refusees)));
        champs.set_bouton(prevision.bouton().into());
        champs.set_prevision(champs.get_prevision().wrapping_add(1));
        self.montrer_l_attente(ui);
    }

    /// Ce que la prévision montrée laisse faire, ou ce qu'il faut attendre pour cela.
    fn montrer_l_attente(&self, ui: &FenetrePrincipale) {
        let champs = ui.global::<RenommageEnLot>();
        let prevision = self.modele.prevision();
        let attend = !self.lu || self.presse;
        champs.set_pret(!attend && prevision.peut_partir());
        champs.set_phrase(match attend && prevision.peut_partir() {
            true => LECTURE.into(),
            false => prevision.phrase().into(),
        });
    }

    /// Vrai si la prévision montrée est celle de ce lot sous cette règle.
    fn montre(&self, regle: &Regle) -> bool {
        let montree = self.modele.prevision();
        Arc::ptr_eq(&montree.lot, &self.lot) && montree.regle == *regle
    }

    /// Fait lire le dossier par un ouvrier. Faux si la boîte se ferme.
    fn lire(&mut self, liaison: &mut Liaison) -> bool {
        #[cfg(test)]
        super::essais::noter_une_lecture();
        let panneau = liaison.nav.panneau();
        let Some(chemin) = panneau.base_des_noms().map(Path::to_path_buf) else {
            return false;
        };
        self.version = panneau.version_du_dossier();
        let (fenetre, demande) = (liaison.numero, nouvelle_generation());
        let (voir_caches, lot) = (caches::montres(), Arc::clone(&self.lot));
        let lancement = lancer("recif-lot-noms", move || {
            // Le même lot ne se prévoit pas deux fois.
            let relu =
                relire(&chemin, voir_caches, &lot).map(|relu| (relu != *lot).then_some(relu));
            sur_la_boucle(
                || "les noms du dossier d'un renommage en lot",
                move || {
                    agir(fenetre, move |liaison| {
                        liaison.dans_la_boite::<BoiteLot>(|boite, liaison| {
                            boite.recevoir_le_dossier(liaison, demande, relu)
                        });
                    });
                },
            );
        });
        if let Err(e) = lancement {
            signaler(format_args!(
                "Lecture d'un renommage en lot impossible : {e}"
            ));
            liaison.dire(ILLISIBLE.to_owned());
            return false;
        }
        self.lecture = Some(demande);
        true
    }

    /// Le dossier est lu ; `None` si le lot n'a pas changé. Les éléments partis le quittent, sans déranger l'ordre des
    /// autres ; ceux qui arrivent n'y entrent pas, mais leur nom est pris. Faux si la boîte se ferme.
    fn recevoir_le_dossier(
        &mut self,
        liaison: &mut Liaison,
        demande: u64,
        relu: Result<Option<Lot>, ErreurListe>,
    ) -> bool {
        // Celle d'une boîte d'avant.
        if self.lecture != Some(demande) {
            return true;
        }
        self.lecture = None;
        self.lu = true;
        match relu {
            Err(_) => {
                liaison.dire(ILLISIBLE.to_owned());
                return false;
            }
            Ok(Some(lot)) if lot.elements.is_empty() => return false,
            Ok(Some(lot)) => {
                self.lot = Arc::new(lot);
                if let Some(ui) = liaison.ui.upgrade() {
                    self.montrer_le_lot(&ui);
                }
            }
            Ok(None) => {}
        }
        self.prevoir(liaison);
        // Le dossier a pu changer pendant la lecture. Le départ passe avant : ce qui part est la liste montrée, le
        // chantier la revérifie, et l'ordre inverse attendrait sans fin là où un fichier grossit.
        self.partir(liaison) && self.suivre(liaison)
    }

    /// Un champ ou le dossier a changé : la prévision se refait, sauf si elle est déjà la bonne. D'ici là, rien ne
    /// part.
    fn prevoir(&mut self, liaison: &Liaison) {
        let Some(ui) = liaison.ui.upgrade() else {
            return;
        };
        let regle = regle_des_champs(&ui);
        let champs = ui.global::<RenommageEnLot>();
        if self.montre(&regle) {
            return self.montrer_l_attente(&ui);
        }
        champs.set_pret(false);
        if self.lot.poids() > SUR_LE_FIL
            && (self.en_cours.is_some() || self.lancer(liaison.numero, regle.clone()))
        {
            return;
        }
        #[cfg(test)]
        super::essais::noter_une_prevision(self.lot.elements.len());
        self.poser(&ui, Prevision::de(Arc::clone(&self.lot), regle));
    }

    fn poser(&mut self, ui: &FenetrePrincipale, prevision: Prevision) {
        // Ce n'est plus la liste que l'utilisateur a acceptée.
        self.presse = self.presse && prevision.montre_comme(&self.modele.prevision());
        self.modele.poser(prevision);
        self.montrer_la_prevision(ui);
    }

    /// Remet la prévision à un ouvrier ; faux s'il n'a pas pu naître.
    fn lancer(&mut self, fenetre: u64, regle: Regle) -> bool {
        let demande = nouvelle_generation();
        let lot = Arc::clone(&self.lot);
        let lancement = lancer("recif-lot", move || {
            let prevision = Prevision::de(lot, regle);
            sur_la_boucle(
                || "la prévision d'un renommage en lot",
                move || {
                    agir(fenetre, move |liaison| {
                        liaison.dans_la_boite::<BoiteLot>(|boite, liaison| {
                            boite.recevoir(liaison, demande, prevision)
                        });
                    });
                },
            );
        });
        match lancement {
            Ok(()) => self.en_cours = Some(demande),
            Err(e) => signaler(format_args!("Prévision d'un renommage impossible : {e}")),
        }
        self.en_cours.is_some()
    }

    /// L'ouvrier a répondu. Un champ ou le dossier a pu changer depuis : sa réponse se jette, et la suivante part.
    /// Faux si la boîte se ferme.
    fn recevoir(&mut self, liaison: &mut Liaison, demande: u64, prevision: Prevision) -> bool {
        // Celle d'une boîte d'avant.
        if self.en_cours != Some(demande) {
            return true;
        }
        self.en_cours = None;
        let Some(ui) = liaison.ui.upgrade() else {
            return true;
        };
        if Arc::ptr_eq(&prevision.lot, &self.lot) && prevision.regle == regle_des_champs(&ui) {
            self.poser(&ui, prevision);
        } else {
            self.prevoir(liaison);
        }
        self.partir(liaison)
    }

    /// « Renommer ». Si le dossier vient de changer, il se relit d'abord. Faux si la boîte se ferme.
    fn renommer(&mut self, liaison: &mut Liaison) -> bool {
        if !self.suivre(liaison) {
            return false;
        }
        let Some(ui) = liaison.ui.upgrade() else {
            return false;
        };
        self.presse =
            self.lu && self.montre(&regle_des_champs(&ui)) && self.modele.prevision().peut_partir();
        self.montrer_l_attente(&ui);
        self.partir(liaison)
    }

    /// Ce que la liste montre part, d'une seule opération, si « Renommer » est pressé et n'attend plus rien. Faux si la
    /// boîte se ferme.
    fn partir(&mut self, liaison: &mut Liaison) -> bool {
        let Some(ui) = liaison.ui.upgrade() else {
            return false;
        };
        let attend = self.lecture.is_some() || !self.montre(&regle_des_champs(&ui));
        if !self.presse || attend {
            return true;
        }
        // Le départ peut avoir attendu : jamais dans un autre dossier que celui de la boîte.
        if sujet(liaison) != self.sujet {
            return false;
        }
        let Some(base) = liaison.nav.panneau().base_des_noms() else {
            return false;
        };
        let paires = self.modele.prevision().paires(base);
        let origine = liaison.origine();
        agir_au_chantier(move |c| c.renommer_en_lot(origine, paires));
        false
    }
}

impl BoiteDOutil for BoiteLot {
    fn fermer(self: Box<Self>, liaison: &mut Liaison) {
        if let Some(ui) = liaison.ui.upgrade() {
            let champs = ui.global::<RenommageEnLot>();
            champs.set_lignes(ModelRc::default());
            champs.set_refusees(ModelRc::default());
        }
    }

    /// Le dossier a pu changer : il se relit.
    fn suivre(&mut self, liaison: &mut Liaison) -> bool {
        let panneau = liaison.nav.panneau();
        let illisible = panneau.erreur.is_some() || panneau.gardee().is_some();
        if self.sujet != sujet(liaison) || panneau.dossier().is_none() || illisible {
            return false;
        }
        // Celle en cours finit d'abord ; pendant une lecture du panneau, le changement n'est pas fini.
        if self.lecture.is_some() {
            return true;
        }
        if self.version == panneau.version_du_dossier() || !panneau.est_lu() {
            return true;
        }
        self.lire(liaison)
    }
}

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let dans_la_boite = move |f: fn(&mut BoiteLot, &mut Liaison) -> bool| {
        agir(numero, move |liaison| {
            liaison.dans_la_boite(f);
        });
    };
    let champs = ui.global::<RenommageEnLot>();
    champs.on_changer(move || {
        dans_la_boite(|boite, liaison| {
            boite.presse = false;
            boite.prevoir(liaison);
            true
        });
    });
    champs.on_renommer(move || dans_la_boite(BoiteLot::renommer));
}

/// Le dossier vient de changer, et la boîte ne le sait pas encore : elle le suit, ou l'utilisateur presse « Renommer ».
#[cfg(test)]
pub(crate) fn changer_pour_un_essai(numero: u64, renommer: bool) {
    agir(numero, move |liaison| {
        liaison.dans_la_boite::<BoiteLot>(|boite, liaison| {
            boite.version = boite.version.wrapping_sub(1);
            match renommer {
                true => boite.renommer(liaison),
                false => boite.suivre(liaison),
            }
        });
    });
}

/// Ce que l'outil attend encore d'un ouvrier.
pub(super) fn attente(liaison: &Liaison) -> Option<&'static str> {
    let Some(Boite::Outil(boite)) = &liaison.boite else {
        return None;
    };
    let boite = (&**boite as &dyn Any).downcast_ref::<BoiteLot>()?;
    (boite.lecture.is_some() || boite.en_cours.is_some())
        .then_some("les noms d'un renommage en lot")
}
