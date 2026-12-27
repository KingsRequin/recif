//! Un document Office dans l'aperçu (R279) : ce que l'on en sait sans Office, et où en est son
//! gestionnaire. Celui-ci est sur un autre fil (`hotes.rs`) : [`Office`] dit les ordres à lui donner,
//! d'après ce que l'aperçu montre, et prend ce qu'il annonce.
//!
//! La vignette de Windows tient la place tant que le document n'est pas là, et chaque fois que sa
//! fenêtre enfant se cache. Sans vignette, c'est le pictogramme de sa famille : jamais un vide.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use recif_apercu::Echec;
use recif_apercu::office::{
    Contenu, Defilement, EvenementOffice, RectPx, Teintes, contenu_de, est_protege,
    vient_d_internet,
};
use recif_core::apercu::lecteur::{INACTIVITE_AVANT_LIBERATION_MS, liberer_le_lecteur};
use recif_core::apercu::{Genre, Info, Jeton, Sujet};
use recif_core::chemin::meme_chemin;

use super::video::{AVANT_DE_LIRE, FENETRE_OCCUPEE};
use super::{Apercu, EtatApercu, Lu, Visibilite, texte};
use crate::exterieur::OrdreOffice;

/// La phrase d'un document refusé, marqué par Windows comme venu d'Internet.
pub const VENU_D_INTERNET: &str = "Ce document vient d'Internet : Office n'en montre pas d'aperçu.";

/// Un cran de molette, comme le compte Windows.
const CRAN: f32 = 120.0;

/// Lit ce que `chemin` dit de lui. Un document à mot de passe ne va pas jusqu'à Office, qui le
/// demanderait dans une fenêtre à lui ; ni un fichier qui n'a du document que le nom (R931) : du texte se
/// montre comme un texte, le reste garde sa fiche.
pub(super) fn lire(chemin: &Path, jeton: &Jeton) -> (Result<Lu, Echec>, Vec<Info>) {
    let lu = match contenu_de(chemin) {
        Contenu::Texte => return texte::lire(chemin, Genre::Texte, jeton),
        Contenu::Autre => Err(Echec::FauxDocument),
        Contenu::Document if est_protege(chemin) => Err(Echec::Protege),
        Contenu::Document => Ok(Lu::Office {
            d_internet: vient_d_internet(chemin),
        }),
    };
    (lu, Vec::new())
}

/// Un document, et la version de son fichier (R314).
type Document = (u32, u64);

/// Où en est le document montré.
#[derive(Debug, Default)]
pub struct Office {
    etape: Etape,
    /// Le document qui attend, et l'heure où il part.
    attend: Option<(Document, Duration)>,
    /// La place donnée au gestionnaire.
    place: RectPx,
    /// Celles qu'il a reçues ; aucune avant le premier document.
    teintes: Option<Teintes>,
    /// Les documents demandés qui n'ont pas eu leur réponse : seule celle du dernier compte.
    sans_reponse: u32,
    /// Le fichier demandé en dernier, et ceux que le gestionnaire n'a pas encore dit retirés.
    fichier: PathBuf,
    a_retirer: VecDeque<PathBuf>,
    /// Le sujet que l'utilisateur a ouvert dans son appli avant qu'il ne se montre : il garde sa fiche.
    ouvert: Option<u32>,
    /// Un gestionnaire a pu naître depuis la dernière libération.
    a_liberer: bool,
    /// L'heure depuis laquelle il ne montre plus rien ; `None` pendant un document.
    inactif_depuis: Option<Duration>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Etape {
    #[default]
    Repos,
    /// Demandé au gestionnaire.
    Demande(Document),
    /// Il est dans la fenêtre enfant.
    Montre(Document),
    /// Rien ne le montre ; `refuse`, un gestionnaire l'a eu.
    Fiche { document: Document, refuse: bool },
}

impl Etape {
    fn document(self) -> Option<Document> {
        match self {
            Etape::Repos => None,
            Etape::Demande(document) | Etape::Montre(document) | Etape::Fiche { document, .. } => {
                Some(document)
            }
        }
    }
}

/// Ce que l'aperçu veut du gestionnaire, à l'heure `maintenant` de son horloge.
struct Voulu<'a> {
    /// Le document montré et son fichier ; aucun, rien ne se montre.
    document: Option<(Document, &'a Path)>,
    /// La fenêtre ne se voit plus : le gestionnaire est lâché tout de suite.
    fenetre_cachee: bool,
    /// La fenêtre peut porter le document.
    prete: bool,
    place: RectPx,
    teintes: Teintes,
    maintenant: Duration,
}

impl Office {
    /// Le document se voit dans la fenêtre enfant.
    pub fn est_montre(&self) -> bool {
        matches!(self.etape, Etape::Montre(_))
    }

    /// Un gestionnaire a refusé le document, ou aucun ne le connaît.
    fn est_sans_document(&self) -> bool {
        matches!(self.etape, Etape::Fiche { .. })
    }

    /// Vrai si le gestionnaire a peut-être ouvert un fichier qui vérifie `critere`.
    pub(super) fn tient(&self, critere: impl Fn(&Path) -> bool) -> bool {
        let montre = matches!(self.etape, Etape::Demande(_) | Etape::Montre(_));
        montre && critere(&self.fichier) || self.a_retirer.iter().any(|f| critere(f))
    }

    fn est_refuse(&self) -> bool {
        matches!(self.etape, Etape::Fiche { refuse: true, .. })
    }

    /// Les ordres à donner pour en venir à `voulu`, et le délai après lequel il faut y revenir. Ils
    /// n'ont pas encore leur fenêtre enfant.
    fn suivre(&mut self, voulu: &Voulu) -> (Vec<OrdreOffice>, Option<Duration>) {
        let mut ordres = Vec::new();
        let document = voulu.document.map(|(document, _)| document);
        let ici = self.etape.document();
        if ici.is_some() && ici != document {
            if matches!(self.etape, Etape::Demande(_) | Etape::Montre(_)) {
                self.retirer(voulu.maintenant, &mut ordres);
            }
            self.etape = Etape::Repos;
        }
        let tenu = matches!(self.etape, Etape::Demande(_) | Etape::Montre(_));
        if tenu && self.place != voulu.place {
            self.place = voulu.place;
            ordres.push(OrdreOffice::Deplacer(voulu.place));
        }
        if tenu && self.teintes.replace(voulu.teintes) != Some(voulu.teintes) {
            ordres.push(OrdreOffice::Teindre(voulu.teintes));
        }
        let depart = self.montrer_a_son_heure(voulu, &mut ordres);
        let liberation = self.liberer(voulu, &mut ordres);
        (ordres, depart.into_iter().chain(liberation).min())
    }

    fn retirer(&mut self, maintenant: Duration, ordres: &mut Vec<OrdreOffice>) {
        ordres.push(OrdreOffice::Retirer);
        self.a_retirer.push_back(std::mem::take(&mut self.fichier));
        self.inactif_depuis = Some(maintenant);
    }

    /// Demande le document voulu, s'il ne l'est pas déjà, [`AVANT_DE_LIRE`] après son arrivée : ceux que
    /// l'on ne fait que passer ne lancent pas Word. Rend le délai qui reste.
    fn montrer_a_son_heure(
        &mut self,
        voulu: &Voulu,
        ordres: &mut Vec<OrdreOffice>,
    ) -> Option<Duration> {
        let Some((document, chemin)) = voulu.document.filter(|_| self.etape == Etape::Repos) else {
            self.attend = None;
            return None;
        };
        let depart = match self.attend {
            Some((attendu, depart)) if attendu == document => depart,
            _ => voulu.maintenant + AVANT_DE_LIRE,
        };
        self.attend = Some((document, depart));
        if voulu.maintenant < depart {
            return Some(depart - voulu.maintenant);
        }
        if !voulu.prete {
            return Some(FENETRE_OCCUPEE);
        }
        ordres.push(OrdreOffice::Montrer {
            chemin: chemin.to_path_buf(),
            hwnd: None,
            rect: voulu.place,
            teintes: voulu.teintes,
        });
        self.etape = Etape::Demande(document);
        self.fichier = chemin.to_path_buf();
        self.attend = None;
        self.place = voulu.place;
        self.teintes = Some(voulu.teintes);
        self.sans_reponse += 1;
        self.a_liberer = true;
        self.inactif_depuis = None;
        None
    }

    /// Lâche le gestionnaire qui ne montre plus rien, après 30 s comme mpv (R276), ou avec sa
    /// fenêtre ; le délai qui reste.
    fn liberer(&mut self, voulu: &Voulu, ordres: &mut Vec<OrdreOffice>) -> Option<Duration> {
        if !self.a_liberer {
            return None;
        }
        if !voulu.fenetre_cachee {
            let inactif = voulu.maintenant.saturating_sub(self.inactif_depuis?);
            if !liberer_le_lecteur(inactif.as_millis() as u64) {
                return Some(Duration::from_millis(INACTIVITE_AVANT_LIBERATION_MS) - inactif);
            }
        }
        ordres.push(OrdreOffice::Liberer);
        self.a_liberer = false;
        self.inactif_depuis = None;
        None
    }

    /// Le gestionnaire annonce `evenement`.
    fn recevoir(&mut self, evenement: &EvenementOffice, maintenant: Duration) {
        let montre = match evenement {
            EvenementOffice::Montre => true,
            EvenementOffice::Aucun | EvenementOffice::Echec => false,
            EvenementOffice::Retire => {
                self.a_retirer.pop_front();
                return;
            }
            EvenementOffice::Perdu => {
                // Celui qui se demande encore aura sa réponse.
                if matches!(self.etape, Etape::Montre(_)) {
                    self.etape = Etape::Repos;
                    self.inactif_depuis = Some(maintenant);
                }
                return;
            }
            EvenementOffice::Touche(_)
            | EvenementOffice::BasculerApercu
            | EvenementOffice::Libere => return,
        };
        self.sans_reponse = self.sans_reponse.saturating_sub(1);
        let Etape::Demande(document) = self.etape else {
            return;
        };
        if self.sans_reponse > 0 {
            return;
        }
        if montre {
            self.etape = Etape::Montre(document);
        } else {
            self.etape = Etape::Fiche {
                document,
                refuse: *evenement == EvenementOffice::Echec,
            };
            self.inactif_depuis = Some(maintenant);
        }
    }
}

impl EtatApercu {
    /// Vrai si un document Office est montré, ou son affiche en attendant.
    pub(super) fn est_un_document(&self) -> bool {
        matches!(&self.lu, Some(Ok(Lu::Office { .. })))
    }

    fn est_ouvert_ailleurs(&self) -> bool {
        self.office.ouvert == Some(self.numero_du_sujet)
    }

    /// Rien ne montre le document : sa fiche.
    pub fn est_sans_document(&self) -> bool {
        self.est_ouvert_ailleurs() || self.office.est_sans_document()
    }

    /// Pourquoi le document ne se montre pas, si l'on peut en dire quelque chose.
    pub(super) fn refus_du_document(&self) -> Option<&'static str> {
        let d_internet = matches!(&self.lu, Some(Ok(Lu::Office { d_internet: true })));
        (d_internet && self.office.est_refuse()).then_some(VENU_D_INTERNET)
    }

    /// La place du document dans sa fenêtre enfant, qui prend tout le média, en pixels de l'écran.
    fn place_du_document(&self) -> RectPx {
        let (largeur, hauteur) = self.cadre().zone;
        let px = |logique: f32| (logique * self.echelle).round().max(1.0) as i32;
        (0, 0, px(largeur), px(hauteur))
    }
}

impl Apercu {
    /// Accorde le gestionnaire d'Office à ce que l'aperçu montre : les ordres à lui donner, et le délai
    /// avant d'y revenir. `prete`, la fenêtre peut porter le document.
    pub fn suivre_les_documents(
        &mut self,
        teintes: Teintes,
        prete: bool,
        maintenant: Duration,
    ) -> (Vec<OrdreOffice>, Option<Duration>) {
        let visible = self.est_visible() && !self.est_suspendu();
        let etat = &mut self.etat;
        let place = etat.place_du_document();
        let document = match &etat.sujet {
            Sujet::Fichier { element, .. }
                if visible && etat.est_un_document() && !etat.est_ouvert_ailleurs() =>
            {
                Some((
                    (etat.numero_du_sujet, etat.revision_lue),
                    element.chemin.as_path(),
                ))
            }
            _ => None,
        };
        etat.office.suivre(&Voulu {
            document,
            fenetre_cachee: self.visibilite == Visibilite::FenetreCachee,
            prete,
            place,
            teintes,
            maintenant,
        })
    }

    /// L'utilisateur ouvre `chemin` dans son appli. S'il n'est pas encore montré, il ne le sera pas : son
    /// appli ne l'ouvre pas à deux endroits à la fois.
    pub fn s_ouvre(&mut self, chemin: &Path) {
        let etat = &mut self.etat;
        if let Sujet::Fichier { element, .. } = &etat.sujet
            && meme_chemin(&element.chemin, chemin)
        {
            etat.office.ouvert = (!etat.office.est_montre()).then_some(etat.numero_du_sujet);
        }
    }

    /// Le gestionnaire d'Office annonce `evenement`.
    pub fn recevoir_d_office(&mut self, evenement: &EvenementOffice, maintenant: Duration) {
        self.etat.office.recevoir(evenement, maintenant);
    }

    /// `crans` de molette (positifs vers le haut, ou vers la gauche) au point `point` du média, pour le
    /// document montré ; aucun ordre sans lui.
    pub fn defiler_le_document(
        &self,
        crans: f32,
        en_largeur: bool,
        point: (f32, f32),
    ) -> Option<OrdreOffice> {
        let etat = &self.etat;
        let px = |logique: f32| (logique * etat.echelle).round() as i32;
        etat.office.est_montre().then(|| {
            OrdreOffice::Defiler(Defilement {
                delta: (crans * CRAN).round() as i32,
                en_largeur,
                point: (px(point.0), px(point.1)),
            })
        })
    }
}
