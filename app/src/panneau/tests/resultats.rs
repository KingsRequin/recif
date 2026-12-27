//! La recherche d'un onglet et ses étages, avec un faux ouvrier : l'essai répond lui-même à la place
//! d'Everything.

use std::rc::Rc;

use recif_core::grille::{Forme, Grille};
use recif_core::groupes::groupes;
use recif_core::requete::Endroit::{self, Courant, Dossier, SousDossiers, Technique};
use recif_core::requete::{Portee, Recherche};
use recif_core::vues::{Affichage, GenreVue};

use super::*;
use crate::contenu::Defilement;
use crate::exterieur::RechercheRetenue;
use crate::ouvriers::recherche::Echec;

mod cibles;
mod dossier;
mod fraicheur;
mod frein;
mod illisible;
mod lieu;
mod mesures;
mod partout;
mod portee;
mod regles;
mod repli;
mod sommeil;

pub(super) use fraicheur::horloge_posee;

struct Banc {
    tmp: tempfile::TempDir,
    p: Panneau,
    rx: Receiver<Lecture>,
    fictif: Rc<Fictif>,
}

/// Un dossier lu, avec ces fichiers et un sous-dossier `sous` ; ses recherches attendent l'essai.
fn banc(fichiers: &[&str]) -> Banc {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["sous"], fichiers);
    let fictif = Rc::new(Fictif::default());
    fictif.retenir_les_recherches.set(true);
    exterieur::poser(Exterieur::Fictif(fictif.clone()));
    let (p, rx) = panneau();
    let mut banc = Banc { tmp, p, rx, fictif };
    let dossier = banc.dossier();
    banc.p.aller(&dossier);
    banc.lire();
    banc
}

impl Banc {
    fn dossier(&self) -> PathBuf {
        texte(self.tmp.path())
    }

    /// Applique les réponses jusqu'à la fin de la lecture du dossier.
    fn lire(&mut self) {
        attendre(&mut self.p, &self.rx);
    }

    /// Les recherches demandées depuis le dernier appel.
    fn demandes(&self) -> Vec<RechercheRetenue> {
        self.fictif.recherches.take()
    }

    /// La seule recherche demandée depuis le dernier appel.
    fn demande(&self) -> RechercheRetenue {
        let mut demandes = self.demandes();
        assert_eq!(demandes.len(), 1, "une demande : {demandes:?}");
        demandes.remove(0)
    }

    /// Un étage complet arrive ; vrai si le panneau en a changé.
    fn etage(&mut self, a: &RechercheRetenue, endroit: Endroit, noms: &[&str], fin: bool) -> bool {
        a.rendre(endroit, noms.len() as u32, trouves(noms), fin);
        self.recevoir()
    }

    /// Applique les réponses de la recherche.
    fn recevoir(&mut self) -> bool {
        let mut change = false;
        while let Ok(lecture) = self.rx.try_recv() {
            let recherche = matches!(lecture, Lecture::Trouvailles(_));
            change |= self.p.recevoir(lecture) && recherche;
        }
        change
    }

    fn salve(&mut self, changements: Vec<Changement>, lus: &[&str]) -> bool {
        let lus = trouves(lus).into_iter().map(|e| (e.nom.clone(), e));
        self.p.recevoir(Lecture::Changements {
            generation: self.p.suivi.generation(),
            changements,
            lus: lus.collect(),
        })
    }

    fn ecarts(&self) -> Vec<Ecart> {
        self.p.partage().borrow_mut().prendre_ecarts()
    }

    fn defiler(&self, haut: f32) {
        self.p.partage().borrow_mut().defilement = Defilement {
            haut,
            forme: Some(Forme::details(784.0)),
            hauteur: 90.0,
        };
    }

    /// La hauteur de l'élément `nom` dans la vue.
    fn a_l_ecran(&self, nom: &str) -> f32 {
        let contenu = self.p.contenu();
        let entrees = contenu.entrees();
        let groupes = groupes(entrees, &self.p.tri_montre());
        let grille = Grille::nouvelle(Forme::details(784.0), entrees.len(), &groupes);
        let rang = entrees.iter().position(|e| e.nom == nom).expect("montré");
        grille.place(rang).y - contenu.defilement.haut
    }

    fn choisir(&mut self, nom: &str) {
        let rang = noms(&self.p).iter().position(|n| n == nom);
        let rang = rang.unwrap_or_else(|| panic!("{nom} dans {:?}", noms(&self.p)));
        (self.p).choisir(|s, entrees| s.cliquer(entrees, rang, Modificateurs::default()));
    }

    /// Les titres montrés, et le nombre d'éléments de chacun.
    fn titres(&self) -> Vec<(Option<String>, usize)> {
        let tri = self.p.tri_montre();
        let groupes = groupes(self.p.contenu().entrees(), &tri);
        let titre = |g: &recif_core::groupes::Groupe| g.titre(tri.groupe).into_owned();
        (groupes.iter())
            .map(|g| (g.entete.then(|| titre(g)), g.nombre))
            .collect()
    }

    fn totaux(&self) -> Vec<(Endroit, Option<u32>)> {
        let etages = self.p.resultats().expect("ouverte").etages();
        etages.iter().map(|e| (e.endroit, e.total)).collect()
    }
}

/// Des résultats de ces noms, modifiés l'un après l'autre.
fn trouves(noms: &[&str]) -> Vec<Entree> {
    (noms.iter().enumerate())
        .map(|(i, nom)| Entree {
            nom: nom.into(),
            modifie_ms: i as i64,
            ..Entree::default()
        })
        .collect()
}

fn choisis(p: &Panneau) -> Vec<OsString> {
    let contenu = p.contenu();
    let choisies = contenu.selection.choisies(contenu.entrees());
    choisies.map(|e| e.nom.clone()).collect()
}

#[test]
fn ici_filtre_aussitot_puis_montre_les_sous_dossiers() {
    let mut b = banc(&["rapport.txt", "image.png"]);
    b.p.filtrer("rap");
    assert_eq!(noms(&b.p), ["rapport.txt"], "sans attendre Everything");
    assert!(b.p.cherche_encore());
    assert_eq!(b.p.total_du_dossier(), Some(3));
    let a = b.demande();
    let attendue = Recherche {
        texte: "rap".into(),
        ..Recherche::default()
    };
    assert_eq!(a.demande.recherche, attendue);
    assert_eq!(a.demande.dossier, Some(b.dossier()));
    assert_eq!(a.demande.tri, Tri::default());

    b.ecarts();
    assert!(b.etage(
        &a,
        SousDossiers,
        &[r"sous\rapport 2.txt", r"sous\rapport 1.txt"],
        false
    ));
    let deux = ["rapport.txt", r"sous\rapport 1.txt", r"sous\rapport 2.txt"];
    assert_eq!(noms(&b.p), deux);
    assert!(b.p.cherche_encore());
    assert!(b.etage(&a, Technique, &[r"target\rapport.rs"], true));
    assert_eq!(noms(&b.p)[3..], [r"target\rapport.rs"]);
    assert!(!b.p.cherche_encore());
    assert_eq!(
        b.titres(),
        [
            (None, 1),
            (Some("Dans les sous-dossiers".into()), 2),
            (Some("Windows, programmes et dossiers techniques".into()), 1),
        ]
    );
    assert_eq!(b.totaux(), [(SousDossiers, Some(2)), (Technique, Some(1))]);
    // Trois résultats de plus ne sont pas du dossier : « 1 sur 3 » serait faux.
    assert_eq!(b.p.total_du_dossier(), None);
}

#[test]
fn une_recherche_videe_rend_le_dossier_sans_rien_demander() {
    let mut b = banc(&["rapport.txt", "image.png"]);
    b.p.ouvrir_recherche();
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], false);
    b.p.filtrer("");
    assert_eq!(noms(&b.p), ["sous", "image.png", "rapport.txt"]);
    assert!(b.demandes().is_empty());
    assert!(!b.p.cherche_encore());
    assert_eq!(b.titres(), []);
    // La demande d'avant est abandonnée ; ni elle ni l'étage vide du dossier même n'effacent rien.
    assert_ne!(
        a.demande.courante.load(Ordering::Relaxed),
        a.demande.generation
    );
    assert!(!b.etage(&a, Dossier, &[], true));
    assert_eq!(noms(&b.p).len(), 3);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, Dossier, &[], true);
    assert_eq!(noms(&b.p), ["rapport.txt"]);
    // Fermée, la recherche fait taire l'ouvrier.
    b.p.fermer_recherche();
    assert_eq!(a.demande.courante.load(Ordering::Relaxed), 0);
    assert_eq!(noms(&b.p).len(), 3);
}

#[test]
fn une_reponse_perimee_est_jetee() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("ra");
    let vieille = b.demande();
    b.p.filtrer("rap");
    let neuve = b.demande();
    assert_ne!(vieille.demande.generation, neuve.demande.generation);
    assert_eq!(
        vieille.demande.onglet, neuve.demande.onglet,
        "elle la remplace"
    );
    assert!(!b.etage(&vieille, SousDossiers, &[r"sous\radis.txt"], true));
    assert_eq!(noms(&b.p), ["rapport.txt"]);
    assert!(b.p.cherche_encore(), "la neuve attend toujours");
    assert!(b.etage(&neuve, SousDossiers, &[r"sous\rapport.txt"], true));
    // Finie, plus rien n'est attendu, pas même d'elle.
    assert!(!b.etage(&neuve, SousDossiers, &[], true));
    assert_eq!(noms(&b.p).len(), 2);
}

#[test]
fn une_lettre_de_plus_retire_aussitot_ce_qui_ne_correspond_plus() {
    let mut b = banc(&["rapport.txt", "radis.txt"]);
    b.p.filtrer("ra");
    let a = b.demande();
    b.etage(
        &a,
        SousDossiers,
        &[r"sous\radeau.txt", r"sous\rapport.txt"],
        false,
    );
    b.etage(&a, Technique, &[r"target\ra.txt"], true);
    b.p.filtrer("rap");
    assert_eq!(noms(&b.p), ["rapport.txt", r"sous\rapport.txt"]);
    assert_eq!(b.totaux(), [(SousDossiers, None), (Technique, None)]);
    // Une de moins : ce qui est là reste juste, la réponse le complétera.
    b.demandes();
    b.p.filtrer("ra");
    assert_eq!(
        noms(&b.p),
        ["radis.txt", "rapport.txt", r"sous\rapport.txt"]
    );
    let a = b.demande();
    b.etage(
        &a,
        SousDossiers,
        &[r"sous\radeau.txt", r"sous\rapport.txt"],
        true,
    );
    assert_eq!(noms(&b.p)[2..], [r"sous\radeau.txt", r"sous\rapport.txt"]);
    assert_eq!(
        b.totaux(),
        [(SousDossiers, Some(2))],
        "l'étage non refait s'en va"
    );
}

#[test]
fn f5_relance_et_garde_ce_qui_est_montre() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    let sous: Vec<String> = (0..9).map(|i| format!(r"sous\rapport {i}.txt")).collect();
    let sous: Vec<&str> = sous.iter().map(String::as_str).collect();
    b.etage(&a, SousDossiers, &sous, true);
    b.choisir(sous[4]);
    b.defiler(150.0);
    let hauteur = b.a_l_ecran(sous[4]);

    b.p.actualiser();
    let a = b.demande();
    assert_eq!(noms(&b.p).len(), 10, "rien ne clignote");
    fs::write(b.tmp.path().join("rapport 0.txt"), b"x").unwrap();
    b.p.actualiser();
    assert_ne!(b.demande().demande.generation, a.demande.generation);
    b.p.actualiser();
    b.lire();
    assert_eq!(noms(&b.p).len(), 11);
    let a = b.demande();
    assert_eq!(b.a_l_ecran(sous[4]), hauteur, "le dossier relu");
    // Deux de moins au-dessus de ce qui se voit.
    b.etage(&a, SousDossiers, &sous[2..], true);
    assert_eq!(noms(&b.p).len(), 9);
    assert_eq!(b.a_l_ecran(sous[4]), hauteur, "l'étage refait");
    assert_eq!(choisis(&b.p), [sous[4]]);
    assert_eq!(b.p.contenu().curseur(), Some(4));
}

#[test]
fn un_etage_qui_arrive_garde_le_choix_le_curseur_et_le_defilement() {
    let fichiers: Vec<String> = (0..9).map(|i| format!("rapport {i}.txt")).collect();
    let fichiers: Vec<&str> = fichiers.iter().map(String::as_str).collect();
    let mut b = banc(&fichiers);
    b.p.filtrer("rap");
    let a = b.demande();
    b.choisir(fichiers[6]);
    b.defiler(130.0);
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], false);
    b.etage(&a, Technique, &[r"target\rapport.txt"], true);
    assert_eq!(b.p.contenu().defilement.haut, 130.0);
    assert_eq!(b.p.contenu().curseur(), Some(6));
    assert_eq!(choisis(&b.p), [fichiers[6]]);
    // Vide, il ne refait pas la liste : un clic en cours y resterait.
    b.p.actualiser();
    b.lire();
    let a = b.demande();
    b.ecarts();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], false);
    assert_eq!(b.ecarts(), []);
}

#[test]
fn deux_homonymes_sont_deux_elements() {
    let mut b = banc(&["note.txt"]);
    b.p.filtrer("note");
    let a = b.demande();
    b.etage(
        &a,
        SousDossiers,
        &[r"sous\note.txt", r"autre\note.txt"],
        true,
    );
    assert_eq!(
        noms(&b.p),
        ["note.txt", r"autre\note.txt", r"sous\note.txt"]
    );
    b.choisir(r"sous\note.txt");
    assert_eq!(choisis(&b.p), [r"sous\note.txt"]);
    assert_eq!(
        b.p.preparer_glisser(2),
        [b.dossier().join(r"sous\note.txt")]
    );
}

#[test]
fn a_la_limite_un_autre_ordre_redemande() {
    let mut b = banc(&["a.txt"]);
    b.p.filtrer("txt");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\1.txt", r"sous\2.txt"], true);
    b.p.trier_par(Colonne::Nom);
    assert!(b.demandes().is_empty(), "tout est là : l'ordre suffit");
    assert_eq!(noms(&b.p), ["a.txt", r"sous\2.txt", r"sous\1.txt"]);

    b.p.filtrer("tx");
    let a = b.demande();
    assert!(!a.demande.tri.croissant);
    a.rendre(
        SousDossiers,
        19_240,
        trouves(&[r"sous\9.txt", r"sous\8.txt"]),
        true,
    );
    b.recevoir();
    assert_eq!(b.totaux(), [(SousDossiers, Some(19_240))]);
    b.p.trier_par(Colonne::Nom);
    assert_eq!(
        noms(&b.p),
        ["a.txt", r"sous\8.txt", r"sous\9.txt"],
        "en attendant"
    );
    let a = b.demande();
    assert!(a.demande.tri.croissant);
    // Grouper ne change pas quels sont les premiers.
    b.etage(&a, SousDossiers, &[r"sous\1.txt"], true);
    let mut affichage = b.p.affichage();
    affichage.tri.groupe = recif_core::groupes::Groupement::Type;
    b.p.poser_affichage(affichage);
    assert!(b.demandes().is_empty());
}

#[test]
fn entree_attend_la_fin_sauf_pour_le_dossier_meme() {
    let mut b = banc(&["rapport.txt", "image.png"]);
    b.p.filtrer("rapport");
    assert!(b.p.un_seul_resultat(), "le dossier suffit");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    assert!(b.p.un_seul_resultat(), "il est le premier de la liste");
    assert_eq!(noms(&b.p)[0], "rapport.txt");

    b.p.filtrer("plage");
    assert!(!b.p.un_seul_resultat());
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\plage.txt"], false);
    assert!(!b.p.un_seul_resultat(), "un autre peut venir");
    b.etage(&a, Technique, &[], true);
    assert!(b.p.un_seul_resultat());
    b.p.filtrer("plag");
    assert!(!b.p.un_seul_resultat(), "elle repart");
    b.demande().echouer(Echec::Interne);
    b.recevoir();
    assert!(!b.p.un_seul_resultat(), "elle n'a pas tout dit");
}

#[test]
fn un_echec_n_efface_rien() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], false);
    b.ecarts();
    let echec = Echec::Everything;
    a.echouer(echec);
    assert!(b.recevoir());
    assert_eq!(b.p.resultats().unwrap().etat(), Etat::Echouee(echec));
    assert_eq!(noms(&b.p), ["rapport.txt", r"sous\rapport.txt"]);
    assert_eq!(b.ecarts(), []);
    // La frappe suivante recommence.
    b.p.filtrer("rapp");
    assert!(b.p.cherche_encore());
}

#[test]
fn un_dossier_groupe_par_type_groupe_aussi_ses_etages() {
    use recif_core::groupes::Groupement;
    let mut b = banc(&["photo.txt", "photo.png"]);
    let mut affichage = b.p.affichage();
    affichage.tri.groupe = Groupement::Type;
    b.p.poser_affichage(affichage);
    b.p.filtrer("photo");
    let seuls = [(Some("Images".into()), 1), (Some("Documents".into()), 1)];
    assert_eq!(b.titres(), seuls);
    let a = b.demande();
    b.etage(
        &a,
        SousDossiers,
        &[r"sous\photo.txt", r"sous\photo.png"],
        true,
    );
    let attendus = [
        "photo.png",
        "photo.txt",
        r"sous\photo.png",
        r"sous\photo.txt",
    ];
    assert_eq!(noms(&b.p), attendus);
    assert_eq!(b.titres()[..2], seuls, "rien ne change au-dessus");
    let sous = |groupe: &str| (Some(format!("Dans les sous-dossiers · {groupe}")), 1);
    assert_eq!(b.titres()[2..], [sous("Images"), sous("Documents")]);
    // Dégroupé, chaque étage garde le sien ; le dossier ne retient que son tri.
    let mut affichage = b.p.affichage();
    affichage.tri.groupe = Groupement::Aucun;
    b.p.poser_affichage(affichage);
    assert_eq!(
        b.titres(),
        [(None, 2), (Some("Dans les sous-dossiers".into()), 2)]
    );
    let retenu = vues::avec_retenues(|vues| vues.de(&b.p.emplacement()));
    assert_eq!(retenu, Affichage::default());
}

#[test]
fn le_nom_ici_d_un_resultat() {
    let mut b = banc(&["rapport.txt"]);
    b.p.filtrer("rap");
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\Rapport.txt"], true);
    let ici = |p: &Panneau, nom: &str| p.nom_ici(&p.emplacement().join(nom));
    // Du dossier même, montré ou non ; plus bas, seulement montré.
    assert_eq!(ici(&b.p, "absent.txt"), Some("absent.txt".into()));
    assert_eq!(
        ici(&b.p, r"sous\rapport.txt"),
        Some(r"sous\Rapport.txt".into())
    );
    assert_eq!(ici(&b.p, r"sous\absent.txt"), None);
    assert!(b.p.noms_en_chemins());
    b.p.fermer_recherche();
    assert!(!b.p.noms_en_chemins());
}
