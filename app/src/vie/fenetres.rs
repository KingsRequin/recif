//! La naissance, l'affichage, la fermeture et la mise en réserve des fenêtres principales.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use recif_core::place::{Ecran, Place, Rect, place_a_l_ouverture};
use recif_core::session::FenetreRetenue;
use recif_lien::choix::DossierDAilleurs;
use recif_sys::chrome::BarreDeTitre;
use recif_sys::instance::DepuisWindows;
use recif_sys::{place, systeme};
use recif_ui::FenetrePrincipale;
use slint::ComponentHandle;

use super::placement::{ecran_voulu, place_voulue, sert_sur};
use super::regle::{DELAI_REGLE, avis_de_recreation};
use super::reserve::Reserve;
use super::{RAISON_RETENUE, Vie, avec_vie, fin_de_session};
use crate::essai::rafale;
use crate::incidents::{self, signaler};
use crate::journal::{self, decimale, mo};
use crate::lancement::EssaiFenetre;
use crate::liaison::{self, Liaison};
use crate::navigation::decrit::Depart;
use crate::navigation::dossier_de_depart;
use crate::onglets_fermes::Ferme;
use crate::{fenetre, theme};

/// Une fenêtre principale.
pub(super) struct Fenetre {
    pub(super) numero: u64,
    pub(super) ui: FenetrePrincipale,
    pub(super) barre: Rc<BarreDeTitre>,
    /// Sa navigation : elle part avec la fenêtre, sauf si celle-ci n'est que cachée.
    _liaison: Rc<RefCell<Liaison>>,
    pub(super) visible: bool,
    /// Créée par Windows sans que la barre de titre maison l'ait prise (son crochet a échoué) : elle se
    /// voit et sert, sans [`Self::hwnd`].
    pub(super) sans_barre: bool,
    /// Elle s'est peinte depuis qu'elle se montre.
    pub(super) peinte: bool,
    /// À mettre devant dès que Windows l'aura créée (voir [`Vie::passer_devant`]).
    pub(super) a_mettre_devant: Cell<bool>,
    /// Préparée en fond, pas encore peinte et cachée (voir [`Vie::preparer_en_fond`]).
    en_naissance: bool,
    /// Où en est sa mise en réserve.
    reserve: Reserve,
    /// La minuterie de sa naissance en fond ou de sa mise en réserve : la fin de la transition
    /// de Windows à attendre, ou la peinture attendue qui ne vient pas.
    minuterie: slint::Timer,
    /// Jamais montrée à l'utilisateur : préparée en fond.
    jamais_montree: bool,
    /// Rendue à sa taille, cachée, après sa réserve : son image est encore celle de la fenêtre
    /// rapetissée, que DWM montrerait avant la première peinture. Voilée à son prochain
    /// affichage (voir [`Vie::montrer`]).
    a_repeindre: bool,
    /// L'onglet venu d'une autre fenêtre pour elle, rendu si elle ne se montre pas (R698).
    a_rendre: Option<Ferme>,
    /// Ce que la session en retenait à sa dernière description, d'abord celle de sa demande.
    pub(super) connue: RefCell<FenetreRetenue>,
}

/// Une demande d'ouverture qui attend la fin d'une naissance.
pub(super) enum EnAttente {
    Fenetre(Depart, Instant),
    /// Celle de Windows garde son heure limite, et trouvera peut-être une fenêtre où s'ouvrir.
    Windows(DepuisWindows, Instant, DossierDAilleurs),
}

impl EnAttente {
    /// Ce que la session en retient : rien de ce que Windows demande, qu'il ouvrira lui-même si Récif s'arrête.
    pub(super) fn retenue(&self) -> Option<FenetreRetenue> {
        match self {
            Self::Fenetre(depart, _) => Some(depart.retenue()),
            Self::Windows(..) => None,
        }
    }
}

/// Comment naît une fenêtre.
#[derive(Debug, Clone, Copy)]
enum Naissance {
    /// Montrée aussitôt ; le commentaire va au journal avec son temps d'affichage.
    Montree(&'static str),
    /// Montrée aussitôt, à la place de celle que la règle des 5 minutes a détruite : son temps
    /// d'affichage va aussi dans sa barre d'état (R33).
    Recreee,
    /// La fenêtre d'essai (R325) : montrée aussitôt, son cadre visible sur sa place.
    Essai,
    /// Peinte une fois sans se voir, puis cachée et gardée prête (R28).
    EnFond,
}

/// Le temps laissé à une fenêtre masquée pour la peinture attendue (la première de la fenêtre
/// préparée en fond, ou celle de la fenêtre rapetissée qui part en réserve) : au-delà, la suite
/// se fait sans l'attendre.
const DELAI_PEINTURE_MASQUEE: Duration = Duration::from_secs(2);

/// Le temps laissé à la transition de Windows (animation de fermeture, quand les animations sont
/// actives) avant de mettre en réserve la dernière fenêtre fermée : la montrer de nouveau,
/// même masquée, couperait l'animation.
const ATTENTE_TRANSITION: Duration = Duration::from_millis(300);

/// Au-delà, la fenêtre que winit n'a toujours pas créée est lâchée : la création prend d'ordinaire
/// 20 à 100 ms.
pub(super) const ATTENTE_NAISSANCE: Duration = Duration::from_secs(2);

/// Au bout de [`ATTENTE_NAISSANCE`], le temps laissé à winit pour un tour de boucle entier : il ne crée
/// ses fenêtres qu'à la fin d'un tour. Nul, il passerait dans le même tour : Slint revoit ses minuteries
/// après chaque événement.
pub(super) const TOUR_DE_PLUS: Duration = Duration::from_millis(100);

/// Le temps laissé au lecteur de vidéo et à Office pour quitter une fenêtre qui s'en va (R295) : ils y
/// mettent d'ordinaire moins d'une seconde.
const ATTENTE_LIBERATION: Duration = Duration::from_secs(5);

impl Fenetre {
    /// La fenêtre Windows, une fois que winit l'a créée.
    pub(super) fn hwnd(&self) -> Option<isize> {
        self.barre.hwnd()
    }

    /// Vrai si Windows l'a créée, pour ce que Récif en sait.
    pub(super) fn est_nee(&self) -> bool {
        self.hwnd().is_some() || self.sans_barre
    }

    /// Elle aurait dû naître. Si winit l'a créée sans sa barre de titre, elle est gardée telle quelle, et
    /// sa barre ne se posera pas sur la fenêtre suivante. Vrai si elle existe.
    fn constater_la_naissance(&mut self) -> bool {
        if !self.est_nee() && fenetre::est_creee(&self.ui) {
            signaler(format_args!(
                "Fenêtre {} créée sans la barre de titre de Récif : gardée ainsi",
                self.numero
            ));
            self.barre.abandonner();
            self.sans_barre = true;
            // Sa barre l'aurait dit.
            self.peinte = true;
        }
        self.est_nee()
    }

    /// Cachée, elle prend cette place, où elle se montrera.
    fn aller_a(&self, voulue: &Place) {
        if let Some(h) = self.hwnd()
            && let Err(e) = place::poser_cachee(h, &voulue.rect)
        {
            signaler(format_args!(
                "Place de la fenêtre {} non posée : {e}",
                self.numero
            ));
        }
        self.ui.window().set_maximized(voulue.agrandie);
    }
}

/// Cache la fenêtre `f` et la rend ordinaire (ni outil ni masquée par DWM), puis, rapetissée,
/// lui rend son rectangle `rect` (voir [`Vie::mettre_en_reserve`]) : elle sera voilée à son
/// prochain affichage.
fn ranger(f: &mut Fenetre, rect: Option<Rect>) {
    if let Err(e) = f.ui.hide() {
        signaler(format_args!(
            "Fenêtre {} impossible à cacher : {e}",
            f.numero
        ));
    }
    f.barre.sortir_de_la_discretion();
    if let (Some(h), Some(rect)) = (f.hwnd(), rect) {
        f.a_repeindre = true;
        if let Err(e) = place::reprendre_sa_taille(h, &rect) {
            signaler(format_args!(
                "Fenêtre {} non rendue à sa taille : {e}",
                f.numero
            ));
        }
    }
}

impl Vie {
    /// Vrai si une fenêtre n'a pas fini de naître, ou de partir en réserve. Une fenêtre montrée
    /// que winit n'a pas encore créée attend sa barre de titre, préparée la dernière : une autre
    /// préparée maintenant pourrait la lui prendre. Une fenêtre préparée en fond, pas encore
    /// peinte et cachée, sera resservie ; de même la fenêtre qui se peint rapetissée pour sa
    /// réserve (pas celle qui attend la fin de la transition de fermeture : une demande la
    /// montre telle quelle).
    pub(super) fn naissance_en_cours(&self) -> bool {
        self.fenetres.iter().any(|f| {
            (f.visible && !f.est_nee()) || f.en_naissance || f.reserve.retient_les_demandes()
        })
    }

    /// Une fenêtre sur `depart`, ou la demande attend la fin de la naissance en cours (voir
    /// [`Self::relancer_les_demandes`]).
    pub(super) fn ouvrir_fenetre(&mut self, depart: Depart, debut: Instant) {
        if self.une_fenetre_attendrait() {
            self.attendre_une_naissance(EnAttente::Fenetre(depart, debut));
            return;
        }
        self.ouvrir_fenetre_maintenant(depart, debut);
    }

    /// Vrai si une fenêtre demandée maintenant attendrait son tour.
    pub(super) fn une_fenetre_attendrait(&self) -> bool {
        self.naissance_en_cours() || !self.en_attente.is_empty()
    }

    pub(super) fn attendre_une_naissance(&mut self, demande: EnAttente) {
        self.en_attente.push_back(demande);
        if !self.garde_naissance.running() {
            self.garder_la_naissance();
        }
    }

    /// La première demande de la file passe. Faux s'il n'y en a pas.
    pub(super) fn relancer_la_premiere(&mut self) -> bool {
        match self.en_attente.pop_front() {
            Some(EnAttente::Fenetre(depart, debut)) => {
                self.ouvrir_fenetre_maintenant(depart, debut);
            }
            Some(EnAttente::Windows(demande, debut, conduite)) => {
                self.montrer_d_ailleurs_maintenant(demande, debut, conduite);
            }
            None => return false,
        }
        true
    }

    /// Une fenêtre n'est pas née. L'onglet venu d'une autre pour elle y attend Ctrl+Maj+T (R698) ; le
    /// reste, `retenue`, rejoint la session (R628) : jamais les deux.
    fn rendre(&mut self, ferme: Option<Ferme>, retenue: FenetreRetenue) {
        match ferme {
            Some(ferme) => liaison::rendre_l_onglet(ferme),
            None => self.mettre_en_attente(retenue),
        }
        self.ecrire();
    }

    /// Une naissance ou une mise en réserve a fini (fenêtre créée par winit, fenêtre préparée
    /// puis gardée cachée, fenêtre lâchée) : les demandes qui attendaient passent, dans l'ordre,
    /// tant qu'aucune autre naissance ne commence. Celle qui commence a tout son temps, et la garde,
    /// même si plus rien n'attend après elle.
    pub(super) fn relancer_les_demandes(&mut self) {
        self.mettre_devant_les_nees();
        self.dire_les_montrees();
        while !self.naissance_en_cours() && self.relancer_la_premiere() {}
        self.garde_naissance.stop();
        if self.une_fenetre_attendrait() {
            self.garder_la_naissance();
        }
        self.avancer_win_e();
    }

    /// Voir [`Self::naissance_trop_longue`]. Le délai passé, winit a encore un tour de boucle
    /// ([`TOUR_DE_PLUS`]) : l'interface était peut-être prise tout ce temps, ou la boucle pas encore
    /// lancée.
    fn garder_la_naissance(&self) {
        self.garde_naissance
            .start(slint::TimerMode::SingleShot, ATTENTE_NAISSANCE, || {
                avec_vie(|vie| {
                    vie.garde_naissance
                        .start(slint::TimerMode::SingleShot, TOUR_DE_PLUS, || {
                            avec_vie(Vie::naissance_trop_longue);
                        });
                });
            });
    }

    /// Au bout de [`ATTENTE_NAISSANCE`], une fenêtre montrée que winit n'a toujours pas créée est
    /// lâchée, avec sa barre de titre, seule ou non : ce qu'elle montrait se retrouve, et les
    /// demandes suivantes passent. Créée sans sa barre de titre, elle est gardée. Une fenêtre préparée
    /// en fond, ou qui part en réserve, a sa propre limite ([`DELAI_PEINTURE_MASQUEE`]).
    pub(super) fn naissance_trop_longue(&mut self) {
        let mut i = 0;
        while i < self.fenetres.len() {
            let f = &mut self.fenetres[i];
            if f.visible && !f.constater_la_naissance() {
                signaler(format_args!(
                    "Fenêtre {} jamais créée au bout de 2 s : lâchée",
                    f.numero
                ));
                f.barre.abandonner();
                let mut f = self.fenetres.remove(i);
                let (ferme, retenue) = (f.a_rendre.take(), f.decrire());
                self.lacher(f);
                self.rendre(ferme, retenue);
            } else {
                i += 1;
            }
        }
        self.relancer_les_demandes();
        // Un essai sans fenêtre n'aurait plus rien pour s'arrêter.
        if self.place_d_essai.is_some() && self.fenetres.is_empty() {
            let _ = slint::quit_event_loop();
        }
    }

    /// Une fenêtre sur `depart` : la fenêtre cachée si elle est sur l'écran voulu, sinon une
    /// nouvelle.
    pub(super) fn ouvrir_fenetre_maintenant(&mut self, depart: Depart, debut: Instant) {
        let voulue = place_voulue(&depart);
        if let Some(rect) = self.place_d_essai {
            let rect = voulue.map_or(rect, |voulue| voulue.place.rect);
            if let Err(e) = self.creer_l_essai(&depart, rect, debut) {
                signaler(format_args!("Fenêtre d'essai impossible à créer : {e}"));
                self.rendre(depart.a_rendre(), depart.retenue());
            }
            return;
        }
        let ecran = ecran_voulu(&depart, place::ecran_courant);
        if let Some(i) = self.fenetres.iter().position(|f| !f.visible) {
            let meme_ecran = match (self.fenetres[i].hwnd(), &ecran) {
                (Some(h), Some(ecran)) => {
                    place::ecran_de(h).is_some_and(|sien| sert_sur(&sien, ecran))
                }
                _ => true,
            };
            if meme_ecran {
                let numero = self.fenetres[i].numero;
                let vides = std::mem::take(&mut self.caches_vides);
                let comment = match (self.fenetres[i].jamais_montree, vides) {
                    (true, false) => "préparée en fond",
                    (true, true) => "préparée en fond, caches vidés",
                    (false, false) => "gardée cachée",
                    (false, true) => "gardée cachée, caches vidés",
                };
                if let Some(voulue) = voulue {
                    self.fenetres[i].aller_a(&voulue.place);
                }
                self.fenetres[i].a_rendre = depart.a_rendre();
                self.fenetres[i].connue.replace(depart.retenue());
                liaison::recommencer(numero, depart, !self.etat.apercu_ferme);
                self.montrer(i, debut, comment, false);
                return;
            }
            // Cachée sur un autre écran : elle laisse la place à une fenêtre sur celui-ci.
            let ancienne = self.fenetres.remove(i);
            journal::debug(format_args!(
                "Fenêtre {} détruite : cachée sur un autre écran",
                ancienne.numero
            ));
            self.lacher(ancienne);
        }
        self.caches_vides = false;
        let naissance = if std::mem::take(&mut self.detruite_par_la_regle) {
            Naissance::Recreee
        } else {
            Naissance::Montree("créée")
        };
        let place = match voulue {
            Some(voulue) => Some(voulue.place),
            None => self.place_sur(ecran.as_ref()),
        };
        if let Err(e) = self.creer_fenetre(&depart, place, debut, naissance) {
            signaler(format_args!("Fenêtre impossible à créer : {e}"));
            self.rendre(depart.a_rendre(), depart.retenue());
        }
    }

    /// `--fond` : une fenêtre sur le dossier de démarrage, sur l'écran de la souris (celui où la
    /// première s'ouvrira d'après la règle de place), peinte sans se voir puis cachée.
    pub(super) fn preparer_en_fond(&mut self, debut: Instant) {
        let place = self.place_sur(place::ecran_courant().as_ref());
        if let Err(e) = self.creer_fenetre(&Depart::Demarrage, place, debut, Naissance::EnFond) {
            signaler(format_args!("Fenêtre prête impossible à préparer : {e}"));
        }
    }

    /// `--essai-fenetre` (R325) : la fenêtre d'essai, à sa place, sur son dossier, l'aperçu
    /// ouvert ou fermé comme demandé (l'état n'est pas écrit : rien n'en reste), et le nom à
    /// choisir choisi dès que la liste le montre. Elle se montre sans s'activer.
    pub(super) fn ouvrir_l_essai(&mut self, essai: EssaiFenetre, debut: Instant) {
        if let Some(ouvert) = essai.apercu {
            self.etat.apercu_ferme = !ouvert;
        }
        let depart = dossier_de_depart(essai.dossier);
        let rect = essai.place;
        let en_face = (essai.second.as_ref())
            .map_or_else(String::new, |second| format!(" et {}", second.display()));
        journal::info(format_args!(
            "Fenêtre d'essai sur {}{en_face} : {}×{} px en ({}, {})",
            depart.display(),
            rect.largeur(),
            rect.hauteur(),
            rect.gauche,
            rect.haut
        ));
        if let Err(e) = self.creer_l_essai(&Depart::sur(depart.clone(), essai.second), rect, debut)
        {
            signaler(format_args!("Fenêtre d'essai impossible à créer : {e}"));
            let _ = slint::quit_event_loop();
            return;
        }
        if let (Some(nom), Some(f)) = (essai.choisir, self.fenetres.last()) {
            liaison::choisir_a_l_arrivee(f.numero, depart.join(nom));
            if let Some(demande) = essai.rafale {
                rafale::lancer(f.numero, demande);
            }
        }
    }

    fn creer_l_essai(
        &mut self,
        depart: &Depart,
        rect: Rect,
        debut: Instant,
    ) -> Result<(), slint::PlatformError> {
        let place = Place {
            rect,
            agrandie: false,
        };
        self.creer_fenetre(depart, Some(place), debut, Naissance::Essai)
    }

    /// La place d'une fenêtre qui s'ouvre sur `ecran` (voir [`place_a_l_ouverture`]) ; sans
    /// écran connu, aucune : elle s'ouvre agrandie.
    fn place_sur(&self, ecran: Option<&Ecran>) -> Option<Place> {
        ecran.map(|ecran| place_a_l_ouverture(&self.etat.places, ecran))
    }

    /// La seule fonction qui crée une fenêtre : sa barre de titre est préparée, puis elle est
    /// montrée aussitôt (R19), à `place` (agrandie sans elle) ; ou, née en fond, peinte sans se
    /// voir.
    fn creer_fenetre(
        &mut self,
        depart: &Depart,
        place: Option<Place>,
        debut: Instant,
        naissance: Naissance,
    ) -> Result<(), slint::PlatformError> {
        let numero = liaison::reserver();
        let t = Instant::now();
        let (ui, barre) = fenetre::creer(numero)?;
        let composant = t.elapsed();
        // La taille d'abord : la liaison place l'aperçu d'après elle dès son branchement, avant
        // la première réponse de la lecture du dossier. Posée après, elle ne le replaçait qu'au
        // tour suivant de la boucle, et un élément choisi dès son arrivée (`--choisir`) pouvait
        // finir sous l'aperçu, la liste rétrécie après coup.
        let fenetre = ui.window();
        let rect = match place {
            Some(pose) => {
                let rect = pose.rect;
                // winit crée la fenêtre sur l'écran de cette position. La taille donnée évite que
                // Slint la ramène à sa taille préférée (piège 3) ; la place exacte est posée à la
                // naissance de la fenêtre, avant qu'elle ne se montre (piège 5). Physique et non
                // logique comme le dit le piège 3 : Slint 1.19.1 ne redemande une taille physique
                // au changement d'échelle que sous Wayland (`physical_size_before_scale_factor`),
                // et l'échelle de l'écran visé n'est pas connue ici. Vérifié à 150 % :
                // agrandie, puis rétablie et rouverte au pixel près.
                fenetre.set_position(slint::PhysicalPosition::new(rect.gauche, rect.haut));
                fenetre.set_size(slint::PhysicalSize::new(
                    rect.largeur().max(1) as u32,
                    rect.hauteur().max(1) as u32,
                ));
                fenetre.set_maximized(pose.agrandie);
                Some(rect)
            }
            None => {
                fenetre.set_maximized(true);
                None
            }
        };
        let liaison = liaison::brancher(numero, &ui, depart, !self.etat.apercu_ferme);
        if journal::detaille() {
            journal::debug(format_args!(
                "Fenêtre {numero} : composant en {} ms, liaison en {} ms",
                decimale(composant.as_secs_f64() * 1000.0, 1),
                decimale((t.elapsed() - composant).as_secs_f64() * 1000.0, 1)
            ));
        }
        ui.window().on_close_requested(move || {
            // Hors de l'événement de la fenêtre : elle peut alors être cachée ou lâchée.
            slint::Timer::single_shot(Duration::ZERO, move || {
                avec_vie(move |vie| vie.fermer(numero));
            });
            slint::CloseRequestResponse::KeepWindowShown
        });
        barre.apres_deplacement(Box::new(move || {
            incidents::sur_la_boucle(
                || format!("la place de la fenêtre {numero} après son déplacement"),
                move || avec_vie(move |vie| vie.deplacee(numero)),
            );
        }));
        barre.a_la_fin_de_session(Box::new(fin_de_session));
        if self.chantier_occupe {
            barre.retenir_la_fin_de_session(Some(RAISON_RETENUE));
        }
        // Les fichiers coupés suivent le presse-papiers : une autre appli qui y pose autre chose
        // les rend ordinaires. Hors de la procédure de fenêtre, comme les autres rappels.
        barre.suivre_le_presse_papiers(Box::new(|| {
            incidents::sur_la_boucle(
                || "le changement du presse-papiers",
                liaison::actions::presse_papiers_change,
            );
        }));
        // Ce qu'on y dépose (glisser-déposer entrant) : sa cible OLE vit avec la fenêtre
        // Windows, de sa création à sa destruction.
        barre.accepter_les_depots(liaison::depot::hote(numero, ui.as_weak()));
        if self.essai_masque {
            barre.naitre_discrete();
        }
        match naissance {
            // Sans voile, Windows la montrerait blanche jusqu'à sa première image.
            Naissance::Montree(_) | Naissance::Recreee | Naissance::Essai => {
                barre.voiler_jusqu_a_la_prochaine_peinture();
            }
            Naissance::EnFond => barre.naitre_discrete(),
        }
        // La place d'une fenêtre est son rectangle, cadre invisible compris (comme Windows la
        // rend) ; celle de la fenêtre d'essai, son cadre visible (`--place`, R325).
        let au_cadre_visible = matches!(naissance, Naissance::Essai);
        barre.a_la_creation(Box::new(move |hwnd| {
            if let Some(rect) = rect {
                let posee = if au_cadre_visible {
                    place::poser_cachee_au_cadre_visible(hwnd, &rect)
                } else {
                    place::poser_cachee(hwnd, &rect)
                };
                if let Err(e) = posee {
                    signaler(format_args!("Place de la fenêtre non posée : {e}"));
                }
            }
            journal::debug(format_args!(
                "Fenêtre {numero} née {} ms après la demande",
                decimale(debut.elapsed().as_secs_f64() * 1000.0, 1)
            ));
            // Née, elle a pris sa barre de titre : les demandes qui attendaient passent, hors de
            // la procédure de fenêtre.
            incidents::sur_la_boucle(
                || "la reprise des demandes en attente",
                || avec_vie(Vie::relancer_les_demandes),
            );
        }));
        self.fenetres.push(Fenetre {
            numero,
            ui,
            barre,
            _liaison: liaison,
            visible: false,
            sans_barre: false,
            peinte: false,
            a_mettre_devant: Cell::new(false),
            en_naissance: false,
            reserve: Reserve::Aucune,
            minuterie: slint::Timer::default(),
            jamais_montree: true,
            a_repeindre: false,
            a_rendre: depart.a_rendre(),
            connue: RefCell::new(depart.retenue()),
        });
        let i = self.fenetres.len() - 1;
        match naissance {
            Naissance::Montree(comment) => self.montrer(i, debut, comment, false),
            Naissance::Essai => self.montrer(i, debut, "essai", false),
            Naissance::Recreee => {
                self.montrer(i, debut, "recréée après la règle des 5 minutes", true);
            }
            Naissance::EnFond => self.peindre_en_fond(i, debut),
        }
        Ok(())
    }

    /// Montre la fenêtre `i`, née discrète : peinte et composée sans paraître à l'écran, elle
    /// part en réserve après sa première peinture (ou au bout de [`DELAI_PEINTURE_MASQUEE`]).
    fn peindre_en_fond(&mut self, i: usize, debut: Instant) {
        let f = &mut self.fenetres[i];
        let numero = f.numero;
        let cacher = move || {
            avec_vie(move |vie| vie.cacher_apres_naissance(numero, debut));
        };
        f.barre.apres_la_prochaine_peinture(Box::new(move || {
            // Hors de la procédure de fenêtre : Slint ne s'y touche pas.
            incidents::sur_la_boucle(
                || format!("la mise en réserve de la fenêtre {numero}, née en fond"),
                cacher,
            );
        }));
        if let Err(e) = f.ui.show() {
            signaler(format_args!(
                "Fenêtre prête {numero} impossible à peindre : {e} ; lâchée, la première \
                 demandée sera créée"
            ));
            // Gardée, elle resterait masquée et outil : resservie, elle ne se verrait jamais.
            if f.hwnd().is_none() {
                f.barre.abandonner();
            } else {
                f.barre.sortir_de_la_discretion();
            }
            let f = self.fenetres.remove(i);
            self.lacher(f);
            self.relancer_les_demandes();
            return;
        }
        f.en_naissance = true;
        f.minuterie
            .start(slint::TimerMode::SingleShot, DELAI_PEINTURE_MASQUEE, cacher);
    }

    /// La fenêtre préparée en fond est peinte : elle part en réserve.
    fn cacher_apres_naissance(&mut self, numero: u64, debut: Instant) {
        let Some(i) = self
            .fenetres
            .iter()
            .position(|f| f.numero == numero && f.en_naissance)
        else {
            return;
        };
        let f = &mut self.fenetres[i];
        f.minuterie.stop();
        f.en_naissance = false;
        f.constater_la_naissance();
        journal::debug(format_args!(
            "Fenêtre {numero} peinte en fond en {} ms",
            decimale(debut.elapsed().as_secs_f64() * 1000.0, 1)
        ));
        self.mettre_en_reserve(i, "préparée en fond");
    }

    /// La dernière fenêtre fermée, cachée, a laissé jouer la transition de Windows : elle part
    /// en réserve, si aucune demande ne l'a montrée entre-temps.
    fn reserve_apres_la_transition(&mut self, numero: u64) {
        let Some(i) = self.fenetres.iter().position(|f| f.numero == numero) else {
            return;
        };
        if !self.fenetres[i].reserve.sortir_de_l_attente() {
            return;
        }
        self.mettre_en_reserve(i, "cachée");
    }

    /// La fenêtre `i`, qui ne doit plus se voir (née discrète et peinte, ou fermée et cachée),
    /// part en réserve : gardée prête, cachée, sans l'image de sa taille. Le moteur logiciel
    /// garde l'image de sa dernière peinture, celle de l'écran entier pour une fenêtre agrandie
    /// (31 Mo en 4K), et ne la remplace qu'en peignant ; rien ne se peint dans une fenêtre
    /// cachée. Discrète (masquée par DWM, sans bouton ni activation), elle est donc rapetissée,
    /// montrée et peinte à cette taille, puis cachée, et elle reprend son rectangle. Les
    /// demandes attendent la fin, comme pour une naissance. Réduite dans la barre des tâches,
    /// elle est cachée telle quelle.
    fn mettre_en_reserve(&mut self, i: usize, comment: &'static str) {
        let f = &mut self.fenetres[i];
        let numero = f.numero;
        let rect = match f.hwnd() {
            Some(h) if !f.ui.window().is_minimized() => {
                f.barre.redevenir_discrete();
                place::rapetisser(h)
                    .inspect_err(|e| {
                        signaler(format_args!(
                            "Fenêtre {numero} non rapetissée : {e} ; cachée avec son image"
                        ));
                    })
                    .ok()
            }
            _ => None,
        };
        let Some(rect) = rect else {
            ranger(f, None);
            self.tout_est_cache(numero, comment);
            self.relancer_les_demandes();
            return;
        };
        f.reserve = Reserve::EnCours(rect);
        let finir = move || avec_vie(move |vie| vie.finir_la_reserve(numero, comment));
        f.barre.apres_la_prochaine_peinture(Box::new(move || {
            // Hors de la procédure de fenêtre : Slint ne s'y touche pas.
            incidents::sur_la_boucle(
                || format!("la mise en réserve de la fenêtre {numero}"),
                finir,
            );
        }));
        // Cachée après sa fermeture, elle se montre, discrète, pour peindre ; née en fond, elle
        // l'est déjà.
        if let Err(e) = f.ui.show() {
            signaler(format_args!(
                "Fenêtre {numero} non montrée pour sa réserve : {e} ; cachée avec son image"
            ));
            self.finir_la_reserve(numero, comment);
            return;
        }
        f.minuterie
            .start(slint::TimerMode::SingleShot, DELAI_PEINTURE_MASQUEE, finir);
    }

    /// La fenêtre `numero`, rapetissée, s'est peinte (ou ne l'a pas fait à temps) : cachée,
    /// rendue à sa taille, gardée prête selon la règle de la mémoire.
    fn finir_la_reserve(&mut self, numero: u64, comment: &'static str) {
        let Some(f) = self.fenetres.iter_mut().find(|f| f.numero == numero) else {
            return;
        };
        let Some(rect) = f.reserve.finir() else {
            return;
        };
        f.minuterie.stop();
        ranger(f, Some(rect));
        self.tout_est_cache(numero, comment);
        self.relancer_les_demandes();
    }

    /// Montre la fenêtre `i`. Le temps depuis `debut` jusqu'à sa première image va au journal,
    /// et aussi dans sa barre d'état si `dire` (R33).
    fn montrer(&mut self, i: usize, debut: Instant, comment: &'static str, dire: bool) {
        self.minuterie.stop();
        theme::relire();
        let f = &mut self.fenetres[i];
        let numero = f.numero;
        // Fermée à l'instant : elle se montre telle quelle, sans partir en réserve.
        if f.reserve.sortir_de_l_attente() {
            f.minuterie.stop();
        }
        // Sortie de sa réserve, elle reste masquée jusqu'à sa première image à sa taille : DWM
        // composerait d'abord l'image de la fenêtre rapetissée, étirée ou en blanc. Le drapeau
        // ne tombe qu'une fois la fenêtre montrée : restée cachée, elle sera voilée à son
        // prochain affichage. De même si le thème a changé depuis son image.
        if f.a_repeindre || f.barre.a_une_image_d_avant() {
            f.barre.voiler_jusqu_a_la_prochaine_peinture();
        }
        f.peinte = false;
        f.barre.apres_la_prochaine_peinture(Box::new(move || {
            let ms = debut.elapsed().as_secs_f64() * 1000.0;
            journal::info(format_args!(
                "Fenêtre {numero} affichée en {} ms ({comment})",
                decimale(ms, 1)
            ));
            // Hors de la procédure de fenêtre : Slint ne s'y touche pas.
            incidents::sur_la_boucle(
                || format!("la première image de la fenêtre {numero}"),
                move || {
                    if dire {
                        liaison::dire(numero, avis_de_recreation(ms));
                    }
                    avec_vie(move |vie| vie.peinte(numero));
                },
            );
        }));
        if let Err(e) = f.ui.show() {
            signaler(format_args!("Fenêtre {numero} impossible à montrer : {e}"));
            let (ferme, retenue) = (f.a_rendre.take(), f.decrire());
            // Jamais créée, elle lâche sa barre de titre, qui attendait sa naissance.
            if f.hwnd().is_none() {
                f.barre.abandonner();
                let f = self.fenetres.remove(i);
                self.lacher(f);
            }
            self.rendre(ferme, retenue);
            self.relancer_les_demandes();
            return;
        }
        f.visible = true;
        crate::maj::fenetre_montree();
        f.jamais_montree = false;
        f.a_repeindre = false;
        if !f.est_nee() {
            self.garder_la_naissance();
        }
        self.passer_devant(&self.fenetres[i]);
        if let Some(avis) = self.avis_a_dire.take() {
            liaison::dire(numero, avis);
            for remis in self.avis_remis.drain(..) {
                remis();
            }
        }
        liaison::agir(numero, liaison::Liaison::montrer_l_avis_garde);
        self.montre_la_demande(numero, debut);
        self.session_changee();
    }

    /// `f`, qui se voit ou est réduite, passe devant les autres.
    pub(super) fn passer_devant(&self, f: &Fenetre) {
        let fenetre = f.ui.window();
        if fenetre.is_minimized() {
            fenetre.set_minimized(false);
        }
        // La fenêtre d'essai ne prend jamais le premier plan (R325).
        if self.place_d_essai.is_some() {
            return;
        }
        match f.hwnd() {
            Some(h) => systeme::premier_plan(h),
            // winit la créera au tour suivant, et la montrera sans la demander devant : après un Win+E,
            // Windows la laisserait derrière.
            None => f.a_mettre_devant.set(true),
        }
    }

    /// Les fenêtres que Windows vient de créer passent devant, si on l'avait demandé avant leur création. Une fois
    /// devant, ou peintes ([`Self::peinte`]), elles n'y reviennent plus d'elles-mêmes.
    pub(super) fn mettre_devant_les_nees(&self) {
        for f in &self.fenetres {
            let Some(h) = f.hwnd().filter(|_| f.visible && f.a_mettre_devant.get()) else {
                continue;
            };
            systeme::premier_plan(h);
            f.a_mettre_devant.set(!place::au_premier_plan(h));
        }
    }

    /// Fermer la fenêtre `numero` : sa place est retenue, puis elle est cachée, et la transition
    /// de Windows joue. Elle est détruite s'il en reste une autre à l'écran, et quitte la session ; la
    /// dernière y reste, pour la prochaine ouverture (R627), et part en réserve (R6) au bout de
    /// [`ATTENTE_TRANSITION`] ; celle des fenêtres d'essai arrête le processus. Une fenêtre qui ne se
    /// voit plus (cachée, ou qui part en réserve) n'a rien à fermer : elle retiendrait une place
    /// fausse.
    pub(super) fn fermer(&mut self, numero: u64) {
        let Some(i) = self
            .fenetres
            .iter()
            .position(|f| f.numero == numero && f.visible)
        else {
            return;
        };
        self.retenir_les_places(|f| f.numero == numero);
        let autre = self.fenetres.iter().filter(|f| f.visible).count() > 1;
        if !autre && self.en_attente.is_empty() {
            let derniere = self.fenetres[i].decrire();
            self.mettre_en_attente(derniere);
        }
        let f = &mut self.fenetres[i];
        f.visible = false;
        if let Err(e) = f.ui.hide() {
            signaler(format_args!("Fenêtre {numero} impossible à cacher : {e}"));
        }
        self.ecrire();
        // Une fenêtre d'essai n'a pas de réserve : fermer la dernière arrête le processus (R325).
        let sans_reserve = self.place_d_essai.is_some() && self.regle_d_essai.is_none();
        if sans_reserve && !self.fenetres.iter().any(|f| f.visible) {
            journal::info("Fenêtre d'essai fermée");
            if let Err(e) = slint::quit_event_loop() {
                signaler(format_args!("Arrêt de la boucle impossible : {e}"));
            }
            return;
        }
        if self.fenetres.iter().any(|f| f.visible) {
            let f = self.fenetres.remove(i);
            self.lacher(f);
            journal::debug(format_args!("Fenêtre {numero} fermée"));
            return;
        }
        let f = &mut self.fenetres[i];
        f.reserve = Reserve::Attendue;
        f.minuterie.start(
            slint::TimerMode::SingleShot,
            ATTENTE_TRANSITION,
            move || {
                avec_vie(move |vie| vie.reserve_apres_la_transition(numero));
            },
        );
    }

    /// Détruit `fenetre`, cachée ou jamais née : tout de suite, ou, si une vidéo ou un document se
    /// dessine encore dans son enfant, quand il l'a quittée (R295). Il finit dans un autre processus : détruite
    /// sous lui, elle le ferait échouer. S'il ne dit rien, elle reste cachée, et le journal le note.
    pub(super) fn lacher(&mut self, fenetre: Fenetre) {
        let numero = fenetre.numero;
        if !liaison::finir(numero) {
            return;
        }
        fenetre.minuterie.start(
            slint::TimerMode::SingleShot,
            ATTENTE_LIBERATION,
            move || {
                signaler(format_args!(
                    "Fenêtre {numero} : sa vidéo ou son document ne l'a pas quittée au bout de 5 s ; \
                     elle reste cachée"
                ));
            },
        );
        self.partantes.push(fenetre);
    }

    /// Voir `vie::fenetre_liberee`.
    pub(super) fn finir_de_lacher(&mut self, numero: u64) {
        self.partantes.retain(|f| f.numero != numero);
    }

    /// La fenêtre `numero` vient d'être cachée (`comment`) et plus rien ne se voit : elle reste
    /// prête, sans plus rien surveiller, et la règle des 5 minutes part.
    fn tout_est_cache(&mut self, numero: u64, comment: &str) {
        self.cachees = Instant::now();
        liaison::suspendre(numero);
        journal::info(format_args!(
            "Fenêtre {numero} {comment}, gardée prête (mémoire privée {})",
            mo(systeme::memoire_privee())
        ));
        let delai = self.regle_d_essai.unwrap_or(DELAI_REGLE);
        self.minuterie
            .start(slint::TimerMode::SingleShot, delai, || {
                avec_vie(Vie::regle_des_5_minutes);
            });
    }
}
