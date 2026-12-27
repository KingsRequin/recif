//! Ce qui se fait pendant que Windows attend, à chaque touche du clavier : ni allocation, ni verrou, ni journal, ni
//! COM. Le reste part par un message au même fil (`suite`).

use std::cell::Cell;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::boucle::{Minuterie, Signal};
use super::juger::{
    Devant, Evenement, Modificateurs, Sens, Verdict, devant, en_retard, est_win_e, juger,
};

/// Windows, vu du fil du crochet. Les essais en ont un faux, sans crochet ni touche.
pub(super) trait Systeme {
    fn poser(&self) -> io::Result<()>;
    /// Sans effet si rien n'est posé.
    fn retirer(&self);
    /// Un signal déjà arrivé, sans attendre ; jamais une sonnerie.
    fn restant(&self) -> Option<Signal>;
    /// Une touche sans effet : sans elle, Windows croit la touche Windows pressée seule et ouvre Démarrer.
    fn envoyer_la_touche_neutre(&self);

    // Ce qui suit sert aussi pendant le rappel : ni allocation, ni verrou.
    fn tenues(&self) -> Modificateurs;
    /// Le chemin de l'exe de devant, écrit au début de `place` ; rend sa longueur, 0 s'il ne se lit pas.
    fn exe_de_devant(&self, place: &mut [u16]) -> usize;
    /// L'horloge des événements du clavier.
    fn maintenant(&self) -> u32;
    /// Faux si le message n'est pas parti.
    fn poster(&self, signal: Signal) -> bool;
    /// Sonne une fois, dans `ms` millisecondes ; armée de nouveau, elle repart de zéro. Faux si Windows la refuse.
    fn armer(&self, minuterie: Minuterie, ms: u32) -> bool;
    fn desarmer(&self, minuterie: Minuterie);
}

/// Tout ce que le crochet garde d'une touche à l'autre : « ce E est avalé », et où il en est lui-même.
pub(super) struct Etat {
    /// Le E tenu a été avalé à son appui ; ses répétitions et son relâchement le seront.
    pub(super) avale: Cell<bool>,
    /// Une relève est demandée, pas encore faite.
    pub(super) releve: Cell<bool>,
    /// Le rappel a paniqué : il laisse tout passer jusqu'à la prochaine relève.
    pub(super) en_panne: Cell<bool>,
}

impl Etat {
    pub(super) const fn nouveau() -> Self {
        Self {
            avale: Cell::new(false),
            releve: Cell::new(false),
            en_panne: Cell::new(false),
        }
    }
}

/// Un événement du clavier, le temps du rappel. Sans `Debug`, exprès : il ne s'écrit pas.
pub(super) struct Brut {
    /// Son code virtuel : il suit la disposition du clavier, pas la place de la touche.
    pub(super) touche: u32,
    pub(super) relachement: bool,
    /// Envoyé par un programme, qui choisit son heure.
    pub(super) simule: bool,
    pub(super) heure: u32,
}

/// Le code virtuel de E (`VK_E`).
pub(super) const E: u32 = 0x45;

/// Un E avalé dont rien n'arrive depuis ce temps est oublié : son relâchement est parti ailleurs (fenêtre
/// d'administrateur, écran verrouillé), et le prochain E doit s'écrire. Windows répète une touche tenue au plus tard
/// après 1 s (`SPI_GETKEYBOARDDELAY`) ; les touches filtres, après 2 s dans leurs réglages **[supposé]**.
pub(super) const OUBLI_MS: u32 = 2_500;

/// La place du chemin de l'exe de devant, sur la pile. Plus long, il ne se lit pas, et l'appli est ordinaire.
const PLACE: usize = 1024;

/// Vrai si la touche est à avaler. Une panique la laisse passer et ne va pas plus loin : elle ne traverserait pas
/// Windows sans arrêter Récif.
pub(super) fn recevoir(etat: &Etat, systeme: &impl Systeme, brut: &Brut) -> bool {
    if etat.en_panne.get() {
        return false;
    }
    catch_unwind(AssertUnwindSafe(|| traiter(etat, systeme, brut))).unwrap_or_else(|_| {
        etat.avale.set(false);
        etat.en_panne.set(true);
        systeme.poster(Signal::Panne);
        false
    })
}

fn traiter(etat: &Etat, systeme: &impl Systeme, brut: &Brut) -> bool {
    if !brut.simule && !etat.releve.get() && en_retard(brut.heure, systeme.maintenant()) {
        etat.releve.set(systeme.poster(Signal::Relever));
    }
    if brut.touche != E {
        return false;
    }
    let e = Evenement {
        sens: if brut.relachement {
            Sens::Relachement
        } else {
            Sens::Appui
        },
        avale: etat.avale.get(),
    };
    let tenues = systeme.tenues();
    let devant = if est_win_e(e, tenues) {
        let mut place = [0; PLACE];
        let longueur = systeme.exe_de_devant(&mut place);
        devant(&place[..longueur])
    } else {
        Devant::Ordinaire
    };
    match juger(e, tenues, devant) {
        Verdict::Laisser => {
            oublier(etat, systeme);
            false
        }
        // Un E avalé doit pouvoir s'oublier, et une demande qui ne part pas n'ouvrirait rien : sans l'un ou l'autre, E
        // reste à Windows.
        Verdict::Prendre => {
            let pris = systeme.armer(Minuterie::Oubli, OUBLI_MS) && systeme.poster(Signal::WinE);
            if pris {
                etat.avale.set(true);
            } else {
                systeme.desarmer(Minuterie::Oubli);
            }
            pris
        }
        Verdict::Avaler => {
            // Refusée, celle de l'appui garde son heure : l'oubli vient un peu tôt.
            systeme.armer(Minuterie::Oubli, OUBLI_MS);
            true
        }
        Verdict::Finir => {
            oublier(etat, systeme);
            true
        }
    }
}

/// Le E avalé ne l'est plus. Une relève qui l'attendait repart.
pub(super) fn oublier(etat: &Etat, systeme: &impl Systeme) {
    if etat.avale.take() {
        systeme.desarmer(Minuterie::Oubli);
        if etat.releve.get() {
            etat.releve.set(systeme.poster(Signal::Relever));
        }
    }
}
