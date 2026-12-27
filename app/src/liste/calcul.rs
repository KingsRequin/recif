//! Les calculs de la liste qui ne touchent ni à Slint ni au disque : la clé d'un fichier, ce que
//! Windows doit en dessiner, le message à la place des lignes, et l'application des changements du
//! dossier surveillé. La place des éléments est dans `recif_core::grille`.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::ffi::{OsStr, OsString};
use std::hash::{Hash, Hasher};

use recif_core::entree::{Entree, nom_seul};
use recif_core::famille::{Famille as FamilleCore, famille_de};
use recif_core::pages::ImageDeJeu;
use recif_sys::images::GenreImage;
use recif_sys::surveillance::Changement;

use crate::caches;
use crate::panneau::{Etat, Panneau};

/// Les programmes qui portent leur propre icône.
const PROGRAMMES: [&str; 4] = ["exe", "lnk", "url", "msi"];

/// L'extension d'un nom, en minuscules ; `None` sans extension.
pub fn extension(nom: &OsStr) -> Option<String> {
    let nom = nom_seul(nom).to_string_lossy();
    let (_, extension) = nom.rsplit_once('.')?;
    (!extension.is_empty()).then(|| extension.to_lowercase())
}

/// Ce que Windows doit dessiner pour l'élément `nom` : la vignette d'une image ou d'une vidéo,
/// l'icône d'un programme ; rien pour le reste, qui garde son pictogramme.
pub fn genre_image(nom: &OsStr, est_dossier: bool) -> Option<GenreImage> {
    if est_dossier {
        return None;
    }
    match famille_de(&nom_seul(nom).to_string_lossy(), false) {
        FamilleCore::Image | FamilleCore::Video => Some(GenreImage::Vignette),
        _ => extension(nom)
            .filter(|e| PROGRAMMES.contains(&e.as_str()))
            .map(|_| GenreImage::IconeProgramme),
    }
}

/// La clé d'un fichier pour ses images : son chemin et sa version (date et
/// taille). Un fichier modifié change de clé, et son image se refait. La taille d'un dossier, qui arrive après
/// lui, n'en est pas : elle ne le fait pas recompter.
/// `dossier` est l'empreinte du dossier ([`empreinte_du_dossier`]), calculée une fois.
pub fn cle(dossier: u64, entree: &Entree) -> u64 {
    let mut h = DefaultHasher::new();
    dossier.hash(&mut h);
    entree.nom.hash(&mut h);
    entree.modifie_ms.hash(&mut h);
    if !entree.est_dossier {
        entree.taille.hash(&mut h);
    }
    h.finish()
}

/// La clé du fichier d'une image d'un jeu, qui n'est pas un élément de la liste : son chemin seul.
pub fn cle_du_fichier(image: &ImageDeJeu) -> u64 {
    let mut h = DefaultHasher::new();
    image.hash(&mut h);
    h.finish()
}

/// La clé du compte d'un dossier : avec ou sans ses éléments cachés, ce n'est pas le même.
pub fn cle_du_compte(dossier: u64, entree: &Entree) -> u64 {
    cle(dossier, entree) ^ u64::from(caches::montres())
}

/// La clé de l'autre compte du même dossier : sans ses éléments cachés, ou avec.
pub fn cle_de_l_autre_compte(cle: u64) -> u64 {
    cle ^ 1
}

/// L'empreinte d'un dossier, mêlée à la clé de chacun de ses fichiers : un chemin se hache par
/// composants, trop cher pour chaque ligne à chaque image.
pub fn empreinte_du_dossier(dossier: &(impl Hash + ?Sized)) -> u64 {
    let mut h = DefaultHasher::new();
    dossier.hash(&mut h);
    h.finish()
}

const PAGE_VIDE: &str = "Cette page est vide. Pour y ajouter un dossier ou un fichier : clic droit, \
                         « Ajouter à une page », ou glisser sur la page dans la barre latérale.";

/// Ce qui se dit à la place des lignes : l'erreur de lecture, un dossier vide, une recherche
/// sans résultat ; rien pendant la lecture, ni avant la fin de la recherche. Un lieu distant dit aussi où il en est.
pub fn message(panneau: &Panneau) -> String {
    if let Some(erreur) = panneau.erreur_montree() {
        return erreur.to_string();
    }
    let partout = panneau.en_partout();
    let page = panneau.montre_une_page();
    if !panneau.contenu().entrees().is_empty() {
        return String::new();
    }
    // Rien n'a été lu : une recherche n'a rien à en dire. Une liste gardée malgré la panne, elle, se cherche.
    if let Some(message) = panneau.message_d_ailleurs() {
        return message;
    }
    if panneau.cherche_encore() || !partout && panneau.lit_encore() {
        return String::new();
    }
    let message = match panneau.resultats() {
        Some(r) if partout && !r.demande() => "Tape un nom, ou choisis un filtre",
        Some(r) if partout && r.sans().is_some() => "Partout ne cherche qu'avec Everything",
        // Un échec n'a rien trouvé, sans dire qu'il n'y a rien ; un parcours arrêté en route non plus.
        Some(r) if partout && r.etat() == Etat::Finie => "Aucun résultat",
        Some(r) if matches!(r.etat(), Etat::Echouee(_)) => "La recherche n'a pas abouti",
        Some(_) if partout => "",
        Some(r) if r.parcouru().is_some_and(|p| p.arret.is_some()) => {
            "Aucun résultat parmi les éléments regardés"
        }
        Some(r) if r.demande() && page => "Aucun résultat dans cette page",
        Some(r) if r.demande() && panneau.montre_la_corbeille() => {
            "Aucun résultat dans la corbeille"
        }
        Some(r) if r.demande() && panneau.montre_les_recents() => "Aucun résultat dans les Récents",
        Some(r) if r.demande() => "Aucun résultat dans ce dossier",
        _ if panneau.a_plat() => "Aucun fichier, sous-dossiers compris",
        _ if panneau.montre_les_jeux() => panneau.message_des_jeux(),
        _ if panneau.montre_la_corbeille() => panneau.message_de_la_corbeille(),
        _ if panneau.montre_les_recents() => panneau.message_des_recents(),
        _ if page => PAGE_VIDE,
        _ => "Ce dossier est vide",
    };
    message.to_owned()
}

/// Applique au dossier les changements signalés par sa surveillance. `lire` rend l'entrée d'un
/// nom tel que le disque la montre maintenant (`None` : absent, ou caché de la liste). Vrai s'il
/// faut tout relire ; la liste n'est pas retriée (les entrées lues s'ajoutent à la fin).
///
/// Seul l'état final de chaque nom compte : un fichier créé puis supprimé dans la même salve ne
/// se lit pas. Chaque nom est lu une fois au plus, et la liste n'est parcourue qu'une fois.
///
/// `ReadDirectoryChangesW` peut signaler un fichier sous son nom court (8.3), quand la liste le
/// connaît sous son nom long : l'entrée lue porte le nom long, et elle remplace la ligne de ce
/// nom. Un nom court qui disparaît ne se retrouve pas dans la liste : tout se relit.
pub fn appliquer(
    entrees: &mut Vec<Entree>,
    changements: Vec<Changement>,
    lire: impl Fn(&OsStr) -> Option<Entree>,
) -> bool {
    // Par nom touché : vrai s'il est là après les changements (à relire), faux s'il est parti.
    let mut touches: HashMap<OsString, bool> = HashMap::new();
    for changement in changements {
        match changement {
            Changement::ARelire | Changement::Deplace(_) => return true,
            Changement::Ajoute(nom) | Changement::Modifie(nom) => {
                touches.insert(nom, true);
            }
            Changement::Supprime(nom) => {
                touches.insert(nom, false);
            }
            Changement::Renomme { ancien, nouveau } => {
                touches.insert(ancien, false);
                touches.insert(nouveau, true);
            }
        }
    }
    if touches.is_empty() {
        return false;
    }
    // Les entrées d'abord : leur nom peut différer du nom signalé (nom court).
    let mut lues: HashMap<OsString, Entree> = HashMap::new();
    for (nom, _) in touches.iter().filter(|(_, present)| **present) {
        if let Some(entree) = lire(nom) {
            lues.insert(entree.nom.clone(), entree);
        }
    }
    // Un nom parti que la liste ne connaît pas : rien à retirer, sauf s'il a la forme du nom
    // court d'une de ses lignes (ces noms sont rares : la recherche reste courte).
    let court_perdu = touches.iter().any(|(nom, present)| {
        !present
            && est_nom_court(&nom_seul(nom).to_string_lossy())
            && !entrees.iter().any(|e| &e.nom == nom)
    });
    if court_perdu {
        return true;
    }
    entrees.retain(|e| !touches.contains_key(&e.nom) && !lues.contains_key(&e.nom));
    entrees.extend(lues.into_values());
    false
}

/// `nom` a-t-il la forme d'un nom court 8.3 fabriqué par Windows (`NOUVEA~1.TXT`) : une base de
/// 8 caractères au plus où un « ~ » est suivi d'au moins un chiffre, une extension de 3 au plus,
/// aucune minuscule ? Les fichiers temporaires d'Office (`~$Rapport.docx`, `~WRD0000.tmp`) n'en
/// sont pas.
pub fn est_nom_court(nom: &str) -> bool {
    let (base, extension) = nom.split_once('.').unwrap_or((nom, ""));
    let tilde_puis_chiffre = base
        .split('~')
        .skip(1)
        .any(|apres| apres.starts_with(|c: char| c.is_ascii_digit()));
    tilde_puis_chiffre
        && base.chars().count() <= 8
        && extension.chars().count() <= 3
        && !extension.contains('.')
        && !nom.chars().any(char::is_lowercase)
}

#[cfg(test)]
mod tests {
    use recif_core::requete::{Portee, Recherche};

    use super::*;

    fn entree(nom: &str, taille: u64) -> Entree {
        Entree {
            nom: nom.into(),
            taille,
            ..Entree::default()
        }
    }

    fn noms(entrees: &[Entree]) -> Vec<&str> {
        entrees.iter().map(|e| e.nom.to_str().unwrap()).collect()
    }

    /// Le disque tel qu'il est après les changements : chaque nom lu a 7 octets.
    fn disque(nom: &OsStr) -> Option<Entree> {
        Some(entree(nom.to_str().unwrap(), 7))
    }

    #[test]
    fn ajoute_insere_l_entree_lue() {
        let mut entrees = vec![entree("a.txt", 1)];
        let relire = appliquer(
            &mut entrees,
            vec![Changement::Ajoute("b.txt".into())],
            disque,
        );
        assert!(!relire);
        assert_eq!(noms(&entrees), ["a.txt", "b.txt"]);
        assert_eq!(entrees[1].taille, 7);
    }

    #[test]
    fn supprime_retire_l_entree() {
        let mut entrees = vec![entree("a.txt", 1), entree("b.txt", 1)];
        let relire = appliquer(
            &mut entrees,
            vec![Changement::Supprime("a.txt".into())],
            |_| None,
        );
        assert!(!relire);
        assert_eq!(noms(&entrees), ["b.txt"]);
    }

    #[test]
    fn renomme_change_le_nom() {
        let mut entrees = vec![entree("a.txt", 1), entree("b.txt", 1)];
        let relire = appliquer(
            &mut entrees,
            vec![Changement::Renomme {
                ancien: "a.txt".into(),
                nouveau: "c.txt".into(),
            }],
            disque,
        );
        assert!(!relire);
        let mut vus = noms(&entrees);
        vus.sort_unstable();
        assert_eq!(vus, ["b.txt", "c.txt"]);
    }

    #[test]
    fn modifie_relit_l_entree() {
        let mut entrees = vec![entree("a.txt", 1), entree("b.txt", 1)];
        appliquer(
            &mut entrees,
            vec![Changement::Modifie("b.txt".into())],
            disque,
        );
        let b = entrees.iter().find(|e| e.nom == "b.txt").expect("b.txt");
        assert_eq!(b.taille, 7);
        assert_eq!(entrees.len(), 2);
    }

    #[test]
    fn a_relire_rend_vrai() {
        let mut entrees = vec![entree("a.txt", 1)];
        let relire = appliquer(
            &mut entrees,
            vec![Changement::Ajoute("b.txt".into()), Changement::ARelire],
            disque,
        );
        assert!(relire);
    }

    #[test]
    fn ajoute_d_un_nom_present_sans_doublon() {
        let mut entrees = vec![entree("a.txt", 1)];
        appliquer(
            &mut entrees,
            vec![
                Changement::Ajoute("a.txt".into()),
                Changement::Ajoute("a.txt".into()),
            ],
            disque,
        );
        assert_eq!(noms(&entrees), ["a.txt"]);
        assert_eq!(entrees[0].taille, 7, "l'entrée relue remplace l'ancienne");
    }

    #[test]
    fn suite_de_changements_sur_un_meme_nom() {
        // Créé puis supprimé dans la même fenêtre : rien n'apparaît, et rien n'est lu.
        let mut entrees = vec![entree("a.txt", 1)];
        appliquer(
            &mut entrees,
            vec![
                Changement::Ajoute("tmp".into()),
                Changement::Supprime("tmp".into()),
            ],
            |nom| panic!("{nom:?} ne devrait pas être lu"),
        );
        assert_eq!(noms(&entrees), ["a.txt"]);
        // Supprimé puis recréé : il est là, relu.
        appliquer(
            &mut entrees,
            vec![
                Changement::Supprime("a.txt".into()),
                Changement::Ajoute("a.txt".into()),
            ],
            disque,
        );
        assert_eq!(noms(&entrees), ["a.txt"]);
        assert_eq!(entrees[0].taille, 7);
        // Ajouté mais déjà disparu (ou caché) quand on le lit : rien n'apparaît.
        appliquer(&mut entrees, vec![Changement::Ajoute("x".into())], |_| None);
        assert_eq!(noms(&entrees), ["a.txt"]);
    }

    #[test]
    fn messages_a_la_place_des_lignes_sans_point_final() {
        // Comme « Ce dossier n'existe plus » : des étiquettes, pas des phrases.
        let (envoi, reponses) = std::sync::mpsc::channel();
        let mut p = Panneau::new(std::sync::Arc::new(move |lecture| {
            envoi.send(lecture).unwrap();
        }));
        assert_eq!(message(&p), "Ce dossier est vide");
        p.ouvrir_recherche();
        assert_eq!(message(&p), "Ce dossier est vide", "recherche vide");
        p.filtrer("x");
        assert_eq!(message(&p), "", "les sous-dossiers se cherchent encore");
        // Un étage, puis le dernier.
        for _ in 0..2 {
            p.recevoir(reponses.recv().unwrap());
        }
        assert_eq!(message(&p), "Aucun résultat dans ce dossier");
        p.erreur = Some(recif_sys::liste::ErreurListe::Introuvable);
        assert_eq!(message(&p), "Ce dossier n'existe plus");
        // « Partout » n'est pas ce dossier.
        let partout = |texte: &str| Recherche {
            texte: texte.to_owned(),
            portee: Portee::Partout,
            ..Recherche::default()
        };
        p.chercher(partout(""));
        assert_eq!(message(&p), "Tape un nom, ou choisis un filtre");
        p.chercher(partout("x"));
        assert_eq!(message(&p), "");
        // Un étage, puis le dernier.
        for _ in 0..2 {
            p.recevoir(reponses.recv().unwrap());
        }
        assert_eq!(message(&p), "Aucun résultat");
    }

    /// Sans Everything, une liste vide ne dit « aucun résultat » que si tout a été regardé.
    #[test]
    fn une_liste_vide_ne_dit_pas_plus_que_ce_qui_a_ete_cherche() {
        use crate::exterieur::{self, Exterieur, Fictif};
        use crate::ouvriers::parcours::{Arret, BilanDuParcours};
        use crate::ouvriers::recherche::{Echec, Sans};
        use recif_core::requete::Endroit;
        let fictif = std::rc::Rc::new(Fictif::default());
        fictif.retenir_les_recherches.set(true);
        exterieur::poser(Exterieur::Fictif(fictif.clone()));
        let (envoi, reponses) = std::sync::mpsc::channel();
        let mut p = Panneau::new(std::sync::Arc::new(move |lecture| {
            envoi.send(lecture).unwrap();
        }));
        let repondre = |p: &mut Panneau, texte: &str, portee, suite: &dyn Fn(&_)| {
            p.chercher(Recherche {
                texte: texte.to_owned(),
                portee,
                ..Recherche::default()
            });
            let demande = fictif.recherches.borrow_mut().pop().expect("une demande");
            demande.sans(Sans::EnChargement);
            suite(&demande);
            while let Ok(lecture) = reponses.try_recv() {
                p.recevoir(lecture);
            }
            message(p)
        };
        let fini = |arret| BilanDuParcours {
            arret,
            ..BilanDuParcours::default()
        };
        let regardes = Some(Arret::Regardes(100_000));
        type Retenue = crate::exterieur::RechercheRetenue;
        let ici = Portee::Ici;
        let vu = repondre(&mut p, "a", ici, &|_: &Retenue| {});
        assert_eq!(vu, "", "le parcours continue");
        let vu = repondre(&mut p, "b", ici, &|r: &Retenue| r.parcouru(fini(None)));
        assert_eq!(vu, "Aucun résultat dans ce dossier");
        let vu = repondre(&mut p, "c", ici, &|r: &Retenue| r.parcouru(fini(regardes)));
        assert_eq!(vu, "Aucun résultat parmi les éléments regardés");
        let vu = repondre(&mut p, "d", ici, &|r: &Retenue| r.echouer(Echec::Dossier));
        assert_eq!(vu, "La recherche n'a pas abouti");
        let vu = repondre(&mut p, "e", Portee::Partout, &|_: &Retenue| {});
        assert_eq!(vu, "Partout ne cherche qu'avec Everything");
        p.actualiser();
        let demande = fictif.recherches.borrow_mut().pop().expect("une demande");
        demande.rendre(Endroit::Courant, 0, Vec::new(), false);
        demande.echouer(Echec::Interne);
        while p.cherche_encore() {
            p.recevoir(reponses.recv().unwrap());
        }
        assert_eq!(message(&p), "La recherche n'a pas abouti");
    }

    #[test]
    fn renomme_vers_un_nom_existant_ne_laisse_qu_une_ligne() {
        // « a.txt » renommé en « b.txt », qui existait (remplacé) : une seule ligne, relue.
        let mut entrees = vec![entree("a.txt", 1), entree("b.txt", 1)];
        let relire = appliquer(
            &mut entrees,
            vec![Changement::Renomme {
                ancien: "a.txt".into(),
                nouveau: "b.txt".into(),
            }],
            disque,
        );
        assert!(!relire);
        assert_eq!(noms(&entrees), ["b.txt"]);
        assert_eq!(entrees[0].taille, 7);
    }

    #[test]
    fn supprime_d_un_nom_absent_ne_change_rien() {
        let mut entrees = vec![entree("a.txt", 1)];
        let relire = appliquer(
            &mut entrees,
            vec![Changement::Supprime("b.txt".into())],
            |_| None,
        );
        assert!(!relire);
        assert_eq!(noms(&entrees), ["a.txt"]);
    }

    /// Le disque où « NOUVEA~1.TXT » est le nom court de « Nouveau document.txt » : la lecture
    /// rend toujours le nom long.
    fn disque_8_3(nom: &OsStr) -> Option<Entree> {
        let long = match nom.to_str().unwrap() {
            "NOUVEA~1.TXT" => "Nouveau document.txt",
            autre => autre,
        };
        Some(entree(long, 7))
    }

    #[test]
    fn nom_court_signale_relu_sous_son_nom_long_sans_doublon() {
        // ReadDirectoryChangesW peut signaler le nom court ; la lecture rend le nom long, déjà
        // dans la liste : il la remplace au lieu de s'y ajouter.
        for changement in [
            Changement::Ajoute("NOUVEA~1.TXT".into()),
            Changement::Modifie("NOUVEA~1.TXT".into()),
        ] {
            let mut entrees = vec![entree("a.txt", 1), entree("Nouveau document.txt", 1)];
            let relire = appliquer(&mut entrees, vec![changement.clone()], disque_8_3);
            assert!(!relire, "{changement:?}");
            let mut vus = noms(&entrees);
            vus.sort_unstable();
            assert_eq!(vus, ["Nouveau document.txt", "a.txt"], "{changement:?}");
            let relu = entrees.iter().find(|e| e.nom == "Nouveau document.txt");
            assert_eq!(relu.map(|e| e.taille), Some(7), "{changement:?}");
        }
    }

    #[test]
    fn nom_court_disparu_introuvable_relit_tout() {
        // Supprimé ou renommé sous son nom court : la liste ne le connaît que par son nom long,
        // la ligne resterait ; le dossier se relit.
        for changement in [
            Changement::Supprime("NOUVEA~1.TXT".into()),
            Changement::Renomme {
                ancien: "NOUVEA~1.TXT".into(),
                nouveau: "Rapport.txt".into(),
            },
        ] {
            let mut entrees = vec![entree("Nouveau document.txt", 1)];
            assert!(
                appliquer(&mut entrees, vec![changement.clone()], disque_8_3),
                "{changement:?}"
            );
        }
        // Un nom présent qui porte un « ~ » se retire comme un autre.
        let mut entrees = vec![entree("copie~1.txt", 1), entree("b.txt", 1)];
        let relire = appliquer(
            &mut entrees,
            vec![Changement::Supprime("copie~1.txt".into())],
            |_| None,
        );
        assert!(!relire);
        assert_eq!(noms(&entrees), ["b.txt"]);
    }

    #[test]
    fn forme_d_un_nom_court() {
        for nom in [
            "NOUVEA~1.TXT",
            "PROGRA~1",
            "AB12~10.HTM",
            "~1",
            "RAPPOR~1.D",
        ] {
            assert!(est_nom_court(nom), "{nom}");
        }
        for nom in [
            "~$Rapport.docx", // fichier de verrou d'Office
            "~WRD0000.tmp",   // fichiers temporaires de Word
            "~WRL0001.tmp",
            "a~1.txt",       // minuscule
            "NOUVEAU~1.TXT", // base de 9 caractères
            "NOUVEA~1.TEXT", // extension de 4
            "NOUVEA~.TXT",   // pas de chiffre après le « ~ »
            "NOUVEAU.TXT",   // pas de « ~ »
            "A.B~1.TXT",     // deux points
            "~$RAPPOR.DOC",  // « ~ » suivi d'autre chose qu'un chiffre
        ] {
            assert!(!est_nom_court(nom), "{nom}");
        }
    }

    #[test]
    fn fichier_temporaire_d_office_disparu_ne_relit_pas() {
        // Ctrl+S dans Word crée puis supprime ces fichiers, cachés donc jamais listés : le
        // dossier ne doit pas se relire à chaque enregistrement.
        for nom in ["~$Rapport.docx", "~WRD0000.tmp", "~WRL0001.tmp"] {
            let mut entrees = vec![entree("Rapport.docx", 1)];
            let relire = appliquer(&mut entrees, vec![Changement::Supprime(nom.into())], |_| {
                None
            });
            assert!(!relire, "{nom}");
            assert_eq!(noms(&entrees), ["Rapport.docx"]);
        }
    }
}
