//! Sur quel écran s'ouvre une fenêtre, et si la fenêtre gardée cachée peut y servir. Rien ici ne
//! parle à Windows.

use recif_core::place::{Ecran, PlaceRetenue, place_de_session};
use recif_core::session::FenetreRetenue;

use crate::navigation::decrit::{Depart, PlaceVoulue};

/// La place que demande `depart`, s'il en demande une.
pub(super) fn place_voulue(depart: &Depart) -> Option<PlaceVoulue> {
    match depart {
        Depart::Demarrage | Depart::Dossier(_) => None,
        Depart::Fenetre(decrite) => decrite.place.clone(),
    }
}

/// Où se rouvre une fenêtre de la session (R633) : sur son écran s'il est là, sinon sur `courant`,
/// celui de la souris. Aucune place si Windows ne le dit pas : elle s'ouvre comme toute fenêtre.
pub(super) fn place_dans_la_session(
    retenue: &FenetreRetenue,
    places: &[PlaceRetenue],
    ecrans: &[Ecran],
    courant: Option<&Ecran>,
) -> Option<PlaceVoulue> {
    let (ecran, place) = place_de_session(retenue.place.as_ref(), places, ecrans, courant?);
    Some(PlaceVoulue { ecran, place })
}

/// L'écran où s'ouvre une fenêtre sur `depart` : celui qu'il demande, sinon celui de la souris.
pub(super) fn ecran_voulu(
    depart: &Depart,
    de_la_souris: impl FnOnce() -> Option<Ecran>,
) -> Option<Ecran> {
    match place_voulue(depart) {
        Some(voulue) => Some(voulue.ecran),
        None => de_la_souris(),
    }
}

/// Une fenêtre cachée sur l'écran `cachee` sert-elle pour l'écran `voulu` ? Un écran déplacé dans le
/// bureau reste le même.
pub(super) fn sert_sur(cachee: &Ecran, voulu: &Ecran) -> bool {
    let taille = |e: &Ecran| (e.rect.largeur(), e.rect.hauteur());
    cachee.nom == voulu.nom && taille(cachee) == taille(voulu)
}

#[cfg(test)]
mod tests {
    use recif_core::place::{Rect, place_par_defaut};

    use super::*;
    use crate::navigation::decrit::FenetreDecrite;

    #[test]
    fn la_fenetre_cachee_ne_sert_que_sur_l_ecran_voulu() {
        let ecran = |nom: &str, gauche: i32, largeur: i32| {
            let rect = Rect {
                gauche,
                haut: 0,
                droite: gauche + largeur,
                bas: 1080,
            };
            Ecran {
                nom: nom.into(),
                rect,
                travail: rect,
                dpi: 96,
            }
        };
        let (gauche, droite) = (ecran("1", -1920, 1920), ecran("2", 0, 2560));
        let souris = || Some(gauche.clone());
        // Un dossier s'ouvre sur l'écran de la souris.
        let dossier = Depart::Dossier(r"C:\".into());
        let sur = ecran_voulu(&dossier, souris).unwrap();
        assert!(sert_sur(&gauche, &sur) && !sert_sur(&droite, &sur));
        // Une fenêtre décrite, sur le sien, où que soit la souris.
        let decrite = Depart::Fenetre(FenetreDecrite {
            place: Some(PlaceVoulue {
                place: place_par_defaut(&droite),
                ecran: droite.clone(),
            }),
            ..FenetreDecrite::default()
        });
        let sur = ecran_voulu(&decrite, souris).unwrap();
        assert!(sert_sur(&droite, &sur) && !sert_sur(&gauche, &sur));
        // Sans place, celui de la souris ; aucun si elle ne se lit pas.
        let sans_place = Depart::Fenetre(FenetreDecrite::default());
        assert_eq!(ecran_voulu(&sans_place, souris), Some(gauche.clone()));
        assert_eq!(ecran_voulu(&sans_place, || None), None);
        // Le même écran, déplacé dans le bureau ; pas s'il a changé de résolution.
        assert!(sert_sur(&gauche, &ecran("1", 2560, 1920)));
        assert!(!sert_sur(&gauche, &ecran("1", -1920, 1280)));
    }
}
