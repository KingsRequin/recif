//! La conduite du lecteur d'une fenêtre, sans processus ni fil : quand il en naît un, ce qu'il
//! reçoit, quand il se tue (R437, R441). Elle dit ce qu'il y a à faire ensuite ([`Suite`]) ;
//! `mpv.rs` le fait.
//!
//! Un seul processus sert, vidéo et son. Tué, il finit en quelques millisecondes, et un autre peut
//! naître sans l'attendre.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use recif_apercu::video::{EvenementLecteur, ModeLecture, Nouvelle, Poste};

use crate::exterieur::OrdreLecteur;

/// Laissé à mpv pour commencer un fichier. Il le commence en quelques millisecondes, même sur un
/// partage absent : seul le fichier d'avant peut le retenir.
pub(super) const POUR_COMMENCER: Duration = Duration::from_secs(2);
/// Le même délai quand mpv n'a encore rien commencé de ce genre : le processus naît, la DLL se
/// charge, le pilote graphique démarre.
pub(super) const POUR_DEMARRER: Duration = Duration::from_secs(15);

/// Ce que la conduite demande à un processus ; rien n'attend. Lâché, il est tué.
pub(super) trait Commandes {
    fn charger(&self, chargement: u64, chemin: PathBuf, wid: Option<isize>);
    fn pause(&self, oui: bool);
    fn chercher(&self, secondes: f64);
    fn son(&self, oui: bool);
    fn arreter(&self);
}

impl Commandes for Poste {
    fn charger(&self, chargement: u64, chemin: PathBuf, wid: Option<isize>) {
        self.charger(chargement, chemin, wid);
    }
    fn pause(&self, oui: bool) {
        self.pause(oui);
    }
    fn chercher(&self, secondes: f64) {
        self.chercher(secondes);
    }
    fn son(&self, oui: bool) {
        self.son(oui);
    }
    fn arreter(&self) {
        self.arreter();
    }
}

/// Ce qu'il reste à faire hors de la conduite.
#[derive(Debug, PartialEq)]
pub(super) enum Suite {
    /// Rappeler [`Conduite::en_retard`] après ce délai.
    Surveiller { chargement: u64, delai: Duration },
    /// Une ligne pour le journal.
    Noter(&'static str),
    /// Un événement pour la fenêtre.
    Dire(EvenementLecteur),
}

/// Le fichier voulu, et ce qui a été réglé depuis : un processus qui en remplace un autre le
/// reprend.
struct Charge {
    chargement: u64,
    chemin: PathBuf,
    mode: ModeLecture,
    wid: Option<isize>,
    fond: u32,
    /// mpv a commencé à l'ouvrir.
    commence: bool,
    /// Il est ouvert : on peut s'y déplacer.
    pret: bool,
    /// Un premier processus ne l'a pas commencé, coincé ou tombé.
    repris: bool,
    pause: Option<bool>,
    son: Option<bool>,
    chercher: Option<f64>,
}

struct Processus<L> {
    numero: u64,
    lecteur: L,
    /// La fenêtre où il dessine, une fois pour toutes.
    wid: Option<isize>,
    fond: u32,
    /// Les modes dont l'instance de mpv a commencé un fichier : elle est démarrée.
    demarres: Vec<ModeLecture>,
}

pub(super) struct Conduite<L> {
    naitre: Box<dyn Fn(u64, u32) -> L>,
    en_service: Option<Processus<L>>,
    /// Les processus tués qui n'ont pas encore dit leur fin.
    finissent: Vec<u64>,
    /// Le numéro du dernier processus né.
    ne: u64,
    charge: Option<Charge>,
    /// Les modes dont `Libere` est dû.
    a_liberer: Vec<ModeLecture>,
}

/// Un numéro neuf pour toute la vie de Récif : un rappel en retard ne tombe jamais sur un autre
/// fichier.
fn chargement_neuf() -> u64 {
    static DERNIER: AtomicU64 = AtomicU64::new(0);
    DERNIER.fetch_add(1, Ordering::Relaxed) + 1
}

impl<L: Commandes> Conduite<L> {
    /// `naitre` lance le processus de ce numéro, sur ce fond, qui dira tout par
    /// [`Conduite::recevoir`].
    pub(super) fn nouvelle(naitre: impl Fn(u64, u32) -> L + 'static) -> Self {
        Self {
            naitre: Box::new(naitre),
            en_service: None,
            finissent: Vec::new(),
            ne: 0,
            charge: None,
            a_liberer: Vec::new(),
        }
    }

    /// Aucun processus ne vit ni ne finit.
    pub(super) fn vide(&self) -> bool {
        self.en_service.is_none() && self.finissent.is_empty()
    }

    pub(super) fn ordonner(&mut self, ordre: OrdreLecteur) -> Vec<Suite> {
        match ordre {
            OrdreLecteur::Charger {
                chemin,
                mode,
                hwnd,
                fond,
            } => {
                self.a_liberer.retain(|m| *m != mode);
                self.charge = Some(Charge {
                    chargement: chargement_neuf(),
                    chemin,
                    mode,
                    wid: hwnd,
                    fond,
                    commence: false,
                    pret: false,
                    repris: false,
                    pause: None,
                    son: None,
                    chercher: None,
                });
                return self.servir();
            }
            OrdreLecteur::Pause(oui) => self.regler(|charge, lecteur| {
                charge.pause = Some(oui);
                lecteur.pause(oui);
            }),
            OrdreLecteur::Son(oui) => self.regler(|charge, lecteur| {
                charge.son = Some(oui);
                lecteur.son(oui);
            }),
            OrdreLecteur::Chercher(secondes) => self.regler(|charge, lecteur| {
                if charge.pret {
                    lecteur.chercher(secondes);
                } else {
                    charge.chercher = Some(secondes);
                }
            }),
            OrdreLecteur::Arreter => {
                self.regler(|_, lecteur| lecteur.arreter());
                self.charge = None;
            }
            OrdreLecteur::Liberer => {
                self.charge = None;
                self.a_liberer = vec![ModeLecture::Video, ModeLecture::Son];
                self.tuer();
                return self.dire_libere();
            }
        }
        Vec::new()
    }

    /// Ce que dit le processus `processus`. Il a pu attendre son tour pendant qu'un autre fichier
    /// était demandé : seul compte ce qui parle encore de celui qui est voulu.
    pub(super) fn recevoir(&mut self, processus: u64, nouvelle: Nouvelle) -> Vec<Suite> {
        if nouvelle == Nouvelle::Fini {
            return self.fini(processus);
        }
        let Some(en_service) = self.en_service.as_mut().filter(|p| p.numero == processus) else {
            return Vec::new();
        };
        match nouvelle {
            Nouvelle::Commence { mode, chargement } => {
                let premier = !en_service.demarres.contains(&mode);
                if premier {
                    en_service.demarres.push(mode);
                }
                match self.charge.as_mut().filter(|c| c.mode == mode) {
                    Some(charge) if charge.chargement == chargement => charge.commence = true,
                    // Celui-ci n'attend plus que la fin du précédent.
                    Some(charge) if premier => {
                        return vec![Suite::Surveiller {
                            chargement: charge.chargement,
                            delai: POUR_COMMENCER,
                        }];
                    }
                    _ => {}
                }
            }
            Nouvelle::Dit {
                chargement,
                evenement,
            } => {
                let voulue = self.charge.as_mut().filter(|c| c.chargement == chargement);
                let Some(charge) = voulue else {
                    return Vec::new();
                };
                match evenement {
                    EvenementLecteur::Pret => {
                        charge.pret = true;
                        if let Some(secondes) = charge.chercher.take() {
                            en_service.lecteur.chercher(secondes);
                        }
                    }
                    // Plus rien n'est chargé : ni réglage, ni retard.
                    EvenementLecteur::Erreur
                    | EvenementLecteur::Absent
                    | EvenementLecteur::RienALire => self.charge = None,
                    _ => {}
                }
                return vec![Suite::Dire(evenement)];
            }
            // Va au journal sans passer par ici.
            Nouvelle::Note(_) | Nouvelle::Fini => {}
        }
        Vec::new()
    }

    fn fini(&mut self, processus: u64) -> Vec<Suite> {
        self.finissent.retain(|p| *p != processus);
        let mut suites = self.dire_libere();
        if self.en_service.take_if(|p| p.numero == processus).is_none() {
            return suites;
        }
        suites.extend(match &self.charge {
            None => Vec::new(),
            // Pas encore ouvert, le fichier n'y est pour rien.
            Some(charge) if !charge.commence && !charge.repris => {
                self.reprendre("mpv tombé avant d'ouvrir le fichier ; un autre le reprend")
            }
            // Le même fichier le referait tomber.
            Some(_) => {
                self.charge = None;
                vec![Suite::Dire(EvenementLecteur::Erreur)]
            }
        });
        suites
    }

    /// Le délai du chargement `chargement` est passé. S'il est encore voulu et que mpv ne l'a pas
    /// commencé, un processus neuf le reprend, une fois.
    pub(super) fn en_retard(&mut self, chargement: u64) -> Vec<Suite> {
        let retard = |c: &&Charge| c.chargement == chargement && !c.commence;
        let Some(charge) = self.charge.as_ref().filter(retard) else {
            return Vec::new();
        };
        let repris = charge.repris;
        self.tuer();
        if repris {
            self.charge = None;
            return vec![
                Suite::Noter("un second processus ne commence pas le fichier, tué"),
                Suite::Dire(EvenementLecteur::Erreur),
            ];
        }
        self.reprendre("mpv coincé, tué ; un autre reprend le fichier")
    }

    /// Donne le fichier voulu à un processus neuf, une fois ; `note` dit pourquoi au journal.
    fn reprendre(&mut self, note: &'static str) -> Vec<Suite> {
        if let Some(charge) = &mut self.charge {
            charge.repris = true;
            charge.chargement = chargement_neuf();
        }
        let mut suites = vec![Suite::Noter(note)];
        suites.extend(self.servir());
        suites
    }

    /// Donne le fichier voulu au processus, un neuf s'il n'y en a pas, ou s'il dessine
    /// ailleurs ou sur un autre fond.
    fn servir(&mut self) -> Vec<Suite> {
        let Some(charge) = &self.charge else {
            return Vec::new();
        };
        let (wid, fond) = (charge.wid, charge.fond);
        let ailleurs = |p: &Processus<L>| p.fond != fond || p.wid.is_some_and(|w| Some(w) != wid);
        if wid.is_some() && self.en_service.as_ref().is_some_and(ailleurs) {
            self.tuer();
        }
        let Some(charge) = &self.charge else {
            return Vec::new();
        };
        let processus = self.en_service.get_or_insert_with(|| {
            self.ne += 1;
            Processus {
                numero: self.ne,
                lecteur: (self.naitre)(self.ne, fond),
                wid: None,
                fond,
                demarres: Vec::new(),
            }
        });
        processus.wid = processus.wid.or(wid);
        let lecteur = &processus.lecteur;
        lecteur.charger(charge.chargement, charge.chemin.clone(), wid);
        if let Some(oui) = charge.son {
            lecteur.son(oui);
        }
        if let Some(oui) = charge.pause {
            lecteur.pause(oui);
        }
        let delai = if processus.demarres.contains(&charge.mode) {
            POUR_COMMENCER
        } else {
            POUR_DEMARRER
        };
        vec![Suite::Surveiller {
            chargement: charge.chargement,
            delai,
        }]
    }

    /// Règle le fichier voulu, s'il y en a un.
    fn regler(&mut self, regler: impl FnOnce(&mut Charge, &L)) {
        if let (Some(charge), Some(processus)) = (&mut self.charge, &self.en_service) {
            regler(charge, &processus.lecteur);
        }
    }

    fn tuer(&mut self) {
        if let Some(processus) = self.en_service.take() {
            self.finissent.push(processus.numero);
        }
    }

    fn dire_libere(&mut self) -> Vec<Suite> {
        if !self.finissent.is_empty() {
            return Vec::new();
        }
        let libres = self.a_liberer.drain(..);
        libres
            .map(|mode| Suite::Dire(EvenementLecteur::Libere(mode)))
            .collect()
    }
}
