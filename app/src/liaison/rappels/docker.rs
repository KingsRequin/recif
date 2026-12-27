//! Les rappels de la vue des conteneurs d'un serveur.

use recif_ui::{DockerUi, FenetrePrincipale};
use slint::ComponentHandle;

use super::{agir_dans, noter_de};

pub(super) fn brancher(ui: &FenetrePrincipale, numero: u64) {
    let docker = ui.global::<DockerUi>();
    docker.on_choisir(move |cote, cle| {
        agir_dans(numero, cote, move |l| {
            l.choisir_de_docker(&cle);
        });
    });
    docker.on_ouvrir(move |cote, cle| {
        agir_dans(numero, cote, move |l| l.ouvrir_de_docker(&cle));
    });
    docker.on_plier(move |cote, cle| {
        agir_dans(numero, cote, move |l| l.plier_de_docker(&cle));
    });
    docker.on_bouton(move |cote, cle, bouton, nouvel| {
        agir_dans(numero, cote, move |l| {
            l.bouton_de_docker(&cle, bouton, nouvel);
        });
    });
    docker.on_defile(move |cote, vue, haut| {
        noter_de(numero, cote, move |l, cote| {
            if let Some(rangee) = l.nav.rangee_mut(cote) {
                rangee.panneau_mut().docker_a_defile(vue, haut);
            }
        });
    });
    docker.on_menu(move |cote, cle, x, y, hauteur| {
        agir_dans(numero, cote, move |l| {
            l.menu_de_docker(&cle, (x, y), hauteur);
        });
    });
}
