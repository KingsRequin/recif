//! « Partout » : les étages seuls, leur affichage à eux, et le dossier intact derrière.

use super::*;

fn partout(texte: &str) -> Recherche {
    Recherche {
        texte: texte.into(),
        portee: Portee::Partout,
        ..Recherche::default()
    }
}

const TROUVES: [&str; 3] = [
    r"C:\vieux\rapport.txt",
    r"D:\rapport.txt",
    r"C:\neuf\rapport.txt",
];

/// « rapport » cherché partout, tout rendu.
fn cherche() -> Banc {
    let mut b = banc(&["rapport.txt", "image.png"]);
    b.p.chercher(partout("rapport"));
    let a = b.demande();
    assert_eq!(a.demande.recherche, partout("rapport"));
    b.etage(&a, Courant, &TROUVES, false);
    b.etage(&a, Technique, &[r"C:\Windows\rapport.dll"], true);
    b
}

#[test]
fn seuls_les_etages_se_montrent_du_plus_recent_au_plus_ancien() {
    let mut b = banc(&["rapport.txt", "image.png"]);
    b.p.chercher(partout(""));
    assert_eq!(noms(&b.p), [""; 0], "rien n'est encore demandé");
    assert!(b.demandes().is_empty());
    assert!(!b.p.cherche_encore());

    let mut b = cherche();
    let mut attendus = TROUVES.to_vec();
    attendus.reverse();
    attendus.push(r"C:\Windows\rapport.dll");
    assert_eq!(noms(&b.p), attendus);
    let technique = Some("Windows, programmes et dossiers techniques".into());
    assert_eq!(b.titres(), [(None, 3), (technique, 1)]);
    assert_eq!(b.p.total_du_dossier(), None);
    assert!(!b.p.un_seul_resultat());
    assert_eq!(b.p.preparer_glisser(0), [PathBuf::from(TROUVES[2])]);
}

#[test]
fn le_premier_etage_repond_avant_la_fin() {
    let mut b = cherche();
    let a_repondu = |b: &Banc| b.p.resultats().expect("ouverte").a_repondu();
    assert!(a_repondu(&b));
    // Ceux d'avant restent à l'écran : ils ne répondent pas à la frappe de plus.
    b.p.chercher(partout("rapports"));
    assert!(!a_repondu(&b));
    let a = b.demande();
    b.etage(&a, Courant, &[], false);
    assert!(a_repondu(&b) && b.p.cherche_encore());
    b.p.chercher(partout("rapport"));
    let a = b.demande();
    a.echouer(Echec::Interne);
    b.recevoir();
    assert!(a_repondu(&b), "un échec ne s'attend pas sans fin");
}

#[test]
fn le_dossier_change_derriere_sans_toucher_la_liste() {
    let mut b = cherche();
    let avant = noms(&b.p);
    let version = b.p.contenu().version();
    b.ecarts();
    b.salve(
        vec![Changement::Ajoute("rapport 2.txt".into())],
        &["rapport 2.txt"],
    );
    b.p.lire(true, false);
    b.lire();
    assert_eq!(noms(&b.p), avant);
    assert_eq!(b.ecarts(), []);
    assert_eq!(b.p.contenu().version(), version);
    // Le dossier relu n'a pas ce fichier, que seule la salve disait ; une autre l'apporte.
    b.salve(
        vec![Changement::Ajoute("rapport 3.txt".into())],
        &["rapport 3.txt"],
    );
    let entier = b.p.dossier_entier().unwrap();
    assert_eq!(entier.len(), 4, "la comparaison voit le dossier");
    b.p.chercher(Recherche {
        texte: "rapport".into(),
        ..Recherche::default()
    });
    assert_eq!(noms(&b.p), ["rapport 3.txt", "rapport.txt"]);
}

/// `D:\secret.txt` est caché ; les éléments cachés viennent d'être masqués, il est choisi avec l'autre.
fn masques() -> (Banc, Vec<Entree>) {
    let mut b = banc(&["rapport.txt"]);
    let mut entrees = trouves(&[r"D:\secret.txt", r"D:\serment.txt"]);
    entrees[0].attributs = recif_core::entree::attr::CACHE;
    crate::caches::montrer(true);
    b.p.chercher(partout("se"));
    b.demande()
        .rendre(Courant, 2, entrees.iter().rev().cloned().collect(), true);
    b.recevoir();
    b.p.choisir(|s, entrees| s.tout(entrees));
    assert_eq!(b.p.cibles().len(), 2);
    crate::caches::montrer(false);
    b.p.suivre_les_caches();
    entrees.remove(0);
    (b, entrees)
}

/// Aussitôt, et quoi qu'Everything réponde : Ctrl+A puis Suppr n'emporte rien de masqué.
#[test]
fn les_elements_masques_quittent_la_liste() {
    let reste = [r"D:\serment.txt"];
    for echoue in [false, true] {
        let (mut b, entrees) = masques();
        assert_eq!(noms(&b.p), reste);
        assert_eq!(choisis(&b.p), reste);
        let a = b.demande();
        if echoue {
            a.echouer(Echec::Interne);
        } else {
            a.rendre(Courant, 1, entrees, true);
        }
        b.recevoir();
        b.lire();
        assert_eq!(noms(&b.p), reste);
        b.p.choisir(|s, entrees| s.tout(entrees));
        assert_eq!(b.p.cibles().len(), 1);
    }
}

/// Comme dans un dossier (R900) : rien n'a changé sur le disque, il n'y a rien à en dire.
#[test]
fn le_renommage_d_un_element_masque_se_ferme_sans_rien_dire() {
    let mut b = banc(&["rapport.txt"]);
    let mut entrees = trouves(&[r"D:\secret.txt"]);
    entrees[0].attributs = recif_core::entree::attr::CACHE;
    crate::caches::montrer(true);
    b.p.chercher(partout("se"));
    b.demande().rendre(Courant, 1, entrees, true);
    b.recevoir();
    b.choisir(r"D:\secret.txt");
    assert!(b.p.commencer_renommage().is_some());
    crate::caches::montrer(false);
    b.p.suivre_les_caches();
    assert_eq!(b.p.renommage(), None);
    assert_eq!(b.p.renommage_perdu, None);
}

#[test]
fn f5_relance_et_garde_la_liste() {
    let mut b = cherche();
    b.choisir(TROUVES[1]);
    b.p.actualiser();
    let a = b.demande();
    b.lire();
    assert_eq!(noms(&b.p).len(), 4);
    b.etage(&a, Courant, &TROUVES[..2], true);
    assert_eq!(noms(&b.p), [TROUVES[1], TROUVES[0]]);
    assert_eq!(choisis(&b.p), [TROUVES[1]]);
}

#[test]
fn son_tri_n_est_celui_d_aucun_dossier() {
    let mut b = banc(&["rapport.txt", "image.png"]);
    b.p.trier_par(Colonne::Taille);
    let du_dossier = b.p.affichage();
    b.p.chercher(partout("rapport"));
    let a = b.demande();
    assert_eq!(
        (a.demande.tri.colonne, a.demande.tri.croissant),
        (Colonne::Modifie, false)
    );
    b.etage(&a, Courant, &TROUVES, true);
    b.p.trier_par(Colonne::Nom);
    let mut affichage = b.p.affichage();
    affichage.vue.genre = GenreVue::Miniatures;
    b.p.poser_affichage(affichage);
    // Les mêmes noms se départagent par leur dossier.
    assert_eq!(noms(&b.p), [TROUVES[2], TROUVES[0], TROUVES[1]]);
    let retenu = || vues::avec_retenues(|vues| vues.de(&texte(b.tmp.path())));
    assert_eq!(retenu(), du_dossier);

    b.p.filtrer("rapp");
    assert_eq!(
        b.p.tri().colonne,
        Colonne::Nom,
        "gardé d'une lettre à l'autre"
    );
    b.p.chercher(Recherche {
        texte: "rapp".into(),
        ..Recherche::default()
    });
    assert_eq!(b.p.affichage(), du_dossier);
    b.p.fermer_recherche();
    assert_eq!(b.p.affichage(), du_dossier);
    assert_eq!(retenu(), du_dossier);
}

#[test]
fn le_tri_du_dossier_attend_derriere() {
    let mut b = cherche();
    b.p.trier_par(Colonne::Nom);
    b.salve(vec![Changement::Ajoute("album.txt".into())], &["album.txt"]);
    b.p.fermer_recherche();
    assert_eq!(
        noms(&b.p),
        ["sous", "album.txt", "image.png", "rapport.txt"]
    );
}

#[test]
fn un_dossier_illisible_ne_s_y_dit_pas() {
    let mut b = cherche();
    b.p.lire(true, false);
    let echec = Lecture::Fin {
        generation: b.p.generation,
        resultat: Err(ErreurListe::AccesRefuse),
        bilan: None,
    };
    b.p.recevoir(echec);
    assert_eq!(b.p.erreur, Some(ErreurListe::AccesRefuse));
    assert_eq!(b.p.erreur_montree(), None);
    assert_eq!(noms(&b.p).len(), 4);
    b.p.filtrer("rapports");
    assert_eq!(b.demandes().len(), 1, "elle cherche quand même");
    b.p.fermer_recherche();
    assert_eq!(b.p.erreur_montree(), Some(ErreurListe::AccesRefuse));
}

#[test]
fn changer_de_portee_laisse_les_etages_de_l_autre() {
    let mut b = cherche();
    b.p.chercher(Recherche {
        texte: "rapport".into(),
        ..Recherche::default()
    });
    assert_eq!(noms(&b.p), ["rapport.txt"]);
    let a = b.demande();
    b.etage(&a, SousDossiers, &[r"sous\rapport.txt"], true);
    b.p.chercher(partout("rapport"));
    assert_eq!(noms(&b.p), [""; 0]);
}

#[test]
fn un_filtre_seul_cherche() {
    use recif_core::famille::Famille;
    let mut b = banc(&["rapport.txt", "image.png"]);
    let mut recherche = Recherche::default();
    recherche.filtres.basculer(Famille::Image);
    b.p.chercher(recherche.clone());
    assert_eq!(noms(&b.p), ["image.png"]);
    b.demande();
    recherche.portee = Portee::Partout;
    b.p.chercher(recherche);
    let a = b.demande();
    b.etage(&a, Courant, &[r"C:\a.png", r"C:\b.jpg"], true);
    b.p.filtrer("a.");
    assert_eq!(noms(&b.p), [r"C:\a.png"], "le filtre reste");
}

#[test]
fn le_nom_ici_n_existe_que_montre() {
    let b = cherche();
    let nom = |chemin: &str| b.p.nom_ici(Path::new(chemin));
    assert_eq!(nom(r"d:\RAPPORT.txt"), Some(TROUVES[1].into()));
    assert_eq!(nom(r"D:\autre.txt"), None);
    let du_dossier = b.dossier().join("rapport.txt");
    assert_eq!(
        b.p.nom_ici(&du_dossier),
        None,
        "dans le dossier, pas dans la liste"
    );
}

#[test]
fn a_plat_ne_touche_pas_partout() {
    let mut b = cherche();
    let avant = noms(&b.p);
    b.p.mettre_a_plat(true);
    b.lire();
    assert_eq!(noms(&b.p), avant);
    let a = b.demande();
    b.etage(&a, Courant, &TROUVES[..1], true);
    assert_eq!(noms(&b.p), [TROUVES[0]]);
}

#[test]
fn le_dossier_du_seul_resultat_choisi() {
    let mut b = cherche();
    assert_eq!(b.p.dossier_du_resultat_choisi(), None);
    b.p.choisir(|s, entrees| s.cliquer(entrees, 0, Modificateurs::default()));
    assert_eq!(
        b.p.dossier_du_resultat_choisi().as_deref(),
        Some(r"C:\neuf")
    );
    b.fictif
        .montre
        .replace(Some((r"C:\neuf".into(), r"D:\Albums".into())));
    assert_eq!(
        b.p.dossier_du_resultat_choisi().as_deref(),
        Some(r"D:\Albums")
    );
    b.fictif.montre.take();
    b.p.choisir(|s, entrees| s.tout(entrees));
    assert_eq!(b.p.dossier_du_resultat_choisi(), None);
    // Ici, la liste est celle d'un dossier.
    b.p.porter_la_recherche(Portee::Ici);
    b.p.choisir(|s, entrees| s.cliquer(entrees, 0, Modificateurs::default()));
    assert_eq!(b.p.dossier_du_resultat_choisi(), None);
}

/// Beaucoup d'éléments arrivent d'un coup : la liste se parcourt une fois, pas une fois par élément.
#[test]
fn les_noms_ici_d_un_lot_parcourent_la_liste_une_fois() {
    let mut b = cherche();
    let arrives: Vec<String> = (0..500)
        .map(|i| format!(r"D:\Été\rapport {i}.txt"))
        .collect();
    let noms: Vec<&str> = arrives.iter().map(String::as_str).collect();
    b.p.relancer();
    let a = b.demandes().pop().unwrap();
    b.etage(&a, Courant, &noms, true);
    // À l'envers, à la casse près, avec un absent : l'ordre demandé reste.
    let mut chemins: Vec<PathBuf> = (arrives.iter().rev())
        .map(|nom| PathBuf::from(nom.to_uppercase()))
        .collect();
    chemins.insert(3, r"D:\Été\rapport X.txt".into());
    PARCOURS.set(0);
    let ici = b.p.noms_ici(&chemins);
    assert_eq!(PARCOURS.get(), 1);
    let attendus: Vec<OsString> = noms.iter().rev().map(OsString::from).collect();
    assert_eq!(ici, attendus);
}
