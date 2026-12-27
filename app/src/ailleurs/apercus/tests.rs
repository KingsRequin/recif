use std::sync::mpsc;

use recif_core::distant::{Hote, NomDistant};
use recif_distant::faux::Geste;
use recif_distant::{Annuaire, Faux};
use tempfile::TempDir;

use super::*;

struct Banc {
    faux: Faux,
    hote: Hote,
    session: Box<dyn Lointain>,
    ici: TempDir,
    cache: Cache,
}

fn jeton() -> Jeton {
    Jeton::new(Arc::default(), 0)
}

impl Banc {
    fn nouveau(max: u64) -> Self {
        let faux = Faux::default();
        let hote = faux.serveur("alpha");
        faux.dossier(&hote, "/srv");
        let ici = TempDir::new().unwrap();
        Self {
            session: faux.ouvrir(&hote, &jeton()).unwrap(),
            cache: Cache::dans(ici.path().join("apercus"), max),
            faux,
            hote,
            ici,
        }
    }

    fn lieu(&self, nom: &str) -> LieuDistant {
        let nom = NomDistant::new(nom).unwrap();
        LieuDistant {
            hote: self.hote.clone(),
            chemin: recif_distant::faux::chemin("/srv").joindre(&nom),
        }
    }

    fn poser(&self, nom: &str, taille: usize) {
        (self.faux).fichier(&self.hote, format!("/srv/{nom}"), vec![b'a'; taille]);
    }

    fn venir(&mut self, nom: &str) -> Result<Arc<Venu>, Rate> {
        let lieu = self.lieu(nom);
        let etat = self.faux.voir(&self.hote, format!("/srv/{nom}")).unwrap();
        (self.cache).faire_venir(&mut *self.session, &lieu, &etat, nom, false, &jeton())
    }

    /// Les fichiers que porte le dossier des aperçus.
    fn gardes(&self) -> usize {
        fichiers(&self.ici.path().join("apercus"))
    }
}

fn fichiers(dossier: &Path) -> usize {
    let elements = fs::read_dir(dossier).into_iter().flatten().flatten();
    let compte = |chemin: PathBuf| match chemin.is_dir() {
        true => fichiers(&chemin),
        false => usize::from(chemin.extension().is_none_or(|type_| type_ != "tenu")),
    };
    elements.map(|element| compte(element.path())).sum()
}

/// Effacé, ou raccourci, par un outil de nettoyage : il revient, au lieu d'un aperçu illisible.
#[test]
fn un_fichier_abime_ici_revient() {
    let mut b = Banc::nouveau(1000);
    b.poser("a", 4);
    let premier = b.venir("a").unwrap();
    fs::remove_file(&premier.chemin).unwrap();
    let second = b.venir("a").unwrap();
    assert!(second.chemin.exists());
    fs::write(&second.chemin, "a").unwrap();
    assert_eq!(fs::read(&b.venir("a").unwrap().chemin).unwrap().len(), 4);
    assert_eq!(b.faux.compte(Geste::Lire), 3);
}

/// Deux Récif du même nom, dont celui d'une fenêtre d'essai : le ménage de l'un laisse ce que l'autre montre.
#[test]
fn le_menage_laisse_ce_qu_un_autre_recif_tient() {
    let mut b = Banc::nouveau(1000);
    b.poser("a", 4);
    let montre = b.venir("a").unwrap();
    let autre = Cache::dans(b.ici.path().join("apercus"), 1000);
    autre.faire_le_menage();
    assert!(montre.chemin.exists());
    let premier = std::mem::replace(&mut b.cache, autre);
    let a_lui = b.venir("a").unwrap();
    assert_ne!(montre.chemin, a_lui.chemin);
    // Le premier s'arrête d'un coup, sans rien effacer.
    drop(premier);
    b.cache.faire_le_menage();
    assert!(!montre.chemin.exists() && a_lui.chemin.exists());
    assert_eq!(b.gardes(), 1);
}

/// Les plus anciens s'en vont, jamais celui qui se montre.
#[test]
fn le_cache_ne_deborde_pas() {
    let mut b = Banc::nouveau(100);
    for nom in ["a", "b", "c", "d"] {
        b.poser(nom, 40);
    }
    let a = b.venir("a").unwrap();
    drop(b.venir("b").unwrap());
    drop(b.venir("c").unwrap());
    assert!(a.chemin.exists(), "montré");
    assert_eq!(b.gardes(), 2);
    drop(b.venir("a").unwrap());
    assert_eq!(b.faux.compte(Geste::Lire), 3, "déjà là");
    drop(b.venir("b").unwrap());
    assert_eq!(b.faux.compte(Geste::Lire), 4, "il était parti");
    // Tout ce qui y est se montre : rien ne part.
    let b_montre = b.venir("b").unwrap();
    assert!(matches!(b.venir("d"), Err(Rate::Plein)));
    assert!(a.chemin.exists() && b_montre.chemin.exists());
    assert_eq!(b.gardes(), 2);
}

#[test]
fn ce_qui_change_revient_et_ce_qui_change_en_route_ne_reste_pas() {
    let mut b = Banc::nouveau(1000);
    b.poser("a", 4);
    let avant = b.venir("a").unwrap();
    b.poser("a", 5);
    let apres = b.venir("a").unwrap();
    assert_ne!(avant.chemin, apres.chemin);
    assert_eq!(fs::read(&apres.chemin).unwrap().len(), 5);

    b.poser("b", 4);
    let hote = b.hote.clone();
    (b.faux).pendant(&b.hote, Geste::Lire, move |faux| {
        faux.fichier(&hote, "/srv/b", vec![b'a'; 9]);
    });
    assert!(matches!(b.venir("b"), Err(Rate::LaBas(Panne::AChange))));
    b.poser("c", 4);
    b.faux.mentir_sur_la_taille(&b.hote, "/srv/c", 8);
    assert!(b.venir("c").is_err());
    assert_eq!(b.gardes(), 2);
}

/// Un hôte peut dire une petite taille, et donner sans fin.
#[test]
fn un_menteur_ne_remplit_pas_le_disque() {
    let mut b = Banc::nouveau(1000);
    b.poser("a", 4 << 20);
    b.faux.par_blocs_de(10);
    b.faux.mentir_sur_la_taille(&b.hote, "/srv/a", 100);
    assert!(b.venir("a").is_err());
    assert!(b.faux.octets_lus() <= 101, "{}", b.faux.octets_lus());
    assert_eq!(b.gardes(), 0);
}

/// Ce qui n'est pas à lui dans son dossier y reste, et une lecture en route ne laisse rien après la fermeture.
#[test]
fn vider_n_efface_que_le_sien() {
    let mut b = Banc::nouveau(1000);
    let racine = b.ici.path().join("apercus");
    fs::create_dir_all(racine.join("7")).unwrap();
    fs::write(racine.join("7").join("reste"), "").unwrap();
    fs::create_dir(racine.join("a moi")).unwrap();
    b.poser("a", 4);
    let tenu = b.venir("a").unwrap();
    b.cache.faire_le_menage();
    assert!(!racine.join("7").exists(), "d'un lancement d'avant");
    assert!(tenu.chemin.exists() && racine.join("a moi").exists());

    b.poser("b", 4);
    let (envoi, vide) = mpsc::channel();
    let cache = b.cache.clone();
    b.faux.pendant(&b.hote, Geste::Lire, move |_| {
        cache.vider();
        envoi.send(()).unwrap();
    });
    assert!(b.venir("b").is_err());
    vide.recv().unwrap();
    assert_eq!(b.gardes(), 0);
    assert!(racine.join("a moi").exists());
}

/// Déjà là, le dossier se vérifie comme un neuf : un lien mènerait les aperçus chez un autre.
#[test]
fn un_dossier_deja_la_se_verifie() {
    let mut b = Banc::nouveau(100);
    let cible = b.ici.path().join("chez un autre");
    fs::create_dir(&cible).unwrap();
    recif_sys::essais::jonction(&b.ici.path().join("apercus"), &cible);
    b.poser("a.txt", 3);
    let venu = b.venir("a.txt");
    assert!(matches!(venu, Err(Rate::Ici(_))), "{venu:?}");
    assert_eq!(fs::read_dir(&cible).unwrap().count(), 0);
}

/// Une fenêtre revient pendant l'attente : ce qu'elle fait venir, puis quitte, reste.
#[test]
fn lacher_ne_prend_que_ce_qui_etait_la() {
    let mut b = Banc::nouveau(100);
    for nom in ["a.txt", "b.txt"] {
        b.poser(nom, 3);
    }
    let tenu = std::cell::Cell::new(Some(b.venir("a.txt").unwrap()));
    let tours = std::cell::Cell::new(0);
    let cache = b.cache.clone();
    let b = std::cell::RefCell::new(b);
    cache.lacher_en_attendant(|| {
        tours.set(tours.get() + 1);
        match tours.get() {
            1 => drop(b.borrow_mut().venir("b.txt").unwrap()),
            2 => drop(tenu.take()),
            _ => {}
        }
    });
    assert_eq!((b.borrow().gardes(), tours.get()), (1, 2));
}

/// Les fenêtres se cachent pendant qu'un lecteur tient encore un fichier : il s'efface dès que ce lecteur le lâche.
#[test]
fn ce_qu_un_lecteur_lache_en_retard_s_efface_aussi() {
    let mut b = Banc::nouveau(100);
    b.poser("a.txt", 3);
    let tenu = std::cell::Cell::new(Some(b.venir("a.txt").unwrap()));
    let tours = std::cell::Cell::new(0);
    b.cache.lacher_en_attendant(|| {
        tours.set(tours.get() + 1);
        if tours.get() == 3 {
            tenu.take();
        }
    });
    assert_eq!((b.gardes(), tours.get()), (0, 3));
}
