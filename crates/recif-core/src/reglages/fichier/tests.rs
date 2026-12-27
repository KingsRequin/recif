use std::fmt::Write;

use super::*;
use crate::reglages::{FavoriRetire, FavoriVise};

mod regles;

const PLEIN: &str = r##"# Mes réglages, à la main.

version = 1
dossier_demarrage = "D:\\Atelier"   # le plus utile
couleur_preferee = "bleu" # Récif ne la connaît pas
theme   =   'clair'

# Mes disques.
[roles_disques]
e = "Musique" # pas « Données »
Z = ""

[raccourcis]
# Celui de gauche.
copier_en_face = "Ctrl+Maj+D"

# Le premier.
[[favoris]]
nom = "Un"
chemin = 'D:\un'
picto = "folder"
note = "à moi"

[[favoris]]
nom = "Deux" # deux
chemin = 'D:\deux'
picto = "image"

[a_moi]
x = [1, 2,
  3] # trois
"##;

fn changer(texte: &str, changements: &[Changement]) -> String {
    let neuf = reecrire(Some(texte.as_bytes()), changements).unwrap();
    String::from_utf8(neuf).unwrap()
}

fn lu(texte: &str) -> (Reglages, Constat) {
    lire(Some(texte.as_bytes()))
}

fn favori(nom: &str, chemin: &str, picto: &str) -> Favori {
    Favori::new(nom, chemin, picto)
}

#[test]
fn chaque_cle_se_lit() {
    let (r, constat) = lu(PLEIN);
    assert_eq!(constat, Constat::Bon);
    assert_eq!(r.theme, ChoixDuTheme::Clair);
    assert_eq!(r.dossier_demarrage, r"D:\Atelier");
    assert_eq!(r.role_du_disque('E'), Some("Musique"));
    assert_eq!(r.role_du_disque('C'), None, "le reste d'origine");
    assert_eq!(r.role_du_disque('Z'), None, "un rôle vide n'en est pas un");
    assert_eq!(r.raccourcis["copier_en_face"], "Ctrl+Maj+D");
    assert_eq!(
        r.favoris,
        [
            favori("Un", r"D:\un", "folder"),
            favori("Deux", r"D:\deux", "image")
        ]
    );
    let (r, constat) = lu("voir_caches = true");
    assert_eq!(constat, Constat::Bon);
    assert!(r.voir_caches);
    assert_eq!(r.favoris, Reglages::default().favoris);
    assert_eq!(lire(None), (Reglages::default(), Constat::Absent));
}

#[test]
fn une_valeur_fausse_ne_perd_qu_elle() {
    for (texte, cle) in [
        ("theme = 3\n", "theme"),
        ("theme = \"rouge\"\n", "theme"),
        ("[theme]\nx = 1\n", "theme"),
        ("dossier_demarrage = \" \"\n", "dossier_demarrage"),
        ("voir_caches = \"oui\"\n", "voir_caches"),
        ("favoris = 1\n", "favoris"),
        ("[favoris]\nnom = \"a\"\n", "favoris"),
        ("roles_disques = []\n", "roles_disques"),
        ("couleurs_disques.E = \"fuchsia\"\n", "couleurs_disques.E"),
        ("hotes_caches = \"alpha\"\n", "hotes_caches"),
        ("raccourcis.copier = 2\n", "raccourcis.copier"),
        ("version = \"une\"\n", "version"),
        ("vue_par_defaut = 1\n", "vue_par_defaut"),
    ] {
        let (r, constat) = lu(texte);
        assert_eq!(constat, Constat::Fausses(vec![cle.into()]), "{texte}");
        assert_eq!(r, Reglages::default(), "{texte}");
        // Ses voisines valent, et un autre changement la laisse où elle est.
        let raccourci = Changement::Raccourci("coller".into(), Some("F2".into()));
        let autre = match cle {
            "raccourcis.copier" => Changement::Theme(ChoixDuTheme::Sombre),
            _ => raccourci,
        };
        let neuf = changer(texte, &[autre]);
        for ligne in texte.lines() {
            assert!(neuf.contains(ligne), "{neuf}");
        }
    }
}

#[test]
fn dans_une_table_ou_une_liste_seul_l_element_faux_se_perd() {
    let texte = "favoris = [1, { nom = 'A', chemin = 'D:\\a', picto = 'folder' }, { nom = 'B' }]\n\
                 hotes_caches = ['alpha', 2]\n\
                 roles_disques = { E = 'Musique', EE = 'x', F = 1 }\n\
                 vue_par_defaut = { genre = 'miniatures', mini = 'grande', colonne = 'taille' }\n";
    let (r, constat) = lu(texte);
    let fausses = [
        "vue_par_defaut.mini",
        "favoris",
        "roles_disques.EE",
        "roles_disques.F",
        "hotes_caches",
    ];
    assert_eq!(
        constat,
        Constat::Fausses(fausses.map(String::from).to_vec())
    );
    assert_eq!(r.favoris, [favori("A", r"D:\a", "folder")]);
    assert!(r.hotes_caches.iter().eq(["alpha"]));
    assert_eq!(r.role_du_disque('E'), Some("Musique"));
    assert_eq!(r.role_du_disque('F'), None);
    assert_eq!(r.vue_par_defaut.vue.genre, GenreVue::Miniatures);
    assert_eq!(r.vue_par_defaut.vue.mini, Affichage::default().vue.mini);
    assert_eq!(r.vue_par_defaut.tri.colonne, Colonne::Taille);
}

#[test]
fn une_valeur_fausse_se_remplace_quand_sa_cle_change() {
    let sombre = Changement::Theme(ChoixDuTheme::Sombre);
    let texte = "theme = 3 # ici\nvoir_caches = 'oui'\n";
    assert_eq!(
        changer(texte, &[sombre]),
        "theme = \"sombre\" # ici\nvoir_caches = 'oui'\n"
    );
    // Remise à ce qu'elle vaut déjà, elle s'en va.
    let origine = Changement::Theme(ChoixDuTheme::CommeWindows);
    assert_eq!(changer(texte, &[origine]), "# ici\nvoir_caches = 'oui'\n");
    let role = Changement::Role('E', Some("Musique".into()));
    assert_eq!(
        changer("roles_disques = 1\n", &[role]),
        "roles_disques = { E = \"Musique\" }\n"
    );
    let retirer = Changement::Favoris(GesteDeFavori::Retirer(r"%USERPROFILE%\Music".into()));
    let (r, constat) = lu(&changer("favoris = 1\n", &[retirer]));
    assert_eq!((r.favoris.len(), constat), (4, Constat::Bon));
}

#[test]
fn un_fichier_abime_n_est_jamais_reecrit() {
    let caches = [Changement::Caches(true)];
    for (octets, ligne) in [
        (&b"theme = 'clair'\n\nvoir_caches = = 1\n"[..], 3),
        // Une clé en double : laquelle vaut ? À la main de le dire.
        (b"theme = 'clair'\ntheme = 'sombre'\n", 2),
        (b"[raccourcis]\n[raccourcis]\n", 2),
        (b"\xEF\xBB\xBFtheme = 'clair'\r\nx\r\n", 2),
        (b"theme = 'clair'\n# \xFF\n", 2),
        // UTF-16, et un fichier que le disque a rendu nul.
        (b"\xFF\xFEt\0", 1),
        (&[0; 40], 1),
    ] {
        let (r, constat) = lire(Some(octets));
        let dite = matches!(constat, Constat::Abime { ligne: l, .. } if l == ligne);
        assert!(dite, "{octets:?} : {constat:?}");
        assert_eq!(r, Reglages::default());
        assert_eq!(reecrire(Some(octets), &caches), Err(constat));
    }
}

#[test]
fn une_version_plus_recente_non_plus() {
    let texte = "version = 2\ntheme = 'clair'\nvoir_caches = 'demain'\n";
    let (r, constat) = lu(texte);
    assert_eq!(constat, Constat::PlusRecent);
    assert_eq!(r.theme, ChoixDuTheme::Clair, "ce qui se comprend vaut");
    let refus = reecrire(Some(texte.as_bytes()), &[Changement::Caches(true)]);
    assert_eq!(refus, Err(Constat::PlusRecent));
}

#[test]
fn le_fichier_nait_avec_sa_version_et_la_cle_changee() {
    let neuf = reecrire(None, &[Changement::Caches(true)]).unwrap();
    assert_eq!(neuf, b"version = 1\nvoir_caches = true\n");
    // Un fichier vidé à la main garde ce qu'il est.
    assert_eq!(
        changer("", &[Changement::Caches(true)]),
        "voir_caches = true\n"
    );
}

#[test]
fn une_cle_remise_d_origine_s_efface() {
    let aller = [
        Changement::Theme(ChoixDuTheme::Sombre),
        Changement::Depart(r"D:\a b".into()),
        Changement::Vue(ChampDeVue::Genre(GenreVue::Miniatures)),
        Changement::Vue(ChampDeVue::Mini(200)),
        Changement::Vue(ChampDeVue::Colonne(Colonne::Taille)),
        Changement::Vue(ChampDeVue::Croissant(false)),
        Changement::Vue(ChampDeVue::Groupe(Groupement::Type)),
        Changement::Vue(ChampDeVue::DossiersDAbord(false)),
        Changement::Caches(true),
        Changement::Role('e', Some("Musique".into())),
        Changement::Role('C', Some("Socle".into())),
        Changement::CouleurDuDisque('E', Some(Couleur::Musique)),
        Changement::Hote("alpha".into(), true),
        Changement::Hote("bêta".into(), true),
        Changement::Raccourci("copier_en_face".into(), Some("Ctrl+Maj+D".into())),
        Changement::Raccourci("coller".into(), Some(String::new())),
        Changement::Favoris(GesteDeFavori::Nommer(
            r"%USERPROFILE%\Music".into(),
            "Sons".into(),
        )),
    ];
    let retour = [
        Changement::Theme(ChoixDuTheme::CommeWindows),
        Changement::Depart(String::new()),
        Changement::Vue(ChampDeVue::Genre(GenreVue::Details)),
        Changement::Vue(ChampDeVue::Mini(Affichage::default().vue.mini)),
        Changement::Vue(ChampDeVue::Colonne(Colonne::Nom)),
        Changement::Vue(ChampDeVue::Croissant(true)),
        Changement::Vue(ChampDeVue::Groupe(Groupement::Aucun)),
        Changement::Vue(ChampDeVue::DossiersDAbord(true)),
        Changement::Caches(false),
        Changement::Role('E', None),
        Changement::Role('C', None),
        Changement::CouleurDuDisque('E', None),
        Changement::Hote("alpha".into(), false),
        Changement::Hote("bêta".into(), false),
        Changement::Raccourci("copier_en_face".into(), None),
        Changement::Raccourci("coller".into(), None),
        Changement::Favoris(GesteDeFavori::Nommer(
            r"%USERPROFILE%\Music".into(),
            "Musique".into(),
        )),
    ];
    let plein = reecrire(None, &aller).unwrap();
    let mut voulus = Reglages::default();
    for changement in &aller {
        assert!(changement.appliquer(&mut voulus));
    }
    assert_eq!(lire(Some(&plein)), (voulus, Constat::Bon));
    let vide = reecrire(Some(&plein), &retour).unwrap();
    let vide = String::from_utf8(vide).unwrap();
    assert_eq!(vide.trim(), "version = 1");
}

#[test]
fn les_favoris_absents_s_ecrivent_en_entier_au_premier_geste() {
    let neuf = changer(
        "version = 1\n",
        &[Changement::Favoris(GesteDeFavori::Retirer(
            r"%USERPROFILE%\Pictures".into(),
        ))],
    );
    let mut voulu = String::from("version = 1\n");
    for (nom, chemin, picto) in [
        ("Bureau", r"%USERPROFILE%\Desktop", "monitor"),
        ("Téléchargements", r"%USERPROFILE%\Downloads", "download"),
        ("Documents", r"%USERPROFILE%\Documents", "file-text"),
        ("Musique", r"%USERPROFILE%\Music", "audio-lines"),
    ] {
        write!(
            voulu,
            "\n[[favoris]]\nnom = \"{nom}\"\nchemin = '{chemin}'\npicto = \"{picto}\"\n"
        )
        .unwrap();
    }
    assert_eq!(neuf, voulu);
}

#[test]
fn un_favori_part_avance_et_se_renomme_sans_toucher_aux_autres() {
    let geste = |g| changer(PLEIN, &[Changement::Favoris(g)]);
    let sans = |texte: &str| PLEIN.replace(texte, "");
    assert_eq!(
        geste(GesteDeFavori::Retirer(r"d:\DEUX".into())),
        PLEIN.replace(
            "[[favoris]]\nnom = \"Deux\" # deux\nchemin = 'D:\\deux'\npicto = \"image\"\n",
            "# deux\n"
        )
    );
    assert_eq!(
        geste(GesteDeFavori::Nommer(r"D:\deux".into(), "II".into())),
        PLEIN.replace("\"Deux\"", "\"II\"")
    );
    let un = "# Le premier.\n[[favoris]]\nnom = \"Un\"\nchemin = 'D:\\un'\npicto = \"folder\"\nnote = \"à moi\"\n";
    let deux = "[[favoris]]\nnom = \"Deux\" # deux\nchemin = 'D:\\deux'\npicto = \"image\"\n";
    let echanges = PLEIN.replace(&format!("{un}\n{deux}"), &format!("{deux}\n{un}"));
    assert_ne!(echanges, PLEIN);
    assert_eq!(
        geste(GesteDeFavori::Avancer(r"D:\deux".into(), -1)),
        echanges
    );
    assert_eq!(geste(GesteDeFavori::Avancer(r"D:\un".into(), 5)), echanges);
    assert_eq!(
        geste(GesteDeFavori::Avancer(r"D:\un".into(), -1)),
        sans("\0")
    );
}

/// Retiré puis remis, il revient à son rang, sous une entrée neuve ; une valeur fausse ne compte pas.
#[test]
fn un_favori_retire_se_remet_a_son_rang() {
    let liste = |noms: &[&str]| {
        let un = |nom: &&str| match *nom {
            "faux" => "  { nom = 'Faux' },\n".to_owned(),
            nom => format!("  {{ nom = '{nom}', chemin = 'D:\\{nom}', picto = 'x' }},\n"),
        };
        let elements: String = noms.iter().map(un).collect();
        format!("favoris = [\n{elements}]\n")
    };
    let texte = liste(&["a", "faux", "b", "c"]);
    let lus = lire(Some(texte.as_bytes())).0.favoris;
    for (rang, chemin) in [(0, r"D:\a"), (1, r"D:\b"), (2, r"D:\c")] {
        let retire = FavoriRetire::de(&lus, &chemin.into()).unwrap();
        let gestes = [
            GesteDeFavori::Retirer(chemin.into()),
            GesteDeFavori::Remettre(retire),
        ];
        let neuf = changer(&texte, &gestes.map(Changement::Favoris));
        let relus = lire(Some(neuf.as_bytes())).0.favoris;
        assert_eq!(relus, lus, "{rang} : {neuf}");
        assert!(neuf.contains("{ nom = 'Faux' }"));
    }
}

/// Celui qui reste garde sa place et ce que la main y a noté ; l'autre part, sans ses voisins.
#[test]
fn deux_favoris_qui_se_rejoignent_n_en_font_plus_qu_un() {
    let texte = "[[favoris]]\nnom = 'a'\nchemin = 'Q:\\a'\npicto = 'x'\nnote = 1 # à moi\n\n[[favoris]]\nnom = 'Faux'\n\n[[favoris]]\nnom = 'Mien'\nchemin = 'Q:\\b'\npicto = 'y'\n";
    let suivre = GesteDeFavori::Suivre(vec![(r"Q:\b".into(), r"Q:\a".into())]);
    let neuf = changer(texte, &[Changement::Favoris(suivre)]);
    assert_eq!(
        neuf.trim_end(),
        "[[favoris]]\nnom = \"Mien\"\nchemin = 'Q:\\a'\npicto = \"y\"\nnote = 1 # à moi\n\n[[favoris]]\nnom = 'Faux'"
    );
}

#[test]
fn un_champ_de_la_vue_ne_defait_pas_les_autres() {
    let genre = |genre| [Changement::Vue(ChampDeVue::Genre(genre))];
    let texte = "[vue_par_defaut]\ncolonne = 'taille'\nmini = 'x'\n";
    let neuf = changer(texte, &genre(GenreVue::Miniatures));
    assert_eq!(neuf, format!("{texte}genre = \"miniatures\"\n"));
    assert_eq!(changer(&neuf, &genre(GenreVue::Details)), texte);
}

/// Un geste reconnaît que la main a touché à ce qu'il vise, et à rien d'autre.
#[test]
fn une_empreinte_ne_suit_que_ce_que_le_geste_vise() {
    let a = "{ nom = 'A', chemin = 'D:\\a', picto = 'x' }";
    let texte =
        format!("theme = 1\nroles_disques.e = 'x'\nhotes_caches = ['a']\nfavoris = [{a}]\n");
    let theme = Changement::Theme(ChoixDuTheme::Sombre);
    let role = Changement::Role('E', None);
    let hote = Changement::Hote("a".into(), false);
    let retirer = Changement::Favoris(GesteDeFavori::Retirer(r"D:\a".into()));
    let tous = [theme, role, hote, retirer];
    for (de, vers, touches) in [
        ("theme = 1", "theme = 'clair'", [true, false, false, false]),
        ("e = 'x'", "E = 'y'", [false, true, false, false]),
        ("e = 'x'", "F = 'x'", [false, true, false, false]),
        ("['a']", "['a', 'b']", [false; 4]),
        ("['a']", "['b']", [false, false, true, false]),
        ("[{", "[ 3, {", [false; 4]),
        ("'x' }", "'y' }", [false, false, false, true]),
        ("theme", "moi = 1\ntheme", [false; 4]),
    ] {
        let neuf = texte.replacen(de, vers, 1);
        assert_ne!(neuf, texte);
        let bouge = tous.each_ref().map(|changement| {
            let [avant, apres] = [&texte, &neuf].map(|t| changement.empreinte(Some(t.as_bytes())));
            avant != apres
        });
        assert_eq!(bouge, touches, "{neuf}");
    }
}

/// Mal écrit, le fichier dit encore ce que valent les clés que la faute ne touche pas.
#[test]
fn une_empreinte_se_lit_malgre_une_faute_ailleurs() {
    let theme = Changement::Theme(ChoixDuTheme::Sombre);
    let hote = Changement::Hote("a".into(), true);
    for (texte, attendus) in [
        ("theme = \nhotes_caches = ['a']\n", ["", "true"]),
        (
            "theme = 'clair'\nvoir_caches = oui\nfavoris = [\n",
            ["'clair'", "false"],
        ),
        (
            "[[[\ntheme = 'clair'\n'\nhotes_caches = ['a",
            ["'clair'", "false"],
        ),
        ("", ["", "false"]),
    ] {
        let lues = [&theme, &hote].map(|c| c.empreinte(Some(texte.as_bytes())));
        assert_eq!(lues, attendus, "{texte}");
    }
    // Trop de fautes, ou pas du texte : rien ne s'en lit, et cela finit.
    let trop = "x = \n".repeat(200_000) + "theme = 'clair'\n";
    assert_eq!(theme.empreinte(Some(trop.as_bytes())), "");
    assert_eq!(theme.empreinte(Some(b"\xff\xfe")), "");
}

#[test]
fn les_listes_en_ligne_gardent_leur_forme() {
    let texte = "favoris = [\n  { nom = 'A', chemin = 'D:\\a', picto = 'x' }, # le mien\n  \
                 { nom = 'B', chemin = 'D:\\b', picto = 'x' },\n  7,\n]\nhotes_caches = [ 'alpha', 'bêta' ]\n";
    let ajout = GesteDeFavori::Ajouter(favori("C", r"D:\c", "folder"));
    let neuf = changer(texte, &[Changement::Favoris(ajout)]);
    assert!(
        neuf.contains("  7,\n  { nom = \"C\", chemin = 'D:\\c', picto = \"folder\" },\n]\n"),
        "{neuf}"
    );
    let retrait = GesteDeFavori::Retirer(r"D:\a".into());
    let neuf = changer(texte, &[Changement::Favoris(retrait)]);
    assert!(
        neuf.starts_with("favoris = [\n   # le mien\n  { nom = 'B'"),
        "{neuf}"
    );
    let hotes = |changements: &[Changement]| {
        let neuf = changer(texte, changements);
        neuf.lines().last().unwrap().to_owned()
    };
    let hote = |nom: &str, cache| Changement::Hote(nom.into(), cache);
    assert_eq!(hotes(&[hote("alpha", false)]), "hotes_caches = [ 'bêta' ]");
    assert_eq!(hotes(&[hote("bêta", false)]), "hotes_caches = [ 'alpha' ]");
    assert_eq!(
        hotes(&[hote("c", true)]),
        "hotes_caches = [ 'alpha', 'bêta', \"c\" ]"
    );
    assert_eq!(hotes(&[hote("alpha", false), hote("bêta", false)]), "]");
}

#[test]
fn une_liste_videe_garde_ses_commentaires() {
    let texte = "hotes_caches = [\n  'alpha', # le vieux\n]\n";
    let neuf = changer(texte, &[Changement::Hote("alpha".into(), false)]);
    assert_eq!(neuf, "hotes_caches = [\n   # le vieux\n]\n");
}

#[test]
fn une_table_en_ligne_ou_pointee_le_reste() {
    let role = |lettre, role: Option<&str>| Changement::Role(lettre, role.map(str::to_owned));
    let en_ligne = "roles_disques = { E = 'x', G = 'y' } # ici\n";
    for (changement, voulu) in [
        (role('E', None), "{ G = 'y' }"),
        (role('G', None), "{ E = 'x' }"),
        (role('E', Some("z")), "{ E = \"z\", G = 'y' }"),
        (role('H', Some("z")), "{ E = 'x', G = 'y', H = \"z\" }"),
    ] {
        let voulu = format!("roles_disques = {voulu} # ici\n");
        assert_eq!(changer(en_ligne, &[changement]), voulu);
    }
    let rien = changer(en_ligne, &[role('E', None), role('G', None)]);
    assert_eq!(rien, "# ici\n");
    let pointee = "roles_disques.E = 'x'\n[a]\n";
    assert_eq!(
        changer(pointee, &[role('H', Some("z"))]),
        "roles_disques.E = 'x'\nroles_disques.H = \"z\"\n[a]\n"
    );
    assert_eq!(changer(pointee, &[role('E', None)]), "[a]\n");
}

#[test]
fn une_forme_qui_ne_se_change_pas_sans_perte_est_refusee() {
    for texte in ["[voir_caches]\nx = 1\n", "[[voir_caches]]\nx = 1\n"] {
        let refus = reecrire(Some(texte.as_bytes()), &[Changement::Caches(true)]);
        assert_eq!(
            refus,
            Err(Constat::Fausses(vec!["voir_caches".into()])),
            "{texte}"
        );
    }
}

#[test]
fn fins_de_ligne_windows_et_bom_gardes() {
    let texte = format!("\u{feff}{}", PLEIN.replace('\n', "\r\n"));
    let neuf = changer(
        &texte,
        &[
            Changement::Caches(true),
            Changement::Theme(ChoixDuTheme::Sombre),
            Changement::Role('F', Some("Copies".into())),
            Changement::Vue(ChampDeVue::Genre(GenreVue::Miniatures)),
            Changement::Hote("alpha".into(), true),
            Changement::Favoris(GesteDeFavori::Ajouter(favori("C", r"D:\c", "folder"))),
        ],
    );
    assert!(neuf.starts_with("\u{feff}# Mes réglages"));
    assert_eq!(neuf.matches('\n').count(), neuf.matches("\r\n").count());
    assert_eq!(neuf.matches('\r').count(), neuf.matches("\r\n").count());
    assert_eq!(neuf.matches('\u{feff}').count(), 1);
}

#[test]
fn un_texte_se_retrouve_quel_qu_il_soit() {
    for texte in [
        "",
        "'",
        "\"\\",
        "a\nb",
        "\u{7f}\u{1}",
        "D:\\l'été",
        "# non",
        "]",
    ] {
        let changements = [
            Changement::Raccourci(texte.into(), Some(texte.into())),
            Changement::Hote(texte.into(), true),
        ];
        let neuf = reecrire(None, &changements).unwrap();
        let (r, constat) = lire(Some(&neuf));
        assert_eq!(constat, Constat::Bon);
        assert_eq!(r.raccourcis[texte], texte);
        assert!(r.hotes_caches.contains(texte));
    }
}

/// Remplacer ou retirer une valeur qui porte un commentaire le perdrait : c'est refusé, et rien ne change.
#[test]
fn un_commentaire_dans_une_valeur_ne_part_pas_avec_elle() {
    let sombre = Changement::Theme(ChoixDuTheme::Sombre);
    let retirer = Changement::Favoris(GesteDeFavori::Retirer(r"D:\a".into()));
    let liste = "[ # à revoir\n  1 ]";
    let un = "[[favoris]]\nnom = 'A'\nchemin = 'D:\\a'\npicto = 'x'\n";
    for (texte, changement) in [
        (format!("theme = {liste}\n"), sombre),
        (
            format!("roles_disques.E = {liste}\n"),
            Changement::Role('E', Some("Sons".into())),
        ),
        (
            format!("roles_disques.Q = {liste}\n"),
            Changement::Role('Q', None),
        ),
        (
            format!("roles_disques = {{ E = {liste} }}\n"),
            Changement::Role('E', Some("Sons".into())),
        ),
        (
            format!("hotes_caches = {{ x = {liste} }}\n"),
            Changement::Hote("a".into(), true),
        ),
        (format!("{un}note = {liste}\n"), retirer),
    ] {
        let refus = reecrire(Some(texte.as_bytes()), &[changement]);
        assert!(
            matches!(refus, Err(Constat::Fausses(_))),
            "{texte}\n{refus:?}"
        );
    }
}

/// Le commentaire au bout d'un élément reste le sien quand un autre arrive après lui.
#[test]
fn un_element_ajoute_ne_prend_pas_le_commentaire_du_dernier() {
    let ajout = [Changement::Hote("c".into(), true)];
    for (texte, voulu) in [
        (
            "[\n  'a', # au a\n  'b' # au b\n]\n",
            "[\n  'a', # au a\n  'b', # au b\n  \"c\"\n]\n",
        ),
        ("[\n  'b', # au b\n]\n", "[\n  'b', # au b\n  \"c\",\n]\n"),
        ("[ 'a', 'b' ]\n", "[ 'a', 'b', \"c\" ]\n"),
    ] {
        assert_eq!(
            changer(&format!("hotes_caches = {texte}"), &ajout),
            format!("hotes_caches = {voulu}")
        );
    }
}

#[test]
fn un_nombre_qui_n_en_est_pas_un_ne_bloque_rien() {
    let neuf = changer(
        "moi = nan\nplus = { x = [-nan] }\n",
        &[Changement::Caches(true)],
    );
    assert!(neuf.contains("voir_caches = true"), "{neuf}");
}

#[test]
fn un_fichier_enorme_ne_se_lit_pas() {
    let enorme = "# x\n".repeat(300_000);
    assert!(matches!(lu(&enorme).1, Constat::Abime { ligne: 1, .. }));
}
