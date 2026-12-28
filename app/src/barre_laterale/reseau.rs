//! Les emplacements réseau de Windows. La découverte ne demande jamais les partages.
//! Un clic les déplie, un autre les replie. Leurs chemins restent ceux de Windows.
#[cfg(test)]
mod tests;

use std::io;
use std::panic::catch_unwind;
use std::path::{Component, Path, PathBuf, Prefix};

use recif_core::chemin::{meme_chemin, rebaser};
use recif_core::distant::Multimedia;
use recif_core::pages::Couleur;
use recif_core::signes::sans_tromper;
use recif_sys::reseau;
use recif_ui::{HoteDeLaBarre, SigneUi};

use super::Rapport;
use crate::exterieur::{self, Exterieur};
use crate::ouvriers::{Retour, lancer};

#[derive(Debug)]
pub enum Lecture {
    Multimedia(Option<Vec<Multimedia>>),
    Voisinage(io::Result<Vec<PathBuf>>, io::Result<Vec<PathBuf>>),
    Disques(PathBuf, io::Result<Vec<PathBuf>>),
}

#[derive(Default)]
pub(super) struct Reseau {
    pub(super) multimedias: Vec<Multimedia>,
    lecture_medias: bool,
    lecture_voisinage: bool,
    machines: Vec<Machine>,
    raccourcis: Vec<PathBuf>,
}

struct Machine {
    chemin: PathBuf,
    etat: Etat,
}

enum Etat {
    Ferme,
    Lecture,
    Ouvert(Vec<PathBuf>),
    Echec(&'static str),
}

enum Ligne<'a> {
    Machine(&'a Machine),
    Dossier(&'a Path, bool),
}

fn fictifs() -> Option<Vec<PathBuf>> {
    exterieur::avec(|e| match e {
        Exterieur::Fictif(f) => Some(f.partages.borrow().clone()),
        Exterieur::Reel => (!e.hotes_reels()).then(Vec::new),
    })
}

fn serveur(p: &Path) -> Option<PathBuf> {
    let Component::Prefix(prefixe) = p.components().next()? else {
        return None;
    };
    let Prefix::UNC(nom, _) = prefixe.kind() else {
        return None;
    };
    let mut machine = std::ffi::OsString::from(r"\\");
    machine.push(nom);
    Some(machine.into())
}

impl Reseau {
    pub fn relire(&mut self, retour: &Retour<Rapport>) {
        if let Some(disques) = fictifs() {
            self.multimedias = exterieur::avec(Exterieur::fictif)
                .map(|f| f.lieux.multimedias())
                .unwrap_or_default();
            let mut machines: Vec<_> = disques.iter().filter_map(|p| serveur(p)).collect();
            machines.sort();
            machines.dedup();
            self.recevoir(Lecture::Voisinage(Ok(machines), Ok(vec![])));
            return;
        }
        // F5 retrouve les médias de « Ce PC » même quand la découverte SMB n'a pas fini.
        if !self.lecture_medias {
            let retour = retour.clone();
            self.lecture_medias = lancer("recif-medias-reseau", move || {
                let appareils = catch_unwind(recif_sys::multimedia::serveurs)
                    .ok()
                    .and_then(Result::ok)
                    .map(|noms| {
                        noms.into_iter()
                            .filter_map(|s| Multimedia::new(&s))
                            .collect()
                    });
                retour(Rapport::Reseau(Lecture::Multimedia(appareils)));
            })
            .is_ok();
        }
        if self.lecture_voisinage {
            return;
        }
        let retour = retour.clone();
        self.lecture_voisinage = lancer("recif-reseau", move || {
            let lus = catch_unwind(reseau::ordinateurs).unwrap_or(Err(io::ErrorKind::Other.into()));
            let liens =
                catch_unwind(reseau::raccourcis).unwrap_or(Err(io::ErrorKind::Other.into()));
            retour(Rapport::Reseau(Lecture::Voisinage(lus, liens)));
        })
        .is_ok();
    }

    pub fn recevoir(&mut self, lu: Lecture) -> Option<&'static str> {
        match lu {
            Lecture::Multimedia(appareils) => {
                self.lecture_medias = false;
                if let Some(appareils) = appareils {
                    self.multimedias = appareils;
                }
            }
            Lecture::Voisinage(machines, liens) => {
                self.lecture_voisinage = false;
                if let Ok(liens) = liens {
                    self.raccourcis = liens;
                }
                if let Ok(machines) = machines {
                    let mut avant = std::mem::take(&mut self.machines);
                    self.machines = machines
                        .into_iter()
                        .map(|chemin| {
                            if let Some(i) =
                                avant.iter().position(|m| meme_chemin(&m.chemin, &chemin))
                            {
                                avant.swap_remove(i)
                            } else {
                                Machine {
                                    chemin,
                                    etat: Etat::Ferme,
                                }
                            }
                        })
                        .collect();
                }
            }
            Lecture::Disques(chemin, lus) => {
                if let Some(m) = self
                    .machines
                    .iter_mut()
                    .find(|m| m.chemin == chemin && matches!(m.etat, Etat::Lecture))
                {
                    m.etat = match lus {
                        Ok(v) if v.is_empty() => Etat::Echec(
                            "Aucun partage visible. Vérifiez le partage de fichiers puis cliquez pour réessayer.",
                        ),
                        Ok(v) => Etat::Ouvert(v),
                        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Etat::Echec(
                            "Accès refusé. Vérifiez les identifiants réseau dans Windows puis cliquez pour réessayer.",
                        ),
                        Err(e) if e.raw_os_error() == Some(53) => Etat::Echec(
                            "Chemin réseau introuvable. Vérifiez le partage Windows des disques sur la box ou le serveur, puis cliquez pour réessayer.",
                        ),
                        Err(_) => Etat::Echec(
                            "Vérifiez la connexion et le partage de fichiers puis cliquez pour réessayer.",
                        ),
                    };
                    if let Etat::Echec(info) = m.etat {
                        return Some(info);
                    }
                }
            }
        }
        None
    }

    fn lignes(&self) -> impl Iterator<Item = Ligne<'_>> {
        let machines = self.machines.iter().flat_map(|m| {
            let disques = match &m.etat {
                Etat::Ouvert(v) => v.as_slice(),
                _ => &[],
            };
            std::iter::once(Ligne::Machine(m))
                .chain(disques.iter().map(|p| Ligne::Dossier(p, true)))
        });
        let liens = self.raccourcis.iter().filter(|p| {
            !self
                .machines
                .iter()
                .any(|m| matches!(&m.etat, Etat::Ouvert(v) if v.iter().any(|d| meme_chemin(d, p))))
        });
        machines.chain(liens.map(|p| Ligne::Dossier(p, false)))
    }

    pub fn ouvrir(&mut self, i: usize, retour: &Retour<Rapport>) -> Option<PathBuf> {
        let chemin = match self.lignes().nth(i)? {
            Ligne::Dossier(p, _) => return Some(p.to_owned()),
            Ligne::Machine(m) => m.chemin.clone(),
        };
        let m = self.machines.iter_mut().find(|m| m.chemin == chemin)?;
        match m.etat {
            Etat::Lecture => return None,
            Etat::Ouvert(_) => {
                m.etat = Etat::Ferme;
                return None;
            }
            _ => {}
        }
        self.lire_disques(chemin, retour);
        None
    }

    /// Seul F5 redemande les disques déjà dépliés. Réutiliser la fenêtre ne s'y connecte pas.
    pub fn actualiser_disques(&mut self, retour: &Retour<Rapport>) {
        let ouverts: Vec<_> = self
            .machines
            .iter()
            .filter(|m| matches!(m.etat, Etat::Ouvert(_)))
            .map(|m| m.chemin.clone())
            .collect();
        for chemin in ouverts {
            self.lire_disques(chemin, retour);
        }
    }

    fn lire_disques(&mut self, chemin: PathBuf, retour: &Retour<Rapport>) {
        let Some(m) = self.machines.iter_mut().find(|m| m.chemin == chemin) else {
            return;
        };
        m.etat = Etat::Lecture;
        if let Some(mut v) = fictifs() {
            v.retain(|p| serveur(p).as_ref() == Some(&chemin));
            self.recevoir(Lecture::Disques(chemin, Ok(v)));
        } else {
            let retour = retour.clone();
            if lancer("recif-partages", move || {
                let lus = catch_unwind(|| reseau::partages(&chemin))
                    .unwrap_or(Err(io::ErrorKind::Other.into()));
                retour(Rapport::Reseau(Lecture::Disques(chemin, lus)));
            })
            .is_err()
            {
                m.etat = Etat::Echec("Lecture impossible. Cliquez pour réessayer.");
            }
        }
    }

    pub fn rang(&self, dossier: &Path) -> Option<usize> {
        let machine = serveur(dossier)?;
        self.lignes()
            .enumerate()
            .filter_map(|(i, ligne)| match ligne {
                Ligne::Dossier(p, _) if rebaser(dossier, p, p).is_some() => {
                    Some((p.components().count(), i))
                }
                Ligne::Machine(m) if meme_chemin(&m.chemin, &machine) => Some((0, i)),
                _ => None,
            })
            .max()
            .map(|(_, i)| i)
    }

    pub fn vues(&self) -> impl Iterator<Item = HoteDeLaBarre> {
        let recherche = (self.lecture_medias || self.lecture_voisinage).then(|| HoteDeLaBarre {
            nom: "Recherche réseau…".into(),
            infobulle: "Détection des ordinateurs par Windows".into(),
            signe: SigneUi {
                picto: "server".into(),
                couleur: Couleur::Ciel.nom().into(),
            },
            eteinte: true,
            ..HoteDeLaBarre::default()
        });
        self.lignes()
            .map(|ligne| {
                let (nom, info, picto, partage) = match ligne {
                    Ligne::Machine(m) => {
                        let nom = m.chemin.to_string_lossy();
                        let nom = nom.trim_start_matches('\\');
                        let (suite, info) = match &m.etat {
                            Etat::Ferme => ("  ›", "Afficher les partages Windows"),
                            Etat::Lecture => ("  …", "Recherche des disques partagés…"),
                            Etat::Ouvert(_) => ("  ⌄", ""),
                            Etat::Echec(info) => ("  · Réessayer", *info),
                        };
                        (format!("{nom}{suite}"), info.to_owned(), "server", false)
                    }
                    Ligne::Dossier(p, enfant) => {
                        let chemin = p.to_string_lossy();
                        let nom = chemin
                            .trim_end_matches('\\')
                            .rsplit('\\')
                            .next()
                            .unwrap_or_default();
                        (nom.to_owned(), chemin.into_owned(), "hard-drive", enfant)
                    }
                };
                HoteDeLaBarre {
                    nom: sans_tromper(nom).as_ref().into(),
                    infobulle: sans_tromper(info).as_ref().into(),
                    signe: SigneUi {
                        picto: picto.into(),
                        couleur: Couleur::Ciel.nom().into(),
                    },
                    partage,
                    ..HoteDeLaBarre::default()
                }
            })
            .chain(recherche)
    }
}
