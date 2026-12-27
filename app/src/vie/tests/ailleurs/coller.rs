//! Le presse-papiers entre ce PC et un lieu distant : ce qui se copie, ce qui se déplace, et tout ce qui se refuse.

use std::fs;

use recif_core::distant::{Alias, Genre, NomDistant, Panne, Poses, Serie};
use recif_sys::donnees::{ErreurPressePapiers, Fichiers};

use super::rapporter::{Copie, contient, tout};
use super::*;
use crate::ailleurs::meme_hote::oublier_les_serveurs;

const DEUX: CoteUi = CoteUi::Second;

impl Copie {
    /// Ctrl et cette lettre, jusqu'à la fin de ce qu'elle lance.
    pub(super) fn ctrl(&self, lettre: &str) {
        self.e.texte(lettre, true, false);
        self.tourner();
    }

    fn a_gauche(&self) {
        self.e.geste(|p| p.invoke_prendre(UN));
    }

    pub(super) fn a_droite(&self) {
        self.e.geste(|p| p.invoke_prendre(DEUX));
    }

    /// Le panneau de gauche va dans ce dossier d'« alpha ».
    fn aller_la_bas(&self, chemin: &str) {
        self.a_gauche();
        aller(
            self.e.numero,
            Lieu::ailleurs(app().avec(CheminDistant::new(chemin).unwrap())),
        );
        self.e.tourner();
    }

    /// Un autre programme pose ces fichiers.
    pub(super) fn copier_ailleurs(&self, chemins: Vec<PathBuf>, coupes: bool) {
        self.e.fictif.poses.replace(None);
        self.e.fictif.presse_papiers.replace(Some(Fichiers {
            chemins,
            coupes,
            d_ailleurs: true,
        }));
    }

    /// Un autre programme, ou un Récif d'avant, écrit ce format.
    fn ecrire_les_poses(&self, octets: Vec<u8>) {
        self.e.fictif.presse_papiers.replace(None);
        self.e.fictif.poses.replace(Some(octets));
    }

    pub(super) fn coupees(&self) -> Vec<String> {
        let lignes = lignes_de(self.e.numero, Cote::Premier).into_iter();
        lignes
            .filter(|l| l.coupee)
            .map(|l| l.nom.to_string())
            .collect()
    }

    /// Rien n'est arrivé ni parti, et la barre d'état dit pourquoi.
    #[track_caller]
    fn refuse(&self, avant: &[String], attendu: &str) {
        let passager = self.passager();
        assert!(passager.contains(attendu), "{attendu} : {}", self.dits());
        assert_eq!(self.question(), None);
        assert_eq!(self.chez(), avant);
        assert!(!self.occupe());
    }
}

fn poses(de: LieuDistant, noms: &[&str], coupes: bool) -> Poses {
    Poses {
        de,
        elements: (noms.iter())
            .map(|nom| (NomDistant::new(*nom).unwrap(), Genre::Fichier))
            .collect(),
        incomplets: false,
        coupes,
    }
}

#[test]
fn ctrl_c_la_bas_puis_ctrl_v_ici_rapporte() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.tout_choisir();
    c.ctrl("c");
    assert_eq!(c.passager(), "2 éléments copiés.");
    assert!(
        c.e.fictif.presse_papiers.borrow().is_none(),
        "aucun fichier"
    );
    assert!(c.e.fictif.texte.borrow().is_none(), "aucun texte");
    c.rien_n_est_parti();
    c.a_droite();
    c.ctrl("v");
    assert_eq!(c.arrives(), tout(), "{}", c.dits());
    assert_eq!(c.chez(), avant);
    // Copié, il se colle encore : les noms sont pris, cela se demande.
    c.ctrl("v");
    assert!(c.question().is_some());
    c.repondre("Annuler");
}

/// Coupé puis collé sur ce PC : une copie vérifiée, et un bouton pour effacer les originaux. Rien d'autre ne les efface.
#[test]
fn ctrl_x_la_bas_puis_ctrl_v_ici_garde_les_originaux() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.tout_choisir();
    c.ctrl("x");
    assert_eq!(c.coupees(), NOMS);
    c.a_droite();
    c.ctrl("v");
    assert_eq!(c.arrives(), tout(), "{}", c.dits());
    assert_eq!(c.chez(), avant, "les originaux sont là");
    assert!(c.coupees().is_empty());
    assert!(
        c.e.fictif.poses.borrow().is_none(),
        "rien à coller deux fois"
    );
    c.proposer_les_originaux("Supprimer les 2 originaux…");
    c.repondre("Supprimer définitivement");
    assert!(!c.a("/srv/app/Cargo.toml"));
}

/// Une coupe dont la copie ne se fait pas en entier reste coupée, et l'original ne bouge pas.
#[test]
fn une_coupe_qui_rate_ne_perd_rien() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.e.choisir(FICHIER);
    c.ctrl("x");
    c.a_droite();
    (c.e.fictif.lieux).fermer(&app().hote, Some(Panne::Injoignable));
    c.ctrl("v");
    assert!(c.arrives().is_empty());
    assert_eq!(c.chez(), avant);
    assert_eq!(c.coupees(), ["Cargo.toml"]);
    (c.e.fictif.lieux).fermer(&app().hote, None);
    c.ctrl("v");
    assert_eq!(
        c.arrives(),
        contient([("Cargo.toml", "abc")]),
        "{}",
        c.dits()
    );
}

/// Dans le même lieu, couper déplace et copier se refuse.
#[test]
fn dans_le_meme_lieu_couper_deplace_et_copier_se_refuse() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.e.choisir(FICHIER);
    c.ctrl("c");
    c.ctrl("v");
    c.refuse(&avant, "ne copie rien chez lui");
    c.aller_la_bas("/srv/app/src");
    c.ctrl("v");
    c.refuse(&avant, "ne copie rien chez lui");

    c.aller_la_bas("/srv/app");
    c.e.choisir(FICHIER);
    c.ctrl("x");
    c.ctrl("v");
    c.refuse(&avant, "déjà dans ce dossier");
    assert_eq!(c.coupees(), ["Cargo.toml"]);
    c.aller_la_bas("/srv/app/src");
    c.ctrl("v");
    assert!(c.a("/srv/app/src/Cargo.toml") && !c.a("/srv/app/Cargo.toml"));
    assert!(c.e.fictif.poses.borrow().is_none());
    // Sur place, Ctrl+Z le ramène.
    c.ctrl_z();
    assert_eq!(c.chez(), avant, "{}", c.dits());
}

/// Un dossier ne se déplace pas dans lui-même, ni un fichier là où son nom est pris.
#[test]
fn un_collage_sur_place_n_ecrase_rien() {
    let c = Copie::nouvelle();
    let hote = app().hote;
    (c.e.fictif.lieux).fichier(&hote, "/srv/app/src/Cargo.toml", "l'autre");
    let avant = c.chez();
    c.e.choisir(FICHIER);
    c.ctrl("x");
    c.aller_la_bas("/srv/app/src");
    c.ctrl("v");
    assert_eq!(c.chez(), avant, "{}", c.dits());
    assert_eq!(c.contenu("/srv/app/src/Cargo.toml"), "l'autre");
    c.aller_la_bas("/srv/app");
    assert_eq!(c.coupees(), ["Cargo.toml"]);
    c.e.choisir(DOSSIER);
    c.ctrl("x");
    c.aller_la_bas("/srv/app/src");
    c.ctrl("v");
    assert_eq!(c.chez(), avant, "{}", c.dits());
}

#[test]
fn d_un_lieu_distant_a_un_autre_rien_ne_se_colle() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    let beta = lieu(c.e.fictif.lieux.serveur("beta"), "/root");
    let chez_beta = c.e.fictif.lieux.tout(&beta.hote).len();
    for lettre in ["c", "x"] {
        c.aller_la_bas("/srv/app");
        c.e.choisir(FICHIER);
        c.ctrl(lettre);
        aller(c.e.numero, Lieu::ailleurs(beta.clone()));
        c.e.tourner();
        c.ctrl("v");
        c.refuse(&avant, "passe par ce PC");
        assert_eq!(c.e.fictif.lieux.tout(&beta.hote).len(), chez_beta);
    }
}

/// Des fichiers copiés dans une autre appli s'envoient ; coupés, ils restent où ils sont.
#[test]
fn des_fichiers_de_l_explorateur_s_envoient_s_ils_sont_copies() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.poser("note.txt", "de ce PC");
    let source = c.e.banc.chemin("b").join("note.txt");
    c.a_gauche();
    c.copier_ailleurs(vec![source.clone()], true);
    c.ctrl("v");
    c.refuse(&avant, "Copie-les plutôt");
    assert!(source.exists());
    assert!(
        c.e.fictif.presse_papiers.borrow().is_some(),
        "encore coupés"
    );

    c.copier_ailleurs(vec![source.clone()], false);
    c.ctrl("v");
    assert_eq!(c.contenu("/srv/app/note.txt"), "de ce PC", "{}", c.dits());
    assert!(source.exists());
}

/// Ce qui n'est pas un vrai fichier de ce PC : rien, un nom sans dossier, un élément de la corbeille, une panne.
#[test]
fn ce_qui_n_est_pas_un_vrai_fichier_ne_s_envoie_pas() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    c.a_gauche();
    for (chemins, attendu) in [
        (vec![], "Rien à coller"),
        (vec!["Cargo.toml"], "où sont ces fichiers"),
        (
            vec![r"C:\$Recycle.Bin\S-1-5-21-1\$RABCDEF.txt"],
            "Restaure-le",
        ),
    ] {
        c.copier_ailleurs(chemins.into_iter().map(PathBuf::from).collect(), false);
        c.ctrl("v");
        c.refuse(&avant, attendu);
    }
    c.copier_ailleurs(vec![r"C:\a.txt".into()], false);
    c.e.fictif.panne.replace(Some(ErreurPressePapiers::Occupe));
    c.ctrl("v");
    c.refuse(&avant, "occupé");
}

/// N'importe quel programme peut écrire le format de Récif : ce qu'il y met ne déplace rien, ne joint aucun inconnu, et ce qui
/// n'a pas pu venir de cette version ne se fait pas.
#[test]
fn un_presse_papiers_d_un_autre_ne_se_croit_pas() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    let inconnu = lieu(Hote::Serveur(Alias::new("gamma").unwrap()), "/srv");
    let ecrits = [
        (b"{}".to_vec(), "vient d'un autre Récif"),
        (vec![0xff; 40], "vient d'un autre Récif"),
        (
            br#"{"version":0,"de":{"serveur":"alpha","chemin":"/srv/app"}}"#.to_vec(),
            "vient d'un autre Récif",
        ),
        (
            poses(inconnu, &["a"], false).ecrire().unwrap(),
            "plus dans ta configuration SSH",
        ),
        (
            poses(app(), &["Cargo.toml"], true).ecrire().unwrap(),
            "Coupe-les à nouveau",
        ),
    ];
    for a_droite in [true, false] {
        for (octets, attendu) in &ecrits {
            c.aller_la_bas("/srv/app/src");
            if a_droite {
                c.a_droite();
            }
            c.ecrire_les_poses(octets.clone());
            c.ctrl("v");
            c.refuse(&avant, attendu);
            assert!(c.arrives().is_empty(), "{attendu}");
        }
    }
    let joints = c.e.fictif.lieux.gestes();
    let gamma = Hote::Serveur(Alias::new("gamma").unwrap());
    assert!(joints.iter().all(|(hote, _)| *hote != gamma));
}

/// Ce qu'un Récif refermé a laissé se copie encore.
#[test]
fn ce_qu_un_recif_referme_a_copie_se_colle_encore() {
    let c = Copie::nouvelle();
    c.a_droite();
    c.ecrire_les_poses(poses(app(), &["Cargo.toml"], false).ecrire().unwrap());
    c.ctrl("v");
    assert_eq!(
        c.arrives(),
        contient([("Cargo.toml", "abc")]),
        "{}",
        c.dits()
    );
}

/// Le format de Récif annonce ce qu'il veut : la racine et le genre se demandent à l'hôte.
#[test]
fn le_genre_et_la_racine_viennent_de_l_hote() {
    const GENRES: [Genre; 5] = [
        Genre::Fichier,
        Genre::Dossier,
        Genre::Lien,
        Genre::Special,
        Genre::Illisible,
    ];
    let c = Copie::nouvelle();
    let hote = app().hote;
    c.e.fictif.lieux.lien(&hote, "/tmp/tout", "/");
    c.e.fictif.lieux.fichier(&hote, "/noyau", "abc");
    let coller = |de: &str, nom: &str, genre| {
        let de = app().avec(CheminDistant::new(de).unwrap());
        let annonce = Poses {
            elements: vec![(NomDistant::new(nom).unwrap(), genre)],
            ..poses(de, &[], false)
        };
        c.ecrire_les_poses(annonce.ecrire().unwrap());
        c.ctrl("v");
    };
    c.a_droite();
    for genre in GENRES {
        for de in ["/", "/tmp/tout"] {
            coller(de, "srv", genre);
            let (titre, _) = c.question().unwrap_or_else(|| panic!("{de} {genre:?}"));
            assert_eq!(titre, "Copier tout « srv » ?", "{de} {genre:?}");
            c.rien_n_est_parti();
            c.repondre("Annuler");
        }
    }
    assert!(c.arrives().is_empty());
    // Un fichier de la racine n'est pas tout un dossier, quoi qu'on en dise.
    coller("/", "noyau", Genre::Dossier);
    assert_eq!(c.question(), None);
    assert_eq!(c.arrives(), contient([("noyau", "abc")]), "{}", c.dits());
    // Et un nom pris se demande, même annoncé comme un lien.
    for genre in GENRES {
        coller("/", "noyau", genre);
        let (titre, boutons) = c.question().unwrap_or_else(|| panic!("{genre:?}"));
        assert_eq!(titre, "« noyau » est déjà dans « b »");
        assert!(boutons.contains(&"Remplacer".to_owned()), "{genre:?}");
        c.repondre("Annuler");
    }
}

/// Une coupe se colle une fois : tant que sa copie ou son déplacement est en route, un autre collage se refuse.
#[test]
fn une_coupe_se_colle_une_seule_fois() {
    let c = Copie::nouvelle();
    let ctrl_v = || {
        c.e.texte("v", true, false);
        c.e.tourner();
    };
    c.e.choisir(FICHIER);
    c.ctrl("x");
    c.a_droite();
    c.e.fictif.retenir.set(true);
    ctrl_v();
    ctrl_v();
    assert!(c.passager().contains("déjà en route"), "{}", c.dits());
    c.aller_la_bas("/srv/app/src");
    ctrl_v();
    assert!(c.passager().contains("déjà en route"), "{}", c.dits());
    c.e.fictif.retenir.set(false);
    c.e.fictif.finir();
    c.tourner();
    assert_eq!(c.question(), None);
    assert_eq!(c.arrives(), contient([("Cargo.toml", "abc")]));
    assert!(c.a("/srv/app/Cargo.toml") && !c.a("/srv/app/src/Cargo.toml"));
}

/// Récif refermé, une copie se colle encore ; une coupe quitte le presse-papiers, où personne ne la reprendrait.
#[test]
fn une_coupe_ne_survit_pas_a_recif() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.ctrl("c");
    crate::actions::chantier::laisser_le_presse_papiers();
    assert!(c.e.fictif.poses.borrow().is_some(), "copié");
    c.ctrl("x");
    crate::actions::chantier::laisser_le_presse_papiers();
    assert!(c.e.fictif.poses.borrow().is_none(), "coupé");
    // Celle d'un autre n'est pas à nous.
    c.ctrl("x");
    c.ecrire_les_poses(vec![1]);
    crate::actions::chantier::laisser_le_presse_papiers();
    assert!(c.e.fictif.poses.borrow().is_some(), "d'un autre");
}

/// La lecture de la configuration qui rate n'accuse pas la configuration, et le collage la relance.
#[test]
fn une_configuration_mal_lue_se_relit_au_collage() {
    let c = Copie::nouvelle();
    let avant = c.chez();
    oublier_les_serveurs();
    c.e.fictif.lieux.rater_la_configuration();
    c.presser(Key::F5);
    c.a_droite();
    c.ecrire_les_poses(poses(app(), &["Cargo.toml"], false).ecrire().unwrap());
    c.ctrl("v");
    c.refuse(&avant, "pas encore lue");
    c.ctrl("v");
    assert_eq!(
        c.arrives(),
        contient([("Cargo.toml", "abc")]),
        "{}",
        c.dits()
    );
}

/// Ce qui remplace la coupe sur le presse-papiers la défait, ici comme dans une autre appli.
#[test]
fn autre_chose_sur_le_presse_papiers_defait_la_coupe() {
    let c = Copie::nouvelle();
    let couper = || {
        c.aller_la_bas("/srv/app");
        c.e.choisir(FICHIER);
        c.ctrl("x");
        assert_eq!(c.coupees(), ["Cargo.toml"]);
    };
    couper();
    c.ctrl("c");
    assert!(c.coupees().is_empty(), "recopié");
    couper();
    c.agir(Action::CopierChemin);
    assert!(c.coupees().is_empty(), "un texte");
    couper();
    c.copier_ailleurs(vec![r"C:\a.txt".into()], false);
    crate::actions::chantier::agir_au_chantier(|c| c.presse_papiers_change());
    c.e.tourner();
    assert!(c.coupees().is_empty(), "une autre appli");
}

/// Le presse-papiers refuse : rien n'est coupé.
#[test]
fn un_presse_papiers_occupe_ne_coupe_rien() {
    let c = Copie::nouvelle();
    c.e.fictif.panne.replace(Some(ErreurPressePapiers::Occupe));
    c.e.choisir(FICHIER);
    c.ctrl("x");
    assert!(c.coupees().is_empty());
    assert!(c.passager().contains("occupé"), "{}", c.dits());
}

/// Un dossier de premier niveau ne quitte pas son hôte : il ne se coupe pas.
#[test]
fn un_dossier_de_premier_niveau_ne_se_coupe_pas() {
    let c = Copie::depuis(app().avec(CheminDistant::racine()));
    c.e.geste(|p| p.invoke_cliquer_ligne(UN, 0, false, false));
    c.ctrl("x");
    assert!(c.e.fictif.poses.borrow().is_none());
    assert!(
        c.passager().contains("ne se déplace pas d'ici"),
        "{}",
        c.dits()
    );
}

/// Ce qui se colle dans un terminal : l'adresse, sans guillemets ; sur un téléphone, le seul chemin.
#[test]
fn copier_le_chemin_donne_l_adresse_a_taper() {
    let c = Copie::nouvelle();
    let texte = || {
        c.e.fictif
            .texte
            .borrow()
            .clone()
            .unwrap()
            .into_string()
            .unwrap()
    };
    c.agir(Action::CopierChemin);
    assert_eq!(texte(), "alpha:/srv/app");
    c.e.choisir(FICHIER);
    c.e.texte("c", true, true);
    assert_eq!(texte(), "alpha:/srv/app/Cargo.toml");
    assert_eq!(c.passager(), "Chemin copié.");
    c.tout_choisir();
    c.agir(Action::CopierChemin);
    assert_eq!(texte(), "alpha:/srv/app/src\r\nalpha:/srv/app/Cargo.toml");
    // Collé dans un terminal, un retour à la ligne y lancerait la suite.
    (c.e.fictif.lieux).fichier(&app().hote, "/srv/app/src/a\nrm", "x");
    c.aller_la_bas("/srv/app/src");
    c.e.texte("a", true, false);
    c.agir(Action::CopierChemin);
    assert!(c.passager().contains("qu'un texte ne garde pas"));
    assert_eq!(texte(), "alpha:/srv/app/src\r\nalpha:/srv/app/Cargo.toml");
    let photos = lieu(
        Hote::Telephone(Serie::new("SERIE-1").unwrap()),
        "/sdcard/DCIM",
    );
    aller(c.e.numero, Lieu::ailleurs(photos));
    c.e.tourner();
    c.agir(Action::CopierChemin);
    assert_eq!(texte(), "/sdcard/DCIM");
}

/// Un dossier parti entre la copie et le collage : cela se dit, et rien n'arrive.
#[test]
fn ce_qui_n_est_plus_la_bas_se_dit() {
    let c = Copie::nouvelle();
    c.e.choisir(FICHIER);
    c.ctrl("c");
    c.e.fictif.lieux.oter(&app().hote, "/srv/app/Cargo.toml");
    c.a_droite();
    c.ctrl("v");
    assert!(c.arrives().is_empty());
    assert!(!c.garde().is_empty(), "{}", c.dits());
    assert!(fs::read_dir(c.e.banc.chemin("b")).unwrap().next().is_none());
}
