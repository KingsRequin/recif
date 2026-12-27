//! La question posée avant de vider.

use std::path::PathBuf;

use recif_sys::corbeille::Bilan;

use super::*;

fn au_compte(volume: &str, nombre: Option<u64>) -> AuCompte {
    AuCompte {
        racine: Racine {
            volume: volume.into(),
            dossier: PathBuf::from(volume).join("$Recycle.Bin"),
        },
        bilan: nombre.map(|nombre| Bilan {
            nombre,
            taille: nombre * 1024,
        }),
    }
}

fn volumes(quoi: &Vidage) -> Vec<(&str, u64)> {
    let disques = quoi.disques.iter();
    disques
        .map(|d| (d.racine.volume.to_str().unwrap(), d.attendu.nombre))
        .collect()
}

/// Ce qui est lu ne passe pas pour le tout.
#[test]
fn un_compte_partiel_se_dit_partiel() {
    let mut bilan = BilanDeLaCorbeille {
        en_lecture: true,
        ..BilanDeLaCorbeille::default()
    };
    assert_eq!(
        compte_montre(&bilan),
        "Lecture…",
        "les disques se cherchent"
    );
    bilan.attendus = vec![r"C:\".into(), r"D:\".into()];
    assert_eq!(compte_montre(&bilan), "Lecture de C:, D:…");
    (bilan.nombre, bilan.taille) = (3, 2048);
    bilan.attendus.remove(0);
    assert_eq!(compte_montre(&bilan), "3 éléments, 2,0 Ko (lecture de D:…)");
    // Au-delà de deux, leur nombre : l'en-tête n'a pas la place de les nommer.
    bilan.attendus = ('C'..='I')
        .map(|l| PathBuf::from(format!(r"{l}:\")))
        .collect();
    assert_eq!(
        compte_montre(&bilan),
        "3 éléments, 2,0 Ko (lecture de 7 disques…)"
    );
    bilan.nombre = 0;
    assert_eq!(compte_montre(&bilan), "Lecture de 7 disques…");
    bilan.nombre = 3;
    (bilan.en_lecture, bilan.attendus) = (false, Vec::new());
    assert_eq!(compte_montre(&bilan), "3 éléments, 2,0 Ko");
}

#[test]
fn tous_les_disques_ou_un_seul() {
    let (question, _) = QuestionDuVidage::de(vec![
        au_compte(r"C:\", Some(3)),
        au_compte(r"D:\", Some(0)),
        au_compte(r"E:\", Some(2)),
    ]);
    let mut question = question.unwrap();
    // Un disque sans rien ne se propose pas.
    assert_eq!(question.choix(), ["Tous les disques", "C:", "E:"]);
    assert_eq!(question.choisi(), 0);
    assert_eq!(
        question.message(),
        "5 éléments (5,0 Ko) seront effacés pour de bon. Ctrl+Z ne les rendra pas."
    );
    // Chaque disque garde son compte : la somme cacherait un échange.
    assert_eq!(volumes(&question.a_vider(7)), [(r"C:\", 3), (r"E:\", 2)]);
    question.choisir(2);
    assert_eq!(question.choisi(), 2);
    question.choisir(9);
    assert_eq!(
        question.choisi(),
        2,
        "un rang qui n'existe pas ne change rien"
    );
    let seul = question.a_vider(7);
    assert_eq!((seul.fenetre, volumes(&seul)), (7, vec![(r"E:\", 2)]));
}

#[test]
fn ce_qui_ne_se_vide_pas_se_dit_et_ne_se_prend_pas() {
    let (question, _) = QuestionDuVidage::de(vec![
        au_compte(r"C:\", Some(1)),
        au_compte(r"C:\Montages\Disque\", None),
        au_compte(r"D:\", None),
        au_compte(r"E:\", None),
    ]);
    let question = question.unwrap();
    assert!(
        question.choix().is_empty(),
        "un seul disque : rien à choisir"
    );
    assert_eq!(
        question.message(),
        "1 élément (1,0 Ko) sera effacé pour de bon. Ctrl+Z ne le rendra pas. \
         C:\\Montages\\Disque n'a pas de lettre de lecteur, et ne se vide pas d'ici. \
         D:, E: n'ont pas répondu : leur corbeille reste."
    );
    assert_eq!(volumes(&question.a_vider(1)), [(r"C:\", 1)]);
}

#[test]
fn rien_a_vider_ne_pose_aucune_question() {
    let (question, restants) = QuestionDuVidage::de(vec![au_compte(r"C:\", Some(0))]);
    assert!(question.is_none() && laisses(&restants).is_none());
    let (question, restants) = QuestionDuVidage::de(vec![au_compte(r"C:\Montages\Disque\", None)]);
    assert!(question.is_none());
    assert_eq!(
        laisses(&restants).unwrap(),
        r"C:\Montages\Disque n'a pas de lettre de lecteur, et ne se vide pas d'ici."
    );
}
