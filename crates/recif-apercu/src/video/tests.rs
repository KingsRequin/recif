use std::path::Path;

use super::options::sans_son;
use super::suivi::Valeur;
use super::*;

mod echange;
mod poste;
mod pouls;
mod reels;

fn valeur<'a>(options: &'a [(&'static str, String)], nom: &str) -> Vec<&'a str> {
    options
        .iter()
        .filter(|(n, _)| *n == nom)
        .map(|(_, v)| v.as_str())
        .collect()
}

#[track_caller]
fn contient(options: &[(&'static str, String)], voulues: &[(&str, &str)]) {
    for (nom, voulue) in voulues {
        // La dernière l'emporte dans mpv ; aucune ne doit dire autre chose.
        let valeurs = valeur(options, nom);
        assert!(
            !valeurs.is_empty() && valeurs.iter().all(|v| v == voulue),
            "{nom} : {valeurs:?} au lieu de {voulue}"
        );
    }
}

#[test]
fn options_de_depart_muettes() {
    contient(
        &options_de_depart(Some(1234), "#101113", None, false),
        &[
            ("mute", "yes"),
            ("aid", "no"),
            ("config", "no"),
            ("terminal", "no"),
            ("idle", "yes"),
            ("hwdec", "auto-safe"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("keep-open", "yes"),
            ("wid", "1234"),
            ("background-color", "#101113"),
        ],
    );
}

#[test]
fn options_sans_son_forcent_ao_null() {
    for wid in [None, Some(1234)] {
        contient(
            &options_de_depart(wid, "#101113", None, true),
            &[("ao", "null"), ("aid", "no")],
        );
        let ordinaires = options_de_depart(wid, "#101113", None, false);
        assert!(valeur(&ordinaires, "ao").is_empty());
    }
}

#[test]
fn un_essai_compile_pour_l_etre_n_a_jamais_de_son() {
    assert!(sans_son(false) && sans_son(true));
}

#[test]
fn options_d_un_son_sans_fenetre() {
    let son = options_de_depart(None, "#101113", None, false);
    contient(
        &son,
        &[("vo", "null"), ("vid", "no"), ("force-window", "no")],
    );
    assert!(valeur(&son, "wid").is_empty());
    let video = options_de_depart(Some(1234), "#101113", None, false);
    contient(&video, &[("force-window", "yes")]);
    assert!(valeur(&video, "vo").is_empty() && valeur(&video, "vid").is_empty());
}

#[test]
fn les_nuanceurs_se_gardent_dans_le_dossier_donne() {
    let dossier = Path::new(r"C:\Récif\mpv");
    contient(
        &options_de_depart(Some(1234), "#101113", Some(dossier), false),
        &[
            ("gpu-shader-cache", "yes"),
            ("gpu-shader-cache-dir", r"C:\Récif\mpv"),
            ("icc-cache", "no"),
        ],
    );
}

#[test]
fn options_sans_fichier_voisin_ni_reseau_ni_ecriture() {
    for wid in [None, Some(1234)] {
        contient(
            &options_de_depart(wid, "#101113", None, false),
            &[
                ("demuxer", "lavf"),
                ("access-references", "no"),
                ("demuxer-lavf-o", "protocol_whitelist=none"),
                ("ytdl", "no"),
                ("load-scripts", "no"),
                ("sub-auto", "no"),
                ("audio-file-auto", "no"),
                ("cover-art-auto", "no"),
                ("audio-display", "no"),
                ("cache-on-disk", "no"),
                ("gpu-shader-cache", "no"),
                ("save-watch-history", "no"),
            ],
        );
    }
}

/// Pourquoi `dll` ne sert pas ; elle ne s'y nomme jamais par son chemin.
fn cause_sans_mpv(dll: &Path) -> String {
    let dire = Box::new(|n| panic!("aucune nouvelle attendue : {n:?}"));
    let refus = Lecteur::demarrer(dll, None, "#101113", None, true, dire).err();
    let Refus { echec, cause } = refus.expect("mpv ne démarre pas");
    assert_eq!(echec, Echec::Absent);
    let dossier = dll.parent().unwrap().to_str().unwrap();
    assert!(dossier.is_empty() || !cause.contains(dossier), "{cause}");
    cause
}

#[test]
fn sans_dll_la_video_le_dit() {
    let dossier = tempfile::tempdir().unwrap();
    let absente = dossier.path().join(NOM_DE_LA_DLL);
    let cause = cause_sans_mpv(&absente);
    assert!(cause.contains("(os error 126)"), "{cause}");
    // Abîmée : Windows la refuse, sans boîte d'erreur.
    std::fs::write(&absente, b"MZ, puis rien d'une DLL").unwrap();
    let cause = cause_sans_mpv(&absente);
    assert!(cause.contains("(os error 193)"), "{cause}");
    let dit = Echec::Absent.message().unwrap();
    assert_eq!(dit, "Le lecteur de Récif est absent.");
}

/// Le droit de remplacer la bibliothèque, que donne sa licence : une autre, sous le même nom, se charge sans que Récif
/// regarde ce qu'elle contient (R3009). Celle-ci n'est pas mpv ; `essai_une_dll_remplacee_lit_une_video` en a une vraie.
#[test]
fn une_dll_remplacee_se_charge() {
    let dossier = tempfile::tempdir().unwrap();
    let remplacee = dossier.path().join(NOM_DE_LA_DLL);
    let systeme = Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\version.dll");
    std::fs::copy(systeme, &remplacee).unwrap();
    let cause = cause_sans_mpv(&remplacee);
    // Chargée, puis interrogée : seule la fonction manque.
    assert!(cause.contains("mpv_client_api_version"), "{cause}");
}

/// Une autre version de la DLL a un autre nom : la mise à jour ne télécharge le lecteur que s'il change.
#[test]
fn le_nom_de_la_dll_est_son_empreinte() {
    let (_, suite) = include_str!("../../../../scripts/lecteur-mpv.ps1")
        .split_once("$EmpreinteMpv = '")
        .unwrap();
    let empreinte = suite[..12].to_ascii_lowercase();
    assert_eq!(NOM_DE_LA_DLL, format!("libmpv-{empreinte}.dll"));
}

#[test]
fn une_dll_sans_chemin_absolu_ne_se_cherche_nulle_part() {
    // Une DLL que Windows trouverait par son seul nom : elle n'est pas chargée pour autant, ni une
    // autre DLL prise pour mpv.
    let cause = cause_sans_mpv(Path::new("version.dll"));
    assert!(cause.contains("chemin absolu"), "{cause}");
    let systeme = Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\version.dll");
    let cause = cause_sans_mpv(&systeme);
    assert!(cause.contains("mpv_client_api_version"), "{cause}");
}

#[test]
fn la_dll_est_a_cote_de_l_exe() {
    // `RECIF_MPV` n'est posé que par un essai à la main.
    if std::env::var_os("RECIF_MPV").is_none() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(
            chemin_de_la_dll(),
            exe.parent().unwrap().join(NOM_DE_LA_DLL)
        );
    }
}

/// Fait passer `signaux` et rend ce qui s'en dit, `voulu` étant le chargement demandé.
fn dits(suivi: &mut Suivi, voulu: u64, signaux: &[Signal]) -> Vec<EvenementLecteur> {
    signaux
        .iter()
        .flat_map(|s| suivi.recevoir(*s, voulu))
        .collect()
}

fn propriete(chargement: u64, valeur: Valeur) -> Signal {
    Signal::Propriete { chargement, valeur }
}

/// Le chargement `n` a commencé, sous l'entrée `10 * n`.
fn commence(suivi: &mut Suivi, n: u64) {
    let entree = 10 * n as i64;
    let accepte = Signal::Accepte {
        chargement: n,
        entree,
    };
    assert_eq!(
        dits(suivi, n, &[accepte, Signal::Debut { entree }]),
        [],
        "rien n'est encore prêt"
    );
}

#[test]
fn une_lecture_du_debut_au_bout() {
    use EvenementLecteur::*;
    let mut suivi = Suivi::default();
    commence(&mut suivi, 1);
    let position = |secondes| Position {
        secondes,
        duree: 2.0,
    };
    assert_eq!(
        dits(
            &mut suivi,
            1,
            &[
                Signal::Charge,
                propriete(1, Valeur::Duree(2.0)),
                propriete(1, Valeur::Pause(false)),
                propriete(1, Valeur::Bout(false)),
                propriete(1, Valeur::Position(0.0)),
                Signal::Reprise,
                // Une image de plus, 40 ms après : pas de quoi redessiner la barre, mais la première
                // position après l'image se redit.
                propriete(1, Valeur::Position(0.04)),
                propriete(1, Valeur::Position(0.08)),
                propriete(1, Valeur::Position(0.16)),
                propriete(1, Valeur::Position(1.9)),
                propriete(1, Valeur::Position(1.96)),
                propriete(1, Valeur::Pause(true)),
                propriete(1, Valeur::Bout(true)),
            ],
        ),
        [
            Pret,
            EnPause(false),
            position(0.0),
            PremiereImage,
            position(0.04),
            position(0.16),
            position(1.9),
            EnPause(true),
            position(1.96),
            Fin,
        ]
    );
    // Un déplacement ne refait pas une première image ; le bout se redit.
    assert_eq!(
        dits(
            &mut suivi,
            1,
            &[
                propriete(1, Valeur::Bout(false)),
                Signal::Reprise,
                propriete(1, Valeur::Position(1.95)),
                propriete(1, Valeur::Bout(true)),
            ],
        ),
        [position(1.95), Fin]
    );
}

#[test]
fn ce_qui_reste_du_fichier_quitte_se_tait() {
    let mut suivi = Suivi::default();
    commence(&mut suivi, 1);
    dits(&mut suivi, 1, &[Signal::Charge, Signal::Reprise]);
    // Le 2 est demandé : tout ce que mpv dit encore du 1 est de trop, sa fin comprise.
    let du_premier = [
        Signal::Reprise,
        propriete(1, Valeur::Duree(9.0)),
        propriete(1, Valeur::Position(3.0)),
        propriete(1, Valeur::Bout(true)),
        Signal::Fini {
            entree: 10,
            rate: Some(-13),
            arrete: false,
        },
    ];
    assert_eq!(dits(&mut suivi, 2, &du_premier), []);
    commence(&mut suivi, 2);
    // Le 2 a commencé : une valeur du 1, encore en route, garde son numéro.
    assert_eq!(dits(&mut suivi, 2, &du_premier[1..]), []);
    assert_eq!(
        dits(&mut suivi, 2, &[Signal::Charge]),
        [EvenementLecteur::Pret]
    );
}

#[test]
fn un_chargement_remplace_avant_de_commencer_ne_dit_rien() {
    let mut suivi = Suivi::default();
    let accepte = |chargement, entree| Signal::Accepte { chargement, entree };
    // Le 1 et le 2 partent coup sur coup ; mpv commence le 1 après avoir reçu le 2.
    assert_eq!(
        dits(
            &mut suivi,
            2,
            &[
                accepte(1, 10),
                accepte(2, 20),
                Signal::Debut { entree: 10 },
                Signal::Charge,
                Signal::Reprise,
                Signal::Fini {
                    entree: 10,
                    rate: Some(-13),
                    arrete: false
                },
            ],
        ),
        []
    );
    assert_eq!(suivi.en_cours(), None, "le 1 n'est pas pris pour le 2");
    assert_eq!(
        dits(
            &mut suivi,
            2,
            &[Signal::Debut { entree: 20 }, Signal::Charge]
        ),
        [EvenementLecteur::Pret]
    );
    assert_eq!(suivi.en_cours(), Some(2));
}

#[test]
fn les_echecs_se_disent_une_fois_et_un_arret_jamais() {
    use EvenementLecteur::Erreur;
    let fini = |rate, arrete| Signal::Fini {
        entree: 10,
        rate,
        arrete,
    };
    let mut suivi = Suivi::default();
    commence(&mut suivi, 1);
    assert_eq!(dits(&mut suivi, 1, &[fini(Some(-13), false)]), [Erreur]);
    assert_eq!(
        dits(&mut suivi, 1, &[fini(Some(-13), false)]),
        [],
        "une seule fois"
    );

    let mut suivi = Suivi::default();
    commence(&mut suivi, 1);
    assert_eq!(dits(&mut suivi, 1, &[fini(None, true)]), []);

    let refus = Signal::Refuse {
        chargement: 1,
        erreur: -12,
    };
    assert_eq!(dits(&mut Suivi::default(), 1, &[refus]), [Erreur]);
    assert_eq!(dits(&mut Suivi::default(), 2, &[refus]), []);
    // Rien de demandé (0) : même mpv qui s'arrête n'apprend rien.
    assert_eq!(dits(&mut Suivi::default(), 0, &[Signal::Arret]), []);
    assert_eq!(dits(&mut Suivi::default(), 3, &[Signal::Arret]), [Erreur]);
}

#[test]
fn rien_a_lire_n_est_pas_un_fichier_illisible() {
    use EvenementLecteur::{Erreur, RienALire};
    let fini = |code| Signal::Fini {
        entree: 10,
        rate: Some(code),
        arrete: false,
    };
    for (a_lire, code, attendu) in [
        (false, -16, RienALire),
        // La piste est là, dans un codec que mpv n'a pas : il finit sur le même code.
        (true, -16, Erreur),
        (false, -13, Erreur),
    ] {
        let mut suivi = Suivi::default();
        commence(&mut suivi, 1);
        let signaux = [Signal::Pistes { a_lire }, fini(code)];
        assert_eq!(dits(&mut suivi, 1, &signaux), [attendu], "{a_lire} {code}");
    }
}

#[test]
fn une_file_pleine_se_reessaie_un_refus_non() {
    // mpv a trop de réponses en route : l'ordre passe quand il en a rendu.
    let (mut essais, mut attentes) = (0, 0);
    let fait = insister(
        || {
            essais += 1;
            if essais < 4 {
                Err(ffi::FILE_PLEINE)
            } else {
                Ok(())
            }
        },
        || attentes += 1,
    );
    assert_eq!((fait, attentes), (Ok(()), 3));
    let mut attentes = 0;
    let refuse = insister(|| Err(-4), || attentes += 1);
    assert_eq!((refuse, attentes), (Err(-4), 0));
}
