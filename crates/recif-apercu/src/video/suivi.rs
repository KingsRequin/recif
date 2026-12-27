//! Ce que les signaux de mpv veulent dire pour le fichier demandé en dernier, sans mpv : chaque
//! signal est rapporté à son chargement, et ceux d'un fichier quitté ne disent plus rien (R428).

use super::EvenementLecteur;

/// L'écart de position en deçà duquel rien ne se redit : mpv annonce la sienne à chaque image.
const PAS_DE_POSITION: f64 = 0.1;

/// Le code de mpv quand rien n'a pu se lire : ni piste, ni décodeur pour celles qui y sont.
const RIEN_A_LIRE: i32 = -16;

/// Un événement de mpv, sans pointeur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Signal {
    /// Le `loadfile` du chargement a pris place dans la liste de mpv, sous le numéro `entree`.
    Accepte { chargement: u64, entree: i64 },
    /// Le `loadfile` du chargement est refusé, avec ce code de mpv.
    Refuse { chargement: u64, erreur: i32 },
    /// mpv commence à ouvrir une entrée.
    Debut { entree: i64 },
    /// Le fichier est ouvert.
    Charge,
    /// Le fichier est ouvert, ses pistes sont connues ; `a_lire`, l'une d'elles est du mode de
    /// l'instance. Vient avant tout essai de les lire.
    Pistes { a_lire: bool },
    /// La lecture part, ou repart après un déplacement.
    Reprise,
    /// mpv a fini une entrée : `rate`, avec ce code, ou `arrete` par un autre ordre, sinon au bout.
    Fini {
        entree: i64,
        rate: Option<i32>,
        arrete: bool,
    },
    /// Une propriété observée au nom du chargement.
    Propriete { chargement: u64, valeur: Valeur },
    /// mpv s'arrête de lui-même.
    Arret,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Valeur {
    Position(f64),
    Duree(f64),
    Pause(bool),
    /// Le bout du fichier est atteint, sa dernière image gardée.
    Bout(bool),
}

/// Où en est le dernier chargement.
#[derive(Debug, Default)]
pub(super) struct Suivi {
    /// Le dernier chargement accepté, et son entrée.
    accepte: Option<(u64, i64)>,
    /// Le chargement que mpv lit.
    en_cours: Option<u64>,
    /// Il n'a aucune piste du mode de l'instance.
    rien_a_lire: bool,
    /// Sa première image est venue.
    parti: bool,
    position: Option<f64>,
    duree: f64,
    pause: Option<bool>,
    bout: bool,
    /// La dernière position dite, avec sa durée.
    dite: Option<(f64, f64)>,
}

impl Suivi {
    /// Le chargement que mpv lit : ses propriétés sont celles à observer.
    pub(super) fn en_cours(&self) -> Option<u64> {
        self.en_cours
    }

    /// Ce que `signal` apprend du chargement `voulu` (0 : aucun), dans l'ordre à le dire.
    pub(super) fn recevoir(&mut self, signal: Signal, voulu: u64) -> Vec<EvenementLecteur> {
        match signal {
            Signal::Accepte { chargement, entree } => {
                self.accepte = Some((chargement, entree));
                return Vec::new();
            }
            Signal::Refuse { chargement, .. } => {
                return si(chargement == voulu, EvenementLecteur::Erreur);
            }
            Signal::Debut { entree } => {
                let en_cours = self.accepte.filter(|(_, e)| *e == entree).map(|(c, _)| c);
                *self = Self {
                    accepte: self.accepte,
                    en_cours,
                    ..Self::default()
                };
                return Vec::new();
            }
            Signal::Pistes { a_lire } => {
                self.rien_a_lire = !a_lire;
                return Vec::new();
            }
            Signal::Arret => {
                self.en_cours = None;
                return si(voulu != 0, EvenementLecteur::Erreur);
            }
            Signal::Fini { entree, .. }
                if self.accepte.is_none_or(|(c, e)| c != voulu || e != entree) =>
            {
                return Vec::new();
            }
            Signal::Propriete { chargement, .. } if self.en_cours != Some(chargement) => {
                return Vec::new();
            }
            _ => {}
        }
        // Le reste parle du fichier en cours.
        if voulu == 0 || self.en_cours != Some(voulu) {
            return Vec::new();
        }
        match signal {
            Signal::Charge => vec![EvenementLecteur::Pret],
            Signal::Reprise => {
                // Après un déplacement, si petit soit-il, la position se redit.
                self.dite = None;
                si(
                    !std::mem::replace(&mut self.parti, true),
                    EvenementLecteur::PremiereImage,
                )
            }
            Signal::Fini { rate, arrete, .. } => {
                self.en_cours = None;
                match (rate, arrete) {
                    (Some(RIEN_A_LIRE), _) if self.rien_a_lire => vec![EvenementLecteur::RienALire],
                    (Some(_), _) => vec![EvenementLecteur::Erreur],
                    (None, true) => Vec::new(),
                    (None, false) => si(!self.bout, EvenementLecteur::Fin),
                }
            }
            Signal::Propriete { valeur, .. } => self.valeur(valeur),
            _ => Vec::new(),
        }
    }

    fn valeur(&mut self, valeur: Valeur) -> Vec<EvenementLecteur> {
        match valeur {
            Valeur::Position(secondes) => {
                self.position = Some(secondes);
                self.dire_la_position(PAS_DE_POSITION)
            }
            Valeur::Duree(duree) => {
                self.duree = duree;
                self.dire_la_position(PAS_DE_POSITION)
            }
            Valeur::Pause(oui) => {
                let change = self.pause.replace(oui) != Some(oui);
                si(change, EvenementLecteur::EnPause(oui))
            }
            Valeur::Bout(oui) => {
                let avant = std::mem::replace(&mut self.bout, oui);
                if avant || !oui {
                    return Vec::new();
                }
                // La position du bout d'abord, même à moins d'un pas de la dernière dite.
                let mut dits = self.dire_la_position(0.0);
                dits.push(EvenementLecteur::Fin);
                dits
            }
        }
    }

    /// La position, si elle a bougé de `pas` au moins ou si la durée a changé.
    fn dire_la_position(&mut self, pas: f64) -> Vec<EvenementLecteur> {
        let Some(secondes) = self.position else {
            return Vec::new();
        };
        let duree = self.duree;
        let bouge = self.dite.is_none_or(|(avant, duree_dite)| {
            let ecart = (secondes - avant).abs();
            duree_dite != duree || (ecart > 0.0 && ecart >= pas)
        });
        if bouge {
            self.dite = Some((secondes, duree));
        }
        si(bouge, EvenementLecteur::Position { secondes, duree })
    }
}

fn si(oui: bool, evenement: EvenementLecteur) -> Vec<EvenementLecteur> {
    if oui { vec![evenement] } else { Vec::new() }
}
