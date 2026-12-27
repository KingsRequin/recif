//! Les ouvriers : ce qui touche au disque ou peut bloquer part sur un fil à soi, jamais sur le
//! fil de l'interface. Chaque demande porte un numéro de génération : une réponse qui arrive
//! quand son demandeur est passé à autre chose (dossier quitté, menu refermé) est jetée.
//! La lecture d'un dossier est dans `lecture.rs` (à plat : `a_plat.rs`), sa surveillance dans `surveillance.rs`, les
//! fils qui servent une file de demandes (comptes, types, aperçu) dans `travaux.rs`, la recherche par Everything
//! dans `recherche.rs`, et sans lui dans `parcours.rs`, la corbeille dans `corbeille.rs`,
//! les doublons dans `doublons.rs`, la comparaison de deux dossiers dans `face_a_face.rs`, la comparaison en profondeur dans `profondeur.rs`.

mod a_plat;
mod apercu_distant;
mod avant_de_changer;
pub mod corbeille;
mod distant;
mod docker;
pub mod doublons;
mod envoi;
mod face_a_face;
mod fils;
mod lecture;
pub mod parcours;
pub mod profondeur;
pub mod recherche;
mod surveillance;
mod travaux;

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use recif_sys::liste::ErreurListe;

pub use a_plat::{abaisser_la_limite as abaisser_la_limite_a_plat, limite as limite_a_plat};
pub use apercu_distant::{Bout, faire_venir, suivre_un_lien};
pub use avant_de_changer::{
    DejaLa, EnLigne, Verifies, chercher_dans_le_nuage, chercher_les_noms_pris,
    compter_ce_qui_partirait, verifier_les_genres,
};
pub use distant::{
    DemandeAilleurs, Lue, chercher_les_telephones, en_insistant, lire_ailleurs,
    lire_les_sous_dossiers_d_ailleurs, situer,
};
pub use docker::{DockerLu, agir_sur_docker, lire_docker, relire_docker};
pub use face_a_face::{CoteLu, Distincts, Endroits, comparer_face_a_face};
pub use fils::volume_de;
pub use lecture::{DemandeLecture, Lecture, lire_dossier};
pub use surveillance::Garde;
pub use travaux::Travaux;

/// Le chemin par lequel une réponse revient à son demandeur : dans l'appli, la boucle
/// d'événements de Slint ; dans les tests, un canal.
pub type Retour<T> = Arc<dyn Fn(T) + Send + Sync>;

/// Un numéro de génération neuf, unique dans tout le processus : une réponse se rattache à sa
/// demande par ce seul numéro.
pub fn nouvelle_generation() -> u64 {
    static DERNIERE: AtomicU64 = AtomicU64::new(0);
    DERNIERE.fetch_add(1, Ordering::Relaxed) + 1
}

/// Lance `travail` sur un fil nommé.
pub fn lancer(nom: &str, travail: impl FnOnce() + Send + 'static) -> io::Result<()> {
    #[cfg(test)]
    let travail = crate::incidents::boucle_d_essai::transmise(travail);
    thread::Builder::new()
        .name(nom.to_owned())
        .spawn(travail)
        .map(drop)
}

/// L'erreur rendue quand le fil d'un ouvrier n'a pas pu naître.
pub fn erreur_de_lancement(e: &io::Error) -> ErreurListe {
    ErreurListe::Autre(e.raw_os_error().unwrap_or(0) as u32)
}
