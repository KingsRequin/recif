//! `--quit` : l'arrêt de l'instance qui tourne, et l'attente de sa fin.

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::io;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, FILETIME, HANDLE, HWND, WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForMultipleObjects,
    WaitForSingleObject,
};

use super::{
    ATTENTE_INSTANCE, Accord, Demande, FRAICHEUR_DEMANDE, Issue, creer_mutex, prendre_ou_envoyer,
    processus_de, transmettre,
};

/// Le temps laissé à une instance qui a accepté de s'arrêter tout de suite pour le faire, avant
/// de lui redemander (elle a pu commencer une opération entre sa réponse et l'arrêt).
const ATTENTE_ARRET: Duration = Duration::from_secs(10);
/// Les arrêts acceptés tout de suite sans que l'instance finisse, avant d'échouer. Chacun a son
/// délai, le dernier compris : passé lui, aucune demande remise ne peut plus agir (voir
/// [`FRAICHEUR_DEMANDE`]), et l'erreur dit vrai en disant Récif intact.
const ESSAIS_ARRET: u32 = 4;
/// La tranche d'attente pendant les opérations de l'instance : `--quit` redemande au bout de
/// chacune, et la demande qui suit la dernière opération est acceptée (R136).
const TRANCHE_ARRET: Duration = Duration::from_secs(2);
const _: () = assert!(FRAICHEUR_DEMANDE.as_millis() < ATTENTE_ARRET.as_millis());
/// Ce que dit `--quit` quand son lanceur disparaît pendant l'attente (R137).
const LANCEUR_PARTI: &str = "le lancement qui attendait l'arrêt de Récif est parti (console \
                             fermée, script arrêté) : --quit abandonne";
/// L'intervalle de l'attente sans fenêtre de processus (voir [`attendre_la_main_rendue`]).
const SONDAGE_MAIN: Duration = Duration::from_millis(100);

/// Ce qu'a donné `--quit` (voir [`arreter`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arret {
    /// Aucune instance ne tournait.
    AucuneInstance,
    /// L'instance s'est arrêtée ; `attendue` : après la fin de ses opérations en cours.
    Faite { attendue: bool },
}

/// `--quit` : demande l'arrêt à l'instance qui tourne, puis attend qu'elle ait fini. Si elle
/// finit des opérations, `annoncer` est appelé une fois, et l'attente se fait par tranches de
/// 2 s, sans limite tant qu'elle répond qu'elle travaille : une copie n'est jamais coupée au
/// milieu (R126). Chaque tranche redemande, et la demande qui suit la dernière opération est
/// acceptée (R136) ; une instance dont l'interface ne bat plus le dit, et l'erreur sort sans
/// rien arrêter (R133). Une instance qui accepte de s'arrêter tout de suite mais tourne encore
/// au bout de 10 s est redemandée (elle a pu commencer une opération entre-temps) ; l'erreur
/// vient après quatre acceptations sans fin, comptées depuis la dernière réponse « après ses
/// opérations ». Si le lanceur de `--quit` (la console, le script) disparaît pendant qu'il
/// attend la fin des opérations, l'erreur sort aussitôt ; après une acceptation, la demande
/// peut encore agir : son délai se finit d'abord, et l'issue dite est la vraie (R137).
pub fn arreter(nom: &str, annoncer: &dyn Fn()) -> io::Result<Arret> {
    let lanceur = lanceur();
    arreter_avec(nom, &attente_de_la_fin(nom, lanceur.as_ref()), annoncer)
}

/// L'attente de [`arreter`] : la fin de l'instance (son processus, ou sans lui la main rendue),
/// et celle de `lanceur` si `suivre_le_lanceur` (R137).
fn attente_de_la_fin<'a>(
    nom: &'a str,
    lanceur: Option<&'a Processus>,
) -> impl Fn(Option<&Processus>, Duration, bool) -> io::Result<Fin> + 'a {
    move |processus, limite, suivre_le_lanceur| {
        let lanceur = lanceur.filter(|_| suivre_le_lanceur);
        match processus {
            Some(processus) => attendre_l_un(processus, lanceur, limite),
            None => attendre_la_main_rendue(nom, lanceur, limite),
        }
    }
}

/// L'erreur de `--quit` quand son lanceur est parti (R137).
fn lanceur_parti(detail: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        format!("{LANCEUR_PARTI}{detail}"),
    )
}

/// [`arreter`], l'attente de la fin de l'instance étant donnée (les tests ne peuvent pas
/// attendre la fin de leur propre processus).
fn arreter_avec(nom: &str, attendre: &Attendre, annoncer: &dyn Fn()) -> io::Result<Arret> {
    let mut demandee = false;
    let mut attendue = false;
    let mut acceptations = 0;
    loop {
        let processus = RefCell::new(None);
        let issue = prendre_ou_envoyer(nom, ATTENTE_INSTANCE, &|fenetre| {
            // Ouvert avant l'envoi : l'instance peut partir aussitôt sa réponse donnée.
            *processus.borrow_mut() = Processus::de_la_fenetre(fenetre);
            transmettre(fenetre, &Demande::Quitter)
        });
        let issue = match issue {
            Ok(issue) => issue,
            // Refusée jusqu'au délai après une demande transmise : sa porte est fermée, elle
            // s'arrête (lentement). Sa fin s'attend comme après une acceptation, lanceur parti
            // ou non, avant de dire qu'elle tourne encore.
            Err(e) if demandee && e.kind() == io::ErrorKind::TimedOut => {
                if attendre(processus.into_inner().as_ref(), ATTENTE_ARRET, false)? == Fin::Instance
                {
                    return Ok(Arret::Faite { attendue });
                }
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        let accord = match issue {
            // Plus d'instance : elle est partie depuis la dernière demande, ou n'a jamais tourné.
            Issue::Prise(recepteur) => {
                drop(recepteur);
                return Ok(if demandee {
                    Arret::Faite { attendue }
                } else {
                    Arret::AucuneInstance
                });
            }
            Issue::Transmise(accord) => accord,
        };
        demandee = true;
        let processus = processus.into_inner();
        let acceptee = accord == Accord::Acceptee;
        let limite = match accord {
            Accord::Acceptee => {
                acceptations += 1;
                ATTENTE_ARRET
            }
            Accord::ApresSesOperations => {
                // Rien n'est remis, et les acceptations d'avant ont été dépassées par une
                // opération : le compte repart de zéro.
                acceptations = 0;
                if !std::mem::replace(&mut attendue, true) {
                    annoncer();
                }
                TRANCHE_ARRET
            }
            Accord::NeRepondPlus => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "l'instance de Récif a une opération en cours, mais son interface ne répond \
                     plus : elle n'est pas arrêtée",
                ));
            }
        };
        // Acceptée, la demande peut encore arrêter Récif : le départ du lanceur n'écourte pas
        // son délai, sans quoi `--quit` dirait « abandonne » d'un Récif qui s'arrête.
        match attendre(processus.as_ref(), limite, !acceptee)? {
            Fin::Instance => return Ok(Arret::Faite { attendue }),
            Fin::Lanceur => return Err(lanceur_parti("")),
            Fin::Delai => {}
        }
        if !acceptee {
            continue;
        }
        // Le délai de cette acceptation est passé : la demande, remise il y a plus de
        // `FRAICHEUR_DEMANDE`, ne peut plus agir.
        if acceptations == ESSAIS_ARRET {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "l'instance de Récif a accepté de s'arrêter mais tourne encore (un menu ou une \
                 boîte ouverte dans Récif retient peut-être son interface)",
            ));
        }
        // Avant de redemander : parti pendant ce délai, le lanceur n'attend plus rien.
        match attendre(processus.as_ref(), Duration::ZERO, true)? {
            Fin::Instance => return Ok(Arret::Faite { attendue }),
            Fin::Lanceur => {
                return Err(lanceur_parti(
                    " ; Récif, qui avait accepté de s'arrêter, tourne encore au bout du délai",
                ));
            }
            Fin::Delai => {}
        }
    }
}

/// Attend au plus `limite` la fin de l'instance (son processus, s'il a pu être ouvert), et
/// celle du lanceur de `--quit` si le troisième argument est vrai : dit laquelle est venue, ou
/// le délai.
type Attendre<'a> = dyn Fn(Option<&Processus>, Duration, bool) -> io::Result<Fin> + 'a;

/// Comment une attente de `--quit` a fini.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fin {
    /// L'instance est finie.
    Instance,
    /// Le lanceur de `--quit` est parti.
    Lanceur,
    /// Le délai est passé.
    Delai,
}

/// Les millisecondes de `limite` pour une attente de Windows, sans jamais atteindre `INFINITE`
/// (`u32::MAX`) : une attente a toujours une fin.
fn millisecondes(limite: Duration) -> u32 {
    u32::try_from(limite.as_millis())
        .unwrap_or(u32::MAX)
        .min(u32::MAX - 1)
}

/// Le processus qui a lancé celui-ci (une console, un script), ouvert pour en attendre la fin ;
/// `None` s'il est déjà parti (lancement détaché) ou ne peut pas être ouvert. Son numéro seul ne
/// suffit pas : repris par un processus né après nous, il est écarté par l'heure de création.
fn lanceur() -> Option<Processus> {
    // SAFETY: appels sans argument ; le pseudo-handle du processus courant ne se ferme pas.
    let (moi, ne) = unsafe { (GetCurrentProcessId(), creation(GetCurrentProcess())?) };
    Processus::ouvrir_le_lanceur(parent_de(moi)?, ne)
}

/// Le numéro du parent du processus `pid`, d'après l'instantané des processus de Windows.
fn parent_de(pid: u32) -> Option<u32> {
    // SAFETY: instantané des processus, refermé avant de rendre.
    let instantane = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let mut entree = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut parent = None;
    // SAFETY: instantané valide, entrée de la taille annoncée.
    let mut suivante = unsafe { Process32FirstW(instantane, &mut entree) };
    while suivante.is_ok() {
        if entree.th32ProcessID == pid {
            parent = Some(entree.th32ParentProcessID);
            break;
        }
        // SAFETY: idem.
        suivante = unsafe { Process32NextW(instantane, &mut entree) };
    }
    // SAFETY: ouvert ci-dessus, fermé une seule fois.
    let _ = unsafe { CloseHandle(instantane) };
    parent
}

/// L'heure de création du processus `pid` (`FILETIME`), s'il vit : son numéro seul peut être repris par un autre.
pub fn naissance_du_processus(pid: u32) -> Option<u64> {
    let acces = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
    // SAFETY: simple ouverture, refermée par le `Drop`.
    let processus = Processus(unsafe { OpenProcess(acces, false, pid) }.ok()?);
    let vit = !processus.attendre(Duration::ZERO).ok()?;
    vit.then(|| creation(processus.0)).flatten()
}

/// L'heure de création du processus `processus`, en unités de 100 ns (`FILETIME`).
fn creation(processus: HANDLE) -> Option<u64> {
    let mut temps = [FILETIME::default(); 4];
    let [cree, fin, noyau, utilisateur] = &mut temps;
    // SAFETY: handle avec `PROCESS_QUERY_LIMITED_INFORMATION` (ou le pseudo-handle du
    // processus courant), sorties locales.
    unsafe { GetProcessTimes(processus, cree, fin, noyau, utilisateur) }.ok()?;
    Some((u64::from(temps[0].dwHighDateTime) << 32) | u64::from(temps[0].dwLowDateTime))
}

/// Attend au plus `limite` la fin de l'instance, ou celle du lanceur s'il est surveillé, sans
/// attente active.
fn attendre_l_un(
    instance: &Processus,
    lanceur: Option<&Processus>,
    limite: Duration,
) -> io::Result<Fin> {
    let poignees: Vec<HANDLE> = [Some(instance), lanceur]
        .into_iter()
        .flatten()
        .map(|processus| processus.0)
        .collect();
    // SAFETY: handles ouverts (`SYNCHRONIZE`), vivants jusqu'au `Drop` de leur `Processus`.
    let fin = unsafe { WaitForMultipleObjects(&poignees, false, millisecondes(limite)) };
    if fin == WAIT_OBJECT_0 {
        Ok(Fin::Instance)
    } else if fin == WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
        Ok(Fin::Lanceur)
    } else if fin == WAIT_TIMEOUT {
        Ok(Fin::Delai)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Un processus ouvert pour en attendre la fin : l'instance qui tourne, ou le lanceur de
/// `--quit`.
struct Processus(HANDLE);

impl Processus {
    /// Le processus de la fenêtre de messages `fenetre`, s'il peut être ouvert (une instance
    /// d'un autre niveau de droits ne le peut pas).
    fn de_la_fenetre(fenetre: HWND) -> Option<Self> {
        let processus = processus_de(fenetre);
        // SAFETY: simple ouverture, refermée par le `Drop`.
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, processus) }
            .ok()
            .map(Self)
    }

    /// Le processus `pid`, s'il vit et est né au plus tard à `ne_au_plus_tard` : le lanceur
    /// d'un processus né à cette heure. Un numéro repris par un processus plus jeune est écarté ;
    /// un lanceur déjà fini (lancement détaché) n'est pas surveillé.
    fn ouvrir_le_lanceur(pid: u32, ne_au_plus_tard: u64) -> Option<Self> {
        let acces = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: simple ouverture, refermée par le `Drop`.
        let processus = Self(unsafe { OpenProcess(acces, false, pid) }.ok()?);
        let ne = creation(processus.0)?;
        (ne <= ne_au_plus_tard && !processus.attendre(Duration::ZERO).ok()?).then_some(processus)
    }

    /// Vrai si le processus a fini avant `limite`.
    fn attendre(&self, limite: Duration) -> io::Result<bool> {
        // SAFETY: handle ouvert avec `SYNCHRONIZE`, vivant jusqu'au `Drop`.
        match unsafe { WaitForSingleObject(self.0, millisecondes(limite)) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Drop for Processus {
    fn drop(&mut self) {
        // SAFETY: handle ouvert par ceux qui bâtissent un `Processus`, fermé une fois.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Sans le processus de l'instance : attend au plus `limite` qu'elle rende la main (le mutex
/// libre), ce qu'elle fait à sa toute fin, ou que le lanceur surveillé parte.
fn attendre_la_main_rendue(
    nom: &str,
    lanceur: Option<&Processus>,
    limite: Duration,
) -> io::Result<Fin> {
    let fin = Instant::now() + limite;
    loop {
        if let Some(mutex) = creer_mutex(nom)? {
            // SAFETY: mutex ouvert à l'instant, que rien d'autre ne tient.
            let _ = unsafe { CloseHandle(mutex) };
            return Ok(Fin::Instance);
        }
        if Instant::now() >= fin {
            return Ok(Fin::Delai);
        }
        match lanceur {
            Some(lanceur) => {
                if lanceur.attendre(SONDAGE_MAIN)? {
                    return Ok(Fin::Lanceur);
                }
            }
            None => thread::sleep(SONDAGE_MAIN),
        }
    }
}
