//! La vue à plat d'un onglet : ce que lui font les salves de la surveillance, et ce qui la finit.

use super::*;

mod disque;
mod dossiers;
mod regles;
mod reveil;

/// Un dossier temporaire et ces fichiers, montrés à plat, lus et surveillés.
fn banc(fichiers: &[&str]) -> (tempfile::TempDir, Panneau, Receiver<Lecture>) {
    let tmp = tempfile::tempdir().unwrap();
    ecrire(tmp.path(), fichiers);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    p.mettre_a_plat(true);
    attendre(&mut p, &rx);
    (tmp, p, rx)
}

fn ecrire(racine: &Path, fichiers: &[&str]) {
    for fichier in fichiers {
        let chemin = racine.join(fichier);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, b"x").unwrap();
    }
}

fn choisis(p: &Panneau) -> Vec<String> {
    let noms = p.contenu().selection.noms();
    let mut noms: Vec<String> = noms.into_iter().map(|n| n.into_string().unwrap()).collect();
    noms.sort();
    noms
}

fn choisir(p: &mut Panneau, noms: &[&str]) {
    p.choisir(|selection, entrees| {
        let choisi = |e: &Entree| noms.iter().any(|&nom| e.nom == nom);
        let rangs: Vec<usize> = (0..entrees.len())
            .filter(|&i| choisi(&entrees[i]))
            .collect();
        assert_eq!(rangs.len(), noms.len());
        selection.choisir_ces(entrees, &rangs);
    });
}

fn renomme(ancien: &str, nouveau: &str) -> Changement {
    Changement::Renomme {
        ancien: ancien.into(),
        nouveau: nouveau.into(),
    }
}

/// Une salve où les noms `dossiers` sont relus comme des dossiers.
fn salve_avec(p: &Panneau, changements: Vec<Changement>, dossiers: &[&str]) -> Lecture {
    let mut lecture = salve(p, changements, &[]);
    if let Lecture::Changements { lus, .. } = &mut lecture {
        lus.extend(dossiers.iter().map(|&nom| {
            let entree = Entree {
                nom: nom.into(),
                est_dossier: true,
                ..Entree::default()
            };
            (OsString::from(nom), entree)
        }));
    }
    lecture
}

/// L'heure de la relecture attendue, comme la minuterie la dit.
fn heure(p: &Panneau) -> Lecture {
    Lecture::RelireAPlat {
        generation: p.generation,
    }
}

#[test]
fn mettre_a_plat_puis_revenir_garde_le_choix_et_la_recherche() {
    let tmp = tempfile::tempdir().unwrap();
    ecrire(tmp.path(), &["note.txt", "plan.txt", r"sous\note.txt"]);
    let (mut p, rx) = panneau();
    p.aller(&texte(tmp.path()));
    attendre(&mut p, &rx);
    choisir(&mut p, &["sous", "note.txt"]);

    p.mettre_a_plat(true);
    assert!(p.a_plat());
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["note.txt", r"sous\note.txt", "plan.txt"]);
    assert_eq!(choisis(&p), ["note.txt"], "le dossier n'est plus montré");
    // Le nom seul se cherche, pas celui du sous-dossier.
    p.filtrer("so");
    assert_eq!(noms(&p), [""; 0]);
    p.filtrer("note");
    choisir(&mut p, &["note.txt", r"sous\note.txt"]);
    // F5 et l'option « Fichiers cachés » gardent la vue.
    p.actualiser();
    attendre(&mut p, &rx);
    p.suivre_les_caches();
    attendre(&mut p, &rx);
    assert!(p.a_plat());
    assert_eq!(noms(&p), ["note.txt", r"sous\note.txt"]);
    assert_eq!(choisis(&p), ["note.txt", r"sous\note.txt"]);

    p.mettre_a_plat(false);
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["note.txt"], "la recherche reste");
    assert_eq!(choisis(&p), ["note.txt"]);
    p.fermer_recherche();
    assert_eq!(noms(&p), ["sous", "note.txt", "plan.txt"]);
    assert_eq!(p.bilan_a_plat(), None);
}

#[test]
fn un_fichier_d_un_sous_dossier_se_met_a_jour_seul() {
    let (tmp, mut p, rx) = banc(&["a.txt", r"sous\b.txt"]);
    let generation = p.generation;
    // Par la vraie surveillance.
    fs::write(tmp.path().join(r"sous\c.txt"), b"xyz").unwrap();
    attendre_que(&mut p, &rx, |p| {
        noms(p) == ["a.txt", r"sous\b.txt", r"sous\c.txt"] && p.contenu().entrees()[2].taille == 3
    });
    choisir(&mut p, &[r"sous\b.txt"]);
    fs::rename(
        tmp.path().join(r"sous\b.txt"),
        tmp.path().join(r"sous\z.txt"),
    )
    .unwrap();
    attendre_que(&mut p, &rx, |p| noms(p)[2] == r"sous\z.txt");
    assert_eq!(choisis(&p), [r"sous\z.txt"]);
    fs::remove_file(tmp.path().join(r"sous\c.txt")).unwrap();
    attendre_que(&mut p, &rx, |p| noms(p) == ["a.txt", r"sous\z.txt"]);
    assert_eq!(p.generation, generation, "rien ne s'est relu");
    assert!(!p.relecture_attendue());
}

#[test]
fn un_dossier_parti_emporte_ses_fichiers() {
    let (_tmp, mut p, _rx) = banc(&[
        "sous.txt",
        r"sous\a.txt",
        r"sous\deux\b.txt",
        r"sous-bis\c.txt",
    ]);
    choisir(&mut p, &[r"sous\a.txt", r"sous-bis\c.txt"]);
    let depart = salve(&p, vec![Changement::Supprime("sous".into())], &[]);
    assert!(p.recevoir(depart));
    assert_eq!(noms(&p), [r"sous-bis\c.txt", "sous.txt"]);
    assert_eq!(choisis(&p), [r"sous-bis\c.txt"]);
    let dossiers = &p.bilan_a_plat().unwrap().dossiers;
    assert_eq!(dossiers.len(), 2, "{dossiers:?}");
    assert!(!p.relecture_attendue(), "rien de plus à lire");
}

#[test]
fn un_dossier_renomme_garde_ses_fichiers_choisis() {
    let (_tmp, mut p, _rx) = banc(&["z.txt", r"sous\a.txt", r"sous\deux\b.txt"]);
    choisir(&mut p, &[r"sous\deux\b.txt"]);
    // Un fichier du dossier est modifié juste avant, un autre juste après.
    let lus = &[(r"été\a.txt", r"été\a.txt", 9)];
    let mut renommage = salve(
        &p,
        vec![
            Changement::Modifie(r"sous\deux\b.txt".into()),
            renomme("sous", "été"),
            Changement::Modifie(r"été\a.txt".into()),
        ],
        lus,
    );
    if let Lecture::Changements { lus, .. } = &mut renommage {
        let dossier = Entree {
            nom: "été".into(),
            est_dossier: true,
            ..Entree::default()
        };
        lus.insert("été".into(), dossier);
    }
    assert!(p.recevoir(renommage));
    assert_eq!(noms(&p), [r"été\a.txt", r"été\deux\b.txt", "z.txt"]);
    assert_eq!(p.contenu().entrees()[0].taille, 9);
    assert_eq!(choisis(&p), [r"été\deux\b.txt"]);
    assert!(p.relecture_attendue());
    // Les sous-dossiers suivent : ce qui s'y passe compte encore.
    let depart = salve(
        &p,
        vec![Changement::Supprime(r"été\deux\b.txt".into())],
        &[],
    );
    p.recevoir(depart);
    assert_eq!(noms(&p), [r"été\a.txt", "z.txt"]);
}

#[test]
fn deux_dossiers_qui_echangent_leurs_noms_ne_trompent_pas_le_choix() {
    let (_tmp, mut p, _rx) = banc(&[r"a\x.txt", r"b\x.txt", "z.txt"]);
    choisir(&mut p, &[r"a\x.txt"]);
    let echange = vec![renomme("a", "t"), renomme("b", "a"), renomme("t", "b")];
    let salve = salve_avec(&p, echange, &["a", "b"]);
    p.recevoir(salve);
    assert_eq!(noms(&p), ["z.txt"], "jusqu'à la relecture");
    assert_eq!(choisis(&p), [""; 0]);
    assert!(p.relecture_attendue());
}

#[test]
fn un_dossier_arrive_fait_relire_une_fois() {
    let (tmp, mut p, rx) = banc(&["a.txt", "c.txt"]);
    choisir(&mut p, &["c.txt"]);
    let generation = p.generation;
    let arrive =
        |p: &Panneau, nom: &str| salve_avec(p, vec![Changement::Ajoute(nom.into())], &[nom]);
    // Deux dossiers, en deux salves : une seule relecture, qui attend son heure.
    p.recevoir(arrive(&p, "un"));
    assert!(p.relecture_attendue());
    p.recevoir(arrive(&p, "deux"));
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    assert_eq!(p.generation, generation);
    assert_eq!(noms(&p), ["a.txt", "c.txt"]);

    ecrire(tmp.path(), &[r"un\b.txt"]);
    let heure_dite = heure(&p);
    p.recevoir(heure_dite);
    assert_ne!(p.generation, generation, "elle part");
    assert!(!p.relecture_attendue());
    assert_eq!(noms(&p), ["a.txt", "c.txt"], "rien ne bouge avant sa fin");
    assert_eq!(choisis(&p), ["c.txt"]);
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["a.txt", r"un\b.txt", "c.txt"]);
    assert_eq!(choisis(&p), ["c.txt"]);

    // Une heure d'avant, ou dite sans qu'aucune relecture soit attendue, ne relit rien. Les vraies
    // salves de la création du dossier, venues entre-temps, ont pu en demander une.
    let generation = p.generation;
    p.recevoir(Lecture::RelireAPlat {
        generation: generation - 1,
    });
    assert_eq!(p.generation, generation);
    // Un dossier que la lecture a déjà vu ne fait rien relire.
    let (_tmp, mut p, _rx) = banc(&[r"un\b.txt"]);
    p.recevoir(arrive(&p, "un"));
    p.recevoir(salve_avec(&p, vec![renomme("avant", "un")], &["un"]));
    p.recevoir(salve_avec(
        &p,
        vec![Changement::Modifie("un".into())],
        &["un"],
    ));
    assert!(!p.relecture_attendue());
    let generation = p.generation;
    let heure_dite = heure(&p);
    p.recevoir(heure_dite);
    assert_eq!(p.generation, generation);
}

#[test]
fn ce_qui_se_passe_dans_un_cache_est_ignore() {
    let (_tmp, mut p, _rx) = banc(&["a.txt", r"sous\b.txt"]);
    p.partage().borrow_mut().prendre_ecarts();
    // `.git` et `lien` n'ont pas été lus : la surveillance, elle, en parle.
    let dedans = salve(
        &p,
        vec![
            Changement::Ajoute(r".git\index".into()),
            Changement::Modifie(r".git\index".into()),
            Changement::Ajoute(r"lien\x\y.txt".into()),
            Changement::Supprime(r".git\objets".into()),
            renomme(r".git\HEAD.lock", r".git\HEAD"),
        ],
        &[
            (r".git\index", r".git\index", 1),
            (r"lien\x\y.txt", r"lien\x\y.txt", 1),
            (r".git\HEAD", r".git\HEAD", 1),
        ],
    );
    p.recevoir(dedans);
    // Le dossier caché lui-même n'est pas relu comme montré.
    p.recevoir(salve(&p, vec![Changement::Modifie(".git".into())], &[]));
    p.recevoir(salve(&p, vec![Changement::Ajoute("lien".into())], &[]));
    assert_eq!(noms(&p), ["a.txt", r"sous\b.txt"]);
    assert_eq!(p.partage().borrow_mut().prendre_ecarts(), []);
    assert!(!p.relecture_attendue());

    // Un fichier qui en sort arrive, un autre qui y entre s'en va.
    let echange = salve(
        &p,
        vec![
            renomme(r".git\sorti", "sorti"),
            renomme("a.txt", r".git\a.txt"),
        ],
        &[("sorti", "sorti", 1), (r".git\a.txt", r".git\a.txt", 1)],
    );
    p.recevoir(echange);
    assert_eq!(noms(&p), [r"sous\b.txt", "sorti"]);
    // Sous le nom court d'un dossier, rien ne se reconnaît : tout se relira.
    let court = Changement::Modifie(r"SOUSDO~1\b.txt".into());
    p.recevoir(salve(&p, vec![court], &[]));
    assert!(p.relecture_attendue());
}

#[test]
fn quitter_la_vue_arrete_la_lecture() {
    let tmp = tempfile::tempdir().unwrap();
    let fichiers: Vec<String> = (0..60).map(|i| format!(r"{i}\f.txt")).collect();
    let fichiers: Vec<&str> = fichiers.iter().map(String::as_str).collect();
    ecrire(tmp.path(), &fichiers);
    let (envoi, rx) = mpsc::channel();
    let (feu, arret) = mpsc::channel::<()>();
    let arret = std::sync::Mutex::new(arret);
    // L'ouvrier attend après son premier lot : la vue se quitte pendant sa lecture.
    let retour: Retour<Lecture> = Arc::new(move |l| {
        let lot = matches!(l, Lecture::Lot { .. });
        let _ = envoi.send(l);
        if lot {
            let _ = arret.lock().unwrap().recv_timeout(Duration::from_secs(10));
        }
    });
    let mut p = Panneau::new(retour);
    p.aller(&texte(tmp.path()));
    feu.send(()).unwrap();
    attendre(&mut p, &rx);
    p.mettre_a_plat(true);
    let a_plat = p.generation;
    attendre_que(&mut p, &rx, |p| !p.contenu().entrees().is_empty());
    assert!(
        p.contenu().entrees().len() < 60,
        "la lecture n'est pas finie"
    );

    p.mettre_a_plat(false);
    feu.send(()).unwrap();
    feu.send(()).unwrap();
    attendre(&mut p, &rx);
    assert_eq!(p.contenu().entrees().len(), 60);
    assert!(p.contenu().entrees().iter().all(|e| e.est_dossier));
    // L'onglet fermé, ses ouvriers finissent : la lecture à plat n'a rien rendu de plus, pas même sa
    // fin.
    drop(p);
    drop(feu);
    while let Ok(lecture) = rx.recv_timeout(Duration::from_secs(10)) {
        assert_ne!(lecture.generation(), a_plat, "{lecture:?}");
    }
}

#[test]
fn changer_de_dossier_finit_la_vue_a_plat() {
    let (tmp, mut p, rx) = banc(&["a.txt", r"sous\b.txt"]);
    p.recevoir(salve_avec(
        &p,
        vec![Changement::Ajoute("neuf".into())],
        &["neuf"],
    ));
    assert!(p.relecture_attendue());
    let heure_dite = heure(&p);
    p.aller(&texte(tmp.path()).join("sous"));
    assert!(!p.a_plat());
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["b.txt"]);
    // L'heure d'une relecture à plat, ou une salve d'avant : trop tard.
    let generation = p.generation;
    p.recevoir(heure_dite);
    assert_eq!(p.generation, generation);
    // Le dossier retrouvé ne se met pas à plat tout seul.
    assert!(p.precedent());
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["sous", "a.txt"]);
    // Redemander le dossier montré le relit, à plat.
    p.mettre_a_plat(true);
    attendre(&mut p, &rx);
    p.aller(&texte(tmp.path()));
    assert!(p.a_plat());
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["a.txt", r"sous\b.txt"]);
}

#[test]
fn un_onglet_a_plat_dort_et_se_refait() {
    let (_tmp, mut p, rx) = banc(&["a.txt", r"sous\b.txt"]);
    choisir(&mut p, &[r"sous\b.txt"]);
    p.recevoir(salve(&p, vec![Changement::ARelire], &[]));
    p.endormir();
    assert!(!p.relecture_attendue(), "rien ne tourne pendant le sommeil");
    let decrit = p.decrire();
    p.reveiller();
    attendre(&mut p, &rx);
    assert_eq!(noms(&p), ["a.txt", r"sous\b.txt"]);
    assert_eq!(choisis(&p), [r"sous\b.txt"]);
    // Passé dans une autre fenêtre, ou rouvert, il est encore à plat.
    let (envoi, rx) = mpsc::channel();
    let retour: Retour<Lecture> = Arc::new(move |l| {
        let _ = envoi.send(l);
    });
    let mut refait = Panneau::endormi(retour, &decrit);
    refait.reveiller();
    attendre(&mut refait, &rx);
    assert_eq!(noms(&refait), ["a.txt", r"sous\b.txt"]);
    assert_eq!(choisis(&refait), [r"sous\b.txt"]);
}

#[test]
fn renommer_a_plat_reste_dans_le_sous_dossier() {
    let (_tmp, mut p, _rx) = banc(&["a.txt", r"sous\b.txt", r"sous\c.txt"]);
    choisir(&mut p, &[r"sous\b.txt"]);
    let (montre, plage) = p.commencer_renommage().unwrap();
    assert_eq!((montre.as_str(), plage), ("b.txt", 0..1));
    // Pris dans le même sous-dossier seulement.
    assert!(matches!(p.valider_nom("C.TXT"), Validation::Erreur(_)));
    let chemin = p.chemin_de(OsStr::new(r"sous\b.txt")).unwrap();
    assert_eq!(
        p.valider_nom("a.txt"),
        Validation::Renommer {
            chemin: chemin.clone(),
            nom: "a.txt".into()
        }
    );
    p.commencer_renommage().unwrap();
    assert_eq!(p.valider_nom("b.txt"), Validation::Rien);
    // La casse seule change.
    p.commencer_renommage().unwrap();
    let casse = Validation::Renommer {
        chemin,
        nom: "B.txt".into(),
    };
    assert_eq!(p.valider_nom("B.txt"), casse);
}

#[test]
fn un_element_se_nomme_depuis_le_dossier_montre() {
    let (tmp, mut p, rx) = banc(&["a.txt", r"sous\deux\b.txt"]);
    let ici = |p: &Panneau, chemin: &str| {
        let nom = p.nom_ici(&texte(tmp.path()).join(chemin));
        nom.map(|nom| nom.into_string().unwrap())
    };
    assert_eq!(ici(&p, "a.txt").as_deref(), Some("a.txt"));
    let dessous = r"sous\deux\b.txt";
    assert_eq!(ici(&p, dessous).as_deref(), Some(dessous));
    let voisin = tmp.path().with_file_name("ailleurs.txt");
    assert_eq!(p.nom_ici(&voisin), None);
    assert_eq!(p.nom_ici(tmp.path()), None, "le dossier montré lui-même");
    // Hors de la vue à plat, un sous-dossier est ailleurs.
    p.mettre_a_plat(false);
    attendre(&mut p, &rx);
    assert_eq!(ici(&p, "a.txt").as_deref(), Some("a.txt"));
    assert_eq!(ici(&p, dessous), None);
}

#[test]
fn trop_de_changements_pendant_une_lecture_la_font_recommencer() {
    let (_tmp, mut p, _rx) = banc(&["a.txt"]);
    p.relire_pour_la_surveillance();
    let generation = p.generation;
    for debut in 0..3 {
        let noms = (0..5_000).map(|i| Changement::Supprime(format!("{debut}-{i}").into()));
        let salve = salve(&p, noms.collect(), &[]);
        p.recevoir(salve);
    }
    p.recevoir(Lecture::Fin {
        generation,
        resultat: Ok(()),
        bilan: None,
    });
    // Rien ne s'applique : la relecture part à son heure.
    assert!(p.relecture_attendue());
}
