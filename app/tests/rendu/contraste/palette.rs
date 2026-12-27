//! Les deux palettes de `theme.slint` : chaque couleur sur chaque fond où l'interface la pose.

use super::*;

/// Un texte, et un pictogramme ou un texte éteint (R2632).
const TEXTE: f64 = 75.0;
const PICTO: f64 = 60.0;
/// L'écart OKLab entre deux familles, en dessous duquel deux pictogrammes de 16 px passent l'un pour l'autre.
const ECART: f64 = 0.077;

/// Ce qui prend des voiles : une surface, le voile qu'elle peut déjà porter, celui qui se pose dessus, et ce qui s'y lit.
/// Vide : aucun voile.
struct Porteur {
    surfaces: &'static [&'static str],
    dessous: &'static [&'static str],
    dessus: &'static [&'static str],
    textes: &'static [&'static str],
    pictos: &'static [&'static str],
    /// Les pictogrammes de famille : à leur couleur, accentués par `Balise.vive`, ou aucun.
    familles: Familles,
}

#[derive(PartialEq)]
enum Familles {
    Telles,
    Vives,
    Aucune,
}

const SURFACES: [&str; 3] = ["ecran", "boitier", "menu"];
const CHOISIES: [&str; 2] = ["selection", "selection-repos"];
const TEXTES: [&str; 2] = ["texte", "texte-2"];

const PORTEURS: [Porteur; 8] = [
    // Une ligne, un bouton, un lieu, un menu, une fiche.
    Porteur {
        surfaces: &SURFACES,
        dessous: &[""],
        dessus: &["", "survol"],
        textes: &TEXTES,
        pictos: &["icone"],
        familles: Familles::Telles,
    },
    // Les mêmes, enfoncés, visés par un dépôt ou allumés.
    Porteur {
        surfaces: &["ecran", "menu"],
        dessous: &[""],
        dessus: &["appui"],
        textes: &TEXTES,
        pictos: &["icone"],
        familles: Familles::Telles,
    },
    Porteur {
        surfaces: &["boitier"],
        dessous: &[""],
        dessus: &["appui"],
        textes: &TEXTES,
        pictos: &["icone"],
        familles: Familles::Vives,
    },
    // Un élément choisi, sans voile.
    Porteur {
        surfaces: &CHOISIES,
        dessous: &[""],
        dessus: &[""],
        textes: &TEXTES,
        pictos: &["icone"],
        familles: Familles::Telles,
    },
    // Un élément différent de celui d'en face, survolé ou enfoncé (`element-liste.slint`).
    Porteur {
        surfaces: &["ecran"],
        dessous: &["appui"],
        dessus: &["survol"],
        textes: &["texte"],
        pictos: &["vive icone"],
        familles: Familles::Vives,
    },
    // Un bouton d'une ligne survolée : Docker, les réglages ; un bouton d'une boîte.
    Porteur {
        surfaces: &["ecran", "menu"],
        dessous: &["survol"],
        dessus: &["survol", "appui"],
        textes: &["texte"],
        pictos: &[],
        familles: Familles::Aucune,
    },
    // Un bouton d'une ligne ou d'une fiche choisie ; enfoncé, son pictogramme est en `texte`.
    Porteur {
        surfaces: &CHOISIES,
        dessous: &[""],
        dessus: &["survol"],
        textes: &["texte"],
        pictos: &["vive icone"],
        familles: Familles::Vives,
    },
    Porteur {
        surfaces: &CHOISIES,
        dessous: &[""],
        dessus: &["appui"],
        textes: &["texte"],
        pictos: &[],
        familles: Familles::Aucune,
    },
];
/// Un bouton éteint ne prend aucun voile, mais sa ligne peut être survolée ou choisie.
const ETEINT: [&str; 6] = [
    "ecran",
    "ecran+survol",
    "boitier",
    "menu",
    "selection",
    "selection-repos",
];
const FAMILLES: [&str; 12] = [
    "c-voix",
    "c-musique",
    "c-sons",
    "c-applis",
    "c-mixage",
    "c-systeme",
    "c-jeux",
    "c-lumiere",
    "c-ciel",
    "c-anis",
    "c-neutre",
    "c-rouge",
];
const CODE: [&str; 8] = [
    "code-mot-cle",
    "code-chaine",
    "code-nombre",
    "code-type",
    "code-fonction",
    "code-constante",
    "code-attribut",
    "code-commentaire",
];

/// Les couleurs, leur seuil, et les fonds qu'elles rencontrent. `a+b` : `b` posé sur `a` ; `vive a` : `Balise.vive(a)`.
fn couples() -> Vec<(String, f64, String)> {
    let mut couples = Vec::new();
    let mut ajouter = |couleurs: &[&str], seuil, fonds: &[&str]| {
        for couleur in couleurs {
            couples
                .extend((fonds.iter()).map(|fond| (couleur.to_string(), seuil, fond.to_string())));
        }
    };
    let vives = FAMILLES.map(|famille| format!("vive {famille}"));
    let vives = vives.each_ref().map(String::as_str);
    for porteur in &PORTEURS {
        for surface in porteur.surfaces {
            for dessous in porteur.dessous {
                for dessus in porteur.dessus {
                    let pile = [*surface, *dessous, *dessus].into_iter();
                    let fond: Vec<_> = pile.filter(|couche| !couche.is_empty()).collect();
                    let fond = [fond.join("+")];
                    let fond = fond.each_ref().map(String::as_str);
                    ajouter(porteur.textes, TEXTE, &fond);
                    ajouter(porteur.pictos, PICTO, &fond);
                    match porteur.familles {
                        Familles::Telles => ajouter(&FAMILLES, PICTO, &fond),
                        Familles::Vives => ajouter(&vives, PICTO, &fond),
                        Familles::Aucune => {}
                    }
                }
            }
        }
    }
    // La croix d'un onglet survolé.
    ajouter(&["texte"], PICTO, &["boitier+survol+appui"]);
    // Un texte choisi, code compris, est en `texte`.
    ajouter(&["texte"], TEXTE, &["selection-texte"]);
    ajouter(&TEXTES, TEXTE, &["danger-fond"]);
    ajouter(&["texte-eteint"], PICTO, &ETEINT);
    ajouter(&["modele-3d"], PICTO, &["ecran"]);
    ajouter(&FAMILLES, PICTO, &["jauge-fond"]);
    ajouter(&["c-rouge"], PICTO, &["danger-fond"]);
    ajouter(&["encre"], PICTO, &FAMILLES);
    ajouter(&["fermer-icone"], PICTO, &["fermer-fond"]);
    ajouter(&CODE, TEXTE, &["ecran"]);
    // Ni un texte ni un pictogramme, mais ce qui doit rester visible sous un voile : le bord d'une jauge, un voyant éteint.
    let du_boitier = ["boitier", "boitier+survol", "boitier+appui"];
    ajouter(&["jauge-trait"], 33.0, &du_boitier);
    ajouter(&["voyant-eteint"], 8.0, &du_boitier);
    couples
}

fn lire(fichier: &str) -> String {
    let interface = concat!(env!("CARGO_MANIFEST_DIR"), "/ui");
    std::fs::read_to_string(std::path::Path::new(interface).join(fichier)).unwrap()
}

/// Les couleurs de `theme.slint` et leur opacité (0 à 255), en sombre puis en clair.
fn palettes() -> [HashMap<String, (u32, u32)>; 2] {
    let source = lire("theme.slint");
    let couleur = |texte: &str| {
        let texte = texte.trim().strip_prefix('#').expect("une couleur");
        let valeur = u32::from_str_radix(texte, 16).unwrap();
        match texte.len() {
            6 => (valeur, 0xFF),
            8 => (valeur >> 8, valeur & 0xFF),
            _ => panic!("#{texte}"),
        }
    };
    let mut palettes = [HashMap::new(), HashMap::new()];
    for ligne in source.lines() {
        let Some((nom, valeur)) = (ligne.trim())
            .strip_prefix("out property <color> ")
            .and_then(|reste| reste.split_once(": "))
        else {
            continue;
        };
        let valeur = valeur.trim_end_matches(';');
        let deux = match valeur.strip_prefix("sombre ? ") {
            Some(deux) => deux.split_once(" : ").unwrap(),
            None if valeur.starts_with('#') => (valeur, valeur),
            // Une couleur qui en reprend une autre.
            None => continue,
        };
        palettes[0].insert(nom.to_owned(), couleur(deux.0));
        palettes[1].insert(nom.to_owned(), couleur(deux.1));
    }
    palettes
}

/// La couleur vue : voiles posés, arrondis vers le bas comme au rendu, et `Balise.vive` appliquée.
fn vue(palette: &HashMap<String, (u32, u32)>, fond: &str) -> u32 {
    if let Some(couleur) = fond.strip_prefix("vive ") {
        let part = |couleur: u32, decalage: u32| f64::from((couleur >> decalage) & 0xFF);
        let (couleur, texte) = (palette[couleur].0, palette["texte"].0);
        return [16, 8, 0].into_iter().fold(0, |vue, decalage| {
            let melange = 0.8 * part(couleur, decalage) + 0.2 * part(texte, decalage);
            vue | (melange.round() as u32) << decalage
        });
    }
    fond.split('+').fold(0, |dessous, nom| {
        let (dessus, opacite) = palette[nom];
        [16, 8, 0].into_iter().fold(0, |vue, decalage| {
            let part = |couleur: u32| (couleur >> decalage) & 0xFF;
            let melange = part(dessus) * opacite + part(dessous) * (255 - opacite);
            vue | (melange / 255) << decalage
        })
    })
}

fn oklab(couleur: u32) -> [f64; 3] {
    let lineaire = |decalage: u32| {
        let c = f64::from((couleur >> decalage) & 0xFF) / 255.0;
        match c <= 0.04045 {
            true => c / 12.92,
            false => ((c + 0.055) / 1.055).powf(2.4),
        }
    };
    let (r, v, b) = (lineaire(16), lineaire(8), lineaire(0));
    let l = (0.4122214708 * r + 0.5363325363 * v + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * v + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * v + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

#[test]
fn chaque_couple_tient_son_seuil() {
    let mut faibles = Vec::new();
    for (theme, palette) in ["sombre", "clair"].into_iter().zip(palettes()) {
        for (couleur, seuil, fond) in couples() {
            let lu = lc(vue(&palette, &couleur), vue(&palette, &fond));
            if lu < seuil {
                faibles.push(format!(
                    "{theme} : {couleur} sur {fond}, Lc {lu:.1} sous {seuil}"
                ));
            }
        }
    }
    assert!(
        faibles.is_empty(),
        "{}\n{}",
        faibles.len(),
        faibles.join("\n")
    );
}

#[test]
fn deux_familles_ne_se_confondent_pas() {
    let mut proches = Vec::new();
    for (theme, palette) in ["sombre", "clair"].into_iter().zip(palettes()) {
        for (rang, une) in FAMILLES.iter().enumerate() {
            for autre in &FAMILLES[rang + 1..] {
                let (a, b) = (oklab(palette[*une].0), oklab(palette[*autre].0));
                let ecart = (a.iter().zip(b)).map(|(a, b)| (a - b).powi(2)).sum::<f64>();
                if ecart.sqrt() < ECART {
                    proches.push(format!("{theme} : {une} et {autre}, {:.3}", ecart.sqrt()));
                }
            }
        }
    }
    assert!(proches.is_empty(), "{}", proches.join("\n"));
}

/// La clarté L* d'une couleur, de 0 (noir) à 100 (blanc).
fn clarte(couleur: u32) -> f64 {
    let lineaire = |decalage: u32| {
        let c = f64::from((couleur >> decalage) & 0xFF) / 255.0;
        match c <= 0.04045 {
            true => c / 12.92,
            false => ((c + 0.055) / 1.055).powf(2.4),
        }
    };
    let y = 0.2126 * lineaire(16) + 0.7152 * lineaire(8) + 0.0722 * lineaire(0);
    match y > 0.008856 {
        true => 116.0 * y.cbrt() - 16.0,
        false => 903.3 * y,
    }
}

/// Un survol se voit autant en clair qu'en sombre ; ce qui est enfoncé ou choisi s'en distingue.
#[test]
fn chaque_etat_se_distingue_du_precedent() {
    let mut proches = Vec::new();
    for (theme, palette) in ["sombre", "clair"].into_iter().zip(palettes()) {
        let ecart = |a: &str, b: &str| (clarte(vue(&palette, a)) - clarte(vue(&palette, b))).abs();
        let mut exiger = |a: &str, b: &str, voulu: f64| {
            let lu = ecart(a, b);
            if lu < voulu {
                proches.push(format!("{theme} : {a} et {b}, {lu:.1} pour {voulu}"));
            }
        };
        for surface in SURFACES {
            let (survol, appui) = (format!("{surface}+survol"), format!("{surface}+appui"));
            exiger(surface, &survol, 5.5);
            exiger(&survol, &appui, 2.0);
        }
        // Leur trait les distingue aussi.
        exiger("ecran+survol", "selection", 2.5);
        exiger("ecran+survol", "selection-repos", 2.0);
        exiger("selection", "selection-repos", 2.0);
    }
    assert!(proches.is_empty(), "{}", proches.join("\n"));
}

/// Les déclarations d'un fichier de l'interface, sans ses commentaires, une condition sur plusieurs lignes comprise : la
/// propriété, et les noms du thème qui la composent.
fn declarations(source: &str) -> Vec<(String, Vec<String>)> {
    let code = (source.lines()).map(|ligne| ligne.split("//").next().unwrap());
    let code = code.collect::<Vec<_>>().join(" ");
    let propre = |c: char| c.is_ascii_alphanumeric() || c == '-';
    (code.split([';', '{', '}']))
        .filter(|declaration| declaration.contains("Balise."))
        .map(|declaration| {
            let propriete = (declaration.split_once(": ")).map_or("", |(avant, _)| avant.trim());
            let propriete = propriete.rsplit(|c| !propre(c)).next().unwrap();
            let noms = declaration.split("Balise.").skip(1);
            let noms = noms.map(|reste| reste.chars().take_while(|&c| propre(c)).collect());
            (propriete.to_owned(), noms.collect())
        })
        .collect()
}

#[test]
fn une_condition_sur_plusieurs_lignes_se_lit_entiere() {
    let source = "out property <color> teinte: a ? Balise.icone // Balise.non\n : Balise.vive(Balise.c-sons);\n x: 1px;";
    let noms = ["icone", "vive", "c-sons"].map(str::to_owned).to_vec();
    assert_eq!(declarations(source), [("teinte".to_owned(), noms)]);
}

/// Aucune couleur n'entre dans l'interface, ni comme encre ni comme fond, sans être mesurée ci-dessus ou exceptée ici.
#[test]
fn chaque_couleur_ecrite_est_mesuree() {
    // Ce qui rend une famille, une couleur du code, ou un mélange de deux couleurs mesurées.
    const FONCTIONS: [&str; 7] = [
        "eteindre",
        "vive",
        "couleur",
        "de-page",
        "d-etiquette",
        "code",
        "lien",
    ];
    // Un trait, une ombre, un voyant, une piste ; un bouton éteint, dont le texte ou l'infobulle dit l'état (R2632).
    const MARQUES: [&str; 10] = [
        "trait",
        "trait-net",
        "focus",
        "selection-trait",
        "cadre-actif",
        "ombre-menu",
        "voyant",
        "icone-eteinte",
        "defile",
        "piste-lecture",
    ];
    let mut encres = BTreeSet::new();
    let mut fonds = BTreeSet::new();
    for (couleur, _, fond) in couples() {
        encres.insert(couleur.trim_start_matches("vive ").to_owned());
        fonds.extend(fond.split('+').map(str::to_owned));
    }
    // La coche d'une case, du fond de la liste sur `selection-trait`.
    encres.insert("ecran".to_owned());
    let couleurs: BTreeSet<String> = palettes()[0].keys().cloned().collect();
    let interface = concat!(env!("CARGO_MANIFEST_DIR"), "/ui");
    let mut inconnues = BTreeSet::new();
    for sous in ["", "reglages/"] {
        for fichier in std::fs::read_dir(format!("{interface}/{sous}")).unwrap() {
            let nom = fichier.unwrap().file_name().into_string().unwrap();
            if !nom.ends_with(".slint") || nom == "theme.slint" {
                continue;
            }
            for (propriete, noms) in declarations(&lire(&format!("{sous}{nom}"))) {
                let un_fond = ["background", "fond", "voile-survol"].contains(&propriete.as_str())
                    || propriete == "selection-background-color";
                for couleur in noms {
                    // Une mesure, une durée, une police.
                    let autre = !couleurs.contains(&couleur);
                    let connue = match un_fond {
                        // Une marque pleine (voyant, pastille, trait épais) est une encre, posée en fond.
                        true => fonds.contains(&couleur) || encres.contains(&couleur),
                        false => encres.contains(&couleur),
                    };
                    let exceptee = [&FONCTIONS[..], &MARQUES[..]].concat();
                    if !autre && !connue && !exceptee.contains(&couleur.as_str()) {
                        inconnues.insert(format!("{nom}, {propriete} : {couleur}"));
                    }
                }
            }
        }
    }
    assert!(inconnues.is_empty(), "{inconnues:#?}");
}

/// Les seuls qui posent un voile sur un autre, chacun mesuré par son [`Porteur`] : ceux qui en posent deux dans le même
/// fichier, ou un bouton dans une ligne qui en prend un.
#[test]
fn qui_pose_un_voile_est_connu() {
    let interface = concat!(env!("CARGO_MANIFEST_DIR"), "/ui");
    let mut plusieurs = BTreeSet::new();
    for sous in ["", "reglages/"] {
        for fichier in std::fs::read_dir(format!("{interface}/{sous}")).unwrap() {
            let nom = fichier.unwrap().file_name().into_string().unwrap();
            if !nom.ends_with(".slint") || nom == "theme.slint" {
                continue;
            }
            let voiles = declarations(&lire(&format!("{sous}{nom}")))
                .into_iter()
                .filter(|(propriete, noms)| {
                    propriete == "background" && noms.iter().any(|n| n == "survol" || n == "appui")
                });
            if voiles.count() > 1 {
                plusieurs.insert(nom);
            }
        }
    }
    let connus = [
        "confirmation.slint",
        "element-liste.slint",
        "ligne-docker.slint",
        "lignes.slint",
    ];
    assert_eq!(plusieurs, connus.map(str::to_owned).into());
}
