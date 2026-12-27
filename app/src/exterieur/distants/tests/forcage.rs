//! Ce qui vient de s'écrire gagne le disque, ou pas ; et ce qu'un autre programme tient n'arrête pas le reste.

use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use recif_sys::essais::refuser_les_fichiers;

use super::la_bas::{Loin, noms};
use super::manques::en_cours;
use super::*;

/// `FILE_SHARE_READ | FILE_SHARE_WRITE` : tant qu'il est ouvert ainsi, rien ne le supprime ni ne le déplace.
const SANS_SUPPRESSION: u32 = 3;

/// Les fichiers `noms`, dès que la copie les écrit, tenus par un autre programme.
#[derive(Default)]
struct Tenus(RefCell<BTreeMap<String, fs::File>>);

impl Tenus {
    fn prendre(&self, banc: &Banc, noms: &[&str]) {
        let Some(contenu) = en_cours(banc) else {
            return;
        };
        let mut tenus = self.0.borrow_mut();
        for &nom in noms {
            let mut ouvrir = fs::File::options();
            ouvrir.read(true).share_mode(SANS_SUPPRESSION);
            if !tenus.contains_key(nom)
                && let Ok(fichier) = ouvrir.open(contenu.join(nom))
            {
                tenus.insert(nom.to_owned(), fichier);
            }
        }
    }
}

impl Banc {
    fn forcer_avec(&self, noms: &[&str], place: Place, rappel: Rappel, forcer: Forcer) -> Bilan {
        let noms = noms.iter().map(|nom| NomDistant::new(*nom).unwrap());
        let corbeille = |demande| self.jeter(demande);
        self.mener_en_forcant("/srv", noms.collect(), (place, rappel, &corbeille), forcer)
    }
}

/// Le disque refuse un fichier au dernier moment : il est raté, son dossier incomplet, et les autres arrivent.
#[test]
fn un_forcage_refuse_ne_perd_que_son_fichier() {
    let mut banc = Banc::new();
    banc.pour_deplacer = true;
    for (nom, contenu) in [("d/x", "refusé"), ("d/y", "y"), ("a", "refusé"), ("b", "b")] {
        banc.fichier(nom, contenu);
    }
    let taille = "refusé".len() as u64;
    let bilan = banc.forcer_avec(&["d", "a", "b"], &GRANDE, &|_| {}, &|fichier| match fichier
        .metadata()?
        .len()
        == taille
    {
        true => Err(io::ErrorKind::Other.into()),
        false => Ok(()),
    });
    let attendu = [("b", Some("b")), ("d", None), (r"d\y", Some("y"))];
    assert_eq!(banc.arrives(), arbre(&attendu), "{bilan:?}");
    let dit = distant(&bilan);
    assert_eq!((dit.rates, dit.incomplets), (2, 1), "{bilan:?}");
    assert_eq!((dit.originaux.len(), dit.manquants.len()), (2, 2));
}

/// « Arrêter » pendant que le disque écrit : rien n'arrive, et ce qui attendait son tour ne se force plus.
#[test]
fn arreter_pendant_le_forcage_ne_laisse_rien() {
    let banc = Banc::new();
    let noms: Vec<String> = (0..100).map(|i| format!("d/{i}")).collect();
    for nom in &noms {
        banc.fichier(nom, "x");
    }
    let forces = AtomicUsize::new(0);
    let bilan = banc.forcer_avec(&["d"], &GRANDE, &|_| {}, &|_| {
        forces.fetch_add(1, Ordering::SeqCst);
        banc.annulation.annuler();
        Ok(())
    });
    assert!(bilan.annulee && bilan.erreurs.is_empty(), "{bilan:?}");
    assert_eq!(banc.arrives(), BTreeMap::new());
    // Un par fil, au plus.
    let forces = forces.into_inner();
    assert!((1..=8).contains(&forces), "{forces}");
}

/// Tout est écrit, et le disque n'a pas fini : l'avancée ne dit pas « 100 % », et la place se surveille encore.
#[test]
fn l_avancee_et_la_place_se_suivent_pendant_le_forcage() {
    let banc = Banc::new();
    banc.fichier("a", "123456");
    let force = AtomicBool::new(false);
    let trop_tot = Cell::new(false);
    let place = |_: &Path| {
        Some(if force.load(Ordering::SeqCst) {
            0
        } else {
            1 << 40
        })
    };
    let rappel = |avancee| {
        if let Avancee::Progression { fait, total } = avancee {
            trop_tot.set(trop_tot.get() || fait == total);
        }
    };
    let bilan = banc.forcer_avec(&["a"], &place, &rappel, &|_| {
        force.store(true, Ordering::SeqCst);
        // Sans surveillance, personne n'arrête rien : l'essai échoue au lieu d'attendre toujours.
        let debut = Instant::now();
        while !banc.annulation.est_levee() && debut.elapsed() < Duration::from_secs(20) {
            thread::yield_now();
        }
        Ok(())
    });
    assert_eq!(
        bilan.erreurs,
        ["Il n'y a pas assez de place sur le disque."]
    );
    assert!(!trop_tot.get(), "100 % avant la fin");
    assert_eq!(banc.arrives(), BTreeMap::new());
}

/// Un fichier raté qu'un autre programme tient ne s'efface pas : son dossier, qui l'emporterait, reste avec lui et se dit ; les
/// autres arrivent.
#[test]
fn un_rate_qui_ne_s_efface_pas_n_arrete_pas_la_copie() {
    let refuser = |fichier: &fs::File| match fichier.metadata()?.len() {
        2 => Err(io::ErrorKind::Other.into()),
        _ => Ok(()),
    };
    // Raté par le disque, ou par l'hôte, qui coupe sa lecture.
    for par_l_hote in [false, true] {
        let mut banc = Banc::new();
        banc.pour_deplacer = true;
        for (nom, contenu) in [("d/x", "xx"), ("d/y", "y"), ("a", "xx"), ("b", "b")] {
            banc.fichier(nom, contenu);
        }
        banc.faux.par_blocs_de(1);
        if par_l_hote {
            for nom in ["/srv/d/x", "/srv/a"] {
                banc.faux.mentir_sur_la_taille(&banc.hote, nom, 3);
            }
        }
        let tenus = Tenus::default();
        let tenir = |_| tenus.prendre(&banc, &[r"d\x", "a"]);
        let bilan = match par_l_hote {
            true => banc.forcer_avec(&["d", "a", "b"], &GRANDE, &tenir, &|_| Ok(())),
            false => banc.forcer_avec(&["d", "a", "b"], &GRANDE, &tenir, &refuser),
        };
        assert_eq!(tenus.0.borrow().len(), 2);
        drop(tenus);
        let crees = [banc.arrivee().join("b")];
        assert_eq!(bilan.crees, crees, "{par_l_hote} : {bilan:?}");
        let dit = distant(&bilan);
        let mut manquants: Vec<_> = dit.manquants.iter().map(|m| &*m.chemin).collect();
        manquants.sort_unstable();
        assert_eq!(manquants, ["a", "d", "d/x"], "{bilan:?}");
        assert_eq!((dit.rates, dit.originaux.len()), (2, 1), "{bilan:?}");
        // Le dossier perdu ne se confond pas avec un élément.
        assert_eq!((dit.dossiers_rates, dit.incomplets), (1, 0), "{bilan:?}");
        let perdu = dit.manquants.iter().find(|m| &*m.chemin == "d").unwrap();
        let raison = perdu.raison_entiere();
        assert!(
            raison.starts_with("Tout le dossier manque : un"),
            "{raison}"
        );
    }
}

/// Lâché avant la fin, il s'efface, et son dossier arrive sans lui.
#[test]
fn un_rate_lache_a_temps_ne_retient_pas_son_dossier() {
    let banc = Banc::new();
    banc.fichier("d/x", "xx");
    // Le faux liste à l'envers : `a` se lit après.
    banc.fichier("d/a", "a");
    banc.faux.par_blocs_de(1);
    banc.faux.mentir_sur_la_taille(&banc.hote, "/srv/d/x", 3);
    let tenus = Tenus::default();
    let tenu = Cell::new(false);
    let bilan = banc.mener(&["d"], &GRANDE, &|_| {
        if en_cours(&banc).is_some_and(|contenu| contenu.join(r"d\a").exists()) {
            tenus.0.borrow_mut().clear();
        } else {
            tenus.prendre(&banc, &[r"d\x"]);
            tenu.set(tenu.get() || !tenus.0.borrow().is_empty());
        }
    });
    assert!(tenu.get());
    let attendu = [("d", None), (r"d\a", Some("a"))];
    assert_eq!(banc.arrives(), arbre(&attendu), "{bilan:?}");
    let dit = distant(&bilan);
    assert_eq!((dit.rates, dit.incomplets), (1, 1), "{bilan:?}");
}

/// Plusieurs éléments tenus par un autre programme : leurs attentes ont une seule borne.
#[test]
fn les_attentes_ne_s_additionnent_pas() {
    let banc = Banc::new();
    for nom in ["a", "b", "c"] {
        banc.fichier(nom, nom);
    }
    let tenus = Tenus::default();
    let bilan = banc.mener(&["a", "b", "c"], &GRANDE, &|_| {
        tenus.prendre(&banc, &["a", "b"]);
    });
    assert_eq!(tenus.0.borrow().len(), 2);
    drop(tenus);
    assert_eq!(bilan.crees, [banc.arrivee().join("c")], "{bilan:?}");
    assert_eq!(distant(&bilan).rates, 2);
    assert_eq!(banc.patience.restent(), 0, "la même pour tous");
}

/// Tient `noms` pendant la copie ; `lacher` dit lequel s'en va, après tant d'attentes.
fn attendre_des_tenus(
    noms: &[&'static str],
    lacher: impl Fn(usize) -> Option<&'static str> + 'static,
) -> (Banc, Bilan) {
    let mut banc = Banc::new();
    let tenus = Rc::new(Tenus::default());
    let (attentes, tenus_la) = (Cell::new(0), Rc::clone(&tenus));
    banc.patience = Patience::avec(3, 2, move || {
        attentes.set(attentes.get() + 1);
        if let Some(nom) = lacher(attentes.get()) {
            tenus_la.0.borrow_mut().remove(nom);
        }
    });
    for nom in noms {
        banc.fichier(nom, nom);
    }
    let vus = RefCell::new(HashSet::new());
    let bilan = banc.mener(noms, &GRANDE, &|_| {
        tenus.prendre(&banc, noms);
        vus.borrow_mut().extend(tenus.0.borrow().keys().cloned());
    });
    assert_eq!(vus.borrow().len(), noms.len(), "tous tenus");
    tenus.0.borrow_mut().clear();
    (banc, bilan)
}

/// Un antivirus tient chaque photo un moment : aucune ne prend sur l'attente des suivantes.
#[test]
fn une_attente_qui_aboutit_ne_coute_rien_aux_autres() {
    const NOMS: [&str; 5] = ["a", "b", "c", "d", "e"];
    // Chacune plus longtemps que ses attentes à elle.
    let (banc, bilan) = attendre_des_tenus(&NOMS, |n| (n % 4 == 0).then(|| NOMS[n / 4 - 1]));
    assert_eq!(bilan.crees.len(), NOMS.len(), "{bilan:?}");
    assert!(distant(&bilan).est_sans_defaut());
    assert_eq!(banc.patience.restent(), 3);
}

/// Trois fichiers tenus jusqu'au bout n'accusent pas un dossier qui accepte encore : le quatrième a son attente.
#[test]
fn trois_fichiers_tenus_ne_condamnent_pas_le_suivant() {
    // `a` : deux à lui, trois à tous ; puis deux pour `b`, et deux pour `c`.
    let (banc, bilan) = attendre_des_tenus(&["a", "b", "c", "d"], |n| {
        (n == 5 + 2 + 2 + 1).then_some("d")
    });
    assert_eq!(bilan.crees, [banc.arrivee().join("d")], "{bilan:?}");
}

/// Un élément bloqué a pris toute l'attente commune : le suivant a encore la sienne.
#[test]
fn chacun_garde_une_attente_a_lui() {
    let (banc, bilan) = attendre_des_tenus(&["a", "b", "c"], |n| match n {
        // `a` : deux à lui, trois à tous. Puis `b`, et `c` au dernier moment.
        6 => Some("b"),
        8 => Some("c"),
        _ => None,
    });
    let crees = ["b", "c"].map(|nom| banc.arrivee().join(nom));
    assert_eq!(bilan.crees, crees, "{bilan:?}");
    assert_eq!(banc.patience.restent(), 0);
}

/// Comme à la racine de `C:\`, où un compte ordinaire crée un dossier, et aucun fichier : dit avant le premier octet.
#[test]
fn un_dossier_qui_refuse_les_fichiers_se_dit_avant_le_premier_octet() {
    let banc = Banc::new();
    banc.fichier("a.jpg", "a");
    banc.fichier("d/b.jpg", "b");
    refuser_les_fichiers(&banc.arrivee());
    let bilan = banc.rapporter(&["a.jpg", "d"]);
    assert_eq!(
        bilan.erreurs,
        ["Windows a refusé d'écrire dans ce dossier."]
    );
    assert_eq!(banc.faux.octets_lus(), 0);
    assert_eq!(banc.arrives(), BTreeMap::new());
    // Un dossier seul y va.
    let bilan = banc.rapporter(&["d"]);
    assert_eq!(bilan.crees, [banc.arrivee().join("d")], "{bilan:?}");
}

/// Le dossier devient interdit pendant la copie : trois refus de suite suffisent, les suivants n'attendent plus, aucun ancien
/// de plus ne part à la corbeille, et chacun dit que sa copie n'est pas gardée.
#[test]
fn un_dossier_interdit_en_route_n_attend_pas_pour_chacun() {
    const NOMS: usize = 40;
    let mut banc = Banc::new();
    banc.si_pris = SiPris::Remplacer;
    let noms: Vec<String> = (0..NOMS).map(|n| format!("{n:02}.jpg")).collect();
    for nom in &noms {
        banc.fichier(nom, "neuve");
        banc.poser(nom, "ancienne");
    }
    let attentes = Rc::new(Cell::new(0));
    let compte = Rc::clone(&attentes);
    banc.patience = Patience::avec(600, 30, move || compte.set(compte.get() + 1));
    let interdit = Cell::new(false);
    let jetes = Cell::new(0);
    let corbeille = |demande| match demande {
        Demande::Corbeille { .. } => {
            jetes.set(jetes.get() + 1);
            banc.jeter(demande)
        }
        _ => Bilan::default(),
    };
    let rappel = |_| {
        if !interdit.get() && en_cours(&banc).is_some_and(|contenu| contenu.exists()) {
            refuser_les_fichiers(&banc.arrivee());
            interdit.set(true);
        }
    };
    let distants = noms
        .iter()
        .map(|nom| NomDistant::new(nom.as_str()).unwrap());
    let bilan = banc.mener_tout("/srv", distants.collect(), &GRANDE, &rappel, &corbeille);
    assert!(interdit.get());
    assert_eq!(attentes.get(), 600 + 3 * 30);
    assert_eq!(jetes.get(), 3);
    let dit = distant(&bilan);
    assert_eq!(dit.rates, NOMS, "{bilan:?}");
    for manquant in dit.manquants.iter() {
        assert!(
            manquant.raison.contains("sa copie n'est pas gardée"),
            "{manquant:?}"
        );
    }
}

/// F8 d'un téléphone vers un dossier qui devient interdit après la première photo : l'épreuve arrête les autres, et le lot des
/// originaux à effacer ne porte que celui de la photo arrivée.
#[test]
fn un_dossier_interdit_en_route_garde_les_originaux_du_lot() {
    const NOMS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];
    let mut banc = Banc::new();
    banc.hote = banc.faux.telephone("SERIE-1", "Essai");
    banc.pour_deplacer = true;
    banc.si_pris = SiPris::Remplacer;
    banc.patience = Patience::avec(0, 0, || {});
    for nom in NOMS {
        banc.fichier(nom, "neuve");
    }
    banc.poser("b", "ancienne");
    let corbeille = |demande| match demande {
        Demande::Corbeille { .. } => {
            refuser_les_fichiers(&banc.arrivee());
            banc.jeter(demande)
        }
        _ => Bilan::default(),
    };
    let bilan = banc.mener_avec(&NOMS, &corbeille);
    let fait = distant(&bilan);
    assert_eq!(fait.rates, 5, "{bilan:?}");
    let l = Loin {
        ici: tempfile::tempdir().unwrap(),
        faux: banc.faux.clone(),
        hote: banc.hote.clone(),
        annulation: Annulation::new(),
    };
    let bilan = l.distante(DemandeDistante::Supprimer {
        de: l.lieu("/srv"),
        noms: noms(&NOMS),
        quoi: recif_core::distant::AEffacer::Originaux {
            fichiers: fait.originaux.clone(),
            dossiers: Vec::new(),
        },
    });
    assert_eq!(distant(&bilan).supprimes, 1, "{bilan:?}");
    assert_eq!(l.dans("/srv"), NOMS[1..]);
}
