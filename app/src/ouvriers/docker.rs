//! La lecture des conteneurs d'un serveur, et ce qui s'y fait, chacun sur un fil à lui : une lecture a sa propre connexion, et n'attend pas les dossiers qui
//! se lisent chez le même hôte.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use recif_core::apercu::Jeton;
use recif_core::distant::docker::{ActionDocker, Constat, PanneDocker, Parc, Reglages};
use recif_core::distant::{Alias, Panne};
use recif_distant::Docker;

use super::distant::Reponse;
use super::lecture::Lecture;
use super::{Retour, lancer};
use crate::exterieur::{self, Exterieur};
use crate::journal;

/// Les conteneurs d'un serveur et leurs réglages, ou ce qui a empêché de les lire.
pub type DockerLu = Result<(Parc, Reglages), PanneDocker>;

thread_local! {
    /// Ce que tient la demande en cours de chaque serveur : il n'en reçoit qu'une à la fois (R2566).
    static TOURS: RefCell<HashMap<Alias, Arc<Mutex<()>>>> = RefCell::default();
}

/// Lit les conteneurs de `alias`, sur un geste, depuis le fil de l'interface. `courante` : comme pour
/// [`lire_dossier`](super::lire_dossier) ; périmée, la demande est laissée tomber, même pendant la connexion.
pub fn lire_docker(
    alias: Alias,
    generation: u64,
    courante: Arc<AtomicU64>,
    retour: Retour<Lecture>,
) {
    let lus = move |resultat: DockerLu| Lecture::Docker {
        generation,
        resultat: resultat.map(|(parc, _)| parc),
    };
    let lire_le_parc = |docker: &dyn Docker, alias: &Alias, jeton: &Jeton| {
        docker
            .parc(alias, jeton)
            .map(|parc| (parc, Reglages::new()))
    };
    let jeton = Jeton::new(courante, generation);
    lire(alias, jeton, retour, lire_le_parc, lus);
}

/// Relit les conteneurs de `alias` et leurs réglages, hors de tout onglet, avant une question. `jeton` périmé : elle ne
/// se posera plus.
pub fn relire_docker(alias: Alias, jeton: Jeton, retour: Retour<DockerLu>) {
    let tout =
        |docker: &dyn Docker, alias: &Alias, jeton: &Jeton| docker.parc_et_reglages(alias, jeton);
    lire(alias, jeton, retour, tout, |lu| lu);
}

/// Un jeton que rien ne périme.
fn sans_fin() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

fn lire<T: Send + 'static>(
    alias: Alias,
    jeton: Jeton,
    retour: Retour<T>,
    joindre: fn(&dyn Docker, &Alias, &Jeton) -> DockerLu,
    lus: impl Fn(DockerLu) -> T + Send + 'static,
) {
    let reponse = Reponse::ou(retour, lus(Err(Panne::Interne.into())));
    let annuaire = exterieur::avec(Exterieur::lieux);
    let tour = TOURS.with_borrow_mut(|tours| Arc::clone(tours.entry(alias.clone()).or_default()));
    let _ = lancer("recif-docker", move || {
        let tenu = tour.lock().unwrap_or_else(PoisonError::into_inner);
        if jeton.perime() {
            // Personne n'attend plus : pas de connexion pour rien.
            return reponse.rendre(lus(Err(Panne::Arretee.into())));
        }
        let debut = Instant::now();
        let lu = joindre(annuaire.docker(), &alias, &jeton);
        drop(tenu);
        dire(&lu, debut);
        reponse.rendre(lus(lu));
    });
}

/// Fait `action` chez `alias`, sur un geste, depuis le fil de l'interface ; `retour` a toujours une fin, une fois. Elle n'attend pas
/// les lectures, ni ne les retient : arrêter un conteneur peut prendre des minutes (R2664).
pub fn agir_sur_docker(
    alias: Alias,
    action: ActionDocker,
    retour: Retour<Result<Constat, PanneDocker>>,
) {
    // Une panique a pu suivre son départ.
    let reponse = Reponse::ou(retour, Err(PanneDocker::Incertaine));
    let annuaire = exterieur::avec(Exterieur::lieux);
    let _ = lancer("recif-docker-action", move || {
        let debut = Instant::now();
        let constat = annuaire.docker().agir(&alias, &action, &sans_fin());
        let ms = debut.elapsed().as_millis();
        let fin = match &constat {
            Ok(constat) if constat.fait => "faite",
            Ok(constat) => (constat.cause).map_or("faite en partie", PanneDocker::phrase),
            Err(panne) => panne.phrase(),
        };
        journal::info(format_args!("{action:?} chez un serveur, {ms} ms : {fin}"));
        reponse.rendre(constat);
    });
}

/// Des nombres seulement : ni serveur, ni conteneur, ni image, ni projet.
fn dire(lu: &DockerLu, debut: Instant) {
    let ms = debut.elapsed().as_millis();
    match lu {
        Ok((parc, _)) => {
            let nombre = parc.conteneurs().count();
            journal::debug(format_args!(
                "Docker chez un serveur : {nombre} conteneurs, {ms} ms"
            ));
        }
        Err(panne) => journal::debug(format_args!("Docker chez un serveur, {ms} ms : {panne}")),
    }
}
