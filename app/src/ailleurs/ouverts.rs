//! Les fichiers d'ailleurs ouverts sur ce PC : chacun est une copie, dans un dossier à son numéro, dont Récif suit les changements
//! pour proposer de la renvoyer. Rien ne se renvoie sans un clic ([`RENVOI`]).
//!
//! Le registre est au fil de l'interface ; ce qui touche au disque est dans [`disque`], et se fait sur un ouvrier ; la copie qui
//! change se relit sur le fil de [`veille`]. L'état à retrouver là-bas vient du bilan de la copie, puis de celui de chaque renvoi :
//! jamais d'une relecture, qui prendrait pour le nôtre un changement fait entre-temps.
//!
//! La copie elle-même ne dépend pas de ce qu'on en fait ensuite : l'aperçu d'un fichier d'ailleurs pourra prendre
//! [`disque::Copies::reserver`], sans rien ouvrir ni suivre.

pub mod disque;
mod fiches;
mod veille;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use recif_core::citation::citer;
use recif_core::distant::copie::{Empreinte, Fiche};
use recif_core::distant::{Etat as EtatDistant, LieuDistant};
use recif_sys::copie_ouverte::{Etat, maintenant, ouverture_de_session};

use self::disque::{Copies, Moment, Reste};
pub use self::fiches::{Ecriture, une_fiche_s_ecrit};
use self::veille::{Ordre, Veille};
use super::adresse::hote_cite;
use super::meme_hote::{est_le_meme, rebaser};
use crate::incidents::{signaler, sur_la_boucle};
use crate::journal;
use crate::liaison::{dire_les_restes, proposer_le_renvoi, renvoyer_sans_clic, retirer_le_renvoi};
use crate::ouvriers;

/// Vrai : une copie enregistrée repartirait seule là-bas. Un enregistrement à moitié fait partirait alors aussi.
const RENVOI: bool = false;

/// Ce que le fil de la veille en a dit en dernier.
#[derive(Clone, PartialEq, Eq)]
enum Vue {
    /// Ouverte à l'instant, ou renvoyée : telle que l'hôte l'a.
    Intacte,
    Absente,
    Modifiee(Empreinte),
    /// Windows ne la lit plus, même après une longue attente : elle porte peut-être un travail.
    Illisible,
}

impl Vue {
    /// Ce qui la fait proposer, à comparer avec ce que l'utilisateur a écarté ; `None` : rien n'est à renvoyer.
    fn a_proposer(&self) -> Option<&str> {
        match self {
            Self::Intacte | Self::Absente => None,
            Self::Modifiee(vue) => Some(&vue.contenu),
            Self::Illisible => Some(""),
        }
    }
}

/// Un renommage, ou un déplacement, fait par Récif : l'ancien vrai lieu, et le nouveau.
type Renommage = (LieuDistant, LieuDistant);

struct Ouverte {
    fiche: Fiche,
    vue: Vue,
    /// Le contenu dont l'utilisateur a fermé l'avis : il ne se propose plus, jusqu'au prochain changement.
    ecartee: Option<String>,
    /// Un renvoi est demandé.
    part: bool,
    /// Ce que la copie contenait juste avant de partir.
    envoyee: Option<Empreinte>,
    /// Pourquoi le dernier n'a pas abouti.
    raison: Option<String>,
    /// Le dernier n'a plus trouvé l'original, là : l'y remettre se demande.
    disparu: Option<LieuDistant>,
    /// Ceux d'une copie en route ou d'un renvoi : la fin de l'opération dira le lieu d'avant eux.
    renommages: Vec<Renommage>,
    /// L'un d'eux a changé son lieu depuis que ce renvoi est demandé, vers l'ancien.
    deplacee: bool,
}

/// Pourquoi un renvoi parti vers son ancien lieu n'aboutit pas.
const DEPLACEE: &str = "Récif l'a renommé ou déplacé entre-temps.";

/// Comment un renvoi a fini.
pub enum FinDuRenvoi {
    /// Ce que l'hôte porte maintenant.
    Fait(Fiche),
    /// Rien n'a pris la place de l'original ; `None` : il n'est même pas parti.
    Rate(Option<String>),
    /// L'original n'est plus là où il était, et rien ne l'y a remis.
    Disparu,
}

/// Fait suivre à `fiche` ces renommages, dans l'ordre où ils ont été faits ; vrai si elle a changé.
fn suivre(fiche: &mut Fiche, renommages: &[Renommage]) -> bool {
    let avant = fiche.lieu.chemin.clone();
    for (ancien, nouveau) in renommages {
        let hote = &fiche.lieu.hote;
        if est_le_meme(hote, &ancien.hote)
            && let Some(la) = rebaser(hote, &fiche.lieu.chemin, &ancien.chemin, &nouveau.chemin)
        {
            fiche.lieu.chemin = la;
        }
    }
    fiche.lieu.chemin != avant
}

/// Récif a renommé ou déplacé ces éléments : les copies ouvertes de ce qu'ils portent les suivent, quelle que soit la fenêtre. À appeler
/// hors de tout emprunt d'une fenêtre.
pub fn suivre_les_renommages(renommages: &[Renommage]) {
    let suivies = OUVERTS.with_borrow_mut(|registre| {
        let mut suivies = Vec::new();
        for (&numero, ouverte) in &mut registre.copies {
            let entiere = ouverte.fiche.lu.is_some();
            if ouverte.part || !entiere {
                ouverte.renommages.extend_from_slice(renommages);
            }
            if suivre(&mut ouverte.fiche, renommages) {
                ouverte.deplacee |= ouverte.part;
                if entiere {
                    suivies.push(numero);
                }
            }
        }
        suivies
    });
    for numero in suivies {
        reecrire(numero);
        proposer(numero);
    }
}

fn reecrire(numero: u64) {
    if let (Some(copies), Some(fiche)) = (Copies::du_fil(), fiche(numero)) {
        fiches::reecrire(copies, numero, fiche);
    }
}

#[derive(Default)]
struct Registre {
    copies: BTreeMap<u64, Ouverte>,
    veille: Option<Veille>,
}

thread_local! {
    static OUVERTS: RefCell<Registre> = RefCell::default();
}

/// Une copie modifiée ici n'est pas renvoyée là-bas, ou est en train de l'être.
pub fn reste_a_renvoyer() -> bool {
    OUVERTS.with_borrow(|registre| {
        let mut copies = registre.copies.values();
        copies.any(|ouverte| {
            !ouverte.fiche.lieu.hote.est_multimedia()
                && (ouverte.part || ouverte.vue.a_proposer().is_some())
        })
    })
}

/// Une copie déjà là du même fichier.
pub enum Deja {
    EnRoute,
    /// À rouvrir telle quelle.
    Ouverte(u64, Fiche),
}

/// Celle de `lieu`, que l'hôte dit maintenant être `etat`. Une copie modifiée se rouvre toujours : en rapporter une autre à côté
/// ferait deux versions sur ce PC.
pub fn deja(lieu: &LieuDistant, etat: &EtatDistant) -> Option<Deja> {
    OUVERTS.with_borrow(|registre| {
        let siennes = registre
            .copies
            .iter()
            .filter(|(_, o)| o.fiche.lieu == *lieu);
        let mut intacte = None;
        for (&numero, ouverte) in siennes {
            let rouvrir = || Deja::Ouverte(numero, ouverte.fiche.clone());
            match (ouverte.fiche.attendu(), &ouverte.vue) {
                (None, _) => return Some(Deja::EnRoute),
                (Some(_), Vue::Modifiee(_) | Vue::Illisible) => return Some(rouvrir()),
                (Some(lu), Vue::Intacte) if lu.est_encore(etat) => intacte = Some(rouvrir()),
                (Some(_), Vue::Intacte | Vue::Absente) => {}
            }
        }
        intacte
    })
}

/// Une copie se met en route, ou en revient ouverte.
pub fn inscrire(numero: u64, mut fiche: Fiche) {
    let entiere = fiche.lu.is_some();
    let renommee = OUVERTS.with_borrow_mut(|registre| {
        let en_route = registre.copies.remove(&numero);
        let renommee = en_route.is_some_and(|o| suivre(&mut fiche, &o.renommages));
        let ouverte = Ouverte {
            vue: match fiche.effacee {
                Some(_) => Vue::Absente,
                None => Vue::Intacte,
            },
            fiche,
            ecartee: None,
            part: false,
            envoyee: None,
            raison: None,
            disparu: None,
            renommages: Vec::new(),
            deplacee: false,
        };
        registre.copies.insert(numero, ouverte);
        renommee
    });
    if !entiere {
        return;
    }
    if let (Some(fiche), Some(copies)) = (self::fiche(numero), Copies::du_fil()) {
        ordonner(&copies, Ordre::Suivre(numero, copies.copie(numero, &fiche)));
    }
    if renommee {
        reecrire(numero);
    }
}

pub fn fiche(numero: u64) -> Option<Fiche> {
    OUVERTS.with_borrow(|registre| Some(registre.copies.get(&numero)?.fiche.clone()))
}

/// Une modification de cette copie reste sur ce PC.
pub fn locale_seulement(numero: u64) -> bool {
    OUVERTS.with_borrow(|registre| {
        registre
            .copies
            .get(&numero)
            .is_some_and(|ouverte| ouverte.fiche.lieu.hote.est_multimedia())
    })
}

/// Elle n'est pas arrivée : il n'en reste rien.
pub fn oublier(numero: u64) {
    OUVERTS.with_borrow_mut(|registre| {
        registre.copies.remove(&numero);
        if let Some(veille) = &registre.veille {
            veille.ordonner(Ordre::Oublier(numero));
        }
    });
    retirer_le_renvoi(numero);
}

fn ordonner(copies: &Copies, ordre: Ordre) {
    OUVERTS.with_borrow_mut(|registre| {
        if registre.veille.is_none() {
            let rendre = Arc::new(|(numero, etat)| {
                sur_la_boucle(
                    || "ce qu'une copie ouverte est devenue",
                    move || recevoir(numero, etat),
                );
            });
            match Veille::commencer(copies.racine().to_owned(), rendre) {
                Ok(veille) => registre.veille = Some(veille),
                Err(e) => {
                    return signaler(format_args!(
                        "Les copies ouvertes ne sont pas suivies : {e}"
                    ));
                }
            }
        }
        if let Some(veille) = &registre.veille {
            veille.ordonner(ordre);
        }
    });
}

/// La veille l'a relue ; `None` : elle y a renoncé.
fn recevoir(numero: u64, etat: Option<Etat>) {
    OUVERTS.with_borrow_mut(|registre| {
        let Some(ouverte) = registre.copies.get_mut(&numero) else {
            return;
        };
        let vue = match etat {
            None => Vue::Illisible,
            Some(Etat::Absente) => Vue::Absente,
            Some(Etat::Lue(vue)) if ouverte.fiche.est_modifiee(&vue) => Vue::Modifiee(vue),
            Some(Etat::Lue(_)) => Vue::Intacte,
            Some(Etat::Tenue) => return,
        };
        // Relue entre-temps, elle se redira si elle redevient illisible.
        if ouverte.vue == Vue::Illisible && vue != Vue::Illisible {
            ouverte.ecartee = None;
        }
        ouverte.vue = vue;
    });
    proposer(numero);
}

/// Montre, ou retire, l'avis qui propose de la renvoyer.
fn proposer(numero: u64) {
    let texte = OUVERTS.with_borrow(|registre| {
        let ouverte = registre.copies.get(&numero)?;
        let quoi = ouverte.vue.a_proposer()?;
        if ouverte.part || ouverte.ecartee.as_deref() == Some(quoi) {
            return None;
        }
        let nom = citer(&ouverte.fiche.nom);
        let ou = citer(&hote_cite(&ouverte.fiche.lieu.hote)).to_string();
        if ouverte.disparu.as_ref() == Some(&ouverte.fiche.lieu) {
            return Some(format!(
                "{nom} n'est plus sur {ou} : effacé, renommé ou déplacé. Ta version est sur ce PC. L'y remettre ?"
            ));
        }
        let debut = match (&ouverte.raison, &ouverte.vue) {
            (Some(raison), _) => format!("{nom} n'est pas parti : {raison}"),
            (None, Vue::Illisible) => {
                format!("{nom} ne se lit plus sur ce PC : Récif ne sait pas s'il a changé.")
            }
            (None, _) => format!("{nom} a changé."),
        };
        if ouverte.fiche.lieu.hote.est_multimedia() {
            return Some(format!("{debut} {ou} est en lecture seule. La copie reste sur ce PC."));
        }
        Some(format!("{debut} Renvoyer sur {ou} ?"))
    });
    match texte {
        // Sans fenêtre où le dire, elle ne part pas : elle se propose.
        Some(_) if RENVOI && !locale_seulement(numero) && renvoyer_sans_clic(numero) => {}
        Some(texte) => proposer_le_renvoi(numero, texte),
        None => retirer_le_renvoi(numero),
    }
}

/// Elle s'est rouverte, et `rouverte` est écrite.
pub fn dater(numero: u64, rouverte: &Fiche) {
    let renommee = OUVERTS.with_borrow_mut(|registre| {
        let ouverte = registre.copies.get_mut(&numero)?;
        ouverte.fiche.ouverte = rouverte.ouverte;
        Some(ouverte.fiche.lieu != rouverte.lieu)
    });
    if renommee == Some(true) {
        reecrire(numero);
    }
}

/// L'utilisateur la rouvre : si elle porte un travail à renvoyer, l'avis revient.
pub fn redire(numero: u64) {
    OUVERTS.with_borrow_mut(|registre| {
        if let Some(ouverte) = registre.copies.get_mut(&numero) {
            ouverte.ecartee = None;
        }
    });
    proposer(numero);
}

/// La croix de son avis : ce contenu ne se propose plus. La copie, elle, reste, et se redira au prochain lancement.
pub fn ecarter(numero: u64) {
    OUVERTS.with_borrow_mut(|registre| {
        if let Some(ouverte) = registre.copies.get_mut(&numero)
            && let Some(quoi) = ouverte.vue.a_proposer()
        {
            ouverte.ecartee = Some(quoi.to_owned());
        }
    });
}

/// Un renvoi commence : sa copie, sa fiche, et vrai si l'original, qui n'est plus là-bas, est à y remettre ; l'avis s'en va. `None` : un
/// autre est en route, ou elle n'est plus suivie.
pub fn commencer_un_renvoi(numero: u64) -> Option<(PathBuf, Fiche, bool)> {
    let copies = Copies::du_fil()?;
    let (fiche, recreer) = OUVERTS.with_borrow_mut(|registre| {
        let ouverte = registre.copies.get_mut(&numero).filter(|o| !o.part)?;
        if ouverte.fiche.lieu.hote.est_multimedia() {
            return None;
        }
        ouverte.part = true;
        ouverte.envoyee = None;
        ouverte.raison = None;
        ouverte.ecartee = None;
        ouverte.renommages.clear();
        ouverte.deplacee = false;
        // L'avis l'a demandé, de ce lieu.
        let recreer = ouverte.disparu.take().as_ref() == Some(&ouverte.fiche.lieu);
        Some((ouverte.fiche.clone(), recreer))
    })?;
    retirer_le_renvoi(numero);
    Some((copies.copie(numero, &fiche), fiche, recreer))
}

/// La copie part ; elle contenait `empreinte` juste avant.
pub fn noter_l_envoi(numero: u64, empreinte: Empreinte) {
    OUVERTS.with_borrow_mut(|registre| {
        if let Some(ouverte) = registre.copies.get_mut(&numero) {
            ouverte.envoyee = Some(empreinte);
        }
    });
}

/// Ce que son dernier envoi portait.
pub fn envoyee(numero: u64) -> Option<Empreinte> {
    OUVERTS.with_borrow(|registre| registre.copies.get(&numero)?.envoyee.clone())
}

/// Le renvoi est fini. Pas fait, la copie, toujours modifiée, se propose de nouveau.
pub fn finir_un_renvoi(numero: u64, fin: FinDuRenvoi) {
    let renommee = OUVERTS.with_borrow_mut(|registre| {
        let Some(ouverte) = registre.copies.get_mut(&numero) else {
            return false;
        };
        ouverte.part = false;
        let renommages = std::mem::take(&mut ouverte.renommages);
        let mut renommee = false;
        match fin {
            FinDuRenvoi::Fait(mut fiche) => {
                renommee = suivre(&mut fiche, &renommages);
                ouverte.fiche = fiche;
                ouverte.vue = Vue::Intacte;
            }
            // Il n'est plus à son ancien lieu, ce qui ne dit rien du nouveau.
            FinDuRenvoi::Disparu if ouverte.deplacee => ouverte.raison = Some(DEPLACEE.to_owned()),
            FinDuRenvoi::Rate(Some(raison)) if ouverte.deplacee => {
                ouverte.raison = Some(format!("{raison} {DEPLACEE}"));
            }
            FinDuRenvoi::Rate(raison) => ouverte.raison = raison,
            FinDuRenvoi::Disparu => ouverte.disparu = Some(ouverte.fiche.lieu.clone()),
        }
        // Enregistrée de nouveau pendant l'envoi, elle se reproposera.
        if let Some(veille) = &registre.veille {
            veille.ordonner(Ordre::Regarder(numero));
        }
        renommee
    });
    if renommee {
        reecrire(numero);
    }
    proposer(numero);
}

/// Le ménage du lancement n'est pas fini : ce qui l'attend n'a pas encore toutes les copies.
static MENAGE: Mutex<bool> = Mutex::new(false);
static MENAGE_FINI: Condvar = Condvar::new();

/// Lâché, le ménage est fini, quoi qu'il lui soit arrivé.
struct EnMenage;

impl EnMenage {
    fn commencer() -> Self {
        *MENAGE.lock().unwrap_or_else(PoisonError::into_inner) = true;
        Self
    }
}

impl Drop for EnMenage {
    fn drop(&mut self) {
        *MENAGE.lock().unwrap_or_else(PoisonError::into_inner) = false;
        MENAGE_FINI.notify_all();
    }
}

/// Attend que les copies gardées du lancement précédent soient au registre, ou en route vers lui. Jamais sur le fil de l'interface.
pub fn attendre_le_menage() {
    let en_cours = MENAGE.lock().unwrap_or_else(PoisonError::into_inner);
    drop(
        MENAGE_FINI
            .wait_while(en_cours, |en_cours| *en_cours)
            .unwrap_or_else(PoisonError::into_inner),
    );
}

/// Au lancement, hors du fil de l'interface : le ménage, puis la veille de ce qui reste. L'avis d'une copie modifiée attend la première
/// fenêtre. Seule l'`instance` y touche.
pub fn reprendre(instance: bool) {
    let Some(copies) = Copies::du_fil().filter(|_| instance) else {
        return;
    };
    let en_menage = EnMenage::commencer();
    let travail = move || {
        // Lâché après l'envoi au fil de l'interface, qui passe dans l'ordre.
        let _en_menage = en_menage;
        let Reste { suivies, inconnus } = copies.faire_le_menage(Moment {
            session: ouverture_de_session(),
            maintenant: maintenant(),
        });
        if suivies.is_empty() && inconnus.is_empty() {
            return;
        }
        journal::info(format_args!(
            "Copies de fichiers d'ailleurs : {} suivie(s), {} octets ; {} dossier(s) inconnu(s)",
            suivies.len(),
            copies.octets(&suivies),
            inconnus.len()
        ));
        sur_la_boucle(
            || "les copies gardées d'un lancement précédent",
            move || {
                for (numero, fiche) in suivies {
                    inscrire(numero, fiche);
                }
                match &inconnus[..] {
                    [] => {}
                    [seul] => dire_les_restes(seul.clone()),
                    _ => dire_les_restes(copies.racine().to_owned()),
                }
            },
        );
    };
    if let Err(e) = ouvriers::lancer("recif-menage-copies", travail) {
        signaler(format_args!(
            "Le ménage des copies ouvertes n'a pas pu se faire : {e}"
        ));
    }
}

/// Récif se ferme et se rouvre.
#[cfg(test)]
pub fn tout_oublier() {
    if let Some(copies) = Copies::du_fil() {
        copies.oublier_ce_recif();
    }
    OUVERTS.take();
}

#[cfg(test)]
mod tests;
