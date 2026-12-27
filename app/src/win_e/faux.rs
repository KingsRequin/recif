//! Un clavier et un Windows inventés, qui tiennent les promesses de `recif_sys::win_e`.

use std::io;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};

use recif_sys::win_e::{Numero, Ordre as OrdreDesGestes};

use super::veilleur::{Demander, Ecoute, Guet, Moyens, Ordre, Veilleur};
use super::{Demande, FRAICHEUR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fait {
    Pose,
    /// Windows a refusé le crochet.
    Refus,
    Releve,
    Retrait,
    /// L'Explorateur s'est ouvert : le filet, ou la fin de l'écoute.
    Explorateur,
    /// Win+E n'a été pris par personne : il est à Windows.
    AWindows,
    Renonce,
}

#[derive(Default)]
struct Interieur {
    /// `None` : le registre ne se lit pas.
    allume: Option<bool>,
    /// Les prochaines poses échouent ainsi.
    refus: Vec<io::ErrorKind>,
    /// Ce que la page de réglages en dirait.
    en_panne: bool,
    faits: Vec<Fait>,
    /// L'écoute posée.
    demander: Option<Demander>,
    /// Retirée par Windows : la relève la rend.
    perdu: Option<Demander>,
    sans_fenetre: Vec<Numero>,
    dernier: u32,
    morte: bool,
    /// Le rappel des réveils.
    guet: Option<Box<dyn Fn() + Send>>,
    guets_completes: usize,
    /// Les demandes sans fenêtre, à la dernière lecture de l'interrupteur.
    sans_fenetre_a_la_lecture: usize,
    recues: Vec<Demande>,
    ordre: Option<OrdreDesGestes>,
}

#[derive(Clone, Default)]
pub struct Monde(Arc<Mutex<Interieur>>);

impl Monde {
    pub fn nouveau(allume: bool) -> (Self, Banc) {
        let monde = Self::default();
        monde.dedans().allume = Some(allume);
        let (ordres, recus) = mpsc::channel();
        let veilleur = Veilleur::nouveau(monde.moyens(), ordres.clone());
        ordres.send(Ordre::Suivre).unwrap();
        let banc = Banc {
            veilleur,
            ordres,
            recus,
        };
        (monde, banc)
    }

    fn dedans(&self) -> MutexGuard<'_, Interieur> {
        self.0.lock().unwrap()
    }

    pub fn moyens(&self) -> Moyens {
        let [allume, ordre, pose, guet, recues, renonce] = [(); 6].map(|()| self.clone());
        Moyens {
            allume: Box::new(move || {
                let mut dedans = allume.dedans();
                dedans.sans_fenetre_a_la_lecture = dedans.sans_fenetre.len();
                (dedans.allume).ok_or_else(|| io::ErrorKind::PermissionDenied.into())
            }),
            ordre: Box::new(move || {
                let choisi = ordre.dedans().ordre;
                choisi.unwrap_or(OrdreDesGestes::NeutrePuisDemande)
            }),
            poser: Box::new(move |_, demander| pose.poser(demander)),
            guetter: Box::new(move |rappel| {
                guet.dedans().guet = Some(rappel);
                Ok(Box::new(FauxGuet(guet.clone())) as Box<dyn Guet>)
            }),
            remettre: Arc::new(move |demande| recues.dedans().recues.push(demande)),
            renoncer: Box::new(move |raison| {
                renonce.dedans().en_panne = raison.is_some();
                if raison.is_some() {
                    renonce.noter(Fait::Renonce);
                }
            }),
        }
    }

    fn poser(&self, demander: Demander) -> io::Result<Box<dyn Ecoute>> {
        let mut dedans = self.dedans();
        assert!(dedans.demander.is_none(), "deux écoutes à la fois");
        if !dedans.refus.is_empty() {
            let raison = dedans.refus.remove(0);
            dedans.faits.push(Fait::Refus);
            return Err(raison.into());
        }
        dedans.faits.push(Fait::Pose);
        dedans.demander = Some(demander);
        dedans.morte = false;
        drop(dedans);
        Ok(Box::new(Fausse(self.clone())))
    }

    fn noter(&self, fait: Fait) {
        self.dedans().faits.push(fait);
    }

    /// Ce qui s'est fait depuis la dernière fois.
    pub fn faits(&self) -> Vec<Fait> {
        std::mem::take(&mut self.dedans().faits)
    }

    /// `None` : le registre ne se lit plus.
    pub fn interrupteur(&self, allume: Option<bool>) {
        self.dedans().allume = allume;
    }

    pub fn en_panne(&self) -> bool {
        self.dedans().en_panne
    }

    pub fn refuser(&self, raisons: &[io::ErrorKind]) {
        self.dedans().refus = raisons.to_vec();
    }

    pub fn ordre(&self, ordre: OrdreDesGestes) {
        self.dedans().ordre = Some(ordre);
    }

    /// L'utilisateur presse Win+E.
    pub fn presser(&self) {
        let (demander, numero) = {
            let mut dedans = self.dedans();
            let Some(demander) = dedans.demander.take() else {
                dedans.faits.push(Fait::AWindows);
                return;
            };
            dedans.dernier += 1;
            let numero = Numero::d_essai(dedans.dernier);
            dedans.sans_fenetre.push(numero);
            (demander, numero)
        };
        // Hors du verrou : la demande passe par `remettre`.
        demander(numero);
        self.dedans().demander = Some(demander);
    }

    /// Une seconde a passé : l'Explorateur s'ouvre pour chaque demande sans fenêtre.
    pub fn filet(&self) {
        let mut dedans = self.dedans();
        for _ in std::mem::take(&mut dedans.sans_fenetre) {
            dedans.faits.push(Fait::Explorateur);
        }
    }

    /// Windows a retiré le crochet sans le dire.
    pub fn perdre_le_crochet(&self) {
        let mut dedans = self.dedans();
        dedans.perdu = dedans.demander.take();
    }

    /// Le fil de l'écoute s'est arrêté, et a ouvert l'Explorateur s'il restait une demande.
    pub fn mourir(&self) {
        let mut dedans = self.dedans();
        dedans.demander = None;
        dedans.morte = true;
        if !std::mem::take(&mut dedans.sans_fenetre).is_empty() {
            dedans.faits.push(Fait::Explorateur);
        }
    }

    /// Le PC se réveille. Faux si personne ne guette.
    pub fn reveiller(&self) -> bool {
        let dedans = self.dedans();
        if let Some(rappel) = &dedans.guet {
            rappel();
        }
        dedans.guet.is_some()
    }

    pub fn guets_completes(&self) -> usize {
        self.dedans().guets_completes
    }

    pub fn sans_fenetre_a_la_lecture(&self) -> usize {
        self.dedans().sans_fenetre_a_la_lecture
    }

    /// Les demandes arrivées à l'interface.
    pub fn recues(&self) -> Vec<Demande> {
        std::mem::take(&mut self.dedans().recues)
    }

    /// Les mêmes, lues trop tard.
    pub fn recues_en_retard(&self) -> Vec<Demande> {
        let mut recues = self.recues();
        recues.iter_mut().for_each(|d| d.vieillir(FRAICHEUR));
        assert!(recues.iter().all(|d| d.quand().elapsed() >= FRAICHEUR));
        recues
    }
}

struct FauxGuet(Monde);

impl Guet for FauxGuet {
    fn completer(&self) {
        self.0.dedans().guets_completes += 1;
    }
}

impl Drop for FauxGuet {
    fn drop(&mut self) {
        self.0.dedans().guet = None;
    }
}

struct Fausse(Monde);

impl Ecoute for Fausse {
    fn montree(&self, numero: Numero) -> bool {
        let mut dedans = self.0.dedans();
        dedans.sans_fenetre.retain(|sans| *sans != numero);
        !dedans.morte
    }

    fn reposer(&self) -> bool {
        let mut dedans = self.0.dedans();
        if !dedans.morte {
            dedans.faits.push(Fait::Releve);
            if let Some(perdu) = dedans.perdu.take() {
                dedans.demander = Some(perdu);
            }
        }
        !dedans.morte
    }
}

impl Drop for Fausse {
    fn drop(&mut self) {
        let mut dedans = self.0.dedans();
        (dedans.demander, dedans.perdu) = (None, None);
        if !dedans.morte {
            dedans.faits.push(Fait::Retrait);
        }
        if !std::mem::take(&mut dedans.sans_fenetre).is_empty() {
            dedans.faits.push(Fait::Explorateur);
        }
    }
}

/// Le veilleur sans son fil : ses ordres se font quand l'essai le dit.
pub struct Banc {
    veilleur: Veilleur,
    ordres: mpsc::Sender<Ordre>,
    recus: Receiver<Ordre>,
}

impl Banc {
    /// Fait les ordres arrivés, ceux qu'ils font naître compris.
    pub fn tourner(&mut self) {
        while let Ok(ordre) = self.recus.try_recv() {
            self.veilleur.traiter_les_arrives(ordre, &self.recus);
        }
    }

    /// Un ordre arrive, que rien ne traite encore.
    pub fn faire_attendre(&self) {
        self.ordres.send(Ordre::Suivre).unwrap();
    }

    pub fn suivre(&mut self) {
        self.ordres.send(Ordre::Suivre).unwrap();
        self.tourner();
    }

    pub fn recommencer(&mut self) {
        self.ordres.send(Ordre::Recommencer).unwrap();
        self.tourner();
    }

    /// Récif s'arrête.
    pub fn finir(&mut self) {
        self.ordres.send(Ordre::Finir).unwrap();
        self.tourner();
    }
}
