//! L'écriture dans le provisoire de ce qu'un hôte envoie, fichier par fichier, chacun vérifié (R2214).

use std::fs::{self, File};
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, SystemTime};

use recif_core::apercu::Jeton;
use recif_core::distant::{CheminDistant, Defaut, Original, Panne};
use recif_core::extraction::est_un_nom;
use recif_core::noms::Distincts;
use recif_distant::Lointain;
use recif_sys::operations::Attente;

use super::super::archives::suivi::{Arret, Suivi};
use super::arbre::{Arbre, Quoi};
use super::forcage::{AForcer, OUVRIR_UN_DOSSIER};

/// Un fichier que l'hôte dit vide et qui ne l'est pas (`/proc`, `/sys`) : rien ne dirait s'il est arrivé en entier.
const TAILLE_TUE: &str = "Ce lieu ne dit pas sa vraie taille.";
pub(super) const ECRITURE_REFUSEE: &str = "L'écriture a été refusée par Windows.";
const TOUCHE: &str = "Un autre programme y a touché avant son arrivée.";
const TENU: &str = "Un autre programme y tient un fichier abîmé.";
/// `FILE_WRITE_ATTRIBUTES`.
const ECRIRE_LES_ATTRIBUTS: u32 = 0x100;

/// Un autre programme, un antivirus sans doute, l'a retiré de ce qui venait de s'écrire.
pub(super) const RETIRE: &str = "Il a disparu avant d'arriver, retiré par un autre programme.";
const SANS_DATE: &str = "Copié, mais Windows a refusé sa date de modification.";

/// L'échec d'un élément.
pub(super) enum Echec {
    /// Rien ne peut plus arriver.
    DeTout(Arret),
    /// Les autres continuent.
    DeLui(&'static str),
}

impl Echec {
    /// `dossier` : celui sans lequel rien ne peut arriver.
    pub fn en_ecrivant(e: &io::Error, dossier: &Path) -> Self {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
                Self::DeTout(Arret::en_ecrivant(e))
            }
            io::ErrorKind::NotFound if dossier.is_dir() => Self::DeLui(RETIRE),
            io::ErrorKind::NotFound => Self::DeTout(Arret::en_ecrivant(e)),
            _ => Self::DeLui(ECRITURE_REFUSEE),
        }
    }
}

/// L'écriture d'un arbre dans le dossier provisoire.
pub(super) struct Copie<'a, 'b> {
    pub de: &'a CheminDistant,
    pub lointain: &'a mut dyn Lointain,
    pub jeton: Jeton,
    pub suivi: Suivi<'b>,
    pub arbre: Arbre,
    /// Le rang de chaque fichier arrivé entier, et ce que l'hôte en a dit à la fin.
    pub vus: Vec<(usize, Original)>,
    /// Ceux qui n'ont pas pu garder leur date.
    pub sans_date: Vec<usize>,
    /// Les fichiers ratés qu'un autre programme tient, et qui n'ont pas pu s'effacer.
    pub restes: Vec<usize>,
    /// Les octets dont le disque a fini ([`Copie::avancer`]).
    pub forces: Arc<AtomicU64>,
}

impl Copie<'_, '_> {
    /// Écrit chaque élément à son tour, et donne chaque fichier, vérifié, à `a_forcer`.
    pub(super) fn ecrire_chacun(
        &mut self,
        contenu: &Path,
        a_forcer: SyncSender<AForcer>,
    ) -> Result<(), Arret> {
        let mut fait = 0_u64;
        for rang in 0..self.arbre.elements.len() {
            self.avancer(fait);
            if self.jeton.perime() {
                return Err(self.suivi.arret());
            }
            let quoi = self.arbre.elements[rang].quoi;
            let perdu = self.arbre.suit_son_dossier(rang);
            match quoi {
                Quoi::Rate => {}
                Quoi::Fichier { taille, .. } if perdu => {
                    fait = fait.saturating_add(taille);
                    self.compter_force(taille);
                }
                Quoi::Dossier { .. } if perdu => {}
                Quoi::Dossier { .. } => {
                    let cree = self.creer(contenu, rang, |chemin| fs::create_dir(chemin));
                    match cree.map_err(|e| Echec::en_ecrivant(&e, contenu)) {
                        Ok(_) => {}
                        Err(Echec::DeTout(arret)) => return Err(arret),
                        Err(Echec::DeLui(pourquoi)) => self.arbre.abandonner(rang, pourquoi),
                    }
                }
                Quoi::Fichier { taille, modifie } => {
                    let attendu = Original {
                        chemin: self.arbre.la_bas(self.de, rang),
                        taille,
                        modifie,
                    };
                    match self.ecrire(contenu, rang, &attendu, fait) {
                        Ok(fichier) => {
                            self.vus.push((rang, attendu));
                            let a_forcer_ici = AForcer {
                                rang,
                                taille,
                                fichier,
                            };
                            self.donner(&a_forcer, a_forcer_ici, fait)?;
                        }
                        Err(Echec::DeTout(arret)) => return Err(arret),
                        Err(Echec::DeLui(pourquoi)) => {
                            self.arbre.abandonner(rang, pourquoi);
                            self.compter_force(taille);
                        }
                    }
                    fait = fait.saturating_add(taille);
                }
            }
            fait = fait.saturating_add(1);
        }
        Ok(())
    }

    /// Ce que l'avancée compte : chaque octet deux fois, reçu puis sur le disque, et un pour chaque élément, même vide.
    pub(super) fn total(&self) -> u64 {
        let elements = self.arbre.elements.len() as u64;
        let octets = self.arbre.octets.saturating_mul(2);
        octets.saturating_add(elements)
    }

    /// Dit l'avancée : `recus`, et ce dont le disque a fini.
    pub(super) fn avancer(&mut self, recus: u64) {
        let fait = recus.saturating_add(self.forces.load(Ordering::Relaxed));
        self.suivi.passer(fait, Some(self.total()));
    }

    fn compter_force(&self, taille: u64) {
        self.forces.fetch_add(taille, Ordering::Relaxed);
    }

    /// Crée l'élément de ce `rang` par `creer`, qui échoue si son nom existe : le nom court d'un voisin (« PROGRA~1 »). Il
    /// prend alors le numéro suivant.
    fn creer<T>(
        &mut self,
        contenu: &Path,
        rang: usize,
        creer: impl Fn(&Path) -> io::Result<T>,
    ) -> io::Result<(PathBuf, T)> {
        let voulu = self.arbre.nom_ici(rang);
        let est_dossier = self.arbre.elements[rang].quoi.est_un_dossier();
        let mut dossier = contenu.to_owned();
        if let Some(parent) = self.arbre.elements[rang].parent {
            dossier.push(self.arbre.ici(parent));
        }
        let mut distincts = Distincts::default();
        loop {
            let nom = distincts.nommer(&voulu, est_dossier);
            let chemin = dossier.join(&nom);
            if !est_un_nom(&nom) || chemin.parent() != Some(&dossier) {
                return Err(io::ErrorKind::InvalidFilename.into());
            }
            match creer(&chemin) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
                Ok(cree) => {
                    if nom != voulu {
                        self.arbre.nommer(rang, nom);
                    }
                    return Ok((chemin, cree));
                }
            }
        }
    }

    /// Écrit un fichier, et le vérifie ; raté, il n'en reste rien. `deja` : ce qui est reçu avant lui.
    fn ecrire(
        &mut self,
        contenu: &Path,
        rang: usize,
        attendu: &Original,
        deja: u64,
    ) -> Result<File, Echec> {
        let (chemin, fichier) = self
            .creer(contenu, rang, |chemin| File::create_new(chemin))
            .map_err(|e| Echec::en_ecrivant(&e, contenu))?;
        let ecrit = self.verser(&fichier, attendu, deja).and_then(|datee| {
            let relu = fs::symlink_metadata(&chemin).is_ok_and(|vu| vu.len() == attendu.taille);
            relu.then_some(datee).ok_or(Echec::DeLui(ECRITURE_REFUSEE))
        });
        if ecrit.is_err() && oter(&chemin).is_err() {
            self.restes.push(rang);
        }
        if !ecrit? {
            self.sans_date.push(rang);
        }
        Ok(fichier)
    }

    /// Verse dans `fichier` les octets de `attendu`, qui doit être le même, taille et date, avant et après. Rend faux si le disque
    /// a refusé sa date.
    fn verser(&mut self, mut fichier: &File, attendu: &Original, deja: u64) -> Result<bool, Echec> {
        let taille = attendu.taille;
        let total = self.total();
        let (suivi, forces) = (&mut self.suivi, &self.forces);
        let mut ecrits = 0;
        let mut deborde = false;
        let mut refus = None;
        // Un octet de plus que prévu suffit à savoir qu'il a grossi ; un hôte menteur n'en envoie pas sans fin.
        let au_plus = taille.saturating_add(1);
        let lus = (self.lointain).lire(&attendu.chemin, Some(au_plus), &self.jeton, &mut |bloc| {
            let octets = bloc.len() as u64;
            deborde = octets > taille - ecrits;
            if deborde {
                return ControlFlow::Break(());
            }
            if let Err(e) = fichier.write_all(bloc) {
                refus = Some(e);
                return ControlFlow::Break(());
            }
            ecrits += octets;
            let recus = deja.saturating_add(ecrits);
            suivi.passer(
                recus.saturating_add(forces.load(Ordering::Relaxed)),
                Some(total),
            );
            ControlFlow::Continue(())
        });
        if let Some(e) = refus {
            // Le fichier est ouvert : son dossier est là.
            return Err(match Arret::est_plein(&e) {
                true => Echec::DeTout(Arret::en_ecrivant(&e)),
                false => Echec::DeLui(ECRITURE_REFUSEE),
            });
        }
        if deborde {
            return Err(Echec::DeLui(match taille {
                0 => TAILLE_TUE,
                _ => Panne::AChange.phrase(),
            }));
        }
        lus.map_err(|panne| self.echec(panne))?;
        let apres = self.lointain.etat(&attendu.chemin, &self.jeton);
        let apres = apres.map_err(|panne| self.echec(panne))?;
        if ecrits != taille || !attendu.est_encore(&apres) {
            return Err(Echec::DeLui(Panne::AChange.phrase()));
        }
        // Une date que ce disque refuse ne fait pas perdre le fichier.
        Ok(dater(fichier, attendu.modifie))
    }

    /// Relit, juste avant sa mise en place, tout ce que porte un élément de premier niveau (`rangs`, lui en tête) : un autre
    /// programme a pu y toucher depuis. Ce qui n'y est plus tel quel est abandonné. Chaque dossier, fini, prend sa date.
    pub fn relire(
        &mut self,
        contenu: &Path,
        rangs: &[usize],
        attente: &Attente,
    ) -> Result<(), Echec> {
        for &rang in rangs {
            if self.restes.contains(&rang) {
                self.oter_enfin(&contenu.join(self.arbre.ici(rang)), TENU, attente)?;
            }
        }
        for &rang in rangs {
            if self.jeton.perime() {
                return Err(Echec::DeTout(self.suivi.arret()));
            }
            let quoi = self.arbre.elements[rang].quoi;
            if self.arbre.suit_son_dossier(rang) || quoi == Quoi::Rate {
                continue;
            }
            let chemin = contenu.join(self.arbre.ici(rang));
            let vu = fs::symlink_metadata(&chemin);
            let tel_quel = vu.as_ref().is_ok_and(|vu| match quoi {
                Quoi::Fichier { taille, .. } => vu.is_file() && vu.len() == taille,
                _ => vu.is_dir(),
            });
            if tel_quel {
                continue;
            }
            // Resté là, il arriverait avec son dossier.
            if vu.is_ok() {
                self.oter_enfin(&chemin, TOUCHE, attente)?;
            }
            self.arbre.abandonner(rang, RETIRE);
        }
        for &rang in rangs {
            if let Quoi::Dossier { modifie } = self.arbre.elements[rang].quoi {
                let ouvert = (File::options().access_mode(ECRIRE_LES_ATTRIBUTS))
                    .custom_flags(OUVRIR_UN_DOSSIER)
                    .open(contenu.join(self.arbre.ici(rang)));
                if modifie.is_some() && !ouvert.is_ok_and(|dossier| dater(&dossier, modifie)) {
                    self.sans_date.push(rang);
                }
            }
        }
        Ok(())
    }

    /// Ôte ce fichier, qu'un autre programme tient peut-être encore ; s'il reste, c'est l'échec de son élément, et `pourquoi`.
    fn oter_enfin(
        &self,
        chemin: &Path,
        pourquoi: &'static str,
        attente: &Attente,
    ) -> Result<(), Echec> {
        while oter(chemin).is_err() {
            if self.jeton.perime() {
                return Err(Echec::DeTout(self.suivi.arret()));
            }
            if !attente.attendre() {
                return Err(Echec::DeLui(pourquoi));
            }
        }
        attente.aboutir();
        Ok(())
    }

    /// Dit ceux qui sont arrivés sans leur date, parmi ceux que `est_la` connaît ; rend combien.
    pub fn dire_les_sans_date(&mut self, est_la: impl Fn(&Arbre, usize) -> bool) -> usize {
        let mut combien = 0;
        for rang in std::mem::take(&mut self.sans_date) {
            if self.arbre.elements[rang].quoi != Quoi::Rate && est_la(&self.arbre, rang) {
                self.arbre.signaler(rang, Defaut::SansDate, SANS_DATE);
                combien += 1;
            }
        }
        combien
    }

    fn echec(&self, panne: Panne) -> Echec {
        match panne {
            Panne::Arretee => Echec::DeTout(self.suivi.arret()),
            panne if panne.ferme_la_session() => {
                Echec::DeTout(Arret::Echec(panne.phrase().to_owned()))
            }
            panne => Echec::DeLui(panne.phrase()),
        }
    }
}

/// Ôte un fichier raté : resté là, il arriverait avec son dossier.
pub(super) fn oter(chemin: &Path) -> io::Result<()> {
    fs::remove_file(chemin).or_else(|e| match e.kind() {
        io::ErrorKind::NotFound => Ok(()),
        _ => Err(e),
    })
}

/// Donne cette date à `element`, s'il en a une ; faux si elle ne se pose pas.
fn dater(element: &File, modifie: Option<i64>) -> bool {
    modifie.is_none_or(|secondes| {
        date(secondes).is_some_and(|date| element.set_modified(date).is_ok())
    })
}

/// `None` si Windows n'a pas cette date.
fn date(secondes: i64) -> Option<SystemTime> {
    let ecart = Duration::from_secs(secondes.unsigned_abs());
    match secondes {
        0.. => SystemTime::UNIX_EPOCH.checked_add(ecart),
        _ => SystemTime::UNIX_EPOCH.checked_sub(ecart),
    }
}
