//! Le réveil d'un onglet à plat : il montre ce qu'il lit à mesure, puis repose ce qu'il gardait.

use super::*;

/// Applique les réponses jusqu'à la fin de la lecture en cours, sans l'appliquer : la rend.
fn jusqu_a_la_fin(p: &mut Panneau, reception: &Receiver<Lecture>) -> Lecture {
    loop {
        let lecture = reception
            .recv_timeout(Duration::from_secs(10))
            .expect("réponse de l'ouvrier");
        if matches!(lecture, Lecture::Fin { generation, .. } if generation == p.generation) {
            return lecture;
        }
        p.recevoir(lecture);
    }
}

/// Un onglet à plat endormi sur trois fichiers, `sous\b.txt` choisi, sa liste défilée.
fn endormi() -> (tempfile::TempDir, Panneau, Receiver<Lecture>) {
    let (tmp, mut p, rx) = banc(&["a.txt", r"sous\b.txt", r"sous\c.txt"]);
    choisir(&mut p, &[r"sous\b.txt"]);
    p.partage().borrow_mut().defilement.haut = 42.0;
    p.endormir();
    assert_eq!(noms(&p), [""; 0]);
    (tmp, p, rx)
}

const TOUS: [&str; 3] = ["a.txt", r"sous\b.txt", r"sous\c.txt"];

#[test]
fn au_reveil_la_vue_a_plat_se_montre_avant_la_fin_de_sa_lecture() {
    let (_tmp, mut p, rx) = endormi();
    p.reveiller();
    let fin = jusqu_a_la_fin(&mut p, &rx);
    assert!(p.lit_encore());
    assert_eq!(noms(&p), TOUS);
    // Rouvert ailleurs pendant la lecture, l'onglet n'a rien perdu.
    let decrit = p.decrire();
    assert_eq!(decrit.pas[decrit.position].choix, [r"sous\b.txt"]);
    assert_eq!(decrit.defilement.haut, 42.0);
    p.recevoir(fin);
    assert_eq!(noms(&p), TOUS);
    assert_eq!(choisis(&p), [r"sous\b.txt"]);
    assert_eq!(p.contenu().defilement.haut, 42.0);

    // Relu ensuite, il garde sa liste jusqu'à la fin (R923).
    p.actualiser();
    let fin = jusqu_a_la_fin(&mut p, &rx);
    assert_eq!(noms(&p), TOUS, "ni vidée ni doublée");
    p.recevoir(fin);
    assert_eq!(noms(&p), TOUS);
}

#[test]
fn un_onglet_a_plat_refait_se_montre_avant_la_fin_de_sa_lecture() {
    let (_tmp, p, _rx) = endormi();
    let (envoi, rx) = mpsc::channel();
    let retour: Retour<Lecture> = Arc::new(move |l| {
        let _ = envoi.send(l);
    });
    let mut refait = Panneau::endormi(retour, &p.decrire());
    refait.reveiller();
    let fin = jusqu_a_la_fin(&mut refait, &rx);
    assert_eq!(noms(&refait), TOUS);
    refait.recevoir(fin);
    assert_eq!(choisis(&refait), [r"sous\b.txt"]);
}

#[test]
fn ce_que_l_utilisateur_fait_pendant_la_lecture_du_reveil_tient() {
    let (_tmp, mut p, rx) = endormi();
    p.reveiller();
    let fin = jusqu_a_la_fin(&mut p, &rx);
    choisir(&mut p, &[r"sous\c.txt"]);
    p.partage().borrow_mut().defilement.haut = 7.0;
    let decrit = p.decrire();
    assert_eq!(decrit.pas[decrit.position].choix, [r"sous\c.txt"]);
    p.recevoir(fin);
    assert_eq!(choisis(&p), [r"sous\c.txt"]);
    assert_eq!(p.contenu().defilement.haut, 7.0);
}

#[test]
fn une_vue_a_plat_filtree_garde_son_filtre_au_reveil() {
    let (_tmp, mut p, rx) = banc(&["a.txt", r"sous\b1.txt", r"sous\b2.txt", r"sous\c.txt"]);
    p.filtrer("b");
    let trouves = [r"sous\b1.txt", r"sous\b2.txt"];
    assert_eq!(noms(&p), trouves);
    choisir(&mut p, &[r"sous\b2.txt"]);
    p.endormir();
    p.reveiller();
    let fin = jusqu_a_la_fin(&mut p, &rx);
    assert_eq!(noms(&p), trouves, "avant la fin");
    assert_eq!(p.total_du_dossier(), Some(4));
    p.recevoir(fin);
    assert_eq!(noms(&p), trouves, "après la fin");
    assert_eq!(p.total_du_dossier(), Some(4));
    assert_eq!(choisis(&p), [r"sous\b2.txt"]);
    // Une salve ensuite : seul ce que la recherche trouve se montre.
    let arrives = salve(
        &p,
        vec![
            Changement::Ajoute(r"sous\b3.txt".into()),
            Changement::Ajoute(r"sous\d.txt".into()),
        ],
        &[
            (r"sous\b3.txt", r"sous\b3.txt", 1),
            (r"sous\d.txt", r"sous\d.txt", 1),
        ],
    );
    p.recevoir(arrives);
    assert_eq!(noms(&p), [trouves[0], trouves[1], r"sous\b3.txt"]);
    assert_eq!(p.total_du_dossier(), Some(6));
    p.fermer_recherche();
    assert_eq!(noms(&p).len(), 6);
}

/// La recherche change entre deux lots : le suivant, et la fin, suivent la nouvelle.
#[test]
fn une_recherche_changee_ou_effacee_pendant_le_reveil_vaut_pour_la_suite() {
    let suivants = [r"sous\b2.txt", r"sous\c2.txt"];
    for (cherche, avant, apres) in [
        (Some("c"), &TOUS[2..], vec![r"sous\c.txt", suivants[1]]),
        (
            None,
            &TOUS[..],
            vec![
                "a.txt",
                r"sous\b.txt",
                suivants[0],
                r"sous\c.txt",
                suivants[1],
            ],
        ),
    ] {
        let (_tmp, mut p, rx) = endormi();
        p.filtrer("b");
        p.reveiller();
        let fin = jusqu_a_la_fin(&mut p, &rx);
        assert_eq!(noms(&p), [r"sous\b.txt"]);
        match cherche {
            Some(texte) => p.filtrer(texte),
            None => p.fermer_recherche(),
        }
        assert_eq!(noms(&p), avant, "{cherche:?}");
        let entree = |nom: &str| Entree {
            nom: nom.into(),
            ..Entree::default()
        };
        p.recevoir(Lecture::Lot {
            generation: p.generation,
            tri: p.tri(),
            entrees: suivants.map(entree).to_vec(),
        });
        assert_eq!(noms(&p), apres, "{cherche:?}, le lot suivant");
        p.recevoir(fin);
        assert_eq!(noms(&p), apres, "{cherche:?}, la fin");
        assert_eq!(p.total_du_dossier(), cherche.map(|_| 5));
    }
}

#[test]
fn un_choix_ou_un_defilement_suffit_a_ne_rien_reposer() {
    // Choisi tout en haut, sans défiler : la vue ne part pas à l'ancien défilement.
    let (_tmp, mut p, rx) = endormi();
    p.reveiller();
    let fin = jusqu_a_la_fin(&mut p, &rx);
    choisir(&mut p, &["a.txt"]);
    assert_eq!(p.decrire().defilement.haut, 0.0);
    p.recevoir(fin);
    assert_eq!(choisis(&p), ["a.txt"]);
    assert_eq!(p.contenu().defilement.haut, 0.0);

    // Défilé sans rien choisir : l'ancien choix, peut-être hors de vue, ne revient pas.
    let (_tmp, mut p, rx) = endormi();
    p.reveiller();
    let fin = jusqu_a_la_fin(&mut p, &rx);
    p.partage().borrow_mut().defilement.haut = 7.0;
    p.recevoir(fin);
    assert_eq!(choisis(&p), [""; 0]);
    assert_eq!(p.contenu().defilement.haut, 7.0);
}
