//! Un Markdown lu en blocs.

use super::*;

fn blocs(contenu: &str) -> Vec<BlocMd> {
    markdown(contenu).blocs
}

fn markdown(contenu: &str) -> MarkdownLu {
    let dossier = TempDir::new().unwrap();
    let chemin = dossier.path().join("a.md");
    fs::write(&chemin, contenu).unwrap();
    lire_markdown(&chemin, &valable()).unwrap()
}

fn bloc(genre: GenreBloc, source: &str) -> BlocMd {
    BlocMd {
        genre,
        source: source.into(),
        code: Vec::new(),
        colonnes: 0,
        coupe: false,
    }
}

fn element(marque: &str, niveau: u8, source: &str) -> BlocMd {
    let genre = GenreBloc::Element {
        marque: marque.into(),
        niveau,
        chiffres: 0,
    };
    bloc(genre, source)
}

#[test]
fn markdown_en_blocs() {
    let lus = blocs("# Titre\n\nUn *mot*.\n\n- a\n- b\n\n```rust\nfn x() {}\n```\n");
    assert_eq!(
        lus[..4],
        [
            bloc(GenreBloc::Titre(1), "Titre"),
            bloc(GenreBloc::Paragraphe, "Un *mot*."),
            element("•", 1, "a"),
            element("•", 1, "b"),
        ]
    );
    assert_eq!(lus.len(), 5);
    assert_eq!(lus[4].genre, GenreBloc::Code);
    assert_eq!(lus[4].code.len(), 1);
    assert_eq!(morceaux(&lus[4].code[0])[0], ("fn", Role::MotCle));
}

#[test]
fn markdown_listes_numerotees_imbriquees_et_a_cocher() {
    assert_eq!(
        blocs("3. un\n4. deux\n   - trois\n\n     suite\n"),
        [
            element("3.", 1, "un"),
            element("4.", 1, "deux"),
            element("•", 2, "trois"),
            element("", 2, "suite"),
        ]
    );
    assert_eq!(
        blocs("- [x] fait\n- [ ] à faire\n"),
        [element("✓", 1, "fait"), element("□", 1, "à faire")]
    );
}

#[test]
fn markdown_citation_regle_et_image() {
    assert_eq!(
        blocs("> un\n>\n> deux\n\n---\n\n![Une *photo*](a.png) là\n"),
        [
            bloc(GenreBloc::Citation, "un\n\ndeux"),
            bloc(GenreBloc::Regle, ""),
            bloc(GenreBloc::Paragraphe, "Une *photo* là"),
        ]
    );
}

#[test]
fn markdown_liens_references_et_retours() {
    // Une référence se résout ; un simple retour à la ligne est une espace.
    assert_eq!(
        blocs("Voir [le\nsite][s] et <https://exemple.fr>.\n\n[s]: docs/un%20guide.md\n"),
        [bloc(
            GenreBloc::Paragraphe,
            "Voir [le site](<docs/un%20guide.md>) et [https://exemple.fr](<https://exemple.fr>)."
        )]
    );
}

#[test]
fn markdown_caracteres_actifs_gardes_tels_quels() {
    // Ce qui n'était pas du balisage ne le devient pas ; le HTML s'en va, son texte reste.
    assert_eq!(
        blocs("1\\. a \\*b\\* &lt;c> <b>gras</b> `x*y`\n"),
        [bloc(
            GenreBloc::Paragraphe,
            "1\\. a \\*b\\* \\<c\\> gras `x*y`"
        )]
    );
}

#[test]
fn markdown_tableau_en_colonnes() {
    let lus = blocs("| Nom | N |\n|---|--:|\n| réc | 12 |\n| b | 3 |\n");
    assert_eq!(lus.len(), 1);
    assert_eq!(lus[0].genre, GenreBloc::Tableau);
    let lignes: Vec<&str> = lus[0].code.iter().map(|l| l.texte.as_str()).collect();
    assert_eq!(lignes, ["Nom │  N", "────┼───", "réc │ 12", "b   │  3"]);
}

#[test]
fn markdown_borne_et_paragraphe_geant() {
    let lu = markdown(&"mot\n\n".repeat(1500));
    assert_eq!(lu.coupe, Coupe::Lignes { total: Some(3000) });
    assert_eq!(lu.blocs.len(), 1000);
    let geant = blocs(&"mot ".repeat(100_000));
    assert_eq!(geant.len(), 1);
    assert!(geant[0].source.ends_with('…'));
    assert!(geant[0].source.chars().count() < 10_000);
}

#[test]
fn ligne_minifiee_bornee_en_morceaux() {
    let lu = lire("a.js", "a=1;".repeat(490), Genre::Code).unwrap();
    let ligne = &lu.lignes[0];
    couvre(ligne);
    assert_eq!(ligne.morceaux.len(), code::MORCEAUX_MAX);
    assert_eq!(ligne.morceaux.last().unwrap().1, Role::Defaut);
}

#[test]
fn au_dela_du_budget_plus_rien_ne_se_colore() {
    let ligne = format!("let a = \"{}\";\n", "x".repeat(987));
    let lu = lire("a.rs", ligne.repeat(300), Genre::Code).unwrap();
    let colorees = lu.lignes.iter().filter(|l| l.morceaux.len() > 1).count();
    assert_eq!(colorees, code::COLORES_MAX / 998);
    assert_eq!(lu.lignes.len(), 300, "le texte reste entier");
    lu.lignes.iter().for_each(couvre);
}

#[test]
fn un_markdown_lourd_ne_lache_les_syntaxes_qu_une_fois() {
    let bloc = |langage| format!("```{langage}\na: 1\n```\n\n");
    let alterne = ["css", "toml", "css", "json", "css", "yaml"].map(bloc);
    let lachers = code::essais::lachers_de(|| {
        let lus = blocs(&alterne.concat().repeat(3));
        assert_eq!(lus.len(), 18);
    });
    assert!(lachers <= 1, "{lachers} lâchers");
}

#[test]
fn markdown_html_garde_ses_mots() {
    let html =
        "<p align=\"center\">Un <b>grand</b> &amp; beau<!-- caché --></p>\n<script>x()</script>\n";
    assert_eq!(
        blocs(html),
        [bloc(GenreBloc::Paragraphe, "Un grand \\& beau")]
    );
    assert!(blocs("<!-- rien -->\n").is_empty());
}

#[test]
fn markdown_annule() {
    let dossier = TempDir::new().unwrap();
    let chemin = dossier.path().join("a.md");
    fs::write(&chemin, "a\n\n".repeat(500)).unwrap();
    assert_eq!(lire_markdown(&chemin, &perime()), Err(Echec::Annule));
}

/// Les genres et les sources des blocs de `contenu`.
fn apercu(contenu: &str) -> Vec<(GenreBloc, String)> {
    let blocs = blocs(contenu).into_iter();
    blocs.map(|b| (b.genre, b.source)).collect()
}

#[test]
fn un_retour_final_ne_laisse_rien() {
    let source = |contenu: &str| blocs(contenu)[0].source.clone();
    assert_eq!(source("Première ligne<br>\n"), "Première ligne");
    assert_eq!(source("a<br><br/>\n"), "a");
    assert_eq!(source("a **b<br>**\n"), "a **b**");
    assert_eq!(source("a<br>b\n"), "a\\\nb");
    // Une vraie barre oblique inverse, écrite échappée, reste.
    assert_eq!(source("a\\\\<br>\n"), "a\\\\");
}

#[test]
fn la_marque_precede_ce_que_l_element_contient() {
    let marques = |contenu: &str| -> Vec<String> {
        apercu(contenu)
            .into_iter()
            .map(|(genre, source)| match genre {
                GenreBloc::Element { marque, .. } => format!("{marque} {source}"),
                GenreBloc::Code => "code".into(),
                GenreBloc::Tableau => "tableau".into(),
                GenreBloc::Titre(_) => "titre".into(),
                autre => format!("{autre:?}"),
            })
            .collect()
    };
    assert_eq!(
        marques("1. ```\n   x\n   ```\n2. b\n"),
        ["1. ", "code", "2. b"]
    );
    assert_eq!(
        marques("- | a |\n  |---|\n  | b |\n- c\n"),
        ["• ", "tableau", "• c"]
    );
    assert_eq!(marques("- # T\n- - a\n"), ["• ", "titre", "• ", "• a"]);
    assert_eq!(marques("-\n- b\n"), ["• ", "• b"]);
}

#[test]
fn un_lien_ne_contient_aucune_emphase() {
    let source = |contenu: &str| blocs(contenu)[0].source.clone();
    assert_eq!(
        source("[lien *it* **g** ~~b~~ `c` fin](https://e.fr) *a*\n"),
        "[lien it g b `c` fin](<https://e.fr>) *a*"
    );
    assert_eq!(source("**[a](b.md)**\n"), "**[a](<b.md>)**");
}

#[test]
fn une_emphase_sans_texte_ou_au_bord_vide_se_lit_encore() {
    let source = |contenu: &str| blocs(contenu)[0].source.clone();
    assert_eq!(source("**<img src=\"a.png\">** a\n"), "a");
    assert_eq!(source("a **<img src=\"a.png\"> b <img>** c\n"), "a **b** c");
}

#[test]
fn un_tableau_geant_reste_borne() {
    // 200 colonnes, larges de 35 signes par leur en-tête, sur 1 000 rangées presque vides.
    let entete = format!("|{}\n", format!("{}|", "x".repeat(35)).repeat(200));
    let traits = format!("|{}\n", "---|".repeat(200));
    let rangees = format!("|{}\n", "a|".repeat(200)).repeat(1000);
    let lus = blocs(&format!("{entete}{traits}{rangees}"));
    assert_eq!(lus[0].genre, GenreBloc::Tableau);
    let total: usize = lus
        .iter()
        .flat_map(|b| &b.code)
        .map(|l| l.texte.chars().count())
        .sum();
    assert!(total <= 1_100_000, "{total} signes");
    for ligne in &lus[0].code {
        couvre(ligne);
        assert!(ligne.texte.chars().count() <= 2001, "2 000 signes et « … »");
    }
}

#[test]
fn une_longue_citation_vient_en_plusieurs_blocs() {
    let lus = apercu(&format!("> {}\n>\n", "mot ".repeat(250)).repeat(50));
    let mots: usize = lus.iter().map(|(_, s)| s.matches("mot").count()).sum();
    assert_eq!(mots, 250 * 50, "rien ne se perd");
    for (genre, source) in &lus {
        assert_eq!(*genre, GenreBloc::Citation);
        assert!(source.len() <= 8000, "{} octets", source.len());
    }
}

#[test]
fn un_script_se_ferme_quelle_que_soit_la_casse() {
    assert_eq!(
        apercu("<script>x()</SCRIPT> suite\n"),
        [(GenreBloc::Paragraphe, "suite".into())]
    );
    assert_eq!(
        apercu("<STYLE>a{}</Style > fin\n"),
        [(GenreBloc::Paragraphe, "fin".into())]
    );
}

#[test]
fn un_exposant_et_une_alerte_se_lisent() {
    assert_eq!(
        apercu("-<sup>1</sup> et 10<sup>23</sup>\n"),
        [(GenreBloc::Paragraphe, "\\-¹ et 10²³".into())]
    );
    // Jamais fermé, il s'arrête avec son paragraphe.
    assert_eq!(apercu("a<sup>1\n\n2\n")[1].1, "2");
    assert_eq!(
        apercu("> [!NOTE]\n> a\n"),
        [(GenreBloc::Citation, "**Note**\n\na".into())]
    );
}

#[test]
fn le_retrait_suit_le_plus_long_numero() {
    let chiffres = |contenu: &str| -> Vec<u8> {
        blocs(contenu)
            .into_iter()
            .filter_map(|b| match b.genre {
                GenreBloc::Element { chiffres, .. } => Some(chiffres),
                _ => None,
            })
            .collect()
    };
    assert_eq!(chiffres(&"1. a\n".repeat(9)), [0; 9]);
    assert_eq!(chiffres(&"1. a\n".repeat(10)), [1; 10], "tous s'alignent");
    // Une liste dans une autre garde aussi le retrait de celle qui la contient.
    assert_eq!(chiffres("99. a\n    - b\n100. c\n"), [2, 2, 2]);
    assert_eq!(chiffres("- a\n\n  10. b\n"), [0, 1]);
}

#[test]
fn un_tableau_annule_ou_epuise_s_arrete() {
    let mut tableau = tableau::Tableau::new(vec![pulldown_cmark::Alignment::None]);
    for _ in 0..3 {
        tableau.ouvrir_une_rangee();
        tableau.ajouter("abc".into());
    }
    let annule = tableau.en_colonnes(&mut 100, &perime());
    assert_eq!(annule, Err(Echec::Annule));
    let mut reste = 4;
    let (lignes, coupe) = tableau.en_colonnes(&mut reste, &valable()).unwrap();
    assert!(coupe);
    let textes: Vec<&str> = lignes.iter().map(|l| l.texte.as_str()).collect();
    assert_eq!(textes, ["abc", "───", "abc", "…"]);
    assert_eq!(reste, 0);
}

#[test]
fn un_emoji_ne_decale_pas_la_suite_du_tableau() {
    let lus = blocs("| a | b |\n|---|---|\n| ✅ | c |\n| ok | d |\n");
    // Ce qui suit l'émoji est un morceau posé à sa colonne.
    let morceaux = |i: usize| -> Vec<&str> {
        let ligne: &LigneColoree = &lus[0].code[i];
        couvre(ligne);
        let plages = ligne.morceaux.iter();
        plages.map(|(p, _)| &ligne.texte[p.clone()]).collect()
    };
    assert_eq!(morceaux(2), ["✅", " │ c"]);
    assert_eq!(morceaux(3), ["ok │ d"]);
}

#[test]
fn un_bloc_se_copie_sans_son_balisage() {
    let lus = blocs(
        "# Un *titre*\n\nDu **gras**, du `code_a` et [un lien](b.md).  \nLa suite.\n\n\
         3. trois\n4. quatre\n   - [x] fait\n   - a\\_b\n\n> cité\n>\n> encore\n\n---\n\n\
         ```\n\tfn\n```\n",
    );
    let copies: Vec<_> = lus.iter().map(BlocMd::a_copier).collect();
    assert_eq!(
        copies[..8],
        [
            "Un titre",
            "Du gras, du code_a et un lien.\r\nLa suite.",
            "3. trois",
            "4. quatre",
            "  ✓ fait",
            "  • a_b",
            "cité\r\n\r\nencore",
            "---",
        ]
    );
    assert_eq!(lus[8].code[0].d_origine(), "\tfn");
    assert_eq!(lus[2].avant_le(&lus[3]), "\r\n");
    assert_eq!(lus[1].avant_le(&lus[2]), "\r\n\r\n");
    let liens: Vec<_> = lus.iter().map(BlocMd::a_un_lien).collect();
    assert_eq!(liens.iter().position(|&l| l), Some(1));
    assert_eq!(liens.iter().filter(|&&l| l).count(), 1);
}

/// Un bloc trop long finit par « … » : il le dit, pour qu'une copie le dise aussi, et lui seul.
#[test]
fn un_bloc_coupe_le_dit() {
    let long = "mot ".repeat(3000);
    let coupes =
        |contenu: String| -> Vec<bool> { blocs(&contenu).iter().map(|b| b.coupe).collect() };
    // Une seule ligne géante, ou des lignes qui font ensemble un paragraphe trop long.
    assert_eq!(coupes(format!("a\n\n{long}\n\nb")), [false, true, false]);
    let lignes = "mot mot mot\n".repeat(1000);
    assert_eq!(coupes(format!("a\n\n{lignes}\nb")), [false, true, false]);
    // Son balisage retiré, la ligne géante tient ; il en manque pourtant la fin.
    let balisee = "**a** ".repeat(2000);
    assert_eq!(coupes(format!("{balisee}\n\nb")), [true, false]);
    // Du code en ligne ; une citation, dont le bloc d'avant est entier ; un élément de liste.
    let code = format!("`{}`", "x".repeat(7999) + "\n" + &"x".repeat(3000));
    assert_eq!(coupes(format!("{code}\n\nb")), [true, false]);
    assert_eq!(
        coupes(format!("> court\n>\n> {long}\n\nb")),
        [false, true, false]
    );
    assert_eq!(coupes(format!("- {long}\n- b")), [true, false]);
    // Un tableau dont une cellule, une rangée ou des colonnes manquent.
    let tableau = |cellule: &str| format!("| a | b |\n|---|---|\n| {cellule} | c |\n\nb");
    assert_eq!(coupes(tableau("court")), [false, false]);
    assert_eq!(coupes(tableau(&"y".repeat(2500))), [true, false]);
    let large = format!("|{}\n|{}\n", "a|".repeat(600), "-|".repeat(600));
    assert_eq!(coupes(large), [true]);
    let rangees = format!("| {} |\n", "z".repeat(1900)).repeat(700);
    assert_eq!(coupes(format!("| a |\n|---|\n{rangees}")), [true]);
    // Une ligne de code de plus de 8 000 octets.
    assert_eq!(coupes(format!("```\n{long}\n```\n\nb")), [true, false]);
}

/// Un émoji composé tient dans la largeur de son dessin : la colonne ne s'élargit pas pour ses caractères.
#[test]
fn un_emoji_compose_n_elargit_pas_sa_colonne() {
    let lus = blocs("| a | b |\n|---|---|\n| 👨\u{200D}👩\u{200D}👧 | c |\n| ok | d |\n");
    let textes: Vec<&str> = lus[0].code.iter().map(|l| l.texte.as_str()).collect();
    let famille = "👨\u{200D}👩\u{200D}👧 │ c";
    assert_eq!(textes, ["a  │ b", "───┼──", famille, "ok │ d"]);
}
