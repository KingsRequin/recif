//! Comparer en profondeur (R1727) : une bascule, comme « Comparer » (`comparaison.rs`), qu'elle remplace tant qu'elle est
//! allumée. « Tout lire » l'allume aussi, ou lui fait lire ce qu'elle ne faisait que supposer. L'ouvrier (`ouvriers::profondeur`) tient l'arbre des deux dossiers ; la fenêtre lui dit lequel elle montre.
//! Entrer dans un sous-dossier commun, ou en remonter, y mène aussi l'autre panneau ; tout autre départ l'éteint.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use recif_core::chemin::{memes_composants, rebaser};
use recif_core::comparaison::Difference;
use recif_core::comparaison::profonde::{Bilan, Octets, Source};
use recif_core::disposition::Cote;
use recif_ui::{ComparaisonProfonde, FenetrePrincipale};
use slint::ComponentHandle;

use crate::actions::ailleurs::PAS_EN_PROFONDEUR;
use crate::actions::{Action, Contexte, Montre, PAS_A_PLAT};
use crate::incidents::{signaler, sur_la_boucle};
use crate::liaison::comparaison::{DOUTE, Sujet};
use crate::liaison::{Liaison, agir};
use crate::liste::Differences;
use crate::ouvriers::nouvelle_generation;
use crate::ouvriers::profondeur::{Comparateur, DeLaComparaison, Ici, Vue};

const DEUX_DOSSIERS: &str = "Ouvre d'abord deux dossiers côte à côte";
const MEME: &str = "C'est le même dossier des deux côtés : rien à comparer.";
const AVEUGLE: &str = "Ce qui change ne se voit pas ici : recommence avant de t'y fier";
const EN_COURS: &str = "Comparaison en cours";
// Pourquoi elle s'est éteinte d'elle-même.
const PLUS_DEUX_DOSSIERS: &str = "Comparaison arrêtée : il n'y a plus deux dossiers côte à côte";
const SORTIE: &str = "Comparaison arrêtée : tu as quitté les dossiers comparés";
const D_UN_COTE: &str = "Comparaison arrêtée : ce dossier n'est que d'un côté";
const PAS_COMPARE: &str = "Comparaison arrêtée : ce dossier n'est pas comparé";
const DEPLACE: &str = "Comparaison arrêtée : un des deux dossiers a été déplacé ou supprimé";
const EN_PANNE: &str = "Comparaison arrêtée par une erreur : recommence-la";

/// Ce que l'outil retient d'une fenêtre.
#[derive(Default)]
pub(in crate::liaison) struct Etat {
    allumee: Option<Allumee>,
}

impl Etat {
    pub fn est_allumee(&self) -> bool {
        self.allumee.is_some()
    }
}

/// La comparaison allumée ; ses paires vont par le rang des côtés.
struct Allumee {
    moteur: Comparateur,
    /// Les deux dossiers comparés.
    racines: [PathBuf; 2],
    /// Le premier côté de l'ouvrier est maintenant le second panneau.
    inverse: bool,
    sujets: [Sujet; 2],
    /// Les dossiers montrés.
    montres: [PathBuf; 2],
    /// La dernière demande faite à l'ouvrier, et le côté que l'autre doit rejoindre à la réponse.
    regard: u64,
    a_rejoindre: Option<Cote>,
    finie: bool,
    /// Rien ne se suppose pareil.
    tout_lire: bool,
}

/// Deux dossiers face à face, aucun à plat.
pub(super) fn refus(c: &Contexte) -> Option<&'static str> {
    if c.a_plat {
        return Some(PAS_A_PLAT);
    }
    if c.montre_en_face == Montre::Ailleurs {
        return Some(PAS_EN_PROFONDEUR);
    }
    (!c.en_face || !c.d_un_dossier()).then_some(DEUX_DOSSIERS)
}

/// Allume la comparaison en profondeur, ou l'éteint.
pub(super) fn basculer(liaison: &mut Liaison) {
    if liaison.outils.profondeur.est_allumee() {
        couper(liaison);
    } else {
        allumer(liaison, false);
    }
}

/// « Tout lire » : ce qui n'est que supposé pareil se lit aussi ; éteinte, la comparaison s'allume ainsi.
pub(super) fn tout_lire(liaison: &mut Liaison) {
    let Some(allumee) = &mut liaison.outils.profondeur.allumee else {
        allumer(liaison, true);
        return;
    };
    if !std::mem::replace(&mut allumee.tout_lire, true) {
        allumee.finie = false;
        allumee.moteur.tout_lire();
        tout_est_en_cours(liaison);
        if let Some(ui) = liaison.ui.upgrade() {
            ui.global::<ComparaisonProfonde>().set_a_lire(false);
        }
    }
}

fn allumer(liaison: &mut Liaison, tout_lire: bool) {
    let (Some(sujets), Some(racines)) = (liaison.sujets_a_comparer(), dossiers(liaison)) else {
        return;
    };
    liaison.couper_la_comparaison();
    let fenetre = liaison.numero;
    let rendre = Arc::new(move |dit| {
        sur_la_boucle(
            || "la réponse d'une comparaison en profondeur",
            move || agir(fenetre, move |liaison| recevoir(liaison, dit)),
        );
    });
    match Comparateur::lancer(racines.clone(), tout_lire, rendre) {
        Ok(moteur) => {
            liaison.outils.profondeur.allumee = Some(Allumee {
                moteur,
                montres: racines.clone(),
                racines,
                inverse: false,
                sujets,
                regard: 0,
                a_rejoindre: None,
                finie: false,
                tout_lire,
            });
            tout_est_en_cours(liaison);
            montrer(liaison, true, EN_COURS);
            liaison.poser_la_mise_en_page();
        }
        Err(e) => signaler(format_args!("Comparaison en profondeur impossible : {e}")),
    }
}

/// Vrai si un des deux côtés montre un lieu distant.
fn chez_un_hote(liaison: &Liaison) -> bool {
    let cotes = [Cote::Premier, Cote::Second].into_iter();
    let mut rangees = cotes.filter_map(|cote| liaison.nav.rangee(cote));
    rangees.any(|rangee| rangee.panneau().lieu_distant().is_some())
}

/// Les dossiers des deux panneaux.
fn dossiers(liaison: &Liaison) -> Option<[PathBuf; 2]> {
    let dossier = |cote| {
        let panneau = liaison.nav.rangee(cote)?.panneau();
        panneau.dossier().map(Path::to_path_buf)
    };
    Some([dossier(Cote::Premier)?, dossier(Cote::Second)?])
}

/// Éteint la comparaison : ses ouvriers s'arrêtent d'eux-mêmes, et plus rien n'est marqué.
pub(in crate::liaison) fn couper(liaison: &mut Liaison) {
    if liaison.outils.profondeur.allumee.take().is_some() {
        liaison.poser_les_differences(Default::default());
        montrer(liaison, false, "");
        liaison.poser_la_mise_en_page();
    }
}

/// Elle s'éteint d'elle-même : la barre d'état dit pourquoi.
fn arreter(liaison: &mut Liaison, pourquoi: &str) {
    couper(liaison);
    liaison.dire(pourquoi.to_owned());
}

/// Les deux panneaux viennent de changer de côté, avec ce que montre leur liste.
pub(in crate::liaison) fn echanger(liaison: &mut Liaison) {
    if let Some(allumee) = &mut liaison.outils.profondeur.allumee {
        allumee.racines.reverse();
        allumee.sujets.reverse();
        allumee.montres.reverse();
        allumee.inverse = !allumee.inverse;
        allumee.a_rejoindre = allumee.a_rejoindre.map(Cote::autre);
    }
}

fn tout_est_en_cours(liaison: &mut Liaison) {
    let rien = || Differences::profondes(Default::default(), None);
    liaison.poser_les_differences([rien(), rien()]);
}

fn montrer(liaison: &Liaison, allumee: bool, bilan: &str) {
    if let Some(ui) = liaison.ui.upgrade() {
        let textes = ui.global::<ComparaisonProfonde>();
        textes.set_allumee(allumee);
        textes.set_bilan(bilan.into());
        textes.set_a_lire(false);
    }
}

/// Le pont suit les deux panneaux : le bouton dit s'il est allumé, ou pourquoi il est éteint, et la comparaison suit
/// celui qui a changé de dossier.
pub(in crate::liaison) fn suivre_le_pont(liaison: &mut Liaison) {
    if let Some(ui) = liaison.ui.upgrade() {
        let refus = match chez_un_hote(liaison) {
            true => PAS_EN_PROFONDEUR,
            false => liaison.refus_de_comparer(),
        };
        ui.global::<ComparaisonProfonde>().set_refus(refus.into());
    }
    let Some(allumee) = &liaison.outils.profondeur.allumee else {
        return;
    };
    let (Some(sujets), Some(montres)) = (liaison.sujets_a_comparer(), dossiers(liaison)) else {
        arreter(liaison, PLUS_DEUX_DOSSIERS);
        return;
    };
    let parti = |rang: usize| {
        allumee.sujets[rang] != sujets[rang] || allumee.montres[rang] != montres[rang]
    };
    let cote = match [parti(0), parti(1)] {
        [false, false] => return,
        [true, false] => Cote::Premier,
        [false, true] => Cote::Second,
        [true, true] => {
            arreter(liaison, SORTIE);
            return;
        }
    };
    let rang = cote.rang();
    let memes_onglets = allumee.sujets[rang].0 == sujets[rang].0;
    let dedans = rebaser(&montres[rang], &allumee.racines[rang], Path::new(""));
    let (true, Some(dedans)) = (memes_onglets, dedans) else {
        arreter(liaison, SORTIE);
        return;
    };
    if let Some(allumee) = &mut liaison.outils.profondeur.allumee {
        allumee.sujets = sujets;
        allumee.montres = montres;
        allumee.regard = nouvelle_generation();
        allumee.a_rejoindre = Some(cote);
        allumee.finie = false;
        allumee.moteur.regarder(allumee.regard, dedans);
    }
    tout_est_en_cours(liaison);
}

/// L'ouvrier a dit quelque chose. Lâché, il se tait : ce qu'il avait déjà posté porte le numéro d'un autre regard, ou
/// vient d'un autre ouvrier.
fn recevoir(liaison: &mut Liaison, dit: (u64, DeLaComparaison)) {
    let Some(allumee) = &liaison.outils.profondeur.allumee else {
        return;
    };
    let (numero, dit) = dit;
    if allumee.moteur.numero != numero {
        return;
    }
    match dit {
        DeLaComparaison::Vue(vue) if vue.regard == allumee.regard => recevoir_la_vue(liaison, *vue),
        DeLaComparaison::Absent(regard) if regard == allumee.regard => {
            arreter(liaison, D_UN_COTE);
        }
        DeLaComparaison::PasCompare(regard) if regard == allumee.regard => {
            arreter(liaison, PAS_COMPARE);
        }
        DeLaComparaison::Vue(_) | DeLaComparaison::Absent(_) | DeLaComparaison::PasCompare(_) => {}
        DeLaComparaison::Meme => arreter(liaison, MEME),
        DeLaComparaison::Perdue => arreter(liaison, DEPLACE),
        DeLaComparaison::Arretee => arreter(liaison, EN_PANNE),
    }
}

fn recevoir_la_vue(liaison: &mut Liaison, mut vue: Vue) {
    let mut rejoint = false;
    if let Some(Ici {
        mut chemins,
        mut tables,
        manque,
    }) = vue.ici.take()
    {
        let Some(allumee) = &mut liaison.outils.profondeur.allumee else {
            return;
        };
        if allumee.inverse {
            chemins.reverse();
            tables.reverse();
        }
        if let Some(cote) = allumee.a_rejoindre.take() {
            let autre = cote.autre();
            let rang = autre.rang();
            let racine = &allumee.racines[rang];
            let voulu = match chemins[rang].as_os_str().is_empty() {
                true => racine.clone(),
                false => racine.join(&chemins[rang]),
            };
            if !memes_composants(&voulu, &allumee.montres[rang])
                && let Some(rangee) = liaison.nav.rangee_mut(autre)
            {
                rangee.aller(&voulu);
                rejoint = true;
            }
        }
        if rejoint {
            // Les sujets d'abord : c'est la comparaison qui l'y a mené.
            let sujets = liaison.sujets_a_comparer();
            let montres = dossiers(liaison);
            if let (Some(allumee), Some(sujets), Some(montres)) =
                (&mut liaison.outils.profondeur.allumee, sujets, montres)
            {
                (allumee.sujets, allumee.montres) = (sujets, montres);
            }
            liaison.montrer_les_panneaux();
        }
        liaison.poser_les_differences(tables.map(|t| Differences::profondes(t, manque)));
    }
    let Some(allumee) = &mut liaison.outils.profondeur.allumee else {
        return;
    };
    allumee.finie = vue.finie;
    let a_lire = vue.bilan.supposes > 0 && !allumee.tout_lire;
    if let Some(ui) = liaison.ui.upgrade() {
        let textes = ui.global::<ComparaisonProfonde>();
        textes.set_bilan(bilan_de(&vue).into());
        textes.set_a_lire(a_lire);
    }
}

/// Ce que dit le bandeau : où elle en est, après ce qui oblige à s'en méfier : une fenêtre étroite
/// coupe la fin de la phrase.
fn bilan_de(vue: &Vue) -> String {
    let mut bilan = vue.bilan.phrase(vue.finie, vue.octets);
    for (vraie, reserve) in [(vue.aveugle, AVEUGLE), (vue.doute, DOUTE)] {
        if vraie {
            bilan = format!("{reserve}. {bilan}");
        }
    }
    bilan
}

/// La comparaison allumée, finie, se montre comme au milieu de ses lectures : cette part des éléments et des octets est
/// lue, et son dernier dossier reste à voir tant que tout ne l'est pas. Pour les rendus ; faux si elle est éteinte.
pub(crate) fn montrer_en_cours(fenetre: u64, part: f64) -> bool {
    let montree = Rc::new(Cell::new(false));
    let vraie = Rc::clone(&montree);
    agir(fenetre, move |liaison| {
        let Some(allumee) = &liaison.outils.profondeur.allumee else {
            return;
        };
        let regard = allumee.regard;
        let mut restent = 0;
        let mut table = |cote| {
            let mut noms = Vec::new();
            if let Some(rangee) = liaison.nav.rangee(cote) {
                let contenu = rangee.panneau().contenu();
                noms.extend(
                    contenu
                        .entrees()
                        .iter()
                        .map(|e| (e.nom.clone(), e.est_dossier)),
                );
            }
            let dernier_dossier = noms.iter().rposition(|&(_, est_dossier)| est_dossier);
            let lus = (noms.len() as f64 * part) as usize;
            let vu = |rang| rang < lus && (part >= 1.0 || Some(rang) != dernier_dossier);
            let mut table = HashMap::new();
            for (rang, (nom, _)) in noms.into_iter().enumerate() {
                if vu(rang) {
                    table.insert(nom, Difference::Lu(Source::Disque));
                } else {
                    restent += 1;
                }
            }
            table
        };
        let ici = Ici {
            chemins: allumee.racines.clone(),
            tables: [table(Cote::Premier), table(Cote::Second)],
            manque: None,
        };
        let total = 9 << 30;
        let vue = Vue {
            regard,
            ici: Some(ici),
            bilan: Bilan {
                en_cours: restent,
                ..Bilan::default()
            },
            octets: Octets {
                lus: (total as f64 * part) as u64,
                total,
            },
            finie: true,
            aveugle: false,
            doute: false,
        };
        recevoir_la_vue(liaison, vue);
        vraie.set(true);
    });
    montree.get()
}

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let textes = ui.global::<ComparaisonProfonde>();
    textes.on_basculer(move || agir(numero, |l| l.action(Action::ComparerEnProfondeur)));
    textes.on_tout_lire(move || agir(numero, |l| l.action(Action::ToutLire)));
}

/// Ce que l'outil attend encore d'un ouvrier.
pub(super) fn attente(liaison: &Liaison) -> Option<&'static str> {
    let allumee = liaison.outils.profondeur.allumee.as_ref()?;
    (!allumee.finie).then_some("comparaison en profondeur")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_reserves_se_disent_du_debut_a_la_fin() {
        let dit = |finie, aveugle, doute| {
            bilan_de(&Vue {
                regard: 0,
                ici: None,
                bilan: Bilan {
                    lus: 1,
                    ..Bilan::default()
                },
                octets: Octets::default(),
                finie,
                aveugle,
                doute,
            })
        };
        let tout = "Tout a été lu : rien de différent";
        assert_eq!(dit(true, false, false), tout);
        assert_eq!(dit(true, true, true), format!("{DOUTE}. {AVEUGLE}. {tout}"));
        let en_cours = dit(false, true, false);
        assert!(en_cours.starts_with(AVEUGLE) && en_cours.contains(EN_COURS));
    }
}
