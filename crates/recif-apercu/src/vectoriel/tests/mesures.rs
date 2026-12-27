//! Les mesures de la mémoire et du temps des SVG, au plus près de la pesée (R352) et des
//! chiffrages de l'analyse (R360 à R367). Des SVG ordinaires d'abord : beaucoup d'éléments, un
//! long chemin, du texte (les polices), un export d'Illustrator, un de draw.io. Puis chaque
//! forme qui pèse sur l'analyse, au plus près de ce qu'accepte son chiffrage (trouvé par
//! dichotomie) et juste au-delà : entités, texte et retours chariot, sections CDATA, attributs
//! et `=`, déclarations, commentaires, noms comparés, espaces de noms, texte du fichier ; et
//! celles qui pèsent sur la conversion, au plus près de ce qu'accepte la pesée (R373). Enfin ce
//! qui est refusé d'office. Chacun se dessine dans un processus à part, pour lire sa mémoire
//! privée et sa pointe, qui ne doit pas dépasser [`POINTE_AU_PLUS`]. À lancer à la main :
//! `cargo test -p recif-apercu --release -- --ignored memoire_des_svg --nocapture`.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use super::lourds::draw_io;
use super::*;
use crate::image::entete::MEMOIRE_AU_PLUS;
use crate::image::tests::mesures::memoire;
use crate::memoire::du_processus;

/// L'essai lancé dans un processus à part par [`memoire_des_svg`].
const MESURE: &str = "vectoriel::tests::mesures::mesurer_un_svg";

/// La pointe de mémoire privée d'un dessin, en Mo, au plus : la garde (128 Mo) et le reste du
/// processus.
const POINTE_AU_PLUS: u64 = 135;

/// Un SVG de 1 000 × 1 000 dont le corps est `corps`, répété `fois` fois, ou jusqu'à frôler
/// 16 Mio.
fn plein(fois: usize, corps: impl Fn(usize) -> String) -> String {
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1000" height="1000">"#,
    );
    let mut rang = 0;
    while rang < fois && svg.len() < (SVG_AU_PLUS as usize) - 200 {
        svg.push_str(&corps(rang));
        rang += 1;
    }
    svg.push_str("</svg>");
    svg
}

/// Un carré bleu de 1 × 1 au rang `rang`, sur une grille de 1 000 de côté.
fn carre(rang: usize) -> String {
    format!(
        r##"<rect x="{}" y="{}" width="1" height="1" fill="#2850DC"/>"##,
        rang % 1000,
        (rang / 1000) % 1000
    )
}

/// Un texte de cinq lettres au rang `rang`, sur la même grille.
fn texte(rang: usize) -> String {
    format!(
        r#"<text x="{}" y="{}" font-size="12">Récif</text>"#,
        rang % 1000,
        (rang / 1000) % 1000
    )
}

/// Un SVG dont le DTD déclare l'entité `e` de valeur `valeur`, et dont le corps est une
/// description de texte `texte`.
fn entite(valeur: &str, texte: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE svg [<!ENTITY e \"{valeur}\">]>\n{}",
        plein(1, |_| format!("<desc>{texte}</desc>"))
    )
}

/// Un nom de `longueur` octets, fait de la lettre `lettre` et du rang `rang` sur six chiffres :
/// des noms de même longueur qui ne diffèrent qu'à la fin.
fn long(lettre: char, longueur: usize, rang: usize) -> String {
    format!("{}{rang:06}", lettre.to_string().repeat(longueur - 6))
}

/// Un export d'Illustrator reconstitué : ses espaces de noms et son style en entités, et
/// `chemins` carrés bleus sur des lignes à eux.
fn illustrator(chemins: usize) -> String {
    let mut svg = String::from(concat!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n",
        "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" ",
        "\"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\" [\n",
        "\t<!ENTITY ns_extend \"http://ns.adobe.com/Extensibility/1.0/\">\n",
        "\t<!ENTITY ns_ai \"http://ns.adobe.com/AdobeIllustrator/10.0/\">\n",
        "\t<!ENTITY ns_graphs \"http://ns.adobe.com/Graphs/1.0/\">\n",
        "\t<!ENTITY ns_vars \"http://ns.adobe.com/Variables/1.0/\">\n",
        "\t<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">\n",
        "\t<!ENTITY ns_xlink \"http://www.w3.org/1999/xlink\">\n",
        "\t<!ENTITY st0 \"fill:#2850DC;\">\n",
        "]>\n",
        "<svg version=\"1.1\" xmlns:x=\"&ns_extend;\" xmlns:i=\"&ns_ai;\" ",
        "xmlns:graph=\"&ns_graphs;\" xmlns=\"&ns_svg;\" xmlns:xlink=\"&ns_xlink;\" x=\"0px\" ",
        "y=\"0px\" width=\"1000px\" height=\"1000px\" viewBox=\"0 0 1000 1000\" ",
        "xml:space=\"preserve\">\n",
    ));
    for i in 0..chemins {
        let _ = writeln!(
            svg,
            "<path style=\"&st0;\" d=\"M{},{}h1v1h-1z\"/>",
            i % 1000,
            (i / 1000) % 1000
        );
    }
    svg.push_str("</svg>\n");
    svg
}

/// Un SVG dont la racine déclare les espaces de noms `p0` à `p{prefixes - 1}` avant celui du
/// SVG, au corps `corps`.
fn prefixes(prefixes: usize, corps: &str) -> String {
    let declarations: String = (0..prefixes)
        .map(|i| format!(r#" xmlns:p{i}="u""#))
        .collect();
    format!(
        r##"<svg{declarations} xmlns="http://www.w3.org/2000/svg" width="1000" height="1000"><rect width="1000" height="1000" fill="#2850DC"/>{corps}</svg>"##
    )
}

/// Le SVG `svg` dont la fin (`</svg>`) est précédée de `corps`.
fn suivi_de(svg: &str, corps: &str) -> String {
    let debut = svg.strip_suffix("</svg>").expect("un SVG de `plein`");
    format!("{debut}{corps}</svg>")
}

/// Vrai si le SVG `texte` se lit : à sa taille permise, son analyse se chiffre sous `memoire`
/// octets (la garde, ou ce qu'il en reste pour un SVG lié) et sous le plafond des comparaisons.
fn tient_dans(texte: &str, memoire: u64) -> bool {
    texte.len() as u64 <= SVG_AU_PLUS
        && chiffrage::chiffrer(texte).is_some_and(|c| c.tient(memoire))
}

/// Vrai si le SVG `texte` se lit sous la garde.
fn tient(texte: &str) -> bool {
    tient_dans(texte, MEMOIRE_AU_PLUS)
}

/// Vrai si le SVG `texte` se convertit : il se lit, et sa pesée reste sous la garde.
fn pese(texte: &str) -> bool {
    tient(texte)
        && analyser(texte, MEMOIRE_AU_PLUS).is_ok_and(|(_, poids)| poids <= MEMOIRE_AU_PLUS)
}

/// Le plus grand `n` de `bas..haut` qu'accepte `accepte`, par dichotomie : `bas` est accepté,
/// `haut` non, et ce qui est accepté décroît avec `n`.
fn ras(nom: &str, accepte: impl Fn(usize) -> bool, mut bas: usize, mut haut: usize) -> usize {
    assert!(accepte(bas), "{nom} : {bas} refusé");
    assert!(!accepte(haut), "{nom} : {haut} accepté");
    while haut - bas > 1 {
        let milieu = bas + (haut - bas) / 2;
        if accepte(milieu) {
            bas = milieu;
        } else {
            haut = milieu;
        }
    }
    bas
}

/// Des octets en Mio.
fn mio(octets: u64) -> f64 {
    octets as f64 / f64::from(1 << 20)
}

/// Les SVG à mesurer, écrits dans un dossier temporaire.
struct Formes {
    dossier: tempfile::TempDir,
    /// Le nom, le chemin, la taille en Ko et le chiffrage de chacun.
    cas: Vec<(String, PathBuf, usize, String)>,
}

impl Formes {
    /// Écrit le SVG `contenu` sous le nom `nom`, avec son chiffrage, et sa pesée s'il se lit.
    fn ajouter(&mut self, nom: &str, contenu: &str) {
        let chiffre = match chiffrage::chiffrer(contenu) {
            Some(c) => {
                let pesee = match analyser(contenu, MEMOIRE_AU_PLUS) {
                    Ok((_, poids)) => format!(", pesé {:.1} Mo", mio(poids)),
                    _ => String::new(),
                };
                format!(
                    "chiffré {:.1} Mo, {:.1} M de comparaisons{pesee}",
                    mio(c.memoire),
                    c.comparaisons as f64 / 1e6
                )
            }
            None => "refusé d'office".to_string(),
        };
        let chemin = self.dossier.path().join(format!("{nom}.svg"));
        fs::write(&chemin, contenu).unwrap();
        self.cas
            .push((nom.to_string(), chemin, contenu.len() >> 10, chiffre));
    }

    /// Écrit le fichier `nom`, qu'une forme lie, sans le mesurer.
    fn lier(&self, nom: &str, contenu: impl AsRef<[u8]>) {
        fs::write(self.dossier.path().join(nom), contenu).unwrap();
    }

    /// Écrit la forme `forme(n)` au plus grand `n` de `bas..haut` qu'accepte son chiffrage, et
    /// la suivante, qu'il refuse : `forme(bas)` tient, `forme(haut)` non, et le chiffrage croît
    /// avec `n`.
    fn au_ras(&mut self, nom: &str, forme: impl Fn(usize) -> String, bas: usize, haut: usize) {
        self.au_ras_de(tient, nom, forme, bas, haut);
    }

    /// Écrit de même la forme au ras de ce qu'accepte la pesée (R373), après le chiffrage.
    fn au_ras_pese(&mut self, nom: &str, forme: impl Fn(usize) -> String, bas: usize, haut: usize) {
        self.au_ras_de(pese, nom, forme, bas, haut);
    }

    /// Écrit la forme `forme(n)` au plus grand `n` de `bas..haut` qu'accepte `accepte`, et la
    /// suivante.
    fn au_ras_de(
        &mut self,
        accepte: fn(&str) -> bool,
        nom: &str,
        forme: impl Fn(usize) -> String,
        bas: usize,
        haut: usize,
    ) {
        let bas = ras(nom, |n| accepte(&forme(n)), bas, haut);
        self.ajouter(&format!("{nom}-{bas}"), &forme(bas));
        self.ajouter(&format!("{nom}-{}", bas + 1), &forme(bas + 1));
    }
}

#[test]
#[ignore = "mesure : écrit des SVG de 16 Mio, à lancer à la main"]
fn memoire_des_svg() {
    let mut formes = Formes {
        dossier: tempfile::tempdir().unwrap(),
        cas: Vec::new(),
    };
    ordinaires(&mut formes);
    entites(&mut formes);
    morceaux_et_reserves(&mut formes);
    comparaisons(&mut formes);
    espaces_de_noms(&mut formes);
    fichier_et_conversion(&mut formes);
    chaines_recopiees(&mut formes);
    images_liees(&mut formes);
    let mut depassees = Vec::new();
    for (nom, chemin, ko, chiffre) in &formes.cas {
        let sortie = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", MESURE, "--ignored", "--nocapture"])
            .env("RECIF_MESURE_SVG", chemin)
            .output()
            .unwrap();
        let texte = String::from_utf8_lossy(&sortie.stdout);
        assert!(sortie.status.success(), "{nom} : {texte}");
        for ligne in texte.lines().filter(|l| l.starts_with("mesure")) {
            println!("{nom} ({ko} Ko, {chiffre}) : {ligne}");
            let pointe = ligne
                .strip_suffix(" Mo au plus haut")
                .and_then(|debut| debut.rsplit(' ').next())
                .and_then(|pointe| pointe.parse::<u64>().ok());
            if pointe.is_none_or(|pointe| pointe > POINTE_AU_PLUS) {
                depassees.push(nom.clone());
            }
        }
    }
    assert!(
        depassees.is_empty(),
        "au-delà de {POINTE_AU_PLUS} Mo : {depassees:?}"
    );
}

/// Des SVG ordinaires, et ce que la pesée refuse.
fn ordinaires(formes: &mut Formes) {
    // Des carrés de 1 × 1 partout : 100 000, au plus près de ce qu'accepte la pesée, puis 16 Mio
    // (289 000). Avec un saut de ligne entre eux, ou un retour chariot et un saut de ligne, que
    // roxmltree réécrit, au plus près de ce qu'acceptent la pesée et la limite des nœuds (un
    // texte entre deux carrés en est un : 99 999 carrés).
    formes.ajouter("carres-100000", &plein(100_000, carre));
    formes.au_ras_pese("carres", |n| plein(n, carre), 1, 200_000);
    formes.ajouter("carres-16m", &plein(usize::MAX, carre));
    for (nom, fin) in [("lf", "\n"), ("crlf", "\r\n")] {
        let ligne = |i: usize| format!("{}{fin}", carre(i));
        formes.au_ras_pese(&format!("carres-{nom}"), |n| plein(n, ligne), 1, 200_000);
    }
    // Un seul chemin de 15 Mio.
    let mut chemin = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="1000"><path fill="none" stroke="#2850DC" d="M0 0"##,
    );
    let mut rang = 0usize;
    while chemin.len() < (15 << 20) {
        let _ = write!(chemin, " L{} {}", rang % 1000, (rang * 7) % 1000);
        rang += 1;
    }
    chemin.push_str(r#""/></svg>"#);
    formes.ajouter("chemin-15m", &chemin);
    // Une bombe de `use` : dix niveaux de dix renvois, 10¹⁰ éléments une fois déroulés.
    let mut bombe = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100"><defs><rect id="n0" width="1" height="1" fill="#2850DC"/>"##,
    );
    for niveau in 1..=10 {
        let _ = write!(bombe, r#"<g id="n{niveau}">"#);
        for _ in 0..10 {
            let _ = write!(bombe, r##"<use xlink:href="#n{}"/>"##, niveau - 1);
        }
        bombe.push_str("</g>");
    }
    bombe.push_str(r##"</defs><use xlink:href="#n10"/></svg>"##);
    formes.ajouter("bombe-use", &bombe);
    // 16 000 textes de cinq lettres, puis au plus près de ce qu'accepte la pesée : les polices
    // se chargent.
    formes.ajouter("texte-16000", &plein(16_000, texte));
    formes.au_ras_pese("textes", |n| plein(n, texte), 1, 100_000);
    // Un export d'Illustrator de 20 000 chemins, et un de draw.io de 1 200 étiquettes, puis au
    // plus près de ce qu'accepte son chiffrage.
    formes.ajouter("illustrator-20000", &illustrator(20_000));
    formes.ajouter("drawio-1200", &draw_io(1_200));
    formes.au_ras("drawio", draw_io, 1_200, 100_000);
}

/// Les entités (R355, R360, R365), au plus près de ce qu'accepte leur chiffrage, et ce qui est
/// refusé d'office.
fn entites(formes: &mut Formes) {
    let huit_kio = "x".repeat(8 << 10);
    // 8 193 octets qui finissent par un retour chariot : roxmltree en double le morceau jusqu'à
    // 16 384 octets, le plus haut que mesure PAR_OCTET_DEVELOPPE ; 4 063 renvois tenaient avant
    // que le texte du fichier ne compte.
    let huit_kio_cr = format!("{huit_kio}\r");
    formes.au_ras(
        "entites-8k",
        |n| entite(&huit_kio, &"&e;".repeat(n)),
        1,
        5_000,
    );
    formes.au_ras(
        "entites-8193-cr",
        |n| entite(&huit_kio_cr, &"&e;".repeat(n)),
        1,
        5_000,
    );
    formes.ajouter(
        "entites-8193-cr-4063",
        &entite(&huit_kio_cr, &"&e;".repeat(4_063)),
    );
    // « x » et un retour chariot appelés entre deux lettres : deux morceaux par renvoi.
    formes.au_ras(
        "renvois-cr",
        |n| entite("x\r", &"&e;b".repeat(n)),
        1,
        2_000_000,
    );
    // Le texte du fichier dans le même nœud : 12 Mio de retours chariot après les renvois, puis
    // 16 Mio seuls.
    let douze_mio_cr = "\r".repeat(12 << 20);
    formes.au_ras(
        "entites-8k-et-12m-cr",
        |n| entite(&huit_kio, &format!("{}{douze_mio_cr}", "&e;".repeat(n))),
        1,
        5_000,
    );
    formes.ajouter(
        "texte-cr-16m",
        &plein(1, |_| {
            format!("<desc>{}</desc>", "\r".repeat((16 << 20) - 300))
        }),
    );
    // Refusées : une de 10 Kio appelée 10 000 fois, une de 7 Mio appelée 2,5 millions de fois
    // (17 To), un groupe de 100 attributs appelé 60 000 fois et 10 Kio suivis d'un renvoi de
    // caractère appelés 6 000 fois (balisage et renvoi).
    let dix_kio = "x".repeat(10 << 10);
    formes.ajouter(
        "entites-10k-10000",
        &entite(&dix_kio, &"&e;".repeat(10_000)),
    );
    formes.ajouter(
        "entites-7m-2500000",
        &entite(&"x".repeat(7 << 20), &"&e;".repeat(2_500_000)),
    );
    let attributs: String = (0..100).map(|i| format!(" a{i:02}=''")).collect();
    formes.ajouter(
        "balisee-60000",
        &entite(&format!("<g{attributs}/>"), &"&e;".repeat(60_000)),
    );
    formes.ajouter(
        "renvoyante-6000",
        &entite(&format!("{dix_kio}&#120;"), &"&e;".repeat(6_000)),
    );
}

/// Le texte du fichier et ce que roxmltree réserve (R365) : sections CDATA, attributs, `=`,
/// déclarations d'entités et commentaires, au plus près de ce qu'accepte leur chiffrage, et
/// les formes de 16 Mio qui passaient la garde avant lui.
fn morceaux_et_reserves(formes: &mut Formes) {
    for (nom, section) in [
        ("cdata-cr", "\r<![CDATA[\r]]>"),
        ("cdata-b", "b<![CDATA[]]>"),
    ] {
        formes.au_ras(nom, |n| plein(n, |_| section.to_string()), 1, 2_000_000);
        formes.ajouter(
            &format!("{nom}-16m"),
            &plein(usize::MAX, |_| section.to_string()),
        );
    }
    // Vingt attributs par élément : roxmltree réserve un attribut par `=`, et l'arbre XML les
    // tient pendant la conversion (R366) ; au plus près de ce qu'accepte la pesée, puis le
    // chiffrage de l'analyse, un peu plus large.
    let vingt = format!(
        "<g{}/>",
        ('a'..='t')
            .map(|c| format!(" {c}=\"\""))
            .collect::<String>()
    );
    formes.au_ras_pese(
        "attributs-20-pese",
        |n| plein(n, |_| vingt.clone()),
        1,
        200_000,
    );
    formes.au_ras("attributs-20", |n| plein(n, |_| vingt.clone()), 1, 200_000);
    formes.ajouter("attributs-20-16m", &plein(usize::MAX, |_| vingt.clone()));
    // Des `=` dans un texte.
    let egal = |n: usize| plein(1, |_| format!("<desc>{}</desc>", "=".repeat(n)));
    formes.au_ras("egal", egal, 1, 16 << 20);
    formes.ajouter("egal-16m", &egal((16 << 20) - 300));
    // Des déclarations d'entités, que roxmltree garde toutes.
    let declarations = |n: usize| {
        format!(
            "<!DOCTYPE svg [{}]>\n{}",
            "<!ENTITY a ''>".repeat(n),
            plein(1, |_| {
                r##"<rect width="1000" height="1000" fill="#2850DC"/>"##.to_string()
            })
        )
    };
    formes.au_ras("declarations", declarations, 1, 1_200_000);
    formes.ajouter("declarations-16m", &declarations(((16 << 20) - 400) / 14));
    // Des commentaires, qui réservent chacun un nœud, après une entité de 8 Kio appelée 3 700
    // fois.
    let huit_kio = "x".repeat(8 << 10);
    let renvois = "&e;".repeat(3_700);
    formes.au_ras(
        "commentaires-sous-8k-3700",
        |n| entite(&huit_kio, &format!("{renvois}{}", "<!---->".repeat(n))),
        0,
        2_000_000,
    );
}

/// Les noms comparés (R360, R362, R364) : au plus près du plafond des comparaisons, avec des
/// noms courts puis de 256 octets qui ne diffèrent qu'à la fin, et les noms plus longs, refusés
/// d'office.
fn comparaisons(formes: &mut Formes) {
    // Des renvois à la dernière de 1 000 entités, ou à la dernière de 1 000 déclarations dont
    // 999 d'une même entité.
    let recherches = |declarees: usize, fois: usize| {
        let dtd: String = (0..declarees)
            .map(|i| format!("<!ENTITY e{i:05} \"x\">"))
            .collect();
        let renvoi = format!("&e{:05};", declarees - 1);
        format!(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg [{dtd}]>\n{}",
            plein(1, |_| format!("<desc>{}</desc>", renvoi.repeat(fois)))
        )
    };
    formes.au_ras("recherches-1000", |n| recherches(1_000, n), 1, 100_000);
    formes.ajouter("recherches-10000-1000000", &recherches(10_000, 1_000_000));
    let doublons = |declarees: usize, fois: usize| {
        let dtd = format!("{}<!ENTITY z \"x\">", "<!ENTITY a \"\">".repeat(declarees));
        format!(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg [{dtd}]>\n{}",
            plein(1, |_| format!("<desc>{}</desc>", "&z;".repeat(fois)))
        )
    };
    formes.au_ras("doublons-999", |n| doublons(999, n), 1, 100_000);
    formes.ajouter("doublons-100000-20000", &doublons(100_000, 20_000));
    // Un élément aux attributs innombrables, de noms courts ou longs.
    let attributs = |nom: &dyn Fn(usize) -> String, n: usize| {
        plein(1, |_| {
            let attributs: String = (0..n).map(|i| format!(r#" {}="""#, nom(i))).collect();
            format!(r##"<rect width="1000" height="1000" fill="#2850DC"{attributs}/>"##)
        })
    };
    let court = |i: usize| format!("a{i}");
    formes.au_ras("attributs", |n| attributs(&court, n), 1, 20_000);
    formes.ajouter("attributs-65000", &attributs(&court, 65_000));
    formes.au_ras(
        "attributs-noms-256",
        |n| attributs(&|i| long('a', 256, i), n),
        1,
        20_000,
    );
    formes.ajouter(
        "attributs-noms-1594-9980",
        &attributs(&|i| long('a', 1_594, i), 9_980),
    );
    // Autant de renvois que d'entités déclarées, à la dernière.
    let nommees = |longueur: usize, n: usize| {
        let dtd: String = (0..n)
            .map(|i| format!("<!ENTITY {} \"x\">", long('e', longueur, i)))
            .collect();
        let renvoi = format!("&{};", long('e', longueur, n - 1));
        format!(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg [{dtd}]>\n{}",
            plein(1, |_| format!("<desc>{}</desc>", renvoi.repeat(n)))
        )
    };
    formes.au_ras("entites-noms-256", |n| nommees(256, n), 1, 20_000);
    formes.ajouter("entites-noms-1186-7000", &nommees(1_186, 7_000));
    // Des éléments du dernier de 1 000 préfixes déclarés, ou de 4 000.
    let nommes = |longueur: usize, prefixes: usize, elements: usize| {
        let declarations: String = (0..prefixes)
            .map(|i| format!(r#" xmlns:{}="u""#, long('p', longueur, i)))
            .collect();
        let element = format!("<{}:g/>", long('p', longueur, prefixes - 1));
        format!(
            r##"<svg{declarations} xmlns="http://www.w3.org/2000/svg" width="1000" height="1000"><rect width="1000" height="1000" fill="#2850DC"/>{}</svg>"##,
            element.repeat(elements)
        )
    };
    formes.au_ras("prefixes-noms-256", |n| nommes(256, 1_000, n), 1, 100_000);
    formes.ajouter("prefixes-noms-2600-4000", &nommes(2_600, 4_000, 2_000));
    // Des éléments aux cinq attributs `pN:a`, de même nom local : roxmltree compare les adresses
    // de leurs espaces de noms, différentes au dernier octet.
    let adresses = |longueur: usize, elements: usize| {
        let declarations: String = (0..5)
            .map(|i| format!(r#" xmlns:p{i}="{}""#, long('u', longueur, i)))
            .collect();
        format!(
            r##"<svg{declarations} xmlns="http://www.w3.org/2000/svg" width="1000" height="1000"><rect width="1000" height="1000" fill="#2850DC"/>{}</svg>"##,
            r#"<g p0:a="" p1:a="" p2:a="" p3:a="" p4:a=""/>"#.repeat(elements)
        )
    };
    formes.au_ras("adresses-256", |n| adresses(256, n), 1, 1_000_000);
    formes.ajouter("adresses-1400k-50000", &adresses(1_400_000, 50_000));
}

/// Les espaces de noms (R361, R363), au plus près de ce qu'accepte leur chiffrage, et la bombe
/// refusée d'office.
fn espaces_de_noms(formes: &mut Formes) {
    // Autant d'enfants qui déclarent un préfixe que de préfixes à la racine.
    formes.au_ras(
        "espaces-plat",
        |n| prefixes(n, &r#"<g xmlns:z="u"/>"#.repeat(n)),
        1,
        10_000,
    );
    // Une chaîne de groupes qui en déclarent chacun un (refusée ensuite pour sa profondeur).
    let chaine = |n: usize| {
        let corps: String = (0..n)
            .map(|i| format!(r#"<g xmlns:q{i}="u">"#))
            .chain((0..n).map(|_| "</g>".to_string()))
            .collect();
        prefixes(0, &corps)
    };
    formes.au_ras("espaces-chaine", chaine, 1, 10_000);
    formes.ajouter(
        "espaces-65000-2000",
        &prefixes(65_000, &r#"<g xmlns:z="u"/>"#.repeat(2_000)),
    );
    // Des groupes dont l'espace de noms se cherche après 1 000 préfixes.
    formes.au_ras(
        "prefixes-1000",
        |n| prefixes(1_000, &"<g/>".repeat(n)),
        1,
        100_000,
    );
}

/// Le SVG `svg` rempli jusqu'à près de 16 Mio d'un nœud qui s'ouvre par `avant`, se ferme par
/// `apres` et répète `lettre`.
fn rempli(svg: &str, avant: &str, lettre: &str, apres: &str) -> String {
    let reste = (SVG_AU_PLUS as usize).saturating_sub(svg.len() + 300) / lettre.len();
    suivi_de(svg, &format!("{avant}{}{apres}", lettre.repeat(reste)))
}

/// Le fichier et la conversion (R368 à R373) : l'espace de noms par défaut déclaré par une
/// partie locale `xmlns`, le texte qui suit un segment enfoui dans un commentaire, le tampon du
/// fichier, son premier morceau et le texte que l'arbre XML recopie, au plus près de ce
/// qu'acceptent le chiffrage et la pesée.
fn fichier_et_conversion(formes: &mut Formes) {
    let huit_kio = "x".repeat(8 << 10);
    let dtd = format!("<!DOCTYPE svg [<!ENTITY e \"{huit_kio}\">]>\n");
    // 247 préfixes à la racine, puis des groupes qui déclarent l'espace de noms par défaut par
    // `z:xmlns` (R368) : seuls, puis avant des renvois.
    let defaut = |groupes: usize| r#"<g z:xmlns="u"/>"#.repeat(groupes);
    formes.au_ras(
        "espaces-defaut-247",
        |n| prefixes(247, &defaut(n)),
        1,
        100_000,
    );
    formes.ajouter(
        "espaces-defaut-247-100000",
        &prefixes(247, &defaut(100_000)),
    );
    let avec_renvois = |groupes: usize, renvois: usize| {
        let corps = format!("{}<desc>{}</desc>", defaut(groupes), "&e;".repeat(renvois));
        format!("{dtd}{}", prefixes(247, &corps))
    };
    formes.au_ras(
        "espaces-defaut-247-30000-et-8k",
        |n| avec_renvois(30_000, n),
        0,
        5_000,
    );
    formes.ajouter(
        "espaces-defaut-247-100000-et-8k-3416",
        &avec_renvois(100_000, 3_416),
    );
    // Du texte après des segments `<!y` enfouis dans des commentaires (R369), avant des renvois.
    let enfouis = |renvois: usize| {
        let corps = format!(
            "{}{}<desc>{}</desc>",
            "<!--<!y-->x".repeat(99_986),
            "<!---->x".repeat(10),
            "&e;".repeat(renvois)
        );
        format!("{dtd}{}", plein(1, |_| corps.clone()))
    };
    formes.au_ras("enfouis-99986-et-8k", enfouis, 1, 5_000);
    formes.ajouter("enfouis-99986-et-8k-3492", &enfouis(3_492));
    // Des renvois puis 8 Mio + 1 de retours chariot : le tampon du fichier doublait jusqu'à
    // 16 Mio (R370).
    let huit_mio = (8 << 20) + 1;
    let retours = "\r".repeat(huit_mio);
    formes.au_ras(
        "entites-8k-et-8m-cr",
        |n| entite(&huit_kio, &format!("{}{retours}", "&e;".repeat(n))),
        1,
        5_000,
    );
    // Le premier morceau d'un texte, recopié une fois de plus (R371) : 8 Mio + 1 de texte, ou
    // une section CDATA de près de 16 Mio finie par un retour chariot, puis des renvois.
    let lettres = "y".repeat(huit_mio);
    formes.au_ras(
        "texte-8m-et-entites-8k",
        |n| entite(&huit_kio, &format!("{lettres}{}", "&e;".repeat(n))),
        0,
        5_000,
    );
    let section = format!("<![CDATA[{}\r]]>", "x".repeat((16 << 20) - (16 << 10)));
    let section_et = |n: usize| entite(&huit_kio, &format!("{section}{}", "&e;".repeat(n)));
    formes.au_ras("cdata-16m-cr-et-entites-8k", section_et, 0, 5_000);
    formes.ajouter("cdata-16m-cr-et-entites-8k-2031", &section_et(2_031));
    // Des carrés ou des textes de cinq lettres suivis, jusqu'à près de 16 Mio, d'un texte que
    // l'arbre emprunte au tampon, d'un texte de retours chariot qu'il recopie, ou d'un
    // commentaire (R372).
    for (nom, avant, lettre, apres) in [
        ("texte", "<desc>", "y", "</desc>"),
        ("cr", "<desc>", "\r", "</desc>"),
        ("commentaire", "<!--", "y", "-->"),
    ] {
        formes.au_ras_pese(
            &format!("carres-et-{nom}"),
            |n| rempli(&plein(n, carre), avant, lettre, apres),
            1,
            200_000,
        );
        formes.au_ras_pese(
            &format!("textes-et-{nom}"),
            |n| rempli(&plein(n, texte), avant, lettre, apres),
            1,
            100_000,
        );
    }
    formes.ajouter(
        "textes-16000-et-commentaire",
        &rempli(&plein(16_000, texte), "<!--", "y", "-->"),
    );
}

/// Les chaînes où roxmltree range ce qu'il réécrit (R374) : des groupes de 20 à 35 attributs
/// `x="\n"`, tels que la relecture les a relevés, au plus près de ce qu'accepte la pesée, puis le
/// chiffrage ; des textes d'un retour chariot entre des groupes vides, au plus près de ce
/// qu'acceptent la pesée et la limite des nœuds.
fn chaines_recopiees(formes: &mut Formes) {
    let groupes = |attributs: usize, n: usize| {
        let groupe: String = ('a'..='z')
            .chain('A'..='Z')
            .take(attributs)
            .map(|c| format!(" {c}=\"\n\""))
            .collect();
        plein(n, |_| format!("<g{groupe}/>"))
    };
    for (attributs, releve) in [(20, 53_176), (25, 45_435), (30, 39_662), (35, 34_627)] {
        let forme = |n: usize| groupes(attributs, n);
        formes.ajouter(&format!("valeurs-{attributs}-{releve}"), &forme(releve));
        formes.au_ras_pese(&format!("valeurs-{attributs}-pese"), forme, 1, 100_000);
        formes.au_ras(&format!("valeurs-{attributs}"), forme, 1, 100_000);
    }
    formes.au_ras_pese(
        "retours",
        |n| plein(n, |_| "<g/>\r".to_string()),
        1,
        200_000,
    );
}

/// Les images liées (R375) : un SVG qui laisse une part de la garde et lie un SVG au plus près
/// de ce que cette part laisse analyser, puis juste au-delà ; un SVG au ras de la pesée, qui ne
/// laisse presque rien, et lie un SVG de 16 Mio ou un SVGZ qui en décompresse autant.
fn images_liees(formes: &mut Formes) {
    let image = |lien: &str| format!(r#"<image width="1000" height="1000" xlink:href="{lien}"/>"#);
    let principal = |carres: usize, lien: &str| suivi_de(&plein(carres, carre), &image(lien));
    // Le reste après le SVG principal, qui lie un fichier au nom de même longueur.
    let (_, poids) = analyser(&principal(50_000, "lie-a.svg"), MEMOIRE_AU_PLUS).unwrap();
    let reste = MEMOIRE_AU_PLUS - poids;
    // La valeur de 8 193 octets finie par un retour chariot : l'analyse la plus lourde au ras de
    // son chiffrage (R365).
    let valeur = format!("{}\r", "x".repeat(8 << 10));
    let lie = |n: usize| entite(&valeur, &"&e;".repeat(n));
    let n = ras("lie-8193-cr", |n| tient_dans(&lie(n), reste), 1, 5_000);
    for (nom, n) in [("lie-a.svg", n), ("lie-b.svg", n + 1)] {
        formes.lier(nom, lie(n));
        formes.ajouter(
            &format!("carres-50000-lie-8193-cr-{n}"),
            &principal(50_000, nom),
        );
    }
    formes.lier("lie-16m.svg", plein(usize::MAX, carre));
    formes.ajouter("carres-50000-lie-16m", &principal(50_000, "lie-16m.svg"));
    formes.au_ras_pese(
        "carres-lie-16m",
        |n| principal(n, "lie-16m.svg"),
        1,
        200_000,
    );
    let commentaire = rempli(&plein(0, carre), "<!--", "y", "-->");
    formes.lier("lie-16m.svgz", gzip(commentaire.as_bytes()));
    formes.ajouter(
        "carres-50000-lie-svgz-16m",
        &principal(50_000, "lie-16m.svgz"),
    );
    formes.au_ras_pese(
        "carres-lie-svgz-16m",
        |n| principal(n, "lie-16m.svgz"),
        1,
        200_000,
    );
}

#[test]
#[ignore = "lancé par memoire_des_svg, dans un processus à part"]
fn mesurer_un_svg() {
    let Some(chemin) = std::env::var_os("RECIF_MESURE_SVG") else {
        return;
    };
    let (avant, _) = memoire();
    let debut = Instant::now();
    let lue = dessiner_svg(Path::new(&chemin), (600, 600), &jeton());
    let duree = debut.elapsed().as_millis();
    let (apres, haut) = memoire();
    let resultat = match &lue {
        Ok(lue) => format!("dessiné en {} × {}", lue.image.largeur, lue.image.hauteur),
        Err(echec) => format!("{echec:?}"),
    };
    println!(
        "mesure du dessin : {resultat} en {duree} ms ; mémoire privée {avant} Mo avant, {apres} Mo \
         après, {haut} Mo au plus haut"
    );
}

/// L'essai lancé dans un processus à part par [`cout_des_chaines_recopiees`].
const MESURE_DES_CHAINES: &str = "vectoriel::tests::mesures::mesurer_des_chaines";

/// Les éléments, de vingt attributs chacun, sur lesquels se mesure une chaîne recopiée de
/// `longueur` octets : 400 000 valeurs, moins pour les longues (16 Mio de valeurs au plus).
fn elements_des_chaines(longueur: usize) -> usize {
    (((16 << 20) / longueur) / 20).clamp(50, 20_000)
}

#[test]
#[ignore = "mesure : à lancer à la main, en release"]
fn cout_des_chaines_recopiees() {
    // Ce que coûte à l'arbre XML une valeur d'attribut que roxmltree recopie dans une chaîne à
    // lui (`StringStorage::Owned`, un `Arc<str>`), mesuré sur le tas : des valeurs de `longueur`
    // octets qui commencent par un saut de ligne, moins autant qui l'empruntent au texte du
    // fichier, chacune analysée dans un processus à part. Échoue si `poids::chaine` en compte
    // moins.
    let mesurer = |longueur: usize, recopiee: bool| {
        let sortie = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", MESURE_DES_CHAINES, "--ignored", "--nocapture"])
            .env("RECIF_MESURE_CHAINES", format!("{longueur}:{recopiee}"))
            .output()
            .unwrap();
        let texte = String::from_utf8_lossy(&sortie.stdout);
        texte
            .lines()
            .find_map(|l| l.strip_prefix("chaines "))
            .and_then(|octets| octets.trim().parse::<i64>().ok())
            .unwrap_or_else(|| panic!("{longueur} : {texte}"))
    };
    let mut depassees = Vec::new();
    for longueur in [
        1,
        2,
        4,
        7,
        8,
        9,
        12,
        15,
        16,
        17,
        24,
        25,
        31,
        32,
        33,
        40,
        48,
        49,
        64,
        100,
        128,
        200,
        256,
        500,
        1_000,
        1_024,
        4_000,
        16_000,
        65_536,
        300_000,
        1 << 20,
    ] {
        let valeurs = (elements_des_chaines(longueur) * 20) as f64;
        let cout = (mesurer(longueur, true) - mesurer(longueur, false)) as f64 / valeurs;
        let chiffre = poids::chaine(longueur as u64);
        println!(
            "chaîne de {longueur} octets : {cout:.1} octets mesurés, {chiffre} comptés, {:.1} \
             au-delà de sa longueur",
            cout - longueur as f64
        );
        if cout > chiffre as f64 {
            depassees.push(longueur);
        }
    }
    assert!(depassees.is_empty(), "comptées trop bas : {depassees:?}");
}

#[test]
#[ignore = "lancé par cout_des_chaines_recopiees, dans un processus à part"]
fn mesurer_des_chaines() {
    let Ok(cas) = std::env::var("RECIF_MESURE_CHAINES") else {
        return;
    };
    let (longueur, recopiee) = cas.split_once(':').unwrap();
    let longueur: usize = longueur.parse().unwrap();
    let valeur = if recopiee == "true" {
        format!("\n{}", "y".repeat(longueur - 1))
    } else {
        "y".repeat(longueur)
    };
    let element: String = ('a'..='t').map(|c| format!(" {c}=\"{valeur}\"")).collect();
    let texte = format!(
        "<svg>{}</svg>",
        format!("<g{element}/>").repeat(elements_des_chaines(longueur))
    );
    let (avant, _) = du_processus().unwrap();
    let doc = resvg::usvg::roxmltree::Document::parse(&texte).unwrap();
    let (apres, _) = du_processus().unwrap();
    println!("chaines {}", apres as i64 - avant as i64);
    drop(doc);
}
