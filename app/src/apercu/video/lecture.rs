//! Où en est la lecture d'une vidéo ou d'un son, et les ordres qui l'accordent à ce que l'aperçu montre.

use std::path::Path;
use std::time::Duration;

use recif_apercu::Echec;
use recif_apercu::video::{EvenementLecteur, ModeLecture};
use recif_core::apercu::lecteur::{INACTIVITE_AVANT_LIBERATION_MS, liberer_le_lecteur};

use crate::exterieur::OrdreLecteur;

/// Le temps qu'une vidéo reste choisie avant de se lire : celles que l'on ne fait que passer, aux
/// flèches, ne font travailler ni le disque ni le décodeur.
pub(in crate::apercu) const AVANT_DE_LIRE: Duration = Duration::from_millis(150);
/// Avant de redemander une fenêtre Windows qui n'est pas prête.
pub(in crate::apercu) const FENETRE_OCCUPEE: Duration = Duration::from_millis(20);

/// En secondes, avant la fin : il n'y reste que les dernières images.
const TOUT_AU_BOUT: f64 = 0.1;

/// Un sujet, et comment il se lit : une vidéo sans image se lit comme un son.
type Media = (u32, ModeLecture);

/// Où en est la lecture du média montré.
#[derive(Debug, Default)]
pub struct Lecture {
    etape: Etape,
    /// Le média qui attend de se lire, et l'heure où il part.
    attend: Option<(Media, Duration)>,
    son: bool,
    en_pause: bool,
    pub(super) position: f64,
    /// 0 tant qu'elle n'est pas connue.
    pub(super) duree: f64,
    /// Le processus a pu naître depuis la dernière libération.
    a_liberer: bool,
    /// L'heure depuis laquelle il ne lit plus rien ; `None` pendant une lecture.
    inactif_depuis: Option<Duration>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Etape {
    #[default]
    Repos,
    /// Le lecteur tient ce média ; `image`, sa lecture est partie : une vidéo se voit ; `finie`, il
    /// est au bout, sur sa dernière image.
    Chargee {
        media: Media,
        image: bool,
        finie: bool,
    },
    /// Il ne l'a pas lue ; `arretee`, il le sait.
    Echouee {
        media: Media,
        echec: Echec,
        arretee: bool,
    },
    /// Il ne se lit que si on le demande : un son, ou une vidéo finie, puis libérée, dont l'affiche
    /// est revenue.
    ALaDemande { media: Media },
}

/// Ce que l'aperçu veut du lecteur, à l'heure `maintenant` de son horloge.
pub(super) struct Voulu<'a> {
    /// Le média montré et son fichier ; aucun, rien ne se lit.
    pub media: Option<(Media, &'a Path)>,
    /// La fenêtre ne se voit plus, ou une opération attend (R477) : le processus finit tout de suite.
    pub a_quitter: bool,
    /// La couleur derrière l'image (0xRRVVBB).
    pub fond: u32,
    /// La fenêtre peut porter la vidéo.
    pub prete: bool,
    pub maintenant: Duration,
}

impl Etape {
    fn media(self) -> Option<Media> {
        match self {
            Etape::Repos => None,
            Etape::Chargee { media, .. }
            | Etape::Echouee { media, .. }
            | Etape::ALaDemande { media } => Some(media),
        }
    }

    /// Avant la lecture de `media` : une vidéo part d'elle-même, un son attend un clic.
    fn avant(media: Option<Media>) -> Self {
        match media {
            Some(media @ (_, ModeLecture::Son)) => Etape::ALaDemande { media },
            _ => Etape::Repos,
        }
    }
}

impl Lecture {
    /// Les ordres à donner pour en venir à `voulu`, dans l'ordre, et le délai après lequel il
    /// faut y revenir. Les ordres de vidéo n'ont pas encore leur fenêtre enfant.
    pub(super) fn suivre(&mut self, voulu: &Voulu) -> (Vec<OrdreLecteur>, Option<Duration>) {
        let mut ordres = Vec::new();
        let media = voulu.media.map(|(media, _)| media);
        // Un son demandé, au repos, attend son tour.
        let demande = self.attend.map(|(media, _)| media);
        let ici = self.etape.media().or(demande);
        if ici != media {
            if self.est_chargee() {
                self.arreter(&mut ordres, voulu.maintenant);
            }
            *self = Self {
                etape: Etape::avant(media),
                a_liberer: self.a_liberer,
                inactif_depuis: self.inactif_depuis,
                ..Self::default()
            };
        }
        if let Etape::Echouee { arretee, .. } = &mut self.etape
            && !std::mem::replace(arretee, true)
        {
            self.arreter(&mut ordres, voulu.maintenant);
        }
        let depart = self.lire_a_son_heure(voulu, &mut ordres);
        let liberation = self.liberer(voulu, &mut ordres);
        (ordres, depart.into_iter().chain(liberation).min())
    }

    fn arreter(&mut self, ordres: &mut Vec<OrdreLecteur>, maintenant: Duration) {
        ordres.push(OrdreLecteur::Arreter);
        self.inactif_depuis = Some(maintenant);
    }

    /// Lit le média voulu, s'il ne l'est pas déjà et n'attend pas qu'on le demande : une vidéo
    /// [`AVANT_DE_LIRE`] après son arrivée, muette ; un son dès son clic, qui se fait entendre. Rend le
    /// délai qui reste.
    fn lire_a_son_heure(
        &mut self,
        voulu: &Voulu,
        ordres: &mut Vec<OrdreLecteur>,
    ) -> Option<Duration> {
        let Some((media, chemin)) = voulu.media.filter(|_| self.etape == Etape::Repos) else {
            self.attend = None;
            return None;
        };
        let depart = match self.attend {
            Some((attendu, depart)) if attendu == media => depart,
            _ => voulu.maintenant + AVANT_DE_LIRE,
        };
        self.attend = Some((media, depart));
        if voulu.maintenant < depart {
            return Some(depart - voulu.maintenant);
        }
        let (_, mode) = media;
        if mode == ModeLecture::Video && !voulu.prete {
            return Some(FENETRE_OCCUPEE);
        }
        ordres.push(OrdreLecteur::Charger {
            chemin: chemin.to_path_buf(),
            mode,
            hwnd: None,
            fond: voulu.fond,
        });
        let son = mode == ModeLecture::Son;
        if son {
            ordres.push(OrdreLecteur::Son(true));
        }
        *self = Self {
            etape: Etape::Chargee {
                media,
                image: false,
                finie: false,
            },
            son,
            a_liberer: true,
            ..Self::default()
        };
        None
    }

    /// Libère le processus qui ne lit plus rien, après 30 s ou avec sa fenêtre (R276) ; le délai qui
    /// reste.
    fn liberer(&mut self, voulu: &Voulu, ordres: &mut Vec<OrdreLecteur>) -> Option<Duration> {
        if !self.a_liberer {
            return None;
        }
        if !voulu.a_quitter {
            let inactif = voulu.maintenant.saturating_sub(self.inactif_depuis?);
            if !liberer_le_lecteur(inactif.as_millis() as u64) {
                return Some(Duration::from_millis(INACTIVITE_AVANT_LIBERATION_MS) - inactif);
            }
        }
        ordres.push(OrdreLecteur::Liberer);
        self.a_liberer = false;
        self.inactif_depuis = None;
        if let Etape::Chargee { media, .. } = self.etape {
            self.etape = Etape::ALaDemande { media };
            self.son = false;
            self.position = 0.0;
        }
        None
    }

    /// Le lecteur annonce `evenement`. Au bout, il garde la dernière image : l'arrêter l'effacerait.
    /// Les 30 s comptent dès là.
    pub(super) fn recevoir(&mut self, evenement: EvenementLecteur, maintenant: Duration) {
        let Etape::Chargee {
            media,
            image,
            finie,
        } = &mut self.etape
        else {
            return;
        };
        match evenement {
            EvenementLecteur::PremiereImage => *image = true,
            EvenementLecteur::Position { secondes, duree } => {
                self.duree = duree;
                if !*finie {
                    self.position = secondes;
                }
            }
            EvenementLecteur::EnPause(oui) => self.en_pause = oui,
            EvenementLecteur::Fin => {
                *finie = true;
                // La dernière image commence un peu avant.
                self.position = self.duree.max(self.position);
                self.inactif_depuis = Some(maintenant);
            }
            EvenementLecteur::Erreur | EvenementLecteur::Absent | EvenementLecteur::RienALire => {
                let echec = match evenement {
                    EvenementLecteur::Absent => Echec::Absent,
                    _ => Echec::Illisible,
                };
                self.etape = Etape::Echouee {
                    media: *media,
                    echec,
                    arretee: false,
                };
            }
            EvenementLecteur::Pret | EvenementLecteur::Libere(_) => {}
        }
    }

    pub(super) fn lire_ou_pause(&mut self, maintenant: Duration) -> Vec<OrdreLecteur> {
        match &mut self.etape {
            Etape::Chargee { finie: true, .. } => {
                let mut ordres = self.chercher(0.0);
                ordres.push(OrdreLecteur::Pause(false));
                self.en_pause = false;
                ordres
            }
            Etape::Chargee { .. } => {
                self.en_pause = !self.en_pause;
                vec![OrdreLecteur::Pause(self.en_pause)]
            }
            Etape::ALaDemande { media } => {
                self.attend = Some((*media, maintenant));
                self.etape = Etape::Repos;
                Vec::new()
            }
            Etape::Repos | Etape::Echouee { .. } => Vec::new(),
        }
    }

    pub(super) fn basculer_son(&mut self) -> Vec<OrdreLecteur> {
        if !matches!(self.etape, Etape::Chargee { .. }) {
            return Vec::new();
        }
        self.son = !self.son;
        vec![OrdreLecteur::Son(self.son)]
    }

    /// Un clic sur la piste, à `part` (0 à 1) de la vidéo ; `duree`, la sienne, ou celle que Windows
    /// en dit. Sans durée, il ne mène nulle part.
    pub(super) fn aller_a(
        &mut self,
        part: f32,
        duree: f64,
        maintenant: Duration,
    ) -> Vec<OrdreLecteur> {
        let Etape::Chargee { finie, .. } = &mut self.etape else {
            return Vec::new();
        };
        if duree <= 0.0 {
            return Vec::new();
        }
        let secondes = duree * f64::from(part.clamp(0.0, 1.0));
        // En pause, mpv ne dit pas qu'il est au bout : c'est la fin, et Lire repart du début.
        let au_bout = (*finie || self.en_pause) && secondes >= duree - TOUT_AU_BOUT;
        if !au_bout {
            return self.chercher(secondes);
        }
        self.position = duree;
        if std::mem::replace(finie, true) {
            return Vec::new();
        }
        self.inactif_depuis = Some(maintenant);
        vec![OrdreLecteur::Chercher(duree)]
    }

    /// La vidéo chargée va à `secondes`, et n'est plus finie.
    fn chercher(&mut self, secondes: f64) -> Vec<OrdreLecteur> {
        if let Etape::Chargee { finie, .. } = &mut self.etape {
            *finie = false;
        }
        self.inactif_depuis = None;
        // Sans attendre que mpv la redise.
        self.position = secondes;
        vec![OrdreLecteur::Chercher(secondes)]
    }

    /// Le fichier a changé : ce qui a échoué se retente, une fois les changements passés.
    pub(in crate::apercu) fn retenter(&mut self) {
        if let Etape::Echouee { media, .. } = self.etape {
            self.etape = Etape::avant(Some(media));
        }
        self.attend = None;
    }

    /// Le lecteur tient `media`.
    pub(in crate::apercu) fn tient(&self, media: Media) -> bool {
        self.est_chargee() && self.etape.media() == Some(media)
    }

    /// Le lecteur tient le média montré.
    pub fn est_chargee(&self) -> bool {
        matches!(self.etape, Etape::Chargee { .. })
    }

    /// La vidéo se voit dans la fenêtre enfant.
    pub fn a_son_image(&self) -> bool {
        matches!(
            self.etape,
            Etape::Chargee {
                media: (_, ModeLecture::Video),
                image: true,
                ..
            }
        )
    }

    /// Elle avance, ou va le faire.
    pub fn lit(&self) -> bool {
        match self.etape {
            Etape::Repos => true,
            Etape::Chargee { finie, .. } => !finie && !self.en_pause,
            Etape::Echouee { .. } | Etape::ALaDemande { .. } => false,
        }
    }

    pub fn son(&self) -> bool {
        self.son
    }

    /// Pourquoi elle ne se lit pas.
    pub fn echec(&self) -> Option<&'static str> {
        match self.etape {
            Etape::Echouee { echec, .. } => echec.message(),
            _ => None,
        }
    }
}
