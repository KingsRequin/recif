//! Les essais de la vie de l'appli. Ses fenêtres y sont hors écran (voir [`Banc`]).

use super::*;

mod affichages;
mod ailleurs;
mod avis;
mod choix_du_texte;
mod corbeille;
mod depuis_windows;
mod des_reglages;
mod du_theme;
mod etiquettes;
mod fiches;
mod mesures;
mod pages;
mod recents;
mod session;
mod touches;
mod win_e;

#[test]
fn la_fenetre_d_essai_garde_windows_sans_consulter_les_hotes_du_pc() {
    let arguments = ["--essai-fenetre", "--place", "0,0,1200,800"];
    let (lancement, _) = crate::lancement::lire_lancement(arguments.map(std::ffi::OsString::from));
    let Lancement::EssaiFenetre(demande) = lancement else {
        panic!("fenêtre d'essai attendue");
    };
    Mode::EssaiFenetre(demande, None).poser_l_exterieur();
    exterieur::avec(|dehors| {
        assert!(dehors.fictif().is_none());
        // À l'ouverture puis à la relecture des réglages. Le vrai annuaire paniquerait
        // dès le premier appel sous la garde des essais.
        for _ in 0..2 {
            let lieux = dehors.lieux();
            assert!(lieux.serveurs().is_empty());
            assert!(!lieux.sait_joindre_un_telephone());
            assert!(dehors.fichier_des_serveurs().is_none());
        }
    });
}
