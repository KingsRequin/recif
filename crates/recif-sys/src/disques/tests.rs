//! Des volumes qui ne répondent pas : leurs lectures attendent la fin de l'essai, qui dit lui-même quand le délai
//! passe. La vraie liste est essayée dans `tests/disques.rs`.

use std::sync::Mutex;
use std::sync::mpsc::Sender;

use super::*;

/// Contre un blocage seulement.
const GARDE_FOU: Duration = Duration::from_secs(30);

/// Une lecture que Windows retient jusqu'au lâcher du `Sender` rendu.
fn blocage() -> (Sender<()>, impl Fn() + Send + Sync + 'static) {
    let (lacher, retenue) = mpsc::channel::<()>();
    let retenue = Mutex::new(retenue);
    let attendre = move || {
        let _ = retenue.lock().unwrap().recv();
    };
    (lacher, attendre)
}

fn lecture_rapide(nom: &str) -> LectureDisque {
    LectureDisque {
        nom: nom.to_owned(),
        total: 1000,
        libre: 400,
    }
}

#[test]
fn un_volume_lent_est_injoignable_sans_bloquer_les_autres() {
    let (_fin, attendre) = blocage();
    // Le délai passe quand tout ce qui répond l'a fait : `X`, les deux genres et la lecture de `Y`.
    let mut restantes = 4;
    let disques = lister_avec(
        ['Y', 'Z', 'X'],
        |lettre| match lettre {
            'Y' => Some(GenreDisque::Fixe),
            'Z' => Some(GenreDisque::Reseau),
            _ => None,
        },
        move |lettre| {
            if lettre == 'Z' {
                attendre();
            }
            Ok(lecture_rapide("Projets"))
        },
        |reponses| {
            if restantes == 0 {
                return None;
            }
            restantes -= 1;
            Some(reponses.recv_timeout(GARDE_FOU).expect("une réponse"))
        },
    );
    // `X` n'a pas de genre (disquette) : ignoré. Le reste est trié par lettre.
    let [y, z] = disques.as_slice() else {
        panic!("{disques:?}");
    };
    assert_eq!((y.lettre, z.lettre), ('Y', 'Z'));

    assert!(y.joignable);
    assert_eq!(y.nom, "Projets");
    assert_eq!((y.total, y.libre), (1000, 400));
    assert_eq!(y.genre, GenreDisque::Fixe);

    // Injoignable, `Z` garde son genre, lu avant le reste : c'est un lecteur réseau.
    assert!(!z.joignable);
    assert!(z.nom.is_empty());
    assert_eq!((z.total, z.libre), (0, 0));
    assert_eq!(z.genre, GenreDisque::Reseau);
}

/// Le vrai délai : il passe une seule fois, pour toute la liste.
#[test]
fn plusieurs_volumes_lents_ne_s_additionnent_pas() {
    let (_fin, attendre) = blocage();
    let mut attendre_le_delai = avant(Instant::now() + Duration::from_millis(20));
    let mut attentes = 0;
    let disques = lister_avec(
        ['P', 'Q', 'R', 'S'],
        move |_| {
            attendre();
            Some(GenreDisque::Fixe)
        },
        |_| Ok(lecture_rapide("Jamais")),
        |reponses| {
            attentes += 1;
            attendre_le_delai(reponses)
        },
    );
    assert_eq!(attentes, 1);
    assert_eq!(disques.len(), 4);
    assert!(disques.iter().all(|d| !d.joignable));
    // Même le genre n'a pas répondu : il reste inconnu.
    assert!(disques.iter().all(|d| d.genre == GenreDisque::Autre));
}

/// Un partage dont la patience est passée ne rend rien : la liste n'attend pas son propre délai.
#[test]
fn un_partage_muet_est_injoignable_et_garde_son_genre() {
    let disques = lister_avec(
        ['Y', 'Z'],
        |lettre| match lettre {
            'Z' => Some(GenreDisque::Reseau),
            _ => Some(GenreDisque::Fixe),
        },
        |lettre| match lettre {
            'Z' => Err(Muet),
            _ => Ok(lecture_rapide("Projets")),
        },
        |reponses| match reponses.recv_timeout(GARDE_FOU) {
            Ok(reponse) => Some(reponse),
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("plus aucun fil ne répondra"),
        },
    );
    let vus: Vec<_> = (disques.iter())
        .map(|d| (d.lettre, d.genre, d.joignable))
        .collect();
    assert_eq!(
        vus,
        [
            ('Y', GenreDisque::Fixe, true),
            ('Z', GenreDisque::Reseau, false)
        ]
    );
}
