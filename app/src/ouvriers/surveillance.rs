//! La surveillance d'un dossier montré : armée sur l'ouvrier de sa lecture, gardée par son
//! panneau ([`Garde`]), et ce qu'elle note au journal.

use std::collections::{BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use recif_core::entree::Entree;
use recif_sys::liste::{lire_entree, lire_entree_a_plat};
use recif_sys::operations::est_un_provisoire;
use recif_sys::surveillance::{
    Changement, Identite, ParentsRetenus, SuiviDuChemin, Surveillant, surveiller,
};

use super::lecture::{DemandeLecture, Lecture};
use super::{Retour, lancer};
use crate::journal;

/// La surveillance d'un dossier, gardée par son panneau. Le `Drop` d'un [`Surveillant`] attend
/// la fin de son fil (et d'un rappel en cours) : la lâcher ne bloque jamais le fil de
/// l'interface, elle part sur un ouvrier (R14). Lâchée, elle se tait aussitôt : son rappel ne
/// remet plus rien, même avant la fin de son fil.
pub struct Garde {
    surveillant: Option<Box<Surveillant>>,
    /// Vrai tant que le panneau la garde ; son rappel le lit avant chaque envoi.
    ecoutee: Arc<AtomicBool>,
    retient_les_parents: bool,
}

impl Drop for Garde {
    fn drop(&mut self) {
        self.ecoutee.store(false, Ordering::Relaxed);
        if let Some(surveillant) = self.surveillant.take() {
            // Si le fil ne peut pas naître, le surveillant est lâché ici : rien de mieux à faire.
            let _ = lancer("recif-fin-surveillance", move || drop(surveillant));
        }
    }
}

impl Garde {
    /// Le chemin réel du dossier surveillé, lu à l'ouverture de sa poignée.
    pub fn chemin_reel(&self) -> Option<&Path> {
        self.surveillant.as_ref()?.chemin_reel()
    }

    /// L'identité du dossier surveillé, lue à l'ouverture de sa poignée.
    pub fn identite(&self) -> Option<Identite> {
        self.surveillant.as_ref()?.identite()
    }

    /// Fait relire le chemin réel du dossier par le fil de la surveillance, sans l'attendre.
    pub fn verifier_chemin(&self) {
        if let Some(surveillant) = &self.surveillant {
            surveillant.verifier_chemin();
        }
    }

    /// Comme [`Garde::verifier_chemin`], mais une réponse viendra : le nouveau chemin, ou un
    /// `ARelire` (voir [`Surveillant::confirmer_chemin`]).
    pub fn confirmer_chemin(&self) {
        if let Some(surveillant) = &self.surveillant {
            surveillant.confirmer_chemin();
        }
    }

    /// Vrai si les parents du dossier ne se renomment pas tant qu'elle vit : son volume, un partage par exemple, ne prend
    /// pas le verrou qui les libère.
    pub fn retient_les_parents(&self) -> bool {
        self.retient_les_parents
    }

    /// Comme sur un partage.
    #[cfg(test)]
    pub fn retenir_les_parents(&mut self) {
        self.retient_les_parents = true;
    }

    /// Vrai tant que la surveillance ne s'est pas arrêtée d'elle-même : d'autres salves
    /// peuvent venir (voir [`Surveillant::arretee`]).
    pub fn vivante(&self) -> bool {
        self.surveillant.as_ref().is_some_and(|s| !s.arretee())
    }
}

impl fmt::Debug for Garde {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Garde")
    }
}

/// Arme la surveillance du dossier demandé et la remet au panneau. Son rappel ne fait que relire
/// les noms signalés et poster (R13) : il n'attend jamais le fil de l'interface, dont le `Drop`
/// d'un surveillant peut attendre la fin. Ses salves portent la génération de la demande, et
/// se taisent quand le panneau lâche sa garde. Rend le temps de l'inscription aux annonces du
/// volume, ou l'erreur de Windows si le dossier ne peut pas être surveillé.
pub(super) fn armer_surveillance(
    demande: &DemandeLecture,
    courante: &Arc<AtomicU64>,
    retour: &Retour<Lecture>,
) -> io::Result<Duration> {
    let generation = demande.generation;
    let (voir_caches, a_plat) = (demande.voir_caches, demande.a_plat);
    let dossier = demande.chemin.clone();
    let ecoutee = Arc::new(AtomicBool::new(true));
    let rappel = {
        let ecoutee = Arc::clone(&ecoutee);
        let retour = Arc::clone(retour);
        let dossier = dossier.clone();
        move |changements: Vec<Changement>| {
            if !ecoutee.load(Ordering::Relaxed) {
                return;
            }
            let changements = sans_les_provisoires(changements);
            if changements.is_empty() {
                return;
            }
            let encore = || ecoutee.load(Ordering::Relaxed);
            let salve = relire_la_salve(changements, encore, |nom| {
                if a_plat {
                    lire_entree_a_plat(&dossier, nom, voir_caches)
                } else {
                    lire_entree(&dossier.join(nom), voir_caches)
                }
            });
            let Some((changements, lus)) = salve else {
                return;
            };
            retour(Lecture::Changements {
                generation,
                changements,
                lus,
            });
        }
    };
    let surveillant = surveiller(&dossier, a_plat, Box::new(rappel))?;
    let inscrite_en = surveillant.inscrite_en();
    noter_le_suivi_du_chemin(&dossier, surveillant.suivi_du_chemin());
    noter_les_parents_retenus(&dossier, surveillant.parents_retenus());
    let retenus = surveillant.parents_retenus();
    let retient_les_parents = retenus.is_some_and(|retenus| retenus.volume_sans_verrou);
    // Périmée avant même d'être remise : elle s'arrête ici, sur l'ouvrier.
    if courante.load(Ordering::Relaxed) == generation {
        retour(Lecture::Surveillance {
            generation,
            garde: Garde {
                surveillant: Some(Box::new(surveillant)),
                ecoutee,
                retient_les_parents,
            },
        });
    }
    Ok(inscrite_en)
}

/// `changements`, sans ce qui se passe dans le dossier provisoire d'une archive : rien n'en est montré.
fn sans_les_provisoires(changements: Vec<Changement>) -> Vec<Changement> {
    let provisoire = |nom: &OsStr| Path::new(nom).iter().any(est_un_provisoire);
    let dans_un_provisoire = |nom: &OsStr| {
        (Path::new(nom).parent()).is_some_and(|dossier| provisoire(dossier.as_os_str()))
    };
    let garder = |changement| match changement {
        Changement::Ajoute(ref nom) | Changement::Modifie(ref nom) => {
            (!provisoire(nom)).then_some(changement)
        }
        Changement::Renomme { ancien, nouveau } => {
            match (provisoire(&ancien), provisoire(&nouveau)) {
                (true, true) => None,
                (true, false) => Some(Changement::Ajoute(nouveau)),
                (false, true) => Some(Changement::Supprime(ancien)),
                (false, false) => Some(Changement::Renomme { ancien, nouveau }),
            }
        }
        // Montré malgré tout, un provisoire doit pouvoir disparaître ; pas un à un, tout ce qu'il contenait.
        Changement::Supprime(ref nom) => (!dans_un_provisoire(nom)).then_some(changement),
        Changement::ARelire | Changement::Deplace(_) => Some(changement),
    };
    changements.into_iter().filter_map(garder).collect()
}

/// Au journal, un dossier dont la surveillance ne suit pas le chemin : Windows ne le lit pas
/// sur sa poignée (R237, R238).
fn noter_le_suivi_du_chemin(dossier: &Path, suivi: SuiviDuChemin) {
    let manque = match suivi {
        SuiviDuChemin::Complet => return,
        SuiviDuChemin::CorbeilleSeule => {
            "ses déplacements ne seront pas suivis, seulement son départ à la corbeille"
        }
        SuiviDuChemin::Aucun => "ni ses déplacements ni son départ à la corbeille ne seront suivis",
    };
    journal::info(format_args!(
        "{} : Windows ne rend pas son chemin réel, {manque}",
        journal::dossier(dossier)
    ));
}

/// Au journal, le verrou qui laisse renommer les parents d'un dossier surveillé, refusé par
/// Windows (R232, R246) : une fois par volume quand le volume ne le prend pas en charge (un
/// partage réseau, peut-être FAT ou exFAT), une fois par volume et par raison quand le refus
/// peut ne valoir que cette fois : un onglet ouvert des jours ne remplit pas le journal.
fn noter_les_parents_retenus(dossier: &Path, retenus: Option<&ParentsRetenus>) {
    static DITS: Mutex<BTreeSet<(String, Option<String>)>> = Mutex::new(BTreeSet::new());
    let Some(retenus) = retenus else {
        return;
    };
    if !pas_encore_dit(
        &mut DITS.lock().unwrap_or_else(PoisonError::into_inner),
        retenus,
    ) {
        return;
    }
    if !retenus.volume_sans_verrou {
        journal::info(format_args!(
            "{} : Windows a refusé cette fois le verrou qui laisse renommer ses parents ({}) ; \
             Récif le redemande, et d'ici là ils ne se renomment, ne se déplacent ni ne vont à \
             la corbeille (dit une fois par volume et par raison)",
            journal::dossier(dossier),
            retenus.raison,
        ));
    } else {
        journal::info(format_args!(
            "{} : le volume {} refuse le verrou qui laisse renommer les parents d'un dossier \
             montré ({}) ; un autre programme ne peut ni les renommer, ni les déplacer, ni les jeter tant \
             que Récif montre un de leurs dossiers (dit une fois par volume)",
            journal::dossier(dossier),
            retenus.racine.display(),
            retenus.raison,
        ));
    }
}

/// Vrai si ce refus n'a pas encore été dit, et le retient dans `dits` : la racine du volume,
/// dont Windows ignore la casse, avec la raison d'un refus qui peut ne valoir que cette fois.
fn pas_encore_dit(dits: &mut BTreeSet<(String, Option<String>)>, retenus: &ParentsRetenus) -> bool {
    let volume = retenus.racine.to_string_lossy().to_lowercase();
    let raison = (!retenus.volume_sans_verrou).then(|| retenus.raison.clone());
    dits.insert((volume, raison))
}

/// `changements`, et l'entrée actuelle, rendue par `lire`, de chaque nom ajouté, modifié ou renommé ; rien quand tout est à
/// relire, ni quand le dossier a changé de chemin (le panneau le relit sous le nouveau). Au premier nom qui ne se lit pas (un
/// partage muet), la salve s'arrête là et tout est à relire : aucun n'a disparu pour autant, et chaque suivant
/// attendrait autant. `None` si personne ne l'écoute plus.
fn relire_la_salve(
    mut changements: Vec<Changement>,
    encore: impl Fn() -> bool,
    lire: impl Fn(&OsStr) -> io::Result<Option<Entree>>,
) -> Option<(Vec<Changement>, HashMap<OsString, Entree>)> {
    let mut lus = HashMap::new();
    if changements
        .iter()
        .any(|c| matches!(c, Changement::ARelire | Changement::Deplace(_)))
    {
        return Some((changements, lus));
    }
    let mut sans_reponse = false;
    for changement in &changements {
        let nom = match changement {
            Changement::Ajoute(nom) | Changement::Modifie(nom) => nom,
            Changement::Renomme { nouveau, .. } => nouveau,
            Changement::Supprime(_) | Changement::ARelire | Changement::Deplace(_) => continue,
        };
        if lus.contains_key(nom) {
            continue;
        }
        if !encore() {
            return None;
        }
        match lire(nom) {
            Ok(Some(entree)) => drop(lus.insert(nom.clone(), entree)),
            Ok(None) => {}
            Err(_) => {
                sans_reponse = true;
                break;
            }
        }
    }
    if sans_reponse {
        changements.push(Changement::ARelire);
        lus.clear();
    }
    Some((changements, lus))
}

#[cfg(test)]
mod tests {
    use super::*;
    use recif_sys::patience::Muet;
    use std::cell::Cell;
    use std::path::PathBuf;

    fn retenus(racine: &str, volume_sans_verrou: bool, raison: &str) -> ParentsRetenus {
        ParentsRetenus {
            racine: PathBuf::from(racine),
            volume_sans_verrou,
            raison: raison.to_owned(),
        }
    }

    fn modifies(noms: &[&str]) -> Vec<Changement> {
        let modifie = |nom: &&str| Changement::Modifie(OsString::from(nom));
        noms.iter().map(modifie).collect()
    }

    #[test]
    fn un_silence_n_est_pas_une_disparition() {
        let demandes = Cell::new(0);
        let lire = |nom: &OsStr| {
            demandes.set(demandes.get() + 1);
            match nom.to_str() {
                Some("lu") => Ok(Some(Entree::default())),
                Some("parti") => Ok(None),
                _ => Err(Muet.into()),
            }
        };
        let (dits, lus) = relire_la_salve(modifies(&["lu", "parti"]), || true, lire).unwrap();
        assert_eq!(dits, modifies(&["lu", "parti"]));
        assert_eq!(lus.into_keys().collect::<Vec<_>>(), ["lu"]);

        demandes.set(0);
        let salve = modifies(&["lu", "muet", "autre", "encore"]);
        let (dits, lus) = relire_la_salve(salve, || true, lire).unwrap();
        assert_eq!(dits.last(), Some(&Changement::ARelire));
        assert!(lus.is_empty());
        assert_eq!(demandes.get(), 2, "les suivants attendraient autant");
    }

    #[test]
    fn une_salve_que_plus_personne_n_ecoute_s_arrete() {
        let restants = Cell::new(2);
        let lire = |_: &OsStr| {
            restants.set(restants.get() - 1);
            Ok(None)
        };
        let salve = modifies(&["a", "b", "c", "d"]);
        assert_eq!(relire_la_salve(salve, || restants.get() > 0, lire), None);
        assert_eq!(restants.get(), 0);
    }

    #[test]
    fn un_provisoire_ne_fait_rien_relire() {
        let p = format!("~recif-{}", "0a".repeat(16));
        let dedans = |suite: &str| OsString::from(format!(r"{p}\{suite}"));
        let nom = |nom: &str| OsString::from(nom);
        let changements = vec![
            Changement::Ajoute(nom(&p)),
            Changement::Modifie(dedans(r"contenu\a.txt")),
            Changement::Renomme {
                ancien: dedans("a"),
                nouveau: dedans("b"),
            },
        ];
        assert_eq!(sans_les_provisoires(changements), []);
        // Montré malgré tout, il peut disparaître.
        let parti = vec![Changement::Supprime(nom(&p))];
        assert_eq!(sans_les_provisoires(parti.clone()), parti);
        let au_fond = vec![Changement::Supprime(OsString::from(format!(r"d\{p}")))];
        assert_eq!(sans_les_provisoires(au_fond.clone()), au_fond);
        // Pas les milliers d'éléments qu'il contenait.
        let contenu = vec![
            Changement::Supprime(dedans("contenu")),
            Changement::Supprime(dedans(r"contenu\x")),
        ];
        assert_eq!(sans_les_provisoires(contenu), []);
        let changements = vec![
            Changement::Renomme {
                ancien: dedans("contenu"),
                nouveau: nom("photos"),
            },
            Changement::Renomme {
                ancien: nom("a"),
                nouveau: dedans("a"),
            },
            Changement::Ajoute(nom("~recif-notes")),
            Changement::ARelire,
        ];
        let gardes = [
            Changement::Ajoute(nom("photos")),
            Changement::Supprime(nom("a")),
            Changement::Ajoute(nom("~recif-notes")),
            Changement::ARelire,
        ];
        assert_eq!(sans_les_provisoires(changements), gardes);
    }

    #[test]
    fn un_refus_n_est_dit_qu_une_fois_par_volume_et_par_raison() {
        let mut dits = BTreeSet::new();
        // Un refus de cette fois : une fois par racine et par raison, dans toute casse.
        assert!(pas_encore_dit(
            &mut dits,
            &retenus(r"C:\", false, "Accès refusé")
        ));
        assert!(!pas_encore_dit(
            &mut dits,
            &retenus(r"c:\", false, "Accès refusé")
        ));
        assert!(pas_encore_dit(
            &mut dits,
            &retenus(r"C:\", false, "Opération en cours")
        ));
        assert!(pas_encore_dit(
            &mut dits,
            &retenus(r"D:\", false, "Accès refusé")
        ));
        // Un volume sans verrou : une fois par racine, quelle que soit la raison.
        assert!(pas_encore_dit(
            &mut dits,
            &retenus(r"\\serveur\partage\", true, "Fonction incorrecte")
        ));
        assert!(!pas_encore_dit(
            &mut dits,
            &retenus(r"\\SERVEUR\partage\", true, "Paramètre incorrect")
        ));
        // Le refus de cette fois sur C: ne vaut pas le volume sans verrou.
        assert!(pas_encore_dit(
            &mut dits,
            &retenus(r"C:\", true, "Accès refusé")
        ));
    }
}
