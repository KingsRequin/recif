//! La recherche des doublons d'un dossier et de ses sous-dossiers : le parcours, puis les lectures, une à la fois par
//! disque (R1723, R1724). Le plus lourd à gagner se lit d'abord, les fichiers creux en dernier.
//!
//! La taille du parcours est celle que son dossier retient. Pour un fichier à plusieurs noms, Windows ne la tient à
//! jour que sous le nom qui a servi à l'écrire : un autre nom peut en garder une ancienne. Il se compare alors aux
//! mauvais fichiers, se compte parmi ceux qui ont changé, et un doublon peut manquer (ou, si cette ancienne taille est
//! zéro ou celle de personne, manquer sans être compté). Jamais de faux doublon : la taille se relit sur le fichier.
//!
//! Ce qui est trouvé servira à jeter des fichiers : au moindre doute (un fichier change, ne se lit pas jusqu'au bout,
//! ou son disque ne dit pas si c'est le même qu'un autre), il n'est le doublon de personne.

mod envoi;
mod fichiers;
pub mod rangement;
pub mod relecture;
mod releve;

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use recif_core::apercu::Jeton;
use recif_core::doublons::Groupe;
use recif_core::noms::windows_le_corrige;
use recif_sys::contenu::{self, PasLu, Saut};
use recif_sys::liste::{ErreurListe, chemin_etendu};

use super::{Retour, erreur_de_lancement, lancer};
use crate::incidents::signaler;
use crate::journal;
use envoi::Envoi;
use fichiers::{Fichier, Fichiers};
use releve::{Candidat, Releve, par_taille, relever};

/// Deux fichiers de même taille se comparent d'abord sur ce début (R1723).
const DEBUT: u64 = 64 * 1024;

/// Ce que le parcours peut prendre de mémoire, noms et table des tailles : un million et quart de fichiers environ.
/// Au-delà, la recherche porte sur ceux déjà vus, et le dit. S'y ajoutent les fichiers de la taille qui se compare, et
/// les groupes trouvés.
const MEMOIRE: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct DemandeDeDoublons {
    /// L'utilisateur l'a choisi : son disque se réveille.
    pub dossier: PathBuf,
    /// Ce que la liste montre : un fichier caché qu'elle ne montre pas ne se cherche pas.
    pub voir_caches: bool,
    /// Périmé, la recherche s'arrête et ne dit plus rien.
    pub jeton: Jeton,
}

/// Ce que dit une recherche, dans cet ordre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesDoublons {
    /// Le parcours : tant de fichiers vus.
    Parcours { fichiers: usize },
    /// Les lectures : tant d'octets réglés, lus ou qu'il n'y a plus à lire, sur `total`.
    Lecture { faits: u64, total: u64 },
    /// Des groupes trouvés, au plus [`envoi::LOT`].
    Trouves(Vec<Groupe>),
    /// La fin ; une erreur si le dossier choisi ne se lit pas.
    Fin(Result<Bilan, ErreurListe>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bilan {
    /// Tous les fichiers vus.
    pub fichiers: usize,
    pub sautes: Sautes,
    /// Trop de fichiers pour la mémoire permise : les derniers n'ont pas été cherchés.
    pub incomplet: bool,
}

/// Ce qui n'a pas été cherché, et pourquoi. Les fichiers vides n'y sont pas : ils n'ont rien à gagner.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sautes {
    /// Des fichiers dont le contenu est dans le nuage.
    pub nuage: usize,
    /// Des fichiers qui ne se sont pas laissé lire.
    pub illisibles: usize,
    /// Des fichiers qui ont changé pendant la recherche.
    pub changes: usize,
    /// Des fichiers dont leur disque ne dit pas s'ils sont, ou non, le même qu'un autre.
    pub sans_numero: usize,
    /// Des noms que Windows corrige (« a. », qu'il lit « a ») : les jeter pourrait en jeter un autre.
    pub corriges: usize,
    /// Des éléments protégés de Windows (cachés et système), que la liste ne montre jamais.
    pub proteges: usize,
    /// Des fichiers et des dossiers cachés, que la liste ne montre pas.
    pub caches: usize,
    /// Des dossiers techniques (`AppData`, `node_modules`, `Windows`…).
    pub dossiers_techniques: usize,
    /// Des dossiers que Windows n'a pas laissé lire en entier.
    pub dossiers_illisibles: usize,
}

impl Sautes {
    fn ajouter(&mut self, saut: Saut, noms: usize) {
        match saut {
            Saut::Nuage => self.nuage += noms,
            // Le parcours n'en rend pas : il l'est devenu depuis.
            Saut::Lien => self.changes += noms,
            Saut::DisqueArrete | Saut::Illisible => self.illisibles += noms,
        }
    }
}

/// Cherche sur un ouvrier, en fond. La fin vient toujours, sauf si la demande se périme ; `retour` est appelé sur
/// l'ouvrier.
pub fn chercher(demande: DemandeDeDoublons, retour: Retour<DesDoublons>) {
    let ouvrier = {
        let retour = Retour::clone(&retour);
        move || {
            let _en_fond = contenu::en_fond();
            let menee = catch_unwind(AssertUnwindSafe(|| {
                // La règle des dossiers techniques vaut pour le vrai chemin, comme pour la recherche.
                let reel = fs::canonicalize(chemin_etendu(&demande.dossier));
                let reel = reel.as_deref().unwrap_or(&demande.dossier);
                mener(&demande, reel, MEMOIRE, &|dit| retour(dit));
            }));
            if menee.is_err() && !demande.jeton.perime() {
                signaler("Doublons : panique, la recherche s'arrête");
                retour(DesDoublons::Fin(Err(ErreurListe::Interne)));
            }
        }
    };
    if let Err(e) = lancer("recif-doublons", ouvrier) {
        retour(DesDoublons::Fin(Err(erreur_de_lancement(&e))));
    }
}

/// La recherche entière, sur ce fil. `reel` est le vrai chemin de son dossier ; les noms retenus ne prennent pas plus
/// de `memoire`.
fn mener(demande: &DemandeDeDoublons, reel: &Path, memoire: usize, rendre: &dyn Fn(DesDoublons)) {
    let debut = Instant::now();
    let mut envoi = Envoi::nouveau(&demande.jeton, rendre);
    let releve = match relever(demande, reel, memoire, &mut envoi) {
        Ok(releve) => releve,
        Err(e) => return envoi.dire(DesDoublons::Fin(Err(e))),
    };
    let Releve {
        mut candidats,
        fichiers,
        sautes,
        incomplet,
    } = releve;
    if envoi.perime() {
        return;
    }
    let mut tailles = par_taille(&mut candidats);
    let octets = |noms: &[Candidat], nombre: usize| noms[0].taille.saturating_mul(nombre as u64);
    tailles.sort_by_key(|noms| Reverse(octets(noms, noms.len() - 1)));
    envoi.total = (tailles.iter()).fold(0, |total, noms| {
        total.saturating_add(octets(noms, noms.len()))
    });
    let mut lectures = Lectures {
        demande,
        envoi,
        sautes,
    };
    let mut creuses = Vec::new();
    for noms in tailles {
        match lectures.une_taille(noms, false) {
            Ok(Issue::Faite) => {}
            Ok(Issue::Creuse) => creuses.push(noms),
            Err(Arretee) => return,
        }
    }
    for noms in creuses {
        if lectures.une_taille(noms, true).is_err() {
            return;
        }
    }
    let Lectures {
        mut envoi, sautes, ..
    } = lectures;
    envoi.finir();
    journal::info(format_args!(
        "Doublons : {fichiers} fichiers vus, {} groupes, {} ms",
        envoi.trouves,
        debut.elapsed().as_millis()
    ));
    envoi.dire(DesDoublons::Fin(Ok(Bilan {
        fichiers,
        sautes,
        incomplet,
    })));
}

/// Plus personne n'attend la recherche.
struct Arretee;

/// Ce qu'est devenue une taille.
enum Issue {
    Faite,
    /// Rien n'en a été lu : elle prend bien moins de place qu'elle n'en dit, elle se lira après les autres.
    Creuse,
}

/// Vrai si ces fichiers, creux ou compressés, prennent moins du quart de leur taille. Les petits se lisent vite.
fn creux(taille: u64, fichiers: &[Fichier]) -> bool {
    let place = (fichiers.iter()).fold(0, |place: u64, f| place.saturating_add(f.etat.place));
    taille > DEBUT && place < taille.saturating_mul(fichiers.len() as u64) / 4
}

/// Les lectures d'une recherche, une taille après l'autre.
struct Lectures<'a> {
    demande: &'a DemandeDeDoublons,
    envoi: Envoi<'a>,
    sautes: Sautes,
}

impl Lectures<'_> {
    /// Cherche les doublons parmi `noms`, tous de la même taille : quels sont les fichiers, lesquels ont le même
    /// début, puis lesquels sont pareils jusqu'au bout. Des fichiers creux se remettent à plus tard, sauf `au_bout`.
    fn une_taille(&mut self, noms: &[Candidat], au_bout: bool) -> Result<Issue, Arretee> {
        let taille = noms[0].taille;
        let sautes = self.sautes;
        let mut fichiers = Fichiers::default();
        for candidat in noms {
            if self.envoi.perime() {
                return Err(Arretee);
            }
            let chemin = self.demande.dossier.join(&*candidat.nom);
            // Il se lirait à la lettre, mais se jetterait par un chemin que Windows corrige : un autre fichier.
            if windows_le_corrige(&chemin) {
                self.sautes.corriges += 1;
                continue;
            }
            let route = contenu::sans_lien(&self.demande.dossier, &chemin);
            match route.and_then(|()| contenu::etat(&chemin)) {
                Ok(etat) if etat.taille == taille => {
                    fichiers.ajouter(chemin, etat, &mut self.sautes)
                }
                Ok(_) => self.sautes.changes += 1,
                Err(saut) => self.sautes.ajouter(saut, 1),
            }
            self.envoi.lecture(0);
        }
        let fichiers = fichiers.finir(&mut self.sautes);
        if !au_bout && fichiers.len() > 1 && creux(taille, &fichiers) {
            // Ils seront regardés de nouveau : ce qui se saute se comptera alors.
            self.sautes = sautes;
            return Ok(Issue::Creuse);
        }
        // Un seul nom de chaque fichier se lira.
        self.regler(taille, noms.len() - fichiers.len());
        if fichiers.len() < 2 {
            self.regler(taille, fichiers.len());
            return Ok(Issue::Faite);
        }
        for pareils in self.par_empreinte(taille, fichiers, DEBUT)? {
            if taille <= DEBUT {
                self.trouver(taille, pareils);
                continue;
            }
            for pareils in self.par_empreinte(taille, pareils, taille)? {
                self.trouver(taille, pareils);
            }
        }
        Ok(Issue::Faite)
    }

    /// Range par contenu de leurs `jusqu_a` premiers octets des fichiers de cette taille. Ceux qui sont seuls à
    /// l'avoir, et ceux qui n'ont pas pu se lire, n'y sont plus.
    fn par_empreinte(
        &mut self,
        taille: u64,
        fichiers: Vec<Fichier>,
        jusqu_a: u64,
    ) -> Result<Vec<Vec<Fichier>>, Arretee> {
        let en_entier = jusqu_a >= taille;
        let mut paquets: Vec<Vec<Fichier>> = Vec::new();
        let mut par_somme = HashMap::new();
        for fichier in fichiers {
            let chemin = &fichier.chemins[0];
            let route = contenu::sans_lien(&self.demande.dossier, chemin).map_err(PasLu::from);
            let mut lus = 0;
            let mut avance = |octets| {
                lus += octets;
                self.envoi.lecture(if en_entier { lus } else { 0 });
            };
            let jeton = &self.demande.jeton;
            let lue =
                route.and_then(|()| contenu::empreinte_suivie(chemin, jusqu_a, jeton, &mut avance));
            let lue = lue.and_then(|lue| match lue.etat == fichier.etat {
                true => Ok(lue.somme),
                false => Err(PasLu::Change),
            });
            if en_entier || lue.is_err() {
                self.regler(taille, 1);
            }
            match lue {
                Ok(somme) => {
                    let paquet = *par_somme.entry(somme).or_insert(paquets.len());
                    if paquet == paquets.len() {
                        paquets.push(Vec::new());
                    }
                    paquets[paquet].push(fichier);
                }
                Err(PasLu::Arrete) => return Err(Arretee),
                Err(PasLu::Change) => self.sautes.changes += fichier.chemins.len(),
                Err(PasLu::Saute(saut)) => self.sautes.ajouter(saut, fichier.chemins.len()),
            }
        }
        let avant = paquets.len();
        paquets.retain(|paquet| paquet.len() > 1);
        if !en_entier {
            self.regler(taille, avant - paquets.len());
        }
        Ok(paquets)
    }

    fn trouver(&mut self, taille: u64, pareils: Vec<Fichier>) {
        let exemplaires = pareils.into_iter().map(Fichier::exemplaire).collect();
        if let Some(groupe) = Groupe::nouveau(taille, exemplaires) {
            self.envoi.trouve(groupe);
        }
    }

    /// De ces fichiers, il n'y a plus rien à lire.
    fn regler(&mut self, taille: u64, fichiers: usize) {
        let octets = taille.saturating_mul(fichiers as u64);
        self.envoi.faits = self.envoi.faits.saturating_add(octets);
    }
}

#[cfg(test)]
mod tests;
