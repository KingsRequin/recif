//! Les programmes d'Office qui ne sont pas de l'aperçu. Lancé par l'utilisateur, un Word passe la main à
//! celui qui tourne déjà, même né de l'aperçu, et finit en 3 s : sa naissance se retient donc, et rien ne
//! touche au Word de l'aperçu pendant 30 s (R933). La fenêtre que celui-ci montre alors est à l'utilisateur
//! (R956). Un programme né et fini entre deux regards ne se voit pas.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

use super::fenetres::fenetres;
use super::gestes::{repit, reste};
use super::processus::{Ouvert, processus};
use super::serveurs::Serveur;

/// Le programme d'Excel, qui a autant d'instances qu'on en lance. Word et PowerPoint n'en ont qu'une.
const EXCEL: &str = "excel.exe";

/// Un programme qui n'est pas de l'aperçu, vivant ou non.
#[derive(Debug, PartialEq)]
struct Autre {
    nom: String,
    pid: u32,
    ne: u64,
}

/// Ceux qui sont nés depuis moins de 30 s.
static AUTRES: Mutex<Vec<Autre>> = Mutex::new(Vec::new());
/// Les fenêtres que l'utilisateur a fait paraître dans un programme de l'aperçu.
static A_LUI: Mutex<Vec<isize>> = Mutex::new(Vec::new());

fn prendre<T>(liste: &Mutex<Vec<T>>) -> MutexGuard<'_, Vec<T>> {
    liste.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Vrai si un programme `nom` passe la main à celui qui tourne déjà.
pub(super) fn n_a_qu_une_instance(nom: &str) -> bool {
    nom != EXCEL
}

/// Le temps à laisser, à cette `heure`, avant de toucher à un programme `nom` né de l'aperçu : Récif vient
/// de faire ouvrir un document (R481), ou un autre du même nom est né, qui a peut-être passé la main à
/// celui-là (R933). Les fenêtres qu'il montre dans ce second cas sont à l'utilisateur, pour toujours.
pub(super) fn repit_de(nom: &str, nes: &[Serveur], heure: u64) -> Option<Duration> {
    let d_un_autre = (n_a_qu_une_instance(nom))
        .then(|| repit_d_un_autre(&naissances_des_autres(nom, nes, heure), heure))
        .flatten();
    if d_un_autre.is_some() {
        noter_ses_fenetres(nes.iter().filter(|s| s.nom == nom));
    }
    d_un_autre.max(repit())
}

/// La naissance des programmes `nom` qui ne sont pas de l'aperçu, même finis, s'ils ont été vus.
fn naissances_des_autres(nom: &str, nes: &[Serveur], heure: u64) -> Vec<u64> {
    let vus = processus().into_iter();
    let vus = vus
        .filter(|p| p.nom == nom && nes.iter().all(|s| s.pid != p.pid))
        .filter_map(|p| {
            let ouvert = Ouvert::nouveau(p.pid)?;
            // Un programme qui vient de finir se liste encore : le Word de l'aperçu, déjà oublié.
            let vit = !ouvert.attendre(Duration::ZERO);
            let ne = ouvert.naissance().filter(|_| vit)?;
            Some(Autre {
                nom: p.nom,
                pid: p.pid,
                ne,
            })
        });
    let vus: Vec<_> = vus.collect();
    let mut autres = prendre(&AUTRES);
    autres.retain(|a| repit_d_un_autre(&[a.ne], heure).is_some());
    for vu in vus {
        if !autres.contains(&vu) {
            autres.push(vu);
        }
    }
    let du_nom = autres.iter().filter(|a| a.nom == nom);
    du_nom.map(|a| a.ne).collect()
}

/// Ce programme, vu avant d'être reconnu, est de l'aperçu.
pub(super) fn oublier(pid: u32, ne: u64) {
    prendre(&AUTRES).retain(|a| (a.pid, a.ne) != (pid, ne));
}

/// Le temps à laisser au dernier né des autres programmes du même nom.
pub(super) fn repit_d_un_autre(naissances: &[u64], maintenant: u64) -> Option<Duration> {
    let dernier = naissances.iter().max()?;
    // Un `FILETIME` compte par 100 ns.
    let age = maintenant.saturating_sub(*dernier).saturating_mul(100);
    reste(Duration::from_nanos(age))
}

fn noter_ses_fenetres<'a>(serveurs: impl Iterator<Item = &'a Serveur>) {
    let vues = serveurs.flat_map(|s| fenetres(s.pid));
    let vues = vues.filter(|f| f.vue.visible && !f.vue.a_un_maitre);
    let vues: Vec<isize> = vues.map(|f| f.hwnd.0 as isize).collect();
    let mut a_lui = prendre(&A_LUI);
    // SAFETY: simple lecture. Windows peut redonner le numéro d'une fenêtre détruite.
    a_lui.retain(|&hwnd| unsafe { IsWindow(Some(HWND(hwnd as *mut _))) }.as_bool());
    for hwnd in vues {
        if !a_lui.contains(&hwnd) {
            a_lui.push(hwnd);
        }
    }
}

/// Vrai si l'utilisateur a fait paraître cette fenêtre.
pub(super) fn est_a_lui(hwnd: HWND) -> bool {
    prendre(&A_LUI).contains(&(hwnd.0 as isize))
}
