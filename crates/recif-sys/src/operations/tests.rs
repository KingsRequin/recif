//! Les essais des opérations : de vraies opérations de Windows, chacune dans son dossier
//! temporaire, sans aucune fenêtre (`sans_fenetre`) et sous le garde-fou des essais. La corbeille
//! de l'utilisateur n'en garde rien : chaque bilan est confié, avant toute assertion, au
//! `Ramasseur` de l'essai, qui retire de la corbeille ce que l'essai y a mis à sa destruction,
//! même si une assertion a échoué.

mod arret_en_route;
mod au_meme_endroit;
mod bureau;
mod carnet;
mod charge;
mod corbeille_ou_rien;
mod jetes;
mod lies;
mod lot;
mod noms_que_windows_change;
mod regles;
mod retours;
mod sortie;

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use recif_core::annulation::{ALaCorbeille, Faite, Inverse, inverse};
use recif_core::chemin::lettre_du_chemin;
use recif_core::citation::citer;
use recif_core::distant::{AEffacer, Alias, CheminDistant, Hote, LieuDistant, NomDistant, SiPris};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NO_UI, FOF_NOCONFIRMATION,
    FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION, FOF_SILENT, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD,
    FOFX_NOCOPYHOOKS, FOFX_RECYCLEONDELETE, FOFX_SHOWELEVATIONPROMPT, IFileOperationProgressSink,
    SHELLSTATEA,
};
use windows_core::ComObject;

use super::conduite::preparer;
use super::mise_en_file::element_du_shell;
use super::puits::Puits;
use super::recolte::{Recolte, Sorte, refus_hors_de_la_racine};
use super::reglages_d_essai::{self, Conflit, Endroit, Panique, Reglages};
use super::*;
use crate::essais::{jonction, nom_casse, nom_long};

/// Garde-fou contre un blocage seulement : une opération d'essai finit en bien moins.
const GARDE_FOU: Duration = Duration::from_secs(30);

/// Le dossier d'un essai, sous son nom long et sans `\\?\` : Windows rend les chemins sous leur
/// nom long, alors que `%TEMP%` peut être un nom court (`PETITR~1`).
struct Essai {
    /// Reçoit chaque bilan de l'essai ; détruit avant le dossier (ordre des champs).
    ramasseur: Ramasseur,
    _dossier: tempfile::TempDir,
    racine: PathBuf,
}

fn essai() -> Essai {
    let dossier = tempfile::Builder::new()
        .prefix("recif-essai-")
        .tempdir()
        .unwrap();
    let racine = nom_long(dossier.path());
    Essai {
        ramasseur: Ramasseur::default(),
        _dossier: dossier,
        racine,
    }
}

impl Essai {
    fn options(&self) -> Options {
        Options {
            sans_fenetre: true,
            racine: Some(self.racine.clone()),
            ramasse: true,
            ..Options::default()
        }
    }

    fn chemin(&self, relatif: &str) -> PathBuf {
        self.racine.join(relatif)
    }

    fn fichier(&self, relatif: &str, contenu: &str) -> PathBuf {
        let chemin = self.chemin(relatif);
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(&chemin, contenu).unwrap();
        chemin
    }

    fn dossier(&self, relatif: &str) -> PathBuf {
        let chemin = self.chemin(relatif);
        fs::create_dir_all(&chemin).unwrap();
        chemin
    }

    fn faire(&self, demande: Demande) -> Bilan {
        let (envoi, reception) = mpsc::channel();
        lancer(
            demande,
            self.options(),
            Annulation::new(),
            Box::new(move |avancee| {
                let _ = envoi.send(avancee);
            }),
        )
        .unwrap();
        self.attendre_fin(&reception)
    }

    /// Comme [`Essai::faire`], avec une autre issue des conflits que le renommage.
    fn faire_en(&self, conflit: Conflit, demande: Demande) -> Bilan {
        let reglages = Reglages {
            conflit,
            ..Reglages::default()
        };
        reglages_d_essai::pendant(reglages, || self.faire(demande))
    }

    /// Lance `demande` avec une panique du moteur (`panique`) ou un rappel qui panique
    /// (`rappel_panique`), chacune avec le message propre à l'essai ; rend tout ce que le rappel
    /// a reçu, jusqu'à la fin du fil de l'opération (le rappel détruit).
    fn faire_et_tout_recevoir(
        &self,
        panique: Option<Panique>,
        rappel_panique: Option<RappelQuiPanique>,
        demande: Demande,
    ) -> Vec<Avancee> {
        let (envoi, reception) = mpsc::channel();
        let reglages = Reglages {
            panique,
            ..Reglages::default()
        };
        reglages_d_essai::pendant(reglages, || {
            lancer(
                demande,
                self.options(),
                Annulation::new(),
                Box::new(move |avancee| {
                    let paniquer = rappel_panique.filter(|r| (r.quand)(&avancee));
                    let _ = envoi.send(avancee);
                    if let Some(rappel) = paniquer {
                        panic!("{}", rappel.message);
                    }
                }),
            )
        })
        .unwrap();
        let limite = Instant::now() + GARDE_FOU;
        let mut recus = Vec::new();
        loop {
            match reception.recv_timeout(limite.saturating_duration_since(Instant::now())) {
                Ok(avancee) => recus.push(avancee),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    panic!("le fil de l'opération ne finit pas en 30 s : {recus:?}")
                }
            }
        }
        for avancee in &recus {
            if let Avancee::Fin(bilan) = avancee {
                self.ramasseur.garder(bilan);
            }
        }
        crate::essais::jamais_au_premier_plan("opération sur les fichiers");
        recus
    }

    /// Le bilan de l'opération, confié au ramasseur avant toute vérification ; puis aucune
    /// fenêtre de Windows (progression, conflit) n'a pris le premier plan.
    fn attendre_fin(&self, reception: &Receiver<Avancee>) -> Bilan {
        let bilan = recevoir_la_fin(reception);
        self.ramasseur.garder(&bilan);
        crate::essais::jamais_au_premier_plan("opération sur les fichiers");
        bilan
    }
}

/// Le bilan de l'opération, en sautant les progressions.
fn recevoir_la_fin(reception: &Receiver<Avancee>) -> Bilan {
    let limite = Instant::now() + GARDE_FOU;
    loop {
        match reception.recv_timeout(limite.saturating_duration_since(Instant::now())) {
            Ok(Avancee::Fin(bilan)) => {
                // Windows a parlé de chaque élément demandé, fusionné ou ignoré compris.
                assert!(
                    bilan.tus == 0 || bilan.annulee || !bilan.erreurs.is_empty(),
                    "{bilan:?}"
                );
                return *bilan;
            }
            Ok(Avancee::Progression { .. }) => {}
            Err(RecvTimeoutError::Timeout) => panic!("opération bloquée : aucune fin en 30 s"),
            Err(RecvTimeoutError::Disconnected) => {
                panic!("le fil de l'opération s'est arrêté sans fin")
            }
        }
    }
}

/// Retire de la corbeille, à sa destruction, chaque élément qu'on lui a confié, même si une
/// assertion a échoué entre-temps.
#[derive(Default)]
struct Ramasseur(std::sync::Mutex<Vec<ALaCorbeille>>);

impl Ramasseur {
    /// Garde ce qu'une opération a mis à la corbeille.
    fn garder(&self, bilan: &Bilan) {
        if let Some(Faite::Corbeille { elements }) = &bilan.faite {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(elements.iter().cloned());
        }
    }
}

impl Drop for Ramasseur {
    fn drop(&mut self) {
        let elements = std::mem::take(self.0.get_mut().unwrap_or_else(PoisonError::into_inner));
        if let Err(e) = retirer_de_la_corbeille(&elements) {
            // Pas de seconde panique pendant une première : le test échoue déjà.
            if std::thread::panicking() {
                eprintln!("corbeille : retrait impossible de {elements:?} : {e}");
            } else {
                panic!("corbeille : retrait impossible de {elements:?} : {e}");
            }
        }
    }
}

fn noms(dossier: &Path) -> BTreeSet<OsString> {
    fs::read_dir(dossier)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect()
}

fn ensemble<const N: usize>(noms: [&str; N]) -> BTreeSet<OsString> {
    noms.into_iter().map(OsString::from).collect()
}

/// Un nom propre à cet essai, reconnaissable dans la corbeille de l'utilisateur.
fn nom_marque() -> String {
    static NUMERO: AtomicU32 = AtomicU32::new(0);
    let n = NUMERO.fetch_add(1, Ordering::Relaxed);
    format!("recif-essai-{}-{n}.txt", std::process::id())
}

fn copier(sources: Vec<PathBuf>, dossier: &Path) -> Demande {
    Demande::Copier {
        sources,
        dossier: dossier.to_path_buf(),
    }
}

#[test]
fn corbeille_selon_le_reglage_de_windows() {
    use ConfirmationCorbeille::{Demandee, Omise};
    let reel = Options::default();
    let corbeille =
        |confirmation| drapeaux(&Demande::Corbeille { cibles: vec![] }, &reel, confirmation).0;
    for confirmation in [Demandee, Omise] {
        let d = corbeille(confirmation);
        assert_ne!(d & FOFX_RECYCLEONDELETE.0, 0, "{confirmation:?}");
        assert_ne!(d & FOF_ALLOWUNDO.0, 0, "{confirmation:?}");
        // Windows demande toujours avant d'effacer pour de bon ce qui ne peut pas aller à la
        // corbeille, et peut montrer ses questions (rien de FOF_NOERRORUI).
        assert_ne!(d & FOF_WANTNUKEWARNING.0, 0, "{confirmation:?}");
        assert_eq!(
            d & (FOF_NO_UI.0 & !(FOF_NOCONFIRMMKDIR.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0)),
            0,
            "{confirmation:?}"
        );
    }
    // Comme l'explorateur : une question avant chaque mise à la corbeille seulement si la case
    // « Afficher la confirmation de suppression » est cochée.
    assert_eq!(corbeille(Demandee) & FOF_NOCONFIRMATION.0, 0);
    assert_ne!(corbeille(Omise) & FOF_NOCONFIRMATION.0, 0);
    // Le réglage ne change rien d'autre.
    assert_eq!(corbeille(Demandee) | FOF_NOCONFIRMATION.0, corbeille(Omise));
    let supprimer =
        |confirmation| drapeaux(&Demande::Supprimer { cibles: vec![] }, &reel, confirmation).0;
    assert_eq!(supprimer(Demandee), supprimer(Omise));
    assert_ne!(supprimer(Demandee) & FOF_NOCONFIRMATION.0, 0);
}

#[test]
fn reglage_de_confirmation_sans_valeur_ni_avis() {
    // Rien dans l'état (la valeur manque et Windows n'a rien rempli) : Windows demande, sans
    // erreur ni avis ; seul le bit `fNoConfirmRecycle` omet la question.
    let vide = SHELLSTATEA::default();
    assert_eq!(
        ConfirmationCorbeille::depuis_l_etat(&vide),
        ConfirmationCorbeille::Demandee
    );
    let omise = SHELLSTATEA {
        _bitfield1: 1 << 2,
        ..Default::default()
    };
    assert_eq!(
        ConfirmationCorbeille::depuis_l_etat(&omise),
        ConfirmationCorbeille::Omise
    );
    let autres_bits = SHELLSTATEA {
        _bitfield1: !(1 << 2),
        ..Default::default()
    };
    assert_eq!(
        ConfirmationCorbeille::depuis_l_etat(&autres_bits),
        ConfirmationCorbeille::Demandee
    );
}

#[test]
fn reglage_de_confirmation_comme_le_registre() {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    use windows::core::w;
    // Lecture seule. L'explorateur garde `SHELLSTATE` dans `ShellState`, après sa taille
    // (4 octets) : `fNoConfirmRecycle` y est le bit 2 du premier octet.
    let mut octets = [0u8; 64];
    let mut taille = octets.len() as u32;
    // SAFETY: tampon et taille valides pendant l'appel.
    let lu = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer"),
            w!("ShellState"),
            RRF_RT_REG_BINARY,
            None,
            Some(octets.as_mut_ptr().cast()),
            Some(&mut taille),
        )
    };
    let reglage = ConfirmationCorbeille::de_windows();
    if lu.is_ok() && taille > 4 {
        let attendu = if octets[4] & (1 << 2) != 0 {
            ConfirmationCorbeille::Omise
        } else {
            ConfirmationCorbeille::Demandee
        };
        assert_eq!(reglage, attendu);
    }
}

#[test]
fn drapeaux_de_chaque_demande() {
    let deplacer = Demande::Deplacer {
        sources: vec![],
        dossier: PathBuf::new(),
    };
    let renommer = Demande::Renommer {
        chemin: PathBuf::new(),
        nom: OsString::new(),
    };
    let creer = Demande::Creer {
        dossier: PathBuf::new(),
        nom: OsString::new(),
        genre: Genre::Dossier,
    };
    let corbeille = Demande::Corbeille { cibles: vec![] };
    let supprimer = Demande::Supprimer { cibles: vec![] };
    let inverses = [
        Demande::Inverse(Inverse::Corbeille(vec![])),
        Demande::Inverse(Inverse::Deplacer(vec![])),
        Demande::Inverse(Inverse::Restaurer(vec![])),
        Demande::Inverse(Inverse::RenommerEnLot { paires: vec![] }),
    ];

    let reel = Options::default();
    let d = |demande: &Demande| drapeaux(demande, &reel, ConfirmationCorbeille::Demandee).0;
    // Jamais la fenêtre de progression de Windows : elle prenait le premier plan.
    let base = FOFX_ADDUNDORECORD.0
        | FOFX_SHOWELEVATIONPROMPT.0
        | FOF_NOCONFIRMMKDIR.0
        | FOF_SILENT.0
        | FOFX_NOCOPYHOOKS.0
        | FOF_NO_CONNECTED_ELEMENTS.0;
    assert_eq!(d(&copier(vec![], &PathBuf::new())), base | FOF_ALLOWUNDO.0);
    assert_eq!(d(&deplacer), base | FOF_ALLOWUNDO.0);
    assert_eq!(d(&renommer), base | FOF_ALLOWUNDO.0);
    assert_eq!(d(&creer), base | FOF_ALLOWUNDO.0 | FOF_RENAMEONCOLLISION.0);
    assert_eq!(
        d(&corbeille),
        base | FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0 | FOF_WANTNUKEWARNING.0
    );
    assert_eq!(d(&supprimer), base | FOF_NOCONFIRMATION.0);
    // Un inverse a les drapeaux de ce qu'il fait : une mise à la corbeille, ou un déplacement.
    assert_eq!(d(&inverses[0]), d(&corbeille));
    assert_eq!(d(&inverses[1]), d(&deplacer));
    // Une restauration n'entre dans aucun Ctrl+Z : celui de l'explorateur remettrait le
    // fichier `$R…` dans la corbeille sans sa fiche.
    assert_eq!(d(&inverses[2]), base & !FOFX_ADDUNDORECORD.0);
    assert_eq!(
        d(&inverses[2]) & (FOFX_ADDUNDORECORD.0 | FOF_ALLOWUNDO.0),
        0
    );
    // Un lot non plus : il en déferait le second étage seul, et rendrait des noms provisoires.
    let en_lot = Demande::RenommerEnLot { paires: vec![] };
    assert_eq!(d(&en_lot), d(&inverses[2]));
    assert_eq!(d(&inverses[3]), d(&en_lot));

    // En essai : aucune fenêtre, un conflit renomme, et ni le Ctrl+Z de l'explorateur ni
    // l'invite d'élévation de Windows, ni l'avertissement avant un effacement définitif.
    let essai = Options {
        sans_fenetre: true,
        ..Options::default()
    };
    for demande in [deplacer, renommer, creer, corbeille, supprimer]
        .into_iter()
        .chain(inverses)
    {
        for confirmation in [
            ConfirmationCorbeille::Demandee,
            ConfirmationCorbeille::Omise,
        ] {
            // Les extensions de copie ne changent rien d'autre (R934).
            for options in [&reel, &essai] {
                let avec = Options {
                    avec_extensions: true,
                    ..options.clone()
                };
                assert_eq!(
                    drapeaux(&demande, options, confirmation).0,
                    drapeaux(&demande, &avec, confirmation).0 | FOFX_NOCOPYHOOKS.0
                );
                assert_eq!(
                    drapeaux(&demande, &avec, confirmation).0 & FOFX_NOCOPYHOOKS.0,
                    0
                );
            }
            let e = drapeaux(&demande, &essai, confirmation).0;
            assert_eq!(e & FOF_NO_UI.0, FOF_NO_UI.0, "{demande:?}");
            assert_ne!(e & FOF_RENAMEONCOLLISION.0, 0, "{demande:?}");
            assert_eq!(
                e & (FOFX_ADDUNDORECORD.0 | FOFX_SHOWELEVATIONPROMPT.0 | FOF_WANTNUKEWARNING.0),
                0,
                "{demande:?}"
            );
        }
    }
    assert_eq!(
        drapeaux(
            &Demande::Inverse(Inverse::Restaurer(vec![])),
            &essai,
            ConfirmationCorbeille::Omise
        )
        .0 & FOF_ALLOWUNDO.0,
        0
    );
}

#[test]
fn effacement_definitif_non_annulable() {
    let x = PathBuf::from(r"C:\essai\x.txt");
    let y = PathBuf::from(r"C:\essai\y.txt");
    let dans_la_corbeille = PathBuf::from(r"C:\$Recycle.Bin\S-1-5-21-1\$Rabc.txt");
    let mut recolte = Recolte::new(Sorte::Corbeille);
    recolte.efface_pour_de_bon(x.clone());
    recolte.mis_a_la_corbeille(y.clone(), Some(dans_la_corbeille.clone()));
    let bilan = recolte.bilan();
    assert_eq!(
        bilan.faite,
        Some(Faite::Corbeille {
            elements: vec![ALaCorbeille {
                origine: y,
                dans_la_corbeille,
            }],
        })
    );
    assert_eq!(bilan.effaces, vec![x]);
}

#[test]
fn copier_puis_annuler() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let y = t.fichier(r"a\y.txt", "y");
    let b = t.dossier("b");

    let bilan = t.faire(copier(vec![x, y], &b));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let copies = vec![b.join("x.txt"), b.join("y.txt")];
    let faite = bilan.faite.clone().expect("la copie est faite");
    assert_eq!(
        faite,
        Faite::Copie {
            copies: copies.clone()
        }
    );
    assert_eq!(bilan.crees, copies);
    assert_eq!(fs::read_to_string(b.join("y.txt")).unwrap(), "y");

    let retour = t.faire(Demande::Inverse(inverse(&faite)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    match &retour.faite {
        Some(Faite::Corbeille { elements }) => assert_eq!(elements.len(), 2),
        autre => panic!("l'inverse d'une copie met à la corbeille : {autre:?}"),
    }
    assert!(noms(&b).is_empty());
    assert_eq!(noms(&t.chemin("a")), ensemble(["x.txt", "y.txt"]));
}

#[test]
fn copier_un_dossier_ne_garde_que_le_dossier() {
    // Windows signale aussi chaque élément contenu : seul le dossier demandé est récolté.
    let t = essai();
    t.fichier(r"a\arbre\un.txt", "1");
    t.fichier(r"a\arbre\sous\deux.txt", "2");
    let b = t.dossier("b");

    let bilan = t.faire(copier(vec![t.chemin(r"a\arbre")], &b));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let copie = b.join("arbre");
    assert_eq!(
        bilan.faite,
        Some(Faite::Copie {
            copies: vec![copie.clone()]
        })
    );
    assert_eq!(bilan.crees, vec![copie.clone()]);
    assert_eq!(
        fs::read_to_string(copie.join(r"sous\deux.txt")).unwrap(),
        "2"
    );

    let retour = t.faire(Demande::Inverse(Inverse::Corbeille(vec![copie.clone()])));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    match &retour.faite {
        Some(Faite::Corbeille { elements }) => {
            assert_eq!(elements.len(), 1);
            assert_eq!(elements[0].origine, copie);
        }
        autre => panic!("le dossier est à la corbeille : {autre:?}"),
    }
    assert!(retour.effaces.is_empty());
    assert!(noms(&b).is_empty());
}

#[test]
fn deplacer_et_revenir() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let y = t.fichier(r"a\y.txt", "y");
    let b = t.dossier("b");

    let bilan = t.faire(Demande::Deplacer {
        sources: vec![x.clone(), y.clone()],
        dossier: b.clone(),
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let paires = vec![(x.clone(), b.join("x.txt")), (y.clone(), b.join("y.txt"))];
    let faite = Faite::Deplacement {
        paires: paires.clone(),
    };
    assert_eq!(bilan.faite, Some(faite.clone()));
    assert_eq!(bilan.crees, vec![b.join("x.txt"), b.join("y.txt")]);
    assert!(noms(&t.chemin("a")).is_empty());

    let retour = t.faire(Demande::Inverse(inverse(&faite)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(
        retour.faite,
        Some(Faite::Deplacement {
            paires: paires.into_iter().map(|(a, b)| (b, a)).collect()
        })
    );
    assert!(noms(&b).is_empty());
    assert_eq!(fs::read_to_string(&x).unwrap(), "x");
    assert_eq!(fs::read_to_string(&y).unwrap(), "y");
}

#[test]
fn renommer_un_nom_casse() {
    let t = essai();
    let casse = t.racine.join(nom_casse());
    fs::write(&casse, "contenu").unwrap();
    let propre = t.chemin("propre.txt");

    let bilan = t.faire(Demande::Renommer {
        chemin: casse.clone(),
        nom: "propre.txt".into(),
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let faite = Faite::Renommage {
        avant: casse.clone(),
        apres: propre.clone(),
    };
    assert_eq!(bilan.faite, Some(faite.clone()));
    assert_eq!(bilan.crees, vec![propre]);
    assert_eq!(noms(&t.racine), ensemble(["propre.txt"]));

    // Le nom d'origine revient unité pour unité.
    let retour = t.faire(Demande::Inverse(inverse(&faite)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.racine), BTreeSet::from([nom_casse()]));
    assert_eq!(fs::read_to_string(&casse).unwrap(), "contenu");
}

#[test]
fn creer_dossier_et_fichier() {
    let t = essai();
    let existant = t.dossier("Nouveau dossier");

    let bilan = t.faire(Demande::Creer {
        dossier: t.racine.clone(),
        nom: "Nouveau dossier".into(),
        genre: Genre::Dossier,
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let Some(Faite::Creation { chemin }) = bilan.faite.clone() else {
        panic!("un dossier est créé : {bilan:?}");
    };
    assert_ne!(chemin, existant);
    assert_eq!(chemin.parent(), Some(t.racine.as_path()));
    assert!(chemin.is_dir());
    assert_eq!(bilan.crees, vec![chemin]);

    let texte = t.chemin("Nouveau document texte.txt");
    let bilan = t.faire(Demande::Creer {
        dossier: t.racine.clone(),
        nom: "Nouveau document texte.txt".into(),
        genre: Genre::FichierTexte,
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(
        bilan.faite,
        Some(Faite::Creation {
            chemin: texte.clone()
        })
    );
    let infos = fs::metadata(&texte).unwrap();
    assert!(infos.is_file());
    assert_eq!(infos.len(), 0);
}

#[test]
fn corbeille_puis_restaurer() {
    let t = essai();
    let x = t.fichier(&nom_marque(), "contenu connu");

    let bilan = t.faire(Demande::Corbeille {
        cibles: vec![x.clone()],
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(bilan.effaces.is_empty());
    let Some(Faite::Corbeille { elements }) = bilan.faite.clone() else {
        panic!("le fichier est à la corbeille : {bilan:?}");
    };
    assert_eq!(elements.len(), 1);
    assert_eq!(elements[0].origine, x);
    assert!(!x.exists());

    // L'élément est le fichier `$R…` de la corbeille du volume du dossier temporaire.
    let contenu = elements[0].dans_la_corbeille.clone();
    let sid = contenu.parent().unwrap().to_path_buf();
    assert_eq!(
        lettre_du_chemin(&contenu),
        lettre_du_chemin(std::env::temp_dir())
    );
    assert!(
        sid.parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case("$Recycle.Bin")),
        "{contenu:?}"
    );
    let suffixe = contenu.file_name().unwrap().to_str().unwrap()[2..].to_string();

    let retour = t.faire(Demande::Inverse(Inverse::Restaurer(elements)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(fs::read_to_string(&x).unwrap(), "contenu connu");
    assert_eq!(retour.crees, vec![x.clone()]);
    let paires = vec![(contenu, x)];
    assert_eq!(retour.faite, Some(Faite::Restauration { paires }));

    // Plus aucune trace dans la corbeille (lecture seule du dossier de l'utilisateur).
    let restes: Vec<OsString> = fs::read_dir(&sid)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| {
            let n = n.to_string_lossy();
            (n.starts_with("$R") || n.starts_with("$I")) && n[2..].eq_ignore_ascii_case(&suffixe)
        })
        .collect();
    assert!(restes.is_empty(), "restes dans la corbeille : {restes:?}");
}

#[test]
fn restaurer_un_element_sorti_de_la_corbeille() {
    let t = essai();
    let x = t.fichier("x.txt", "x");
    let bilan = t.faire(Demande::Corbeille { cibles: vec![x] });
    let Some(Faite::Corbeille { elements }) = bilan.faite else {
        panic!("le fichier est à la corbeille : {:?}", bilan.erreurs);
    };

    retirer_de_la_corbeille(&elements).unwrap();
    let avant = noms(&t.racine);
    let retour = t.faire(Demande::Inverse(Inverse::Restaurer(elements)));
    assert_eq!(retour.faite, None);
    assert_eq!(
        retour.erreurs,
        vec![format!("{} n'est plus dans la corbeille.", citer("x.txt"))]
    );
    assert_eq!(noms(&t.racine), avant);
}

#[test]
fn restaurer_dans_un_dossier_disparu() {
    // Comme Windows : le dossier d'origine, disparu entre-temps, est recréé.
    let t = essai();
    let x = t.fichier(&format!(r"haut\bas\{}", nom_marque()), "contenu connu");
    let bilan = t.faire(Demande::Corbeille {
        cibles: vec![x.clone()],
    });
    let Some(Faite::Corbeille { elements }) = bilan.faite else {
        panic!("le fichier est à la corbeille : {:?}", bilan.erreurs);
    };
    fs::remove_dir(t.chemin(r"haut\bas")).unwrap();
    fs::remove_dir(t.chemin("haut")).unwrap();

    let retour = t.faire(Demande::Inverse(Inverse::Restaurer(elements)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(fs::read_to_string(&x).unwrap(), "contenu connu");
    assert_eq!(retour.crees, vec![x]);
}

#[test]
fn revenir_dans_un_dossier_disparu() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let b = t.dossier("b");
    let bilan = t.faire(Demande::Deplacer {
        sources: vec![x.clone()],
        dossier: b.clone(),
    });
    let faite = bilan.faite.expect("le fichier est déplacé");
    fs::remove_dir(t.chemin("a")).unwrap();

    let retour = t.faire(Demande::Inverse(inverse(&faite)));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(fs::read_to_string(&x).unwrap(), "x");
    assert!(noms(&b).is_empty());
}

/// Un fichier déplacé de `a\p\q` vers `b`, puis `p` et `q` disparus (`a` reste) : la demande
/// pour le remettre là, le fichier, et son nouvel emplacement.
fn retour_vers_un_dossier_disparu(t: &Essai) -> (Demande, PathBuf, PathBuf) {
    let x = t.fichier(r"a\p\q\x.txt", "x");
    let b = t.dossier("b");
    let bilan = t.faire(Demande::Deplacer {
        sources: vec![x.clone()],
        dossier: b.clone(),
    });
    let faite = bilan.faite.expect("le fichier est déplacé");
    fs::remove_dir(t.chemin(r"a\p\q")).unwrap();
    fs::remove_dir(t.chemin(r"a\p")).unwrap();
    (Demande::Inverse(inverse(&faite)), x, b.join("x.txt"))
}

#[test]
fn un_retour_arrete_ne_laisse_pas_les_dossiers_recrees() {
    let t = essai();
    let (retour, x, deplace) = retour_vers_un_dossier_disparu(&t);

    let annulation = Annulation::new();
    annulation.annuler();
    let (envoi, reception) = mpsc::channel();
    lancer(
        retour,
        t.options(),
        annulation,
        Box::new(move |avancee| {
            let _ = envoi.send(avancee);
        }),
    )
    .unwrap();
    let bilan = t.attendre_fin(&reception);
    assert!(bilan.annulee, "{bilan:?}");
    assert!(deplace.is_file(), "le fichier n'a pas bougé");
    assert!(!x.exists());
    // `a` existait : il reste ; `p` et `q`, recréés pour rien, sont retirés.
    assert!(t.chemin("a").is_dir());
    assert!(
        noms(&t.chemin("a")).is_empty(),
        "{:?}",
        noms(&t.chemin("a"))
    );
}

#[test]
fn un_retour_en_echec_ne_laisse_pas_les_dossiers_recrees() {
    let t = essai();
    let (retour, x, deplace) = retour_vers_un_dossier_disparu(&t);

    // Ouvert sans partage : Windows ne peut pas le déplacer.
    let verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&deplace)
        .unwrap();
    let bilan = t.faire(retour);
    drop(verrou);
    assert!(!bilan.annulee, "un échec n'est pas un arrêt");
    assert_eq!(bilan.erreurs.len(), 1, "{:?}", bilan.erreurs);
    assert!(deplace.is_file() && !x.exists());
    assert!(
        noms(&t.chemin("a")).is_empty(),
        "{:?}",
        noms(&t.chemin("a"))
    );
}

#[test]
fn un_retour_reussi_garde_les_dossiers_recrees() {
    let t = essai();
    let (retour, x, deplace) = retour_vers_un_dossier_disparu(&t);

    let bilan = t.faire(retour);
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(fs::read_to_string(&x).unwrap(), "x");
    assert!(!deplace.exists());
}

#[test]
fn suppression_definitive() {
    let t = essai();
    let x = t.fichier("x.txt", "x");
    let bilan = t.faire(Demande::Supprimer {
        cibles: vec![x.clone()],
    });
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert!(!x.exists());
    assert_eq!(bilan.faite, None);
    assert!(bilan.effaces.is_empty());
}

/// Windows dit un dossier effacé avant son contenu, quand il est encore là.
#[test]
fn un_dossier_plein_supprime_est_dit_fait() {
    let t = essai();
    t.fichier(r"d\sous\x.txt", "x");
    let d = t.chemin("d");
    let bilan = t.faire(Demande::Supprimer {
        cibles: vec![d.clone()],
    });
    assert!(!d.exists());
    assert_eq!((bilan.tus, bilan.sautes), (0, 0), "{bilan:?}");
    assert_eq!(bilan.erreurs, Vec::<String>::new());
}

#[test]
fn lancer_rend_la_main_aussitot() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let b = t.dossier("b");
    let retenue = Retenue::new();
    let options = Options {
        retenue: Some(retenue.clone()),
        ..t.options()
    };

    let (envoi, reception) = mpsc::channel();
    lancer(
        copier(vec![x], &b),
        options,
        Annulation::new(),
        Box::new(move |avancee| {
            let _ = envoi.send(avancee);
        }),
    )
    .unwrap();
    assert!(matches!(reception.try_recv(), Err(TryRecvError::Empty)));
    assert!(noms(&b).is_empty());

    retenue.lacher();
    let bilan = t.attendre_fin(&reception);
    assert_eq!(
        bilan.faite,
        Some(Faite::Copie {
            copies: vec![b.join("x.txt")]
        })
    );
}

#[test]
fn chemin_de_plus_de_260_caracteres_refuse() {
    let t = essai();
    let long = t.racine.join("d".repeat(150)).join("e".repeat(120));
    assert!(long.as_os_str().encode_wide().count() >= 270);
    let etendu = |chemin: &Path| PathBuf::from(format!(r"\\?\{}", chemin.display()));
    fs::create_dir_all(etendu(&long)).unwrap();
    fs::write(etendu(&long.join("x.txt")), "x").unwrap();
    let b = t.dossier("b");

    let bilan = t.faire(copier(vec![long.join("x.txt")], &b));
    assert_eq!(bilan.faite, None);
    assert_eq!(
        bilan.erreurs,
        vec![format!(
            "Chemin trop long pour Windows (plus de 260 caractères) : {}",
            citer("x.txt")
        )]
    );
    assert!(noms(&b).is_empty());
}

#[test]
fn element_disparu() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "x");
    let b = t.dossier("b");
    let bilan = t.faire(copier(vec![t.chemin(r"a\absent.txt"), x], &b));
    assert_eq!(
        bilan.erreurs,
        vec![format!("{} n'existe plus.", citer("absent.txt"))]
    );
    assert_eq!(bilan.disparues, [t.chemin(r"a\absent.txt")]);
    assert_eq!(
        bilan.faite,
        Some(Faite::Copie {
            copies: vec![b.join("x.txt")]
        })
    );
}

#[test]
fn echec_d_un_element_donne_le_message_de_windows() {
    let t = essai();
    let x = t.fichier("verrou.txt", "x");
    // Ouvert sans partage : Windows ne peut pas l'effacer.
    let verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&x)
        .unwrap();
    let bilan = t.faire(Demande::Supprimer {
        cibles: vec![x.clone()],
    });
    drop(verrou);
    // Un échec n'est pas un arrêt.
    assert!(!bilan.annulee);
    let debut = format!("{} : ", citer("verrou.txt"));
    assert_eq!(bilan.erreurs.len(), 1, "{:?}", bilan.erreurs);
    assert!(
        bilan.erreurs[0].starts_with(&debut) && bilan.erreurs[0].len() > debut.len(),
        "{:?}",
        bilan.erreurs
    );
    assert!(x.exists());
}

/// Sans réglage d'essai, un conflit garde les deux : la copie est renommée (`Conflit::Renommer`).
#[test]
fn conflit_par_defaut_renomme_sans_ecraser() {
    let t = essai();
    let x = t.fichier(r"a\x.txt", "nouveau");
    let b = t.dossier("b");
    fs::write(b.join("x.txt"), "ancien").unwrap();

    let bilan = t.faire(copier(vec![x], &b));
    assert_eq!(fs::read_to_string(b.join("x.txt")).unwrap(), "ancien");
    let Some(Faite::Copie { copies }) = &bilan.faite else {
        panic!("la copie est faite à côté : {bilan:?}");
    };
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], b.join("x.txt"));
    assert_eq!(fs::read_to_string(&copies[0]).unwrap(), "nouveau");
}

/// `a\d` et `b\d` partagent `z.txt` et `sub`, avec chacun ses propres fichiers.
fn deux_dossiers_d(t: &Essai) {
    t.fichier(r"a\d\x.txt", "x");
    t.fichier(r"a\d\z.txt", "z nouveau, plus long");
    t.fichier(r"a\d\sub\s.txt", "s");
    t.fichier(r"b\d\y.txt", "y d'avant");
    t.fichier(r"b\d\z.txt", "z d'avant");
    t.fichier(r"b\d\sub\t.txt", "t d'avant");
}

/// Ce qui était dans `b\d` avant la fusion y est encore, intact.
fn b_d_d_avant_intact(t: &Essai) {
    assert_eq!(
        fs::read_to_string(t.chemin(r"b\d\y.txt")).unwrap(),
        "y d'avant"
    );
    assert_eq!(
        fs::read_to_string(t.chemin(r"b\d\sub\t.txt")).unwrap(),
        "t d'avant"
    );
}

fn ensemble_de(chemins: &[PathBuf]) -> BTreeSet<PathBuf> {
    chemins.iter().cloned().collect()
}

#[test]
fn copier_dans_un_dossier_existant_fusionne() {
    let t = essai();
    deux_dossiers_d(&t);
    let b = t.chemin("b");

    let bilan = t.faire_en(Conflit::Fusionner, copier(vec![t.chemin(r"a\d")], &b));
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    // `b\d` et `b\d\sub` existaient : seul ce que la copie a créé est noté (z.txt remplacé
    // compris), jamais ce qui s'y trouvait.
    let Some(Faite::Copie { copies }) = bilan.faite.clone() else {
        panic!("la copie a créé des éléments : {bilan:?}");
    };
    assert_eq!(
        ensemble_de(&copies),
        ensemble_de(&[
            t.chemin(r"b\d\x.txt"),
            t.chemin(r"b\d\z.txt"),
            t.chemin(r"b\d\sub\s.txt"),
        ])
    );
    assert_eq!(bilan.crees, vec![t.chemin(r"b\d")]);
    assert_eq!(
        fs::read_to_string(t.chemin(r"b\d\z.txt")).unwrap(),
        "z nouveau, plus long"
    );

    // Ctrl+Z : ce que la copie a créé va à la corbeille, le reste de `b\d` ne bouge pas.
    let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["sub", "y.txt"]));
    assert_eq!(noms(&t.chemin(r"b\d\sub")), ensemble(["t.txt"]));
    b_d_d_avant_intact(&t);
}

#[test]
fn deplacer_dans_un_dossier_existant_fusionne() {
    let t = essai();
    deux_dossiers_d(&t);
    let b = t.chemin("b");

    let bilan = t.faire_en(
        Conflit::Fusionner,
        Demande::Deplacer {
            sources: vec![t.chemin(r"a\d")],
            dossier: b.clone(),
        },
    );
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let Some(Faite::Deplacement { paires }) = bilan.faite.clone() else {
        panic!("le déplacement a déplacé des éléments : {bilan:?}");
    };
    let paire = |relatif: &str| {
        (
            t.chemin(&format!(r"a\{relatif}")),
            t.chemin(&format!(r"b\{relatif}")),
        )
    };
    assert_eq!(
        paires.iter().cloned().collect::<BTreeSet<_>>(),
        BTreeSet::from([paire(r"d\x.txt"), paire(r"d\z.txt"), paire(r"d\sub\s.txt")])
    );
    assert_eq!(bilan.crees, vec![t.chemin(r"b\d")]);
    // Windows a retiré le dossier vidé.
    assert!(noms(&t.chemin("a")).is_empty());

    // Ctrl+Z : chaque élément déplacé revient, `a\d` recréé ; `b\d` garde ce qu'il avait.
    let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(fs::read_to_string(t.chemin(r"a\d\x.txt")).unwrap(), "x");
    assert_eq!(
        fs::read_to_string(t.chemin(r"a\d\z.txt")).unwrap(),
        "z nouveau, plus long"
    );
    assert_eq!(fs::read_to_string(t.chemin(r"a\d\sub\s.txt")).unwrap(), "s");
    assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["sub", "y.txt"]));
    assert_eq!(noms(&t.chemin(r"b\d\sub")), ensemble(["t.txt"]));
    b_d_d_avant_intact(&t);
}

/// `a` a des fichiers plus anciens que leurs homonymes de `b`, et `a\d\n.txt` en plus.
fn plus_anciens(t: &Essai) {
    let vieillir = |chemin: PathBuf| {
        fs::OpenOptions::new()
            .write(true)
            .open(chemin)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(400 * 24 * 3600))
            .unwrap();
    };
    vieillir(t.fichier(r"a\k.txt", "k vieux"));
    vieillir(t.fichier(r"a\d\k2.txt", "k2 vieux"));
    t.fichier(r"a\d\n.txt", "n");
    t.fichier(r"b\k.txt", "k récent");
    t.fichier(r"b\d\k2.txt", "k2 récent");
}

fn b_recent_intact(t: &Essai) {
    assert_eq!(
        fs::read_to_string(t.chemin(r"b\k.txt")).unwrap(),
        "k récent"
    );
    assert_eq!(
        fs::read_to_string(t.chemin(r"b\d\k2.txt")).unwrap(),
        "k2 récent"
    );
}

#[test]
fn copie_ignoree_hors_de_ctrl_z() {
    // Windows ignore les fichiers plus anciens (USER_IGNORED) et fusionne `d` (MERGE) : seul
    // `n.txt` est créé.
    let t = essai();
    plus_anciens(&t);
    let b = t.chemin("b");

    let bilan = t.faire_en(
        Conflit::GarderLePlusRecent,
        copier(vec![t.chemin(r"a\k.txt"), t.chemin(r"a\d")], &b),
    );
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(
        bilan.faite,
        Some(Faite::Copie {
            copies: vec![t.chemin(r"b\d\n.txt")]
        })
    );
    assert_eq!(bilan.crees, vec![t.chemin(r"b\d")]);
    assert_eq!(bilan.sautes, 2, "k.txt et d\\k2.txt");
    b_recent_intact(&t);

    let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(retour.sautes, 0);
    assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["k2.txt"]));
    b_recent_intact(&t);
}

#[test]
fn deplacement_ignore_hors_de_ctrl_z() {
    let t = essai();
    plus_anciens(&t);
    let b = t.chemin("b");

    let bilan = t.faire_en(
        Conflit::GarderLePlusRecent,
        Demande::Deplacer {
            sources: vec![t.chemin(r"a\k.txt"), t.chemin(r"a\d")],
            dossier: b.clone(),
        },
    );
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    assert_eq!(
        bilan.faite,
        Some(Faite::Deplacement {
            paires: vec![(t.chemin(r"a\d\n.txt"), t.chemin(r"b\d\n.txt"))]
        })
    );
    assert_eq!(bilan.sautes, 2, "k.txt et d\\k2.txt");
    // Les fichiers ignorés restent à leur place.
    assert_eq!(fs::read_to_string(t.chemin(r"a\k.txt")).unwrap(), "k vieux");
    assert_eq!(
        fs::read_to_string(t.chemin(r"a\d\k2.txt")).unwrap(),
        "k2 vieux"
    );
    b_recent_intact(&t);

    let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin(r"a\d")), ensemble(["k2.txt", "n.txt"]));
    assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["k2.txt"]));
    b_recent_intact(&t);
}

/// Une fusion sur trois niveaux (`d`, `d\sub`, `d\sub\sub2` existent des deux côtés), avec un
/// sous-dossier neuf, `d\sub\neuf`, au milieu.
fn fusion_profonde(t: &Essai) {
    t.fichier(r"a\d\sub\sub2\f.txt", "f");
    t.fichier(r"a\d\sub\neuf\h.txt", "h");
    t.fichier(r"b\d\y.txt", "y d'avant");
    t.fichier(r"b\d\sub\t.txt", "t d'avant");
    t.fichier(r"b\d\sub\sub2\v.txt", "v d'avant");
}

/// `b\d` a exactement ce qu'il avait avant la fusion profonde.
fn b_d_profond_intact(t: &Essai) {
    assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["sub", "y.txt"]));
    assert_eq!(noms(&t.chemin(r"b\d\sub")), ensemble(["sub2", "t.txt"]));
    assert_eq!(noms(&t.chemin(r"b\d\sub\sub2")), ensemble(["v.txt"]));
    for (relatif, contenu) in [
        (r"b\d\y.txt", "y d'avant"),
        (r"b\d\sub\t.txt", "t d'avant"),
        (r"b\d\sub\sub2\v.txt", "v d'avant"),
    ] {
        assert_eq!(fs::read_to_string(t.chemin(relatif)).unwrap(), contenu);
    }
}

#[test]
fn copier_une_fusion_profonde_avec_un_sous_dossier_neuf() {
    let t = essai();
    fusion_profonde(&t);

    let bilan = t.faire_en(
        Conflit::Fusionner,
        copier(vec![t.chemin(r"a\d")], &t.chemin("b")),
    );
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let Some(Faite::Copie { copies }) = bilan.faite.clone() else {
        panic!("la copie a créé des éléments : {bilan:?}");
    };
    // Le sous-dossier neuf est noté d'un bloc, avec ce qu'il contient.
    assert_eq!(
        ensemble_de(&copies),
        ensemble_de(&[t.chemin(r"b\d\sub\sub2\f.txt"), t.chemin(r"b\d\sub\neuf")])
    );
    assert_eq!(bilan.crees, vec![t.chemin(r"b\d")]);
    assert_eq!(
        fs::read_to_string(t.chemin(r"b\d\sub\neuf\h.txt")).unwrap(),
        "h"
    );

    let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    b_d_profond_intact(&t);
}

#[test]
fn deplacer_une_fusion_profonde_avec_un_sous_dossier_neuf() {
    let t = essai();
    fusion_profonde(&t);

    let bilan = t.faire_en(
        Conflit::Fusionner,
        Demande::Deplacer {
            sources: vec![t.chemin(r"a\d")],
            dossier: t.chemin("b"),
        },
    );
    assert_eq!(bilan.erreurs, Vec::<String>::new());
    let Some(Faite::Deplacement { paires }) = bilan.faite.clone() else {
        panic!("le déplacement a déplacé des éléments : {bilan:?}");
    };
    let paire = |relatif: &str| {
        (
            t.chemin(&format!(r"a\{relatif}")),
            t.chemin(&format!(r"b\{relatif}")),
        )
    };
    assert_eq!(
        paires.iter().cloned().collect::<BTreeSet<_>>(),
        BTreeSet::from([paire(r"d\sub\sub2\f.txt"), paire(r"d\sub\neuf")])
    );
    assert_eq!(bilan.crees, vec![t.chemin(r"b\d")]);
    // Windows a retiré les dossiers vidés.
    assert!(noms(&t.chemin("a")).is_empty());

    // Ctrl+Z : `a\d\sub\sub2` est recréé, chaque élément déplacé revient.
    let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
    assert_eq!(retour.erreurs, Vec::<String>::new());
    assert_eq!(
        fs::read_to_string(t.chemin(r"a\d\sub\sub2\f.txt")).unwrap(),
        "f"
    );
    assert_eq!(
        fs::read_to_string(t.chemin(r"a\d\sub\neuf\h.txt")).unwrap(),
        "h"
    );
    b_d_profond_intact(&t);
}

/// Fusionne `a\d` dans `b` (copie ou déplacement) pendant que `verrouille` est ouvert sans
/// partage : Windows ne peut ni le lire, ni le remplacer, ni le déplacer.
fn fusionner_avec_un_verrou(t: &Essai, copie: bool, verrouille: &Path) -> Bilan {
    let (source, b) = (t.chemin(r"a\d"), t.chemin("b"));
    let demande = if copie {
        copier(vec![source], &b)
    } else {
        Demande::Deplacer {
            sources: vec![source],
            dossier: b,
        }
    };
    let verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(verrouille)
        .unwrap();
    let bilan = t.faire_en(Conflit::Fusionner, demande);
    drop(verrou);
    bilan
}

/// Ce que la fusion a fait de `a\d\w.txt`, seul élément réussi.
fn seul_w_fait(t: &Essai, copie: bool) -> Faite {
    let (avant, apres) = (t.chemin(r"a\d\w.txt"), t.chemin(r"b\d\w.txt"));
    if copie {
        Faite::Copie {
            copies: vec![apres],
        }
    } else {
        Faite::Deplacement {
            paires: vec![(avant, apres)],
        }
    }
}

#[test]
fn echec_d_un_element_dans_une_fusion() {
    // `b\d\z.txt` verrouillé : seul son remplacement échoue, en copie comme en déplacement.
    for copie in [true, false] {
        let sens = if copie { "copie" } else { "déplacement" };
        let t = essai();
        t.fichier(r"a\d\z.txt", "z nouveau");
        t.fichier(r"a\d\w.txt", "w");
        t.fichier(r"b\d\y.txt", "y d'avant");
        let verrouille = t.fichier(r"b\d\z.txt", "z d'avant");

        let bilan = fusionner_avec_un_verrou(&t, copie, &verrouille);
        assert!(!bilan.annulee, "{sens}");
        assert_eq!(bilan.erreurs.len(), 1, "{sens} : {:?}", bilan.erreurs);
        assert!(
            bilan.erreurs[0].starts_with(&format!("{} : ", citer("z.txt"))),
            "{sens} : {:?}",
            bilan.erreurs
        );
        assert_eq!(bilan.faite, Some(seul_w_fait(&t, copie)), "{sens}");
        assert_eq!(bilan.crees, vec![t.chemin(r"b\d")], "{sens}");
        assert_eq!(
            fs::read_to_string(&verrouille).unwrap(),
            "z d'avant",
            "{sens}"
        );

        let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
        assert_eq!(retour.erreurs, Vec::<String>::new(), "{sens}");
        assert_eq!(
            noms(&t.chemin(r"b\d")),
            ensemble(["y.txt", "z.txt"]),
            "{sens}"
        );
        assert_eq!(
            fs::read_to_string(&verrouille).unwrap(),
            "z d'avant",
            "{sens}"
        );
        assert_eq!(
            noms(&t.chemin(r"a\d")),
            ensemble(["w.txt", "z.txt"]),
            "{sens}"
        );
    }
}

#[test]
fn source_verrouillee_dans_une_fusion() {
    // En copie, seul l'élément verrouillé échoue. En déplacement sur un même volume, Windows
    // refuse tout le dossier fusionné (`SHARING_VIOLATION_SRC` sur `d`, aucun élément traité) :
    // rien ne bouge, rien à défaire.
    for copie in [true, false] {
        let sens = if copie { "copie" } else { "déplacement" };
        let t = essai();
        let verrouille = t.fichier(r"a\d\verrou.txt", "x");
        t.fichier(r"a\d\w.txt", "w");
        t.fichier(r"b\d\y.txt", "y d'avant");

        let bilan = fusionner_avec_un_verrou(&t, copie, &verrouille);
        assert!(!bilan.annulee, "{sens}");
        assert_eq!(bilan.erreurs.len(), 1, "{sens} : {:?}", bilan.erreurs);
        let fautif = citer(if copie { "verrou.txt" } else { "d" });
        assert_eq!(
            bilan.erreurs[0],
            format!("{fautif} : L'élément est ouvert dans un autre programme."),
            "{sens}"
        );
        assert_eq!(fs::read_to_string(&verrouille).unwrap(), "x", "{sens}");
        if copie {
            assert_eq!(bilan.faite, Some(seul_w_fait(&t, copie)));
            assert_eq!(bilan.crees, vec![t.chemin(r"b\d")]);
            let retour = t.faire(Demande::Inverse(inverse(&bilan.faite.unwrap())));
            assert_eq!(retour.erreurs, Vec::<String>::new());
        } else {
            assert_eq!(bilan.faite, None);
            assert_eq!(bilan.crees, Vec::<PathBuf>::new());
        }
        assert_eq!(noms(&t.chemin(r"b\d")), ensemble(["y.txt"]), "{sens}");
        assert_eq!(
            noms(&t.chemin(r"a\d")),
            ensemble(["verrou.txt", "w.txt"]),
            "{sens}"
        );
    }
}

#[test]
fn absent_seulement_quand_windows_dit_introuvable() {
    use std::io;

    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_BAD_NET_NAME, ERROR_BAD_NETPATH, ERROR_FILE_NOT_FOUND,
        ERROR_INVALID_DRIVE, ERROR_NETNAME_DELETED, ERROR_NOT_READY, ERROR_PATH_NOT_FOUND,
        ERROR_SHARING_VIOLATION, WIN32_ERROR,
    };

    use super::recolte::Trace;
    let erreur = |code: WIN32_ERROR| io::Error::from_raw_os_error(code.0 as i32);
    let reseau = [ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME, ERROR_INVALID_DRIVE];
    // std range ces codes sous `NotFound` : ils ne prouvent pas l'absence.
    for code in reseau {
        assert_eq!(erreur(code).kind(), io::ErrorKind::NotFound, "{code:?}");
    }
    let douteux = [
        ERROR_ACCESS_DENIED,
        ERROR_SHARING_VIOLATION,
        ERROR_NOT_READY,
        ERROR_NETNAME_DELETED,
    ];
    for code in reseau.into_iter().chain(douteux) {
        assert_eq!(
            trace::trace_lue(Err(erreur(code))),
            Some(Trace::Illisible),
            "{code:?}"
        );
    }
    let sans_code = io::Error::from(io::ErrorKind::NotFound);
    assert_eq!(trace::trace_lue(Err(sans_code)), Some(Trace::Illisible));
    for code in [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND] {
        assert_eq!(trace::trace_lue(Err(erreur(code))), None, "{code:?}");
    }

    // `recreer` (Ctrl+Z vers un dossier disparu) : un partage qui hoquette n'est jamais pris
    // pour un dossier à créer ; seuls ceux que Windows dit introuvables le sont.
    let partage = Path::new(r"\\serveur\partage\");
    let dossier = Path::new(r"\\serveur\partage\x\y");
    let manquants = |racine_lue: WIN32_ERROR| {
        recolte::dossiers_manquants(dossier, |d| {
            let code = if d == partage {
                racine_lue
            } else {
                ERROR_FILE_NOT_FOUND
            };
            trace::trace_lue(Err(erreur(code))).is_some()
        })
    };
    let sous_le_partage = vec![partage.join("x"), partage.join(r"x\y")];
    assert_eq!(manquants(ERROR_BAD_NETPATH), sous_le_partage);
    assert_eq!(manquants(ERROR_BAD_NET_NAME), sous_le_partage);
    let tout_douteux = recolte::dossiers_manquants(dossier, |_| {
        trace::trace_lue(Err(erreur(ERROR_BAD_NETPATH))).is_some()
    });
    assert_eq!(tout_douteux, Vec::<PathBuf>::new());
    // La mise à la corbeille (« effacé pour de bon ») et la restauration (fiche `$I…`)
    // concluent par `disparu`, qui n'est vrai que pour ces deux codes, et sur un disque qui répond.
}

#[test]
fn trace_d_un_element_sur_le_disque() {
    use super::recolte::Trace;
    let t = essai();
    let fichier = t.fichier("f.txt", "abc");
    let dossier = t.dossier("d");
    let absent = t.chemin("absent");
    assert_eq!(trace::trace(&absent), None);
    assert!(trace::disparu(&absent));
    assert!(matches!(
        trace::trace(&fichier),
        Some(Trace::Fichier(Some(_), 3))
    ));
    assert_eq!(trace::trace(&dossier), Some(Trace::Dossier));
    // Une jonction vers un dossier est un dossier (on s'y fusionne), lue sans suivre le lien.
    let lien = t.chemin("lien");
    jonction(&lien, &dossier);
    let trace = trace::trace(&lien);
    // `remove_dir` retire le lien lui-même, jamais le contenu de sa cible.
    fs::remove_dir(&lien).unwrap();
    assert_eq!(trace, Some(Trace::Dossier));
}

#[test]
fn chemins_hors_de_la_racine() {
    let t = Path::new(r"C:\essais\t");
    let ailleurs = PathBuf::from(r"D:\ailleurs");
    assert_eq!(
        hors_de_la_racine(&copier(vec![t.join("a")], &ailleurs), t),
        Some(ailleurs)
    );
    let creer = |dossier: &Path, nom: &str| Demande::Creer {
        dossier: dossier.to_path_buf(),
        nom: nom.into(),
        genre: Genre::Dossier,
    };
    assert_eq!(hors_de_la_racine(&creer(&t.join("b"), "N"), t), None);
    assert_eq!(
        hors_de_la_racine(
            &Demande::Renommer {
                chemin: t.join("a"),
                nom: "b".into()
            },
            t
        ),
        None
    );
    let dehors = PathBuf::from(r"C:\essais\autre\x.txt");
    let restaurer = Demande::Inverse(Inverse::Restaurer(vec![ALaCorbeille {
        origine: dehors.clone(),
        dans_la_corbeille: r"C:\$Recycle.Bin\S-1-5-21-1\$R1.txt".into(),
    }]));
    assert_eq!(hors_de_la_racine(&restaurer, t), Some(dehors));

    // Sans casse ; et un « .. » ne fait pas sortir en douce.
    let corbeille = |cible: PathBuf| Demande::Corbeille {
        cibles: vec![cible],
    };
    assert_eq!(
        hors_de_la_racine(&corbeille(PathBuf::from(r"c:\ESSAIS\T\x")), t),
        None
    );
    let evasion = t.join(r"..\..\x");
    assert_eq!(
        hors_de_la_racine(&corbeille(evasion.clone()), t),
        Some(evasion)
    );
    assert_eq!(
        hors_de_la_racine(&creer(t, r"..\x"), t),
        Some(t.join(r"..\x"))
    );
}

#[test]
fn chemins_de_chaque_demande() {
    let p = PathBuf::from;
    assert_eq!(
        chemins_de(&Demande::Deplacer {
            sources: vec![p(r"C:\a\x"), p(r"C:\a\y")],
            dossier: p(r"C:\b"),
        }),
        vec![p(r"C:\a\x"), p(r"C:\a\y"), p(r"C:\b")]
    );
    assert_eq!(
        chemins_de(&Demande::Renommer {
            chemin: p(r"C:\a\x"),
            nom: "z".into(),
        }),
        vec![p(r"C:\a\x"), p(r"C:\a\z")]
    );
    assert_eq!(
        chemins_de(&Demande::Creer {
            dossier: p(r"C:\a"),
            nom: "N".into(),
            genre: Genre::FichierTexte,
        }),
        vec![p(r"C:\a"), p(r"C:\a\N")]
    );
    assert_eq!(
        chemins_de(&Demande::Supprimer {
            cibles: vec![p(r"C:\a\x")],
        }),
        vec![p(r"C:\a\x")]
    );
    assert_eq!(
        chemins_de(&Demande::Inverse(Inverse::Deplacer(vec![(
            p(r"C:\b\x"),
            p(r"C:\a\x")
        )]))),
        vec![p(r"C:\b\x"), p(r"C:\a\x")]
    );
}

/// Les deux demandes des archives, que l'appli mène elle-même : une raison, et rien d'autre.
#[test]
fn une_demande_menee_ailleurs_le_dit() {
    let temporaire = tempfile::tempdir().unwrap();
    let ici = |nom: &str| temporaire.path().join(nom);
    fs::write(ici("a.txt"), "a").unwrap();
    for demande in [
        Demande::Compresser {
            sources: vec![ici("a.txt")],
            archive: ici("a.zip"),
        },
        Demande::Extraire {
            archive: ici("a.txt"),
            dossier: ici("sortie"),
        },
    ] {
        let options = Options {
            sans_fenetre: true,
            racine: Some(temporaire.path().to_path_buf()),
            ..Options::default()
        };
        let rappel = Box::new(|_: Avancee| panic!("rien n'est mené, rien ne s'annonce"));
        let erreur = lancer(demande.clone(), options, Annulation::new(), rappel)
            .expect_err("elle ne se mène pas ici");
        assert!(erreur.to_string().contains("archives"), "{erreur}");
        // Le garde-fou des essais connaît tous ses chemins.
        assert!(!chemins_de(&demande).is_empty());
    }
    let restes: Vec<_> = fs::read_dir(temporaire.path()).unwrap().collect();
    assert_eq!(restes.len(), 1, "le disque n'a pas bougé");
}

/// Une demande distante ne touche à rien sur ce PC par le moteur de Windows : ni la copie qu'elle y mettrait, ni un
/// fichier relatif au dossier courant, du nom d'un élément distant.
#[test]
fn une_demande_distante_ne_va_pas_au_moteur_de_windows() {
    let temporaire = tempfile::tempdir().unwrap();
    let ici = |nom: &str| temporaire.path().join(nom);
    fs::write(ici("a.txt"), "a").unwrap();
    let lieu = |chemin: &str| LieuDistant {
        hote: Hote::Serveur(Alias::new("alpha").unwrap()),
        chemin: CheminDistant::new(chemin).unwrap(),
    };
    let nom = |nom: &str| NomDistant::new(nom).unwrap();
    let (de, noms) = (lieu("/srv"), vec![nom("a.txt"), nom("b")]);
    let demandes = [
        DemandeDistante::Rapporter {
            de: de.clone(),
            noms: noms.clone(),
            dossier: temporaire.path().into(),
            si_pris: SiPris::Remplacer,
            cites: Vec::new(),
            liste_incomplete: false,
            pour_deplacer: true,
        },
        DemandeDistante::Envoyer {
            sources: vec![ici("a.txt")],
            vers: de.clone(),
            si_pris: SiPris::Remplacer,
            cites: Vec::new(),
            attendus: Vec::new(),
            recreer: false,
            nuage_accepte: false,
        },
        DemandeDistante::Creer {
            dans: de.clone(),
            nom: nom("n"),
            dossier: true,
        },
        DemandeDistante::Renommer {
            dans: de.clone(),
            nom: nom("a.txt"),
            nouveau: nom("b"),
        },
        DemandeDistante::Deplacer {
            de: de.clone(),
            noms: noms.clone(),
            vers: lieu("/tmp").chemin,
        },
        DemandeDistante::Supprimer {
            de: de.clone(),
            noms,
            quoi: AEffacer::default(),
        },
    ];
    let inverse = Demande::Inverse(Inverse::RenommageDistant {
        paires: vec![(lieu("/srv/b"), lieu("/srv/a.txt"))],
    });
    let demandes = demandes.map(Demande::Distante).into_iter().chain([inverse]);
    let mut partent = Vec::new();
    for demande in demandes {
        assert!(demande.est_distante());
        let options = Options {
            sans_fenetre: true,
            racine: Some(temporaire.path().to_path_buf()),
            ..Options::default()
        };
        let rappel = Box::new(|_: Avancee| panic!("rien n'est mené, rien ne s'annonce"));
        let erreur = lancer(demande.clone(), options, Annulation::new(), rappel)
            .expect_err("elle ne se mène pas ici");
        assert!(erreur.to_string().contains("distants"), "{erreur}");
        assert!(
            chemins_de(&demande)
                .iter()
                .all(|chemin| chemin.is_absolute())
        );
        assert_eq!(departs(&demande), Vec::<PathBuf>::new());
        partent.push(departs_distants(&demande).len());
    }
    assert_eq!(partent, [0, 0, 0, 1, 2, 2, 1]);
    let restes: Vec<_> = fs::read_dir(temporaire.path()).unwrap().collect();
    assert_eq!(restes.len(), 1, "le disque n'a pas bougé");
}

#[test]
fn refus_sans_garde_fou() {
    // Hors essai (sans `garde-essais`), une opération qui sort de sa racine ne fait rien et
    // rend aussitôt ce bilan.
    let options = Options {
        racine: Some(PathBuf::from(r"C:\essais\t")),
        ..Options::default()
    };
    let demande = copier(
        vec![PathBuf::from(r"C:\essais\t\x")],
        Path::new(r"D:\ailleurs"),
    );
    assert_eq!(
        refus_hors_de_la_racine(&demande, &options),
        Some(Bilan {
            erreurs: vec![r"Hors de la racine d'essai : D:\ailleurs".to_string()],
            ..Bilan::default()
        })
    );
    let dedans = copier(
        vec![PathBuf::from(r"C:\essais\t\x")],
        Path::new(r"C:\essais\t\b"),
    );
    assert_eq!(refus_hors_de_la_racine(&dedans, &options), None);
    assert_eq!(refus_hors_de_la_racine(&demande, &Options::default()), None);
}

#[test]
#[should_panic(expected = "hors du dossier temporaire")]
fn garde_fou_hors_des_essais() {
    let t = essai();
    let demande = Demande::Corbeille {
        cibles: vec![PathBuf::from(r"C:\recif-essai-inexistant\x.txt")],
    };
    lancer(demande, t.options(), Annulation::new(), Box::new(|_| {})).unwrap();
}

#[test]
#[should_panic(expected = "hors du dossier temporaire")]
fn garde_fou_couvre_les_destinations() {
    let t = essai();
    let x = t.fichier("x.txt", "x");
    let demande = copier(vec![x], Path::new(r"C:\recif-essai-inexistant"));
    lancer(demande, t.options(), Annulation::new(), Box::new(|_| {})).unwrap();
}

#[test]
#[should_panic(expected = "hors du dossier temporaire")]
fn garde_fou_sans_racine() {
    let t = essai();
    let x = t.fichier("x.txt", "x");
    let options = Options {
        racine: None,
        ..t.options()
    };
    lancer(
        copier(vec![x], &t.chemin("b")),
        options,
        Annulation::new(),
        Box::new(|_| {}),
    )
    .unwrap();
}

#[test]
#[should_panic(expected = "hors du dossier temporaire")]
fn garde_fou_racine_hors_du_dossier_temporaire() {
    let options = Options {
        sans_fenetre: true,
        racine: Some(PathBuf::from(r"C:\Windows")),
        ..Options::default()
    };
    let demande = Demande::Corbeille {
        cibles: vec![PathBuf::from(r"C:\Windows\recif-essai-inexistant.txt")],
    };
    lancer(demande, options, Annulation::new(), Box::new(|_| {})).unwrap();
}

/// Sans personne pour l'en retirer, un essai ne met rien dans la corbeille de Windows. La cible n'existe pas :
/// sans le garde-fou, rien n'y irait non plus.
#[test]
fn garde_fou_de_la_vraie_corbeille() {
    let t = essai();
    let absent = || vec![t.chemin("absent.txt")];
    for demande in [
        Demande::Corbeille { cibles: absent() },
        Demande::Inverse(Inverse::Corbeille(absent())),
    ] {
        let options = Options {
            ramasse: false,
            ..t.options()
        };
        let lance = || lancer(demande, options, Annulation::new(), Box::new(|_| {}));
        let panique = std::panic::catch_unwind(std::panic::AssertUnwindSafe(lance));
        let panique = panique.expect_err("rien ne part");
        let message = crate::incidents::message_de_panique(&*panique);
        assert!(message.contains("sans ramasseur"), "{message}");
    }
}

/// Les fins reçues.
fn fins(recus: &[Avancee]) -> Vec<&Bilan> {
    recus
        .iter()
        .filter_map(|avancee| match avancee {
            Avancee::Fin(bilan) => Some(&**bilan),
            Avancee::Progression { .. } => None,
        })
        .collect()
}

/// Deux fichiers à copier de `a` vers `b`.
fn deux_a_copier(t: &Essai) -> Demande {
    let sources = vec![t.fichier(r"a\x.txt", "x"), t.fichier(r"a\y.txt", "y")];
    copier(sources, &t.dossier("b"))
}

/// Un rappel d'essai qui panique, avec `message`, quand `quand` le dit.
#[derive(Clone, Copy)]
struct RappelQuiPanique {
    quand: fn(&Avancee) -> bool,
    message: &'static str,
}

/// Vrai si l'incident `attendu` a été signalé, mot pour mot. Les incidents sont communs à tout
/// le processus d'essai : chaque essai cherche le sien par son propre message de panique.
fn signale(attendu: &str) -> bool {
    crate::incidents::signales()
        .iter()
        .any(|incident| incident == attendu)
}

const MOTEUR: &str = "Opération sur les fichiers : panique : ";
const RAPPEL: &str = "Opération sur les fichiers : rappel : ";
const INTERNE: &str = "Erreur interne de Récif, l'opération est arrêtée : ";

#[test]
fn un_element_dont_windows_ne_dit_rien_n_est_pas_tenu_pour_fait() {
    use windows::Win32::Foundation::S_OK;
    let t = essai();
    let _com = ComSta::initialiser();
    let chemins = ["a.txt", "b.txt", "c.txt"].map(|nom| t.fichier(nom, nom));
    let rappel = Rc::new(Rappel::new(Box::new(|_| {})));
    let recolte = Recolte::new(Sorte::Suppression);
    let puits = ComObject::new(Puits::new(recolte, Annulation::new(), rappel));
    let interface: IFileOperationProgressSink = puits.to_interface();
    let elements = chemins.each_ref().map(|chemin| {
        puits.ajouter_sommet(chemin, chemin);
        element_du_shell(chemin).unwrap()
    });
    puits.debuter(3);
    // Le premier est effacé, le deuxième dit effacé mais encore là, rien sur le troisième.
    fs::remove_file(&chemins[0]).unwrap();
    for element in &elements[..2] {
        // SAFETY: le puits et l'élément sont valides pendant l'appel.
        unsafe { interface.PostDeleteItem(0, element, S_OK, None) }.unwrap();
    }
    assert_eq!(puits.prendre().bilan().tus, 2);
}

#[test]
fn panique_du_moteur_rend_une_seule_fin_en_erreur() {
    crate::incidents::signales();
    let t = essai();
    let panique = Panique {
        ici: Endroit::AvantLOperation,
        message: "moteur d'essai 5a17",
    };
    let recus = t.faire_et_tout_recevoir(Some(panique), None, deux_a_copier(&t));
    let fins = fins(&recus);
    assert_eq!(fins.len(), 1, "{recus:?}");
    assert!(matches!(recus.last(), Some(Avancee::Fin(_))), "{recus:?}");
    assert_eq!(
        fins[0],
        &Bilan {
            erreurs: vec![format!("{INTERNE}moteur d'essai 5a17")],
            ..Bilan::default()
        }
    );
    assert!(noms(&t.chemin("b")).is_empty(), "rien n'est fait");
    assert!(signale(&format!("{MOTEUR}moteur d'essai 5a17")));
}

#[test]
fn panique_dans_un_evenement_arrete_l_operation_et_rend_une_seule_fin() {
    crate::incidents::signales();
    let t = essai();
    let panique = Panique {
        ici: Endroit::DansPostCopyItem,
        message: "événement d'essai c3d0",
    };
    let recus = t.faire_et_tout_recevoir(Some(panique), None, deux_a_copier(&t));
    let fins = fins(&recus);
    assert_eq!(fins.len(), 1, "{recus:?}");
    assert!(matches!(recus.last(), Some(Avancee::Fin(_))), "{recus:?}");
    let bilan = fins[0];
    // L'erreur interne est dans le bilan (l'appli la montre), pas seulement au journal.
    assert_eq!(
        bilan.erreurs,
        vec![format!("{INTERNE}événement d'essai c3d0")],
        "{bilan:?}"
    );
    // Arrêtée par la panique, et non par l'utilisateur : l'appli ne doit pas dire « arrêtée ».
    assert!(!bilan.annulee, "{bilan:?}");
    // Le premier `PostCopyItem` a paniqué avant de rien noter ; l'élément suivant est refusé.
    assert_eq!(bilan.faite, None, "{bilan:?}");
    assert_eq!(noms(&t.chemin("b")), ensemble(["x.txt"]));
    assert!(signale(&format!("{MOTEUR}événement d'essai c3d0")));
}

#[test]
fn rappel_qui_panique_ne_recoit_plus_rien() {
    crate::incidents::signales();
    let t = essai();
    let rappel = RappelQuiPanique {
        quand: |a| matches!(a, Avancee::Progression { .. }),
        message: "rappel d'essai 91e6",
    };
    let recus = t.faire_et_tout_recevoir(None, Some(rappel), deux_a_copier(&t));
    // Une seule progression, puis plus rien : ni progression, ni fin.
    assert_eq!(recus.len(), 1, "{recus:?}");
    assert!(matches!(recus[0], Avancee::Progression { .. }), "{recus:?}");
    assert!(signale(&format!("{RAPPEL}panique : rappel d'essai 91e6")));
    assert!(signale(&format!(
        "{RAPPEL}il a paniqué pendant l'opération (« rappel d'essai 91e6 »), aucune fin ne lui \
         est rendue."
    )));
}

#[test]
fn rappel_qui_panique_a_la_fin_n_est_pas_rappele() {
    crate::incidents::signales();
    let t = essai();
    let rappel = RappelQuiPanique {
        quand: |a| matches!(a, Avancee::Fin(_)),
        message: "rappel d'essai 4be2",
    };
    let recus = t.faire_et_tout_recevoir(None, Some(rappel), deux_a_copier(&t));
    let fins = fins(&recus);
    assert_eq!(fins.len(), 1, "{recus:?}");
    assert!(matches!(recus.last(), Some(Avancee::Fin(_))), "{recus:?}");
    assert_eq!(fins[0].erreurs, Vec::<String>::new());
    assert_eq!(noms(&t.chemin("b")), ensemble(["x.txt", "y.txt"]));
    assert!(signale(&format!("{RAPPEL}panique : rappel d'essai 4be2")));
}

/// Un chemin sur une lettre que rien n'occupe : le disque est débranché. Un lecteur de cartes vide garde
/// sa lettre, et répond autre chose qu'« introuvable ».
fn sur_un_disque_debranche() -> PathBuf {
    let occupees = crate::disques::lettres_logiques();
    let libre = ('D'..='Z').find(|lettre| !occupees.contains(lettre));
    let chemin = PathBuf::from(format!(r"{}:\d\x.txt", libre.expect("une lettre de libre")));
    let erreur = fs::metadata(&chemin).unwrap_err();
    assert_eq!(
        erreur.raw_os_error(),
        Some(3),
        "Windows dit « introuvable »"
    );
    chemin
}

#[test]
fn un_disque_debranche_ne_fait_pas_dire_l_ancien_perdu() {
    let t = essai();
    let prevu = |destination: PathBuf| recolte::Prevu {
        destination,
        avant: Some(recolte::Trace::Fichier(None, 3)),
    };
    let debranche = sur_un_disque_debranche();
    assert_eq!(puits::ancien_perdu(prevu(debranche)), None);
    let la = t.fichier(r"b\la.txt", "ancien");
    assert_eq!(puits::ancien_perdu(prevu(la)), None);
    let parti = t.chemin(r"b\parti.txt");
    assert_eq!(puits::ancien_perdu(prevu(parti.clone())), Some(parti));
}

#[test]
fn sur_un_disque_debranche_rien_n_est_dit_disparu() {
    // Ni « effacé pour de bon », ni une fiche de la corbeille à effacer.
    let debranche = sur_un_disque_debranche();
    assert!(!trace::disparu(&debranche));
    let retour = Demande::Inverse(Inverse::Corbeille(vec![debranche.clone()]));
    assert_eq!(trace::restes(&retour, None), [debranche]);
    // Sur un disque qui répond, un élément parti avec son dossier a bien disparu.
    let t = essai();
    assert!(trace::disparu(&t.chemin(r"parti\aussi\x.txt")));
}
