//! Le clavier, le choix et le renommage dans la liste, et la boîte de suppression.

use super::*;

#[test]
fn choisir_une_ligne_hors_de_la_vue_apres_defilement() {
    // 60 fichiers de tailles toutes différentes (f05.txt : 105 o) : la vue n'en montre
    // qu'une dizaine, et la barre d'état dit la taille de celui qui est choisi.
    let fichiers: Vec<String> = (0..60)
        .map(|i| format!("\"f{i:02}.txt:{}\"", 100 + i))
        .collect();
    let fichiers = format!("fichiers = [{}]\n", fichiers.join(", "));
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &str| {
        let scenario = essai.scenario(nom, &format!("{fichiers}gestes = [{gestes}]"));
        essai.image(&scenario, &format!("{nom}.png"))
    };
    let en_haut = rendre("rang-haut", "");
    let en_bas = rendre("rang-fin", r#"{ touche = "Fin" }"#);
    let direct = rendre("rang-direct", r#"{ choisir = "f05.txt" }"#);
    let apres_defilement = rendre(
        "rang-defile",
        r#"{ touche = "Fin" }, { choisir = "f05.txt" }"#,
    );
    let voisin = rendre(
        "rang-voisin",
        r#"{ touche = "Fin" }, { choisir = "f06.txt" }"#,
    );

    // Fin a fait défiler la vue : les lignes 3 à 6 de la liste ne sont plus les mêmes (sans
    // défilement, rien n'y change : ni sélection, ni curseur).
    assert!(
        en_haut.bande(215, 295) != en_bas.bande(215, 295),
        "la vue n'a pas défilé"
    );
    // La barre d'état : choisir f05.txt après le défilement choisit la même ligne que sans
    // défilement, et pas sa voisine.
    assert!(
        apres_defilement.barre_d_etat() == direct.barre_d_etat(),
        "une autre ligne a été choisie après le défilement"
    );
    assert!(
        apres_defilement.barre_d_etat() != voisin.barre_d_etat(),
        "la barre d'état ne distingue pas f05 de f06"
    );
}

#[test]
fn entree_et_echap_dans_le_champ_ne_touchent_qu_au_nom() {
    // F2 sur le dossier Photos : Entrée sur le nom inchangé ferme le champ sans rien ouvrir, et
    // Échap l'abandonne ; ni l'une ni l'autre n'arrive à la liste, où Entrée ouvre le dossier.
    let essai = Essai::nouveau();
    const F2: &str = r#"{ choisir = "Photos" }, { touche = "F2" }"#;
    let ouvert = essai.apres("champ-ouvert", F2);
    let entree = essai.apres("champ-entree", &format!(r#"{F2}, {{ touche = "Entree" }}"#));
    let echap = essai.apres("champ-echap", &format!(r#"{F2}, {{ touche = "Echap" }}"#));
    let liste = essai.apres(
        "liste-entree",
        r#"{ choisir = "Photos" }, { touche = "Entree" }"#,
    );
    assert!(
        entree.sous_l_adresse() != ouvert.sous_l_adresse(),
        "le champ est resté ouvert"
    );
    assert!(
        entree.sous_l_adresse() == echap.sous_l_adresse(),
        "Entrée a fait plus que fermer le champ"
    );
    assert!(
        liste.sous_l_adresse() != echap.sous_l_adresse(),
        "Entrée dans la liste n'a pas ouvert Photos"
    );
}

#[test]
fn le_clavier_revient_a_la_liste_quand_le_champ_se_ferme() {
    // Le champ fermé par Échap, par Entrée, ou par le Rust (F5 valide le nom avant de relire),
    // Bas descend sur notes.txt, comme sans renommage : le clavier est revenu aux raccourcis,
    // il n'est pas resté au champ caché, que Slint lâche sans le donner à personne.
    let essai = Essai::nouveau();
    let attendue = essai.apres(
        "bas-sans-champ",
        r#"{ choisir = "Photos" }, { touche = "Bas" }"#,
    );
    for (nom, fermeture) in [
        ("bas-apres-echap", r#"{ touche = "Echap" }"#),
        ("bas-apres-entree", r#"{ touche = "Entree" }"#),
        ("bas-apres-f5", r#"{ touche = "F5" }"#),
    ] {
        let image = essai.apres(
            nom,
            &format!(
                r#"{{ choisir = "Photos" }}, {{ touche = "F2" }}, {fermeture}, {{ touche = "Bas" }}"#
            ),
        );
        assert!(
            image.sous_l_adresse() == attendue.sous_l_adresse(),
            "{nom} : Bas n'est pas arrivé à la liste"
        );
    }
}

#[test]
fn un_nom_refuse_retient_le_clic_ailleurs() {
    // « Photos » renommé « NOTES.TXT », que notes.txt porte déjà (sans casse) : Entrée
    // laisse le champ ouvert avec sa bulle, et un clic sur une autre ligne aussi, sans la
    // choisir (R150). Un nom libre est validé par ce clic, qui choisit l'autre ligne.
    let essai = Essai::nouveau();
    const SAISI: &str = r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "NOTES.TXT" }"#;
    let saisi = essai.apres("refus-saisi", SAISI);
    let entree = essai.apres(
        "refus-entree",
        &format!(r#"{SAISI}, {{ touche = "Entree" }}"#),
    );
    let clic = essai.apres(
        "refus-clic",
        &format!(r#"{SAISI}, {{ choisir = "notes.txt" }}"#),
    );
    assert!(
        entree.sous_l_adresse() != saisi.sous_l_adresse(),
        "la bulle ne s'est pas montrée"
    );
    assert!(
        clic.sous_l_adresse() == entree.sous_l_adresse(),
        "le clic ailleurs n'a pas été retenu par le nom refusé"
    );

    let libre = essai.apres(
        "libre-clic",
        r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "Albums" },
           { choisir = "notes.txt" }"#,
    );
    let notes = essai.apres("notes", r#"{ choisir = "notes.txt" }"#);
    assert!(
        libre.barre_d_etat() == notes.barre_d_etat(),
        "le clic après un nom libre n'a pas choisi notes.txt"
    );
}

#[test]
fn un_nom_refuse_retient_le_clic_droit() {
    // Le même nom refusé : un clic droit sur notes.txt fait comme Entrée (le champ reste
    // ouvert avec sa bulle, aucun menu ne s'ouvre, notes.txt n'est pas choisi), et Maj+clic
    // droit n'ouvre pas le menu de Windows (R150).
    let essai = Essai::nouveau();
    const SAISI: &str = r#"{ choisir = "Photos" }, { touche = "F2" }, { saisie = "NOTES.TXT" }"#;
    let entree = essai.apres(
        "refus-droit-entree",
        &format!(
            r#"{SAISI}, {{ survol = [300.0, 167.0] }}, {{ touche = "Entree" }}, {{ attendre = 500 }}"#
        ),
    );
    let clic = essai.apres(
        "refus-droit-clic",
        &format!(r#"{SAISI}, {{ clic = [300.0, 167.0], bouton = "droit" }}, {{ attendre = 500 }}"#),
    );
    assert!(
        clic.sous_l_adresse() == entree.sous_l_adresse(),
        "le clic droit n'a pas été retenu par le nom refusé"
    );
    // Le journal de ce seul rendu : ceux d'avant, dans le même essai, s'y ajouteraient.
    let journal = journal_apres(
        "refus-maj-clic-droit",
        &format!(r#"{SAISI}, {{ clic = [300.0, 167.0], bouton = "droit", maj = true }}"#),
    );
    assert!(
        menus_de_windows(&journal).is_empty(),
        "journal :\n{journal}"
    );
}

#[test]
fn un_nom_refuse_reprend_le_focus_quand_il_arrive_dans_la_recherche() {
    // La recherche ouverte, F2 sur Photos (cliqué pour de vrai : le focus quitte la recherche),
    // et « NOTES.TXT », refusé. Un clic dans la recherche n'y laisse pas le focus : le nom se
    // valide à son arrivée, et le champ le reprend avec sa bulle, comme après Entrée ; la
    // frappe qui suit va donc au champ, qu'on voit avoir le focus. Une frappe partie dans le
    // même tour que le clic, elle, reste dans la recherche, et le renommage est abandonné :
    // elle n'entre jamais dans le champ (R150).
    let essai = Essai::nouveau();
    const OUVERT: &str = r#"{ touche = "f", ctrl = true }, { clic = [300.0, 177.0] },
        { touche = "F2" }, { saisie = "NOTES.TXT" }"#;
    const RECHERCHE: &str = "{ clic = [260.0, 64.0] }";
    let entree = essai.apres(
        "arrivee-entree",
        &format!(r#"{OUVERT}, {{ touche = "Entree" }}"#),
    );
    let clic = essai.apres("arrivee-clic", &format!("{OUVERT}, {RECHERCHE}"));
    assert!(
        clic.sous_l_adresse() == entree.sous_l_adresse(),
        "le clic dans la recherche n'a pas rendu le focus au champ avec sa bulle"
    );
    let frappe_apres_entree = essai.apres(
        "arrivee-entree-frappe",
        &format!(r#"{OUVERT}, {{ touche = "Entree" }}, {{ saisie = "rapport" }}"#),
    );
    let frappe_apres_clic = essai.apres(
        "arrivee-clic-frappe",
        &format!(r#"{OUVERT}, {RECHERCHE}, {{ saisie = "rapport" }}"#),
    );
    assert!(
        frappe_apres_clic.sous_l_adresse() == frappe_apres_entree.sous_l_adresse(),
        "la frappe après le clic n'est pas allée au champ qui a repris le focus"
    );

    // La frappe du même tour : la recherche la garde, le nom est abandonné (Échap ferme
    // ensuite la recherche, et la liste montre Photos sous son nom).
    let course = essai.apres(
        "arrivee-course",
        &format!(
            r#"{OUVERT}, {RECHERCHE}, {{ saisie = "rapport", aussitot = true }},
               {{ touche = "Echap" }}"#
        ),
    );
    let abandon = essai.apres(
        "arrivee-abandon",
        &format!(
            r#"{OUVERT}, {{ touche = "Echap" }}, {RECHERCHE}, {{ saisie = "rapport" }},
               {{ touche = "Echap" }}"#
        ),
    );
    assert!(
        course.sous_l_adresse() == abandon.sous_l_adresse(),
        "la frappe du même tour que le clic n'a pas abandonné le renommage"
    );
}

#[test]
fn ni_la_molette_ni_la_taille_de_la_fenetre_ne_renomment() {
    // 60 fichiers : la vue en montre six. Pendant un renommage, la molette ne fait rien ; une
    // fenêtre rapetissée ramène la ligne du champ dans la vue, sans valider le nom : le champ
    // garde son texte et le focus (R151).
    let fichiers: Vec<String> = (0..60)
        .map(|i| format!("\"f{i:02}.txt:{}\"", 100 + i))
        .collect();
    let fichiers = format!("fichiers = [{}]\n", fichiers.join(", "));
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &str| {
        let scenario = essai.scenario(nom, &format!("{fichiers}gestes = [{gestes}]"));
        essai.image(&scenario, &format!("{nom}.png"))
    };
    const MOLETTE: &str = "{ molette = [430.0, 200.0, -300.0] }";

    // La molette fait défiler la liste hors renommage…
    let choisi = rendre("molette-choisi", r#"{ choisir = "f02.txt" }"#);
    let defile = rendre(
        "molette-defile",
        &format!(r#"{{ choisir = "f02.txt" }}, {MOLETTE}"#),
    );
    assert!(
        defile.sous_l_adresse() != choisi.sous_l_adresse(),
        "la molette n'a pas fait défiler la liste"
    );
    // … et rien pendant.
    const EDITE: &str = r#"{ choisir = "f02.txt" }, { touche = "F2" }, { saisie = "autre" }"#;
    let edite = rendre("molette-edite", EDITE);
    let edite_molette = rendre("molette-edite-molette", &format!("{EDITE}, {MOLETTE}"));
    assert!(
        edite_molette.sous_l_adresse() == edite.sous_l_adresse(),
        "la molette a fait défiler la liste ou validé le nom"
    );

    // La fenêtre rapetisse sous la ligne de f04 : la ligne revient dans la vue, et la frappe
    // suivante va au champ, qui a gardé « autre ».
    let rapetissee = rendre(
        "taille-apres",
        r#"{ choisir = "f04.txt" }, { touche = "F2" }, { saisie = "autre" },
           { taille = [640.0, 300.0] }, { saisie = "2" }"#,
    );
    let petite = rendre(
        "taille-avant",
        r#"{ taille = [640.0, 300.0] }, { choisir = "f04.txt" }, { touche = "F2" },
           { saisie = "autre2" }"#,
    );
    assert_eq!(
        (rapetissee.largeur, rapetissee.hauteur),
        (640, 300),
        "taille de l'image"
    );
    assert!(
        rapetissee.sous_l_adresse() == petite.sous_l_adresse(),
        "la fenêtre rapetissée a validé le nom ou perdu le champ"
    );
}

#[test]
fn une_vue_plus_basse_qu_une_ligne_ne_ramene_pas_le_champ() {
    // F2 sur f04, puis une fenêtre si basse que la liste n'a plus 30 px : la ligne n'y tiendrait
    // pas, la vue ne cherche pas à l'y ramener (sinon la ramener et l'annonce de la vue se
    // relanceraient sans fin). Rendue à sa taille, la fenêtre retrouve le champ, son texte et son
    // focus.
    let fichiers: Vec<String> = (0..60)
        .map(|i| format!("\"f{i:02}.txt:{}\"", 100 + i))
        .collect();
    let fichiers = format!("fichiers = [{}]\n", fichiers.join(", "));
    let essai = Essai::nouveau();
    let rendre = |nom: &str, gestes: &str| {
        let scenario = essai.scenario(nom, &format!("{fichiers}gestes = [{gestes}]"));
        essai.image(&scenario, &format!("{nom}.png"))
    };
    let basse = rendre(
        "vue-basse",
        r#"{ choisir = "f04.txt" }, { touche = "F2" }, { saisie = "autre" },
           { taille = [640.0, 178.0] }"#,
    );
    assert_eq!((basse.largeur, basse.hauteur), (640, 178));
    let rendue = rendre(
        "vue-rendue",
        r#"{ choisir = "f04.txt" }, { touche = "F2" }, { saisie = "autre" },
           { taille = [640.0, 178.0] }, { taille = [640.0, 400.0] }, { saisie = "2" }"#,
    );
    let directe = rendre(
        "vue-directe",
        r#"{ choisir = "f04.txt" }, { touche = "F2" }, { saisie = "autre2" }"#,
    );
    assert!(
        rendue.sous_l_adresse() == directe.sous_l_adresse(),
        "la fenêtre rendue à sa taille a perdu le champ ou son texte"
    );
}

#[test]
fn les_raccourcis_tapes_dans_le_champ_ne_touchent_qu_au_nom() {
    // Ctrl+C, Ctrl+X, Suppr et Maj+Suppr dans le champ éditent son texte (sans presse-papiers
    // dans le rendu) : après Échap, rien n'a changé, ni fichier, ni opération, ni boîte.
    // Dans la liste, les mêmes touches agissent : la comparaison le verrait.
    let essai = Essai::nouveau();
    const F2: &str = r#"{ choisir = "notes.txt" }, { touche = "F2" }"#;
    let rien = essai.apres(
        "raccourcis-rien",
        &format!(r#"{F2}, {{ touche = "Echap" }}"#),
    );
    let raccourcis = essai.apres(
        "raccourcis-champ",
        &format!(
            r#"{F2}, {{ touche = "c", ctrl = true }}, {{ touche = "x", ctrl = true }},
               {{ touche = "Suppr" }}, {{ touche = "Suppr", maj = true }},
               {{ touche = "Echap" }}"#
        ),
    );
    assert!(
        raccourcis.sous_l_adresse() == rien.sous_l_adresse(),
        "un raccourci tapé dans le champ a agi hors du champ"
    );
    for (nom, touche) in [
        ("raccourcis-liste-x", r#"{ touche = "x", ctrl = true }"#),
        ("raccourcis-liste-suppr", r#"{ touche = "Suppr" }"#),
        (
            "raccourcis-liste-maj-suppr",
            r#"{ touche = "Suppr", maj = true }"#,
        ),
    ] {
        let liste = essai.apres(nom, &format!(r#"{{ choisir = "notes.txt" }}, {touche}"#));
        assert!(
            liste.sous_l_adresse() != rien.sous_l_adresse(),
            "{nom} : la touche n'a rien fait dans la liste"
        );
    }
}

#[test]
fn un_element_parti_pendant_son_renommage_le_ferme_et_le_dit() {
    // F2 sur notes.txt, « rapport » tapé, puis notes.txt supprimé par un autre programme : le
    // champ se ferme sans rien écrire, et la barre d'état dit pourquoi (R166). Le clavier est
    // revenu à la liste : Haut y fait la même chose que sans renommage (même liste, sans champ ;
    // avant Haut, seul l'anneau du clavier les distingue : F2 est une touche, le choix un clic).
    let essai = Essai::nouveau();
    const PART: &str = r#"{ disparait = "notes.txt" }"#;
    const RENOMME: &str = r#"{ choisir = "notes.txt" }, { touche = "F2" }, { saisie = "rapport" }"#;
    let liste = |image: &Image| image.bande(90, image.hauteur - 40).to_vec();
    let perdu = essai.apres("perdu", &format!("{RENOMME}, {PART}"));
    let sans = essai.apres(
        "perdu-sans",
        &format!(r#"{{ choisir = "notes.txt" }}, {PART}"#),
    );
    assert!(
        perdu.barre_d_etat() != sans.barre_d_etat(),
        "la barre d'état ne dit rien"
    );
    const HAUT: &str = r#"{ touche = "Haut" }"#;
    let perdu = essai.apres("perdu-haut", &format!("{RENOMME}, {PART}, {HAUT}"));
    let sans = essai.apres(
        "perdu-sans-haut",
        &format!(r#"{{ choisir = "notes.txt" }}, {PART}, {HAUT}"#),
    );
    assert!(
        liste(&perdu) == liste(&sans),
        "le champ est resté ouvert, ou Haut n'est pas arrivé à la liste"
    );
}

#[test]
fn le_clavier_revient_au_retour_quand_le_champ_s_est_ferme_fenetre_inactive() {
    // F2 sur notes.txt, « rapport » tapé, puis l'utilisateur passe dans une autre appli, et
    // notes.txt est supprimé : le champ se ferme fenêtre inactive, sans le focus à rendre (Slint
    // le retire à la désactivation), et Slint le lâche en le cachant. Au retour, le clavier
    // revient aux raccourcis : Haut fait la même chose que sans renommage (R164). Sans le retour,
    // Haut n'arrive nulle part : c'est ce que le test vérifie d'abord.
    let essai = Essai::nouveau();
    const RENOMME: &str = r#"{ choisir = "notes.txt" }, { touche = "F2" }, { saisie = "rapport" }"#;
    const PART: &str = r#"{ active = false }, { disparait = "notes.txt" }"#;
    const HAUT: &str = r#"{ touche = "Haut" }"#;
    let liste = |image: &Image| image.bande(90, image.hauteur - 40).to_vec();
    let sans_retour = essai.apres(
        "inactive-sans-retour",
        &format!("{RENOMME}, {PART}, {HAUT}"),
    );
    let sans_champ = essai.apres(
        "inactive-sans-champ",
        &format!(r#"{{ choisir = "notes.txt" }}, {PART}, {HAUT}"#),
    );
    assert!(
        liste(&sans_retour) != liste(&sans_champ),
        "fenêtre inactive, Haut est arrivé à la liste : le scénario ne reproduit plus le défaut"
    );
    const RETOUR: &str = r#"{ active = true }"#;
    let retour = essai.apres(
        "inactive-retour",
        &format!("{RENOMME}, {PART}, {RETOUR}, {HAUT}"),
    );
    let sans_champ = essai.apres(
        "inactive-retour-sans-champ",
        &format!(r#"{{ choisir = "notes.txt" }}, {PART}, {RETOUR}, {HAUT}"#),
    );
    assert!(
        liste(&retour) == liste(&sans_champ),
        "au retour, Haut n'est pas arrivé à la liste"
    );
}

#[test]
fn au_retour_le_clavier_reste_a_qui_l_avait() {
    // Inactive puis active de nouveau, la fenêtre ne déplace pas le clavier de qui l'avait : la
    // frappe suivante va au même endroit que sans ce passage, qu'il soit au champ de renommage,
    // à la recherche, au menu d'actions, au menu du chemin ou à la boîte de confirmation.
    let essai = Essai::nouveau();
    const AILLEURS: &str = r#"{ active = false }, { active = true }, "#;
    for (nom, avant, apres) in [
        (
            "retour-champ",
            r#"{ choisir = "notes.txt" }, { touche = "F2" }, { saisie = "rapport" }, "#,
            r#"{ saisie = "s" }"#,
        ),
        (
            "retour-recherche",
            r#"{ touche = "f", ctrl = true }, { saisie = "no" }, "#,
            r#"{ saisie = "z" }"#,
        ),
        (
            "retour-menu",
            // « … » ouvre le menu d'actions de la barre du bas.
            r#"{ choisir = "notes.txt" }, { clic = [276.0, 372.0] }, "#,
            r#"{ touche = "Bas" }"#,
        ),
        (
            "retour-menu-contextuel",
            // La touche Menu ouvre celui du clic droit, sous la ligne du curseur.
            r#"{ choisir = "notes.txt" }, { touche = "Menu" }, "#,
            r#"{ touche = "Bas" }"#,
        ),
        (
            // La barre latérale dépliée, « ··· », au début de l'adresse (à la même place quel que
            // soit le nom du dossier), ouvre le menu du chemin sur les dossiers repliés.
            "retour-menu-chemin",
            r#"{ touche = "b", ctrl = true }, { clic = [352.0, 64.0] }, "#,
            r#"{ touche = "Bas" }"#,
        ),
        (
            "retour-boite",
            r#"{ choisir = "notes.txt" }, { touche = "Suppr", maj = true }, "#,
            r#"{ touche = "Echap" }"#,
        ),
    ] {
        let attendue = essai.apres(&format!("{nom}-attendu"), &format!("{avant}{apres}"));
        let image = essai.apres(nom, &format!("{avant}{AILLEURS}{apres}"));
        assert!(
            image.sous_l_adresse() == attendue.sous_l_adresse(),
            "{nom} : le retour a déplacé le clavier"
        );
    }
}

#[test]
fn fermer_l_onglet_abandonne_son_renommage() {
    // Un second onglet sur le même dossier, F2 sur Photos, « NOTES.TXT » (refusé : le nom ne
    // se validerait pas) : Ctrl+W ferme pourtant l'onglet, son nom abandonné, comme à la croix
    // de la fenêtre (R156), et le premier onglet revient tel qu'il était. (Un renommage du
    // rendu est simulé : un nom libre, validé ou non, laisserait la même image.)
    let essai = Essai::nouveau();
    const ONGLET: &str = r#"{ touche = "t", ctrl = true }"#;
    const FERMER: &str = r#"{ touche = "w", ctrl = true }"#;
    let ferme = essai.apres(
        "onglet-renomme-ferme",
        &format!(
            r#"{ONGLET}, {{ choisir = "Photos" }}, {{ touche = "F2" }},
               {{ saisie = "NOTES.TXT" }}, {FERMER}"#
        ),
    );
    let rien = essai.apres("onglet-ferme", &format!("{ONGLET}, {FERMER}"));
    assert!(
        ferme.sous_l_adresse() == rien.sous_l_adresse(),
        "Ctrl+W a gardé l'onglet et son nom"
    );
}

#[test]
fn un_element_cree_sous_la_boite_n_ouvre_pas_de_renommage() {
    // Ctrl+Maj+N puis Maj+Suppr aussitôt : la boîte s'ouvre pour notes.txt et prend le clavier.
    // Le dossier créé arrive, choisi, et la boîte se ferme (le choix a changé) ; son nom ne
    // passe pas en renommage, le focus étant ailleurs à son arrivée (R165), et le clavier
    // revient aux raccourcis (R161). Même image qu'un renommage ouvert puis abandonné, suivi de
    // Haut, qui ne bouge rien sur la première ligne mais montre l'anneau du clavier, comme
    // Maj+Suppr l'a montré.
    let essai = Essai::nouveau();
    const CREE: &str = r#"{ choisir = "notes.txt" }, { touche = "N", ctrl = true, maj = true }"#;
    const ARRIVE: &str = r#"{ apparait = "Nouveau dossier/" }"#;
    let avec_boite = essai.apres(
        "cree-boite",
        &format!(r#"{CREE}, {{ touche = "Suppr", maj = true }}, {ARRIVE}"#),
    );
    let abandonne = essai.apres(
        "cree-abandonne",
        &format!(r#"{CREE}, {ARRIVE}, {{ touche = "Echap" }}, {{ touche = "Haut" }}"#),
    );
    assert!(
        avec_boite.sous_l_adresse() == abandonne.sous_l_adresse(),
        "le dossier arrivé sous la boîte est passé en renommage"
    );
}

#[test]
fn chercher_avant_l_arrivee_d_un_element_cree_n_ouvre_pas_de_renommage() {
    // Ctrl+Maj+N, puis Ctrl+F et « no » avant que le dossier arrive, puis « tes » : chercher
    // est un geste, le dossier n'est ni choisi ni mis en renommage à son arrivée (R165), et
    // toute la frappe reste dans la recherche (« notes »), comme sans création.
    let essai = Essai::nouveau();
    const SUITE: &str = r#"{ touche = "f", ctrl = true }, { saisie = "no" },
        { apparait = "Nouveau dossier/" }, { saisie = "tes" }"#;
    let cree = essai.apres(
        "chercher-cree",
        &format!(
            r#"{{ choisir = "notes.txt" }}, {{ touche = "N", ctrl = true, maj = true }}, {SUITE}"#
        ),
    );
    let sans = essai.apres(
        "chercher-sans",
        &format!(r#"{{ choisir = "notes.txt" }}, {SUITE}"#),
    );
    assert!(
        cree.sous_l_adresse() == sans.sous_l_adresse(),
        "le dossier créé a été choisi ou mis en renommage après Ctrl+F"
    );
}

#[test]
fn un_element_cree_n_ouvre_pas_de_renommage_si_le_focus_est_dans_la_recherche() {
    // La recherche ouverte, un clic sur notes.txt (le focus la quitte), Ctrl+Maj+N, puis un
    // clic dans la recherche, qui ne passe pas par le Rust : le dossier arrive choisi, mais
    // son nom ne passe pas en renommage, le focus étant dans la recherche (R165) ; la frappe y
    // reste (« zz » ne montre plus rien).
    let essai = Essai::nouveau();
    const AVANT: &str = r#"{ touche = "f", ctrl = true }, { clic = [300.0, 207.0] }"#;
    const APRES: &str = r#"{ clic = [260.0, 64.0] }, { apparait = "Nouveau dossier/" },
        { saisie = "zz" }"#;
    let cree = essai.apres(
        "focus-recherche-cree",
        &format!(r#"{AVANT}, {{ touche = "N", ctrl = true, maj = true }}, {APRES}"#),
    );
    let sans = essai.apres("focus-recherche-sans", &format!("{AVANT}, {APRES}"));
    assert!(
        cree.sous_l_adresse() == sans.sous_l_adresse(),
        "le renommage a pris le focus à la recherche"
    );
}

#[test]
fn les_boutons_de_la_boite_repondent_au_survol_et_a_l_appui() {
    // Au repos, « Annuler » et « Supprimer » ont le même fond ; au survol et à l'appui,
    // « Annuler » prend le voile `appui`, « Supprimer » `danger-fond` (R160). Les deux boutons
    // sont sur la bande 233..266 de la boîte, à 640 × 400.
    let essai = Essai::nouveau();
    // Sourde aux clics quand elle s'ouvre (R2674).
    const BOITE: &str =
        r#"{ choisir = "notes.txt" }, { touche = "Suppr", maj = true }, { attendre = 500 }"#;
    let bande = |image: &Image| image.bande(233, 266).to_vec();
    let repos = bande(&essai.apres("boutons-repos", BOITE));
    for (nom, geste) in [
        ("boutons-survol-supprimer", "{ survol = [482.0, 249.0] }"),
        ("boutons-appui-supprimer", "{ appui = [482.0, 249.0] }"),
        ("boutons-survol-annuler", "{ survol = [384.0, 249.0] }"),
        ("boutons-appui-annuler", "{ appui = [384.0, 249.0] }"),
    ] {
        let image = essai.apres(nom, &format!("{BOITE}, {geste}, {{ attendre = 400 }}"));
        assert!(bande(&image) != repos, "{nom} : le bouton n'a pas changé");
    }
}

#[test]
fn la_boite_de_suppression_ne_confirme_que_supprimer() {
    // Maj+Suppr ouvre la boîte (R48). Entrée seule (« Annuler » a le focus), Échap et un clic
    // sur le voile la ferment de la même façon ; Tab puis Entrée confirme, et l'avis de la
    // suppression (simulée : rien n'est effacé) se lit dans la barre d'état.
    let essai = Essai::nouveau();
    // Sourde aux clics quand elle s'ouvre (R2674).
    const BOITE: &str =
        r#"{ choisir = "notes.txt" }, { touche = "Suppr", maj = true }, { attendre = 500 }"#;
    let ouverte = essai.apres("boite-ouverte", BOITE);
    let entree = essai.apres(
        "boite-entree",
        &format!(r#"{BOITE}, {{ touche = "Entree" }}"#),
    );
    let echap = essai.apres(
        "boite-echap",
        &format!(r#"{BOITE}, {{ touche = "Echap" }}"#),
    );
    let voile = essai.apres(
        "boite-voile",
        &format!("{BOITE}, {{ clic = [4.0, 396.0] }}"),
    );
    let confirmee = essai.apres(
        "boite-confirmee",
        &format!(r#"{BOITE}, {{ touche = "Tab" }}, {{ touche = "Entree" }}"#),
    );
    assert!(
        echap.sous_l_adresse() != ouverte.sous_l_adresse(),
        "Échap n'a pas fermé la boîte"
    );
    assert!(
        entree.sous_l_adresse() == echap.sous_l_adresse(),
        "Entrée seule a confirmé"
    );
    assert!(
        voile.sous_l_adresse() == echap.sous_l_adresse(),
        "le voile n'a pas renoncé"
    );
    assert!(
        confirmee.barre_d_etat() != echap.barre_d_etat(),
        "Tab puis Entrée n'a pas confirmé"
    );
}
