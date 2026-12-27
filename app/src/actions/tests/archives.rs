//! Compresser et extraire, par le chantier : la file, Ctrl+Z, les questions et les avis.

use recif_apercu::archives::Secret;
use recif_core::extraction::Mot;
use recif_core::format::nombre;
use recif_sys::attributs;
use recif_sys::operations::{BilanDArchive, Cites, Manque, est_un_provisoire};

use super::super::chantier::archives::{Question, Reponse};
use super::*;
use crate::exterieur::archives::tests::tar_sans_fin;

/// Les avis qui portent « Annuler », lus dans leur dossier, sans les marques invisibles des noms cités.
fn annulables(suites: &[Suite]) -> Vec<(String, u64)> {
    let nets = suites.iter().filter_map(|suite| match suite {
        Suite::Arrivee {
            fenetre,
            avis,
            annulable: Some(operation),
        } => {
            assert_eq!(*fenetre, FENETRE);
            Some((net(&arrive(avis)), *operation))
        }
        _ => None,
    });
    nets.collect()
}

fn net(texte: &str) -> String {
    texte.replace(['\u{2068}', '\u{2069}'], "")
}

fn textes(suites: &[Suite]) -> Vec<String> {
    avis(suites).iter().map(|texte| net(texte)).collect()
}

/// Ce que l'archive suivante dira.
fn dira(b: &Banc, archive: BilanDArchive) {
    let faite = archive.manque.is_none();
    let arrivee = vec![PathBuf::from(r"C:\d\x")];
    b.fictif.bilans.borrow_mut().push_back(Bilan {
        faite: faite.then(|| Faite::Copie {
            copies: arrivee.clone(),
        }),
        crees: if faite { arrivee } else { Vec::new() },
        avance: faite,
        archive: Some(archive),
        ..Bilan::default()
    });
}

fn extraite() -> BilanDArchive {
    BilanDArchive {
        fichiers: 1,
        ..BilanDArchive::default()
    }
}

fn abimee() -> Bilan {
    Bilan {
        erreurs: vec!["Cette archive est abîmée.".to_owned()],
        ..Bilan::default()
    }
}

fn questions(suites: &[Suite]) -> Vec<Question> {
    let questions = suites.iter().filter_map(|suite| match suite {
        Suite::Question { question, .. } => Some(question.clone()),
        _ => None,
    });
    questions.collect()
}

fn donnees(nom: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/recif-apercu/tests/donnees")
        .join(nom)
}

/// `d.zip`, fait de `d\a.txt` et `d\e\b.txt`, dans « ici ».
fn compressee(t: &mut SurDisque) -> (PathBuf, Vec<Suite>) {
    t.fichier(r"d\a.txt", "a");
    t.fichier(r"d\e\b.txt", "b");
    t.dossier("ici");
    let (sources, archive) = (vec![t.chemin("d")], t.chemin(r"ici\d.zip"));
    let _ = t
        .chantier()
        .compresser(FENETRE, sources, archive.clone(), 0);
    (archive, t.banc.au_repos())
}

#[test]
fn compresser_puis_extraire_puis_tout_defaire() {
    let mut t = sur_disque();
    let (archive, suites) = compressee(&mut t);
    assert_eq!(choix(&suites), [(chemins([&archive]), true)], "à renommer");
    assert_eq!(textes(&suites), ["2 fichiers compressés."]);
    let annulable = |t: &mut SurDisque| net(&t.chantier().annulable().unwrap());
    assert_eq!(annulable(&mut t), "la compression de « d.zip »");

    let ici = t.chemin("ici");
    let _ = t.chantier().extraire(FENETRE, archive.clone(), ici.clone());
    let suites = t.banc.au_repos();
    let extrait = t.chemin(r"ici\d");
    assert_eq!(choix(&suites), [(chemins([&extrait]), false)]);
    assert_eq!(textes(&suites), ["2 fichiers extraits."]);
    assert_eq!(fs::read_to_string(extrait.join(r"e\b.txt")).unwrap(), "b");
    assert_eq!(noms(&ici), ensemble(["d", "d.zip"]));

    assert_eq!(annulable(&mut t), "l'extraction de « d »");
    let operation = annulables(&suites)[0].1;
    let _ = t.chantier().annuler_l_operation(FENETRE, operation);
    t.banc.au_repos();
    assert_eq!(noms(&ici), ensemble(["d.zip"]));
    let _ = t.chantier().annuler(FENETRE);
    t.banc.au_repos();
    assert_eq!(noms(&ici), ensemble([]));
    assert!(t.chemin(r"d\a.txt").exists(), "la source reste");
}

#[test]
fn ctrl_z_d_une_extraction_jette_ses_arrivees_et_rien_d_autre() {
    let mut t = sur_disque();
    let (archive, _) = compressee(&mut t);
    let voisin = t.fichier(r"ici\d\voisin.txt", "à moi");
    let ici = t.chemin("ici");
    let _ = t.chantier().extraire(FENETRE, archive.clone(), ici.clone());
    let suites = t.banc.au_repos();
    let extrait = t.chemin(r"ici\d (2)");
    assert_eq!(choix(&suites), [(chemins([&extrait]), false)]);
    let _ = t.chantier().annuler(FENETRE);
    t.banc.au_repos();
    assert!(!extrait.exists() && archive.exists() && voisin.exists());
    assert_eq!(t.dans_la_corbeille(), BTreeSet::from([extrait]));
}

/// Ce que l'utilisateur a mis ou changé dans l'arrivée ne part pas avec elle.
#[test]
fn une_arrivee_modifiee_reste_et_se_dit() {
    let mut t = sur_disque();
    let (archive, _) = compressee(&mut t);
    let ici = t.chemin("ici");
    let _ = t.chantier().extraire(FENETRE, archive, ici.clone());
    t.banc.au_repos();
    let ajoute = t.fichier(r"ici\d\e\neuf.txt", "à moi");
    let _ = t.chantier().annuler(FENETRE);
    let suites = t.banc.au_repos();
    assert!(ajoute.exists());
    assert_eq!(textes(&suites), ["« d » a changé depuis : il reste là."]);
    assert!(!suites.iter().any(|s| matches!(s, Suite::Disparus { .. })));
    assert!(t.dans_la_corbeille().is_empty());
    // Il ne se redemande pas : le Ctrl+Z suivant défait la compression.
    let _ = t.chantier().annuler(FENETRE);
    t.banc.au_repos();
    assert_eq!(noms(&ici), ensemble(["d"]));
}

/// L'extraction demandée pendant que son archive se copie l'attend.
#[test]
fn extraire_attend_la_copie_de_son_archive() {
    let mut t = sur_disque();
    let (archive, _) = compressee(&mut t);
    let la = t.dossier("là");
    t.banc.fictif.retenir.set(true);
    let copie = depot(vec![archive], la.clone(), EffetsDepot::COPIE);
    let _ = t.chantier().deposer(copie);
    let ailleurs = t.dossier("ailleurs");
    let copiee = la.join("d.zip");
    let _ = t.chantier().extraire(FENETRE, copiee, ailleurs.clone());
    let en_cours = t.chantier().libelles_en_cours();
    assert_eq!(en_cours.len(), 2);
    assert!(en_cours[1].starts_with("En attente"), "{en_cours:?}");
    t.banc.fictif.retenir.set(false);
    t.banc.fictif.finir();
    t.banc.au_repos();
    assert_eq!(noms(&la), ensemble(["d.zip"]));
    assert_eq!(noms(&ailleurs), ensemble(["d"]));
}

#[test]
fn une_question_attend_sans_rien_bloquer() {
    let mut t = sur_disque();
    let ici = t.dossier("ici");
    let archive = t.chemin("secret.rar");
    fs::copy(donnees("comment-hpw-password.rar"), &archive).unwrap();
    let _ = t.chantier().extraire(FENETRE, archive.clone(), ici.clone());
    let suites = t.banc.au_repos();
    let question = questions(&suites).remove(0);
    assert_eq!(question.archive, archive);
    assert_eq!(question.manque, Manque::MotDePasse(Mot::Absent));
    assert_eq!(textes(&suites), Vec::<String>::new());
    assert!(!t.chantier().occupe());
    assert_eq!(noms(&ici), ensemble([]));

    let faux = Reponse::MotDePasse(Secret::new("faux".to_owned()));
    let _ = t.chantier().repondre(question.operation, faux);
    let question = questions(&t.banc.au_repos()).remove(0);
    assert_eq!(question.manque, Manque::MotDePasse(Mot::Faux));
    let bon = || Reponse::MotDePasse(Secret::new("password".to_owned()));
    let _ = t.chantier().repondre(question.operation, bon());
    let suites = t.banc.au_repos();
    assert!(questions(&suites).is_empty());
    assert_eq!(annulables(&suites).len(), 1);
    assert_eq!(noms(&ici).len(), 1);
    // Une question ne sert qu'une fois.
    let _ = t.chantier().repondre(question.operation, bon());
    assert!(!t.chantier().occupe());
}

#[test]
fn renoncer_a_une_question_l_oublie() {
    let mut b = simule();
    let manque = Bilan {
        archive: Some(BilanDArchive {
            manque: Some(Manque::Taux),
            ..BilanDArchive::default()
        }),
        ..Bilan::default()
    };
    b.fictif.bilans.borrow_mut().push_back(manque);
    let archive = PathBuf::from(r"C:\d\a.zip");
    let _ = b.chantier.extraire(FENETRE, archive, r"C:\d".into());
    let question = questions(&b.au_repos()).remove(0);
    b.chantier.arreter(question.operation);
    let _ = b.chantier.repondre(question.operation, Reponse::Continuer);
    assert!(!b.chantier.occupe());
    assert_eq!(b.fictif.demandes.borrow().len(), 1);
}

/// Un fichier du nuage se demande avant ; accepté, il se compresse.
#[test]
fn le_nuage_se_demande_avant() {
    const HORS_LIGNE: u32 = 0x1000;
    let mut t = sur_disque();
    let source = t.fichier("loin.txt", "loin");
    attributs::poser(&source, HORS_LIGNE).unwrap();
    let archive = t.chemin("a.zip");
    let _ = (t.chantier()).compresser(FENETRE, vec![source], archive.clone(), 0);
    let question = questions(&t.banc.au_repos()).remove(0);
    let nuage = Manque::Nuage {
        fichiers: 1,
        octets: 4,
    };
    assert_eq!(question.manque, nuage);
    assert!(!archive.exists());
    let _ = t
        .chantier()
        .repondre(question.operation, Reponse::Continuer);
    t.banc.au_repos();
    assert!(archive.exists());
}

/// Une suppression demandée pendant une compression incomplète ne se fait pas : l'archive n'a pas tout.
#[test]
fn rien_ne_se_supprime_apres_une_archive_incomplete() {
    for (illisibles, attendu) in [(0, 2), (1, 1)] {
        let mut b = simule();
        b.fictif.retenir.set(true);
        let source = PathBuf::from(r"C:\d\a");
        let archive = PathBuf::from(r"C:\d\a.zip");
        let bilan = Bilan {
            faite: Some(Faite::Copie {
                copies: vec![archive.clone()],
            }),
            crees: vec![archive.clone()],
            avance: true,
            archive: Some(BilanDArchive {
                illisibles: Cites {
                    nombre: illisibles,
                    premiers: Vec::new(),
                },
                ..BilanDArchive::default()
            }),
            ..Bilan::default()
        };
        b.fictif.bilans.borrow_mut().push_back(bilan);
        let _ = (b.chantier).compresser(FENETRE, vec![source.clone()], archive, 0);
        let _ = b.chantier.supprimer(FENETRE, vec![source], false);
        b.fictif.retenir.set(false);
        b.fictif.finir();
        b.au_repos();
        assert_eq!(b.fictif.demandes.borrow().len(), attendu);
    }
}

#[test]
fn l_avis_dit_ce_qui_manque() {
    let dit = |extraction: bool, archive: BilanDArchive| {
        let mut b = simule();
        let arrivee = PathBuf::from(r"C:\d\x");
        b.fictif.bilans.borrow_mut().push_back(Bilan {
            faite: Some(Faite::Copie {
                copies: vec![arrivee.clone()],
            }),
            crees: vec![arrivee.clone()],
            avance: true,
            archive: Some(archive),
            ..Bilan::default()
        });
        let _ = if extraction {
            (b.chantier).extraire(FENETRE, r"C:\d\x.zip".into(), r"C:\d".into())
        } else {
            (b.chantier).compresser(FENETRE, vec![r"C:\d\a".into()], arrivee, 0)
        };
        textes(&b.au_repos()).remove(0)
    };
    let extraite = BilanDArchive {
        fichiers: 214,
        liens_sautes: 3,
        noms_corriges: 1,
        fin_incertaine: true,
        ..BilanDArchive::default()
    };
    assert_eq!(
        dit(true, extraite),
        "214 fichiers extraits. La fin de l'archive manque peut-être. 3 fichiers manquent : ce sont des liens. \
         1 nom a été un peu changé."
    );
    let renvois = |copies_manquantes| BilanDArchive {
        fichiers: 2,
        copies_manquantes,
        ..BilanDArchive::default()
    };
    assert_eq!(
        dit(true, renvois(1)),
        "2 fichiers extraits. 1 fichier manque : l'archive n'en garde qu'un renvoi vers un autre, introuvable."
    );
    assert_eq!(
        dit(true, renvois(3)),
        "2 fichiers extraits. 3 fichiers manquent : l'archive n'en garde que des renvois vers d'autres, introuvables."
    );
    assert!(!renvois(1).est_complet());
    let sans_marque = BilanDArchive {
        fichiers: 2,
        marques_perdues: 2,
        ..BilanDArchive::default()
    };
    assert!(!sans_marque.est_complet());
    assert_eq!(
        dit(true, sans_marque),
        "2 fichiers extraits. 2 fichiers n'ont pas gardé la marque « venu d'Internet » de l'archive."
    );
    let cites = |nombre, premiers: &[&str]| Cites {
        nombre,
        premiers: premiers.iter().map(|&nom| nom.to_owned()).collect(),
    };
    let nombreux = BilanDArchive {
        fichiers: 214_000,
        ..BilanDArchive::default()
    };
    assert_eq!(
        dit(false, nombreux),
        format!("{} fichiers compressés.", nombre(214_000))
    );
    let double = BilanDArchive {
        fichiers: 1,
        refuses: cites(1, &["a"]),
        ..BilanDArchive::default()
    };
    assert_eq!(
        dit(false, double),
        "1 fichier compressé. « a » n'est pas dans l'archive : son nom y est déjà pris, ou trop long."
    );
    let creee = BilanDArchive {
        fichiers: 1,
        liens_sautes: 1,
        illisibles: cites(5, &["a", "b", "c"]),
        changes: cites(2, &["d", "e"]),
        trop_grande: true,
        ..BilanDArchive::default()
    };
    assert_eq!(
        dit(false, creee),
        "1 fichier compressé. « a », « b », « c » et 2 autres n'ont pas pu se lire : l'archive ne les a pas. \
         « d » et « e » ont changé pendant la compression. 1 fichier manque : c'est un lien. \
         Récif ne saura pas l'extraire : trop d'éléments ou de niveaux."
    );
}

#[test]
fn un_echec_ou_un_arret_se_dit_en_une_phrase() {
    let dit = |bilan: Bilan| {
        let mut b = simule();
        b.fictif.bilans.borrow_mut().push_back(bilan);
        let _ = (b.chantier).extraire(FENETRE, r"C:\d\x.zip".into(), r"C:\d".into());
        textes(&b.au_repos())
    };
    assert_eq!(
        dit(abimee()),
        ["« x.zip » n'est pas extrait : cette archive est abîmée."]
    );
    let arret = Bilan {
        annulee: true,
        ..Bilan::default()
    };
    assert_eq!(dit(arret), ["Extraction arrêtée."]);
}

/// Le provisoire vit dans le dossier d'arrivée, sous un nom que les listes ne montrent pas.
#[test]
fn une_archive_abimee_ne_laisse_rien() {
    let mut t = sur_disque();
    let ici = t.dossier("ici");
    let archive = t.fichier("a.zip", "PK\u{3}\u{4} rien de bon");
    let _ = t.chantier().extraire(FENETRE, archive, ici.clone());
    let suites = t.banc.au_repos();
    assert_eq!(
        textes(&suites),
        ["« a.zip » n'est pas extrait : cette archive est abîmée."]
    );
    assert!(!noms(&ici).iter().any(|nom| est_un_provisoire(nom)));
    assert_eq!(noms(&ici), ensemble([]));
}

/// Les archives d'un même geste : la barre d'état ne montre que le dernier avis, qui redit donc les échecs d'avant.
#[test]
fn les_echecs_d_un_geste_se_redisent_jusqu_au_dernier_avis() {
    let mut b = simule();
    let mut extraire = |abimees: usize| {
        for _ in 0..abimees {
            b.fictif.bilans.borrow_mut().push_back(abimee());
        }
        dira(&b, extraite());
        let noms = ["a", "b", "c", "d", "e"].iter().take(abimees).chain(&["z"]);
        let archives = noms.map(|nom| PathBuf::from(format!(r"C:\d\{nom}.zip")));
        let _ = (b.chantier).extraire_a_cote(FENETRE, archives.collect(), 0);
        textes(&b.au_repos()).pop().unwrap()
    };
    for (abimees, echecs) in [
        (
            1,
            " « a.zip » n'est pas extrait : cette archive est abîmée.",
        ),
        (2, " « a.zip » et « b.zip » ne sont pas extraits."),
        (
            3,
            " « a.zip », « b.zip » et « c.zip » ne sont pas extraits.",
        ),
        (
            4,
            " « a.zip », « b.zip », « c.zip » et 1 autre ne sont pas extraits.",
        ),
        // Rien ne reste d'un geste à l'autre.
        (0, ""),
    ] {
        assert_eq!(extraire(abimees), format!("1 fichier extrait.{echecs}"));
    }
}

/// Une extraction incomplète se redit aussi, après celle qui la suit.
#[test]
fn les_archives_incompletes_se_redisent_jusqu_au_dernier_avis() {
    let mut b = simule();
    let mut extraire = |incompletes: &[(bool, u64)]| {
        for &(fin_incertaine, liens_sautes) in incompletes {
            let archive = BilanDArchive {
                fin_incertaine,
                liens_sautes,
                ..extraite()
            };
            dira(&b, archive);
        }
        dira(&b, extraite());
        let noms = ["a", "b", "c"].iter().take(incompletes.len()).chain(&["z"]);
        let archives = noms.map(|nom| PathBuf::from(format!(r"C:\d\{nom}.tar")));
        let _ = (b.chantier).extraire_a_cote(FENETRE, archives.collect(), 0);
        textes(&b.au_repos())
    };
    for (incompletes, dit) in [
        (&[(true, 0)][..], " « a.tar » est peut-être incomplet."),
        (&[(false, 3)], " « a.tar » est incomplet."),
        (&[(true, 3)], " « a.tar » est incomplet."),
        (
            &[(true, 0), (true, 0)],
            " « a.tar » et « b.tar » sont peut-être incomplets.",
        ),
        (
            &[(false, 1), (true, 0), (false, 1)],
            " « a.tar » et « c.tar » sont incomplets. « b.tar » est peut-être incomplet.",
        ),
    ] {
        assert_eq!(
            extraire(incompletes).pop().unwrap(),
            format!("1 fichier extrait.{dit}")
        );
    }
    // Son propre avis le dit déjà.
    assert_eq!(
        extraire(&[(true, 0)])[0],
        "1 fichier extrait. La fin de l'archive manque peut-être."
    );
}

#[test]
fn un_tar_sans_fin_se_redit_apres_une_bonne_archive() {
    let mut t = sur_disque();
    let ici = t.dossier("ici");
    let (tar, bonne) = (ici.join("a.tar"), ici.join("b.rar"));
    fs::write(&tar, tar_sans_fin()).unwrap();
    fs::copy(donnees("version.rar"), &bonne).unwrap();
    let _ = (t.chantier()).extraire_a_cote(FENETRE, vec![tar, bonne], 0);
    let dit = textes(&t.banc.au_repos()).pop().unwrap();
    assert_eq!(dit, "1 fichier extrait. « a.tar » est peut-être incomplet.");
}

#[test]
fn un_mot_refuse_trois_fois_se_redit_apres_une_bonne() {
    let mut b = simule();
    let demande = |mot| BilanDArchive {
        manque: Some(Manque::MotDePasse(mot)),
        ..BilanDArchive::default()
    };
    dira(&b, demande(Mot::Absent));
    dira(&b, demande(Mot::Absent));
    let archives = [r"C:\d\a.7z", r"C:\d\b.7z"].map(PathBuf::from).to_vec();
    let _ = b.chantier.extraire_a_cote(FENETRE, archives, 0);
    let posees = questions(&b.au_repos());
    let [premiere, seconde] = &posees[..] else {
        panic!("{posees:?}");
    };
    let mot = || Reponse::MotDePasse(Secret::new("x".to_owned()));
    let mut operation = premiere.operation;
    let mut dits = Vec::new();
    for _ in 0..3 {
        dira(&b, demande(Mot::Douteux));
        let _ = b.chantier.repondre(operation, mot());
        let suites = b.au_repos();
        dits = textes(&suites);
        operation = questions(&suites).first().map_or(0, |q| q.operation);
    }
    let refus = "« a.7z » n'est pas extrait : mot de passe refusé trois fois, ou archive abîmée.";
    assert_eq!(dits, [refus]);
    dira(&b, extraite());
    let _ = b.chantier.repondre(seconde.operation, mot());
    let dits = textes(&b.au_repos());
    assert_eq!(dits, [format!("1 fichier extrait. {refus}")]);
}

/// Lu ailleurs que là où le contenu est arrivé (une page, les Récents, un sous-dossier trouvé), l'avis dit où il est.
#[test]
fn l_avis_dit_ou_le_contenu_est_arrive() {
    let mut b = simule();
    dira(&b, extraite());
    let archive = PathBuf::from(r"C:\Photos\x.zip");
    let _ = (b.chantier).extraire_a_cote(FENETRE, vec![archive.clone()], 0);
    dira(&b, extraite());
    let _ = b
        .chantier
        .compresser(FENETRE, vec![r"C:\a".into()], archive, 0);
    let suites = b.au_repos();
    let lus = |dossier: Option<&str>| {
        let lus = suites.iter().filter_map(|suite| match suite {
            Suite::Arrivee { avis, .. } => Some(net(&avis.clone().lu_dans(dossier.map(Path::new)))),
            _ => None,
        });
        lus.collect::<Vec<_>>()
    };
    assert_eq!(
        lus(Some(r"C:\Photos")),
        ["1 fichier extrait.", "1 fichier compressé."]
    );
    let ailleurs = [
        "1 fichier extrait dans « Photos ».",
        "1 fichier compressé dans « Photos ».",
    ];
    assert_eq!(lus(None), ailleurs);
    assert_eq!(lus(Some(r"C:\d")), ailleurs);
}

/// `secret.rar`, dans « ici », qui attend son mot de passe.
fn secret_en_suspens(t: &mut SurDisque) -> (PathBuf, u64) {
    let ici = t.dossier("ici");
    let archive = ici.join("secret.rar");
    fs::copy(donnees("comment-hpw-password.rar"), &archive).unwrap();
    let _ = t.chantier().extraire(FENETRE, archive.clone(), ici);
    let question = questions(&t.banc.au_repos()).remove(0);
    (archive, question.operation)
}

fn bon() -> Reponse {
    Reponse::MotDePasse(Secret::new("password".to_owned()))
}

/// Déplacée pendant que sa question attend, l'archive s'extrait d'où elle est.
#[test]
fn une_question_suit_son_archive() {
    let mut t = sur_disque();
    let (archive, operation) = secret_en_suspens(&mut t);
    let la = t.dossier("là");
    let depot = depot(vec![archive], la, EffetsDepot::DEPLACEMENT);
    let _ = t.chantier().deposer(depot);
    t.banc.au_repos();
    let _ = t.chantier().repondre(operation, bon());
    let suites = t.banc.au_repos();
    assert_eq!(annulables(&suites).len(), 1, "{suites:?}");
    assert_eq!(noms(&t.chemin("ici")).len(), 1);
}

/// Une autre archive a pris sa place : elle ne reçoit pas le mot de passe de la première.
#[test]
fn une_question_s_oublie_si_une_autre_archive_prend_sa_place() {
    let mut t = sur_disque();
    let (archive, operation) = secret_en_suspens(&mut t);
    let _ = (t.chantier()).supprimer(FENETRE, vec![archive.clone()], false);
    t.banc.au_repos();
    let autre = t.fichier(r"là\secret.rar", "une autre");
    let copie = depot(vec![autre], t.chemin("ici"), EffetsDepot::COPIE);
    let _ = t.chantier().deposer(copie);
    let suites = t.banc.au_repos();
    assert!(archive.exists());
    assert_eq!(t.chantier().en_suspens(), 0);
    let retiree = Suite::QuestionRetiree {
        fenetre: FENETRE,
        operation,
    };
    assert!(suites.contains(&retiree), "{suites:?}");
    let refus = "« secret.rar » n'est pas extrait : un autre élément a pris ce nom entre-temps.";
    assert!(
        textes(&suites).iter().any(|texte| texte == refus),
        "{:?}",
        textes(&suites)
    );
    let _ = t.chantier().repondre(operation, bon());
    assert!(!t.chantier().occupe());
}

/// Jetée pendant sa question, l'archive l'est encore pour la réponse : celle du même nom qui arrive est une autre.
#[test]
fn une_reponse_n_extrait_pas_l_archive_qui_arrive() {
    let mut t = sur_disque();
    let (archive, operation) = secret_en_suspens(&mut t);
    let autre = t.dossier("là").join("secret.rar");
    fs::copy(&archive, &autre).unwrap();
    let _ = (t.chantier()).supprimer(FENETRE, vec![archive], false);
    t.banc.au_repos();
    t.banc.fictif.retenir.set(true);
    let copie = depot(vec![autre], t.chemin("ici"), EffetsDepot::COPIE);
    let _ = t.chantier().deposer(copie);
    let _ = t.chantier().repondre(operation, bon());
    t.banc.fictif.retenir.set(false);
    t.banc.fictif.finir();
    let suites = t.banc.au_repos();
    let refus = "« secret.rar » n'est pas extrait : un autre élément a pris ce nom entre-temps.";
    assert_eq!(textes(&suites).last().map(String::as_str), Some(refus));
    assert_eq!(noms(&t.chemin("ici")), ensemble(["secret.rar"]));
}
