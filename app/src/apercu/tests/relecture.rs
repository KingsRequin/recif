//! Le même élément qui change sur le disque (R307, R314) : ses infos suivent, ce qui est montré
//! reste, rien n'est annulé, et son contenu se relit, une lecture à la fois ; jamais la vidéo ni
//! le son. Une lecture qui panique rend un échec (R313).

use recif_core::apercu::infos_immediates;
use recif_core::entree::DateLocale;

use super::*;

/// Montre `sujet` et mène sa première lecture jusqu'à sa réponse montrée.
fn lu(b: &mut Banc, sujet: &Sujet) -> DemandeApercu {
    b.montrer(sujet);
    let lecture = b.debut();
    lecture.lacher();
    let reponse = b.reponse();
    assert!(b.apercu.recevoir(reponse));
    lecture.demande
}

/// Lâche la lecture commencée et montre sa réponse.
fn finir(b: &mut Banc, lecture: &Debut) {
    lecture.lacher();
    let reponse = b.reponse();
    assert_eq!(reponse.demande, lecture.demande);
    assert!(b.apercu.recevoir(reponse), "la réponse est montrée");
}

/// La même demande, relue `revision` fois.
fn relue(demande: &DemandeApercu, revision: u64) -> DemandeApercu {
    DemandeApercu {
        revision,
        ..demande.clone()
    }
}

/// Vrai si les lectures de `demande` voient leur jeton périmé : elles seraient annulées.
fn annulee(b: &Banc, demande: &DemandeApercu) -> bool {
    Jeton::new(Arc::clone(&b.apercu.courante), demande.generation).perime()
}

fn montre_la_lecture(b: &Banc) -> bool {
    matches!(b.apercu.etat().lu, Some(Ok(Lu::Rien)))
}

#[test]
fn taille_changee_relit_sans_rien_annuler() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    let premiere = lu(&mut b, &a);
    let grandie = avec_taille(&a, 3_000_000);
    b.montrer(&grandie);
    // Les infos suivent le disque, l'info lue reste ; ce qui est montré aussi.
    assert_eq!(b.apercu.etat().sujet, grandie);
    let Sujet::Fichier { element, .. } = &grandie else {
        unreachable!()
    };
    let mut attendues = vec![info_lue()];
    attendues.extend(infos_immediates(element, TYPE_JPEG));
    assert_eq!(b.apercu.etat().infos, attendues);
    assert!(montre_la_lecture(&b));
    // Une relecture, de la même génération : rien n'est annulé.
    let relecture = b.debut();
    assert_eq!(relecture.demande, relue(&premiere, 1));
    assert!(!annulee(&b, &relecture.demande));
    assert!(
        montre_la_lecture(&b),
        "pendant la relecture, ce qui est montré reste"
    );
    finir(&mut b, &relecture);
    // Au repos, réponses reçues : le relevé est complet.
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [premiere, relecture.demande]);
}

#[test]
fn trois_changements_pendant_une_relecture_n_en_retiennent_qu_une() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    let premiere = lu(&mut b, &a);
    b.montrer(&avec_taille(&a, 3_000_000));
    let relecture = b.debut();
    for taille in [3_100_000, 3_200_000, 3_300_000] {
        b.montrer(&avec_taille(&a, taille));
    }
    assert!(!annulee(&b, &relecture.demande));
    assert!(montre_la_lecture(&b));
    finir(&mut b, &relecture);
    // Exactement une de plus, partie à la réponse.
    let derniere = b.debut();
    assert_eq!(derniere.demande, relue(&premiere, 2));
    finir(&mut b, &derniere);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [premiere, relecture.demande, derniere.demande]);
}

#[test]
fn un_changement_pendant_la_premiere_lecture_attend_sa_reponse() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    b.montrer(&a);
    let premiere = b.debut();
    b.montrer(&avec_taille(&a, 3_000_000));
    assert!(!annulee(&b, &premiere.demande));
    finir(&mut b, &premiere);
    let relecture = b.debut();
    assert_eq!(relecture.demande, relue(&premiere.demande, 1));
    finir(&mut b, &relecture);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [premiere.demande, relecture.demande]);
}

#[test]
fn reecrit_a_la_meme_taille_dans_la_meme_minute_se_relit() {
    let mut b = Banc::retenu();
    let a = photo("a.jpg");
    let premiere = lu(&mut b, &a);
    // Une milliseconde plus tard : même taille, même minute montrée.
    let mut reecrit = a.clone();
    if let Sujet::Fichier { element, .. } = &mut reecrit {
        element.modifie_ms += 1;
    }
    b.montrer(&reecrit);
    let relecture = b.debut();
    assert_eq!(relecture.demande, relue(&premiere, 1));
    finir(&mut b, &relecture);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [premiere, relecture.demande]);
}

#[test]
fn une_relecture_en_echec_garde_le_dernier_bon_contenu() {
    let mut b = Banc::new(|demande| {
        if demande.revision == 0 {
            Conduite::Retenue
        } else {
            Conduite::RetenueEnEchec
        }
    });
    let a = photo("a.jpg");
    let premiere = lu(&mut b, &a);
    // Tronqué par son écrivain, qui le tient encore ouvert.
    let tronque = avec_taille(&a, 0);
    b.montrer(&tronque);
    let relecture = b.debut();
    relecture.lacher();
    let reponse = b.reponse();
    assert!(matches!(reponse.lu, Err(Echec::Illisible)));
    assert!(!b.apercu.recevoir(reponse), "l'échec n'est pas montré");
    assert!(montre_la_lecture(&b), "le dernier bon contenu reste");
    // Les infos du disque suivent ; l'info lue reste.
    let Sujet::Fichier { element, .. } = &tronque else {
        unreachable!()
    };
    let mut attendues = vec![info_lue()];
    attendues.extend(infos_immediates(element, TYPE_JPEG));
    assert_eq!(b.apercu.etat().infos, attendues);
    assert!(b.apercu.attentes().is_empty());
    assert_eq!(b.releve(), [premiere, relecture.demande]);
}

#[test]
fn la_video_ne_se_relit_pas() {
    let mut b = Banc::retenu();
    let video = Sujet::Fichier {
        element: element("film.mp4", false),
        genre: Genre::Video,
    };
    // Changée pendant sa lecture, puis après.
    b.montrer(&video);
    let lecture = b.debut();
    b.montrer(&avec_taille(&video, 9_000_000));
    assert!(!annulee(&b, &lecture.demande));
    finir(&mut b, &lecture);
    let grandie = avec_taille(&video, 9_500_000);
    b.montrer(&grandie);
    assert_eq!(b.apercu.etat().sujet, grandie, "ses infos suivent");
    assert!(montre_la_lecture(&b));
    assert!(b.apercu.attentes().is_empty(), "aucune relecture");
    assert_eq!(b.releve(), [lecture.demande]);
}

#[test]
fn un_dossier_change_se_reparcourt() {
    let mut b = Banc::retenu();
    let projets = Sujet::Dossier(element("Projets", true));
    let premiere = lu(&mut b, &projets);
    let mut change = projets.clone();
    if let Sujet::Dossier(element) = &mut change {
        element.modifie = DateLocale {
            minute: 33,
            ..element.modifie
        };
    }
    b.montrer(&change);
    let relecture = b.debut();
    assert_eq!(relecture.demande, relue(&premiere, 1));
    assert_eq!(relecture.demande.quoi, Quoi::Parcours);
    finir(&mut b, &relecture);
    assert!(b.apercu.attentes().is_empty());
}

#[test]
fn un_autre_element_au_meme_chemin_se_lit_de_nouveau() {
    // Un fichier remplacé par un dossier du même nom : une autre identité, une autre
    // génération ; la lecture du fichier est annulée.
    let mut b = Banc::retenu();
    b.montrer(&photo("a.jpg"));
    let lecture = b.debut();
    let dossier = Sujet::Dossier(element("a.jpg", true));
    b.montrer(&dossier);
    assert!(annulee(&b, &lecture.demande));
    assert!(b.apercu.etat().lu.is_none());
    let suivante = b.debut();
    assert_eq!(suivante.demande.quoi, Quoi::Parcours);
    assert_eq!(suivante.demande.revision, 0);
    lecture.lacher();
    suivante.lacher();
}

#[test]
fn une_lecture_qui_panique_rend_un_echec() {
    let mut b = Banc::new(|_| Conduite::Panique);
    b.montrer(&photo("abime.jpg"));
    let lecture = b.debut();
    let reponse = b.reponse();
    assert_eq!(reponse.demande, lecture.demande);
    assert!(matches!(reponse.lu, Err(Echec::Illisible)));
    assert!(b.apercu.recevoir(reponse));
    assert!(matches!(b.apercu.etat().lu, Some(Err(Echec::Illisible))));
    assert!(b.apercu.attentes().is_empty());
}
