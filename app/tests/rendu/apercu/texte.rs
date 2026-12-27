//! Le texte et le Markdown dans l'aperçu (R269 à R272) : la molette les fait défiler dans le
//! panneau et en grand, une relecture garde la place, un autre fichier repart du haut, une seule
//! lecture quelle que soit la vue, et les liens (R387).

use super::*;

/// À 1920 × 1030, le média d'un texte ou d'un Markdown (six lignes d'infos), sans les 8 px de
/// sa poignée : haut, bas, gauche, droite.
const PANNEAU: (u32, u32, u32, u32) = (101, 788, 1391, 1889);
/// Celui de la vue en grand, de même.
const EN_GRAND: (u32, u32, u32, u32) = (40, 1014, 64, 1848);

pub(super) const ESPACE: &str = r#"{ touche = "Espace" }"#;
pub(super) const ECHAP: &str = r#"{ touche = "Echap" }"#;
/// 200 px vers le bas : dix lignes de code.
pub(super) const MOLETTE: &str = "{ molette = [1600, 400, -200] }";

/// Un essai et les fichiers qu'il montre, écrits par le test.
pub(super) struct Dossier {
    essai: Essai,
    noms: Vec<String>,
}

impl Dossier {
    pub(super) fn nouveau<C: AsRef<[u8]>>(fichiers: &[(&str, C)]) -> Self {
        let essai = Essai::avec_apercu();
        for (nom, contenu) in fichiers {
            let chemin = essai.dossier.path().join("sources").join(nom);
            std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
            std::fs::write(chemin, contenu).unwrap();
        }
        let noms = fichiers.iter().map(|(nom, _)| (*nom).into()).collect();
        Self { essai, noms }
    }

    /// Rend ces fichiers après `gestes` : l'image, et le journal des rendus de l'essai.
    pub(super) fn rendre(&self, gestes: &[&str]) -> (Image, String) {
        self.rendre_avec(gestes, &[])
    }

    /// [`Self::rendre`], avec ces options du rendu.
    pub(super) fn rendre_avec(&self, gestes: &[&str], options: &[&str]) -> (Image, String) {
        let sources = self.essai.dossier.path().join("sources");
        let medias: Vec<String> = self
            .noms
            .iter()
            .map(|nom| {
                let source = sources.join(nom);
                format!("{{ nom = '{nom}', source = '{}' }}", source.display())
            })
            .collect();
        let contenu = format!(
            "medias = [{}]\ngestes = [{}]",
            medias.join(", "),
            gestes.join(", ")
        );
        let scenario = self.essai.scenario_de("texte", (1920, 1030), &contenu);
        let rendu = self.essai.rendre(&scenario, "texte.png", options);
        rendu.reussi();
        assert!(alertes(&rendu.journal).is_empty(), "{}", rendu.journal);
        (Image::lire(&rendu.image), rendu.journal)
    }
}

pub(super) fn choisir(nom: &str) -> String {
    format!("{{ choisir = '{nom}' }}")
}

/// `lignes` lignes, toutes différentes.
fn texte(mot: &str, lignes: u32) -> String {
    (1..=lignes).map(|n| format!("{mot} {n}\n")).collect()
}

/// `paragraphes` paragraphes d'une ligne, tous différents.
fn markdown(paragraphes: u32) -> String {
    (1..=paragraphes)
        .map(|n| format!("Paragraphe **{n}**.\n\n"))
        .collect()
}

pub(super) fn zone(image: &Image, (haut, bas, gauche, droite): (u32, u32, u32, u32)) -> Vec<u8> {
    image.zone(haut, bas, gauche, droite)
}

/// Combien de fois `nom` a été lu.
pub(super) fn lectures(journal: &str, nom: &str) -> usize {
    journal
        .lines()
        .filter(|l| l.contains("aperçu : ") && l.contains(&format!("« {nom} » lu")))
        .count()
}

/// Vrai si `apres` montre `avant` remonté de 200 px dans `zone`.
pub(super) fn defile(
    avant: &Image,
    apres: &Image,
    (haut, bas, gauche, droite): (u32, u32, u32, u32),
) -> bool {
    apres.zone(haut, bas - 200, gauche, droite) == avant.zone(haut + 200, bas, gauche, droite)
        && apres.zone(haut, bas, gauche, droite) != avant.zone(haut, bas, gauche, droite)
}

#[test]
fn un_texte_defile_a_la_molette_dans_le_panneau_et_en_grand() {
    let dossier = Dossier::nouveau(&[("a.txt", texte("ligne", 300))]);
    let choix = choisir("a.txt");
    let (haut, _) = dossier.rendre(&[&choix]);
    let (bas, _) = dossier.rendre(&[&choix, MOLETTE]);
    assert!(defile(&haut, &bas, PANNEAU), "dans le panneau");
    let (haut, _) = dossier.rendre(&[&choix, ESPACE]);
    let (bas, _) = dossier.rendre(&[&choix, ESPACE, MOLETTE]);
    assert!(defile(&haut, &bas, EN_GRAND), "en grand");
}

#[test]
fn un_markdown_defile_a_la_molette_dans_le_panneau_et_en_grand() {
    let dossier = Dossier::nouveau(&[("a.md", markdown(120))]);
    let choix = choisir("a.md");
    let (haut, _) = dossier.rendre(&[&choix]);
    let (bas, _) = dossier.rendre(&[&choix, MOLETTE]);
    assert!(defile(&haut, &bas, PANNEAU), "dans le panneau");
    let (haut, _) = dossier.rendre(&[&choix, ESPACE]);
    let (bas, _) = dossier.rendre(&[&choix, ESPACE, MOLETTE]);
    assert!(defile(&haut, &bas, EN_GRAND), "en grand");
}

#[test]
fn un_texte_ou_un_markdown_ne_se_lit_qu_une_fois() {
    for (nom, contenu) in [("a.txt", texte("ligne", 300)), ("a.md", markdown(120))] {
        let dossier = Dossier::nouveau(&[(nom, contenu)]);
        let (_, journal) = dossier.rendre(&[
            &choisir(nom),
            ESPACE,
            "{ taille = [1500, 900] }",
            ECHAP,
            "{ taille = [1920, 1030] }",
        ]);
        assert_eq!(lectures(&journal, nom), 1, "{journal}");
    }
}

#[test]
fn un_texte_modifie_se_relit_a_la_meme_place() {
    let dossier = Dossier::nouveau(&[
        ("a.txt", texte("ligne", 300)),
        ("b.txt", texte("autre version", 320)),
    ]);
    let remplace = "{ remplace = ['a.txt', 'b.txt'] }";
    let (image, journal) = dossier.rendre(&[&choisir("a.txt"), MOLETTE, remplace]);
    assert_eq!(lectures(&journal, "a.txt"), 2, "{journal}");
    let (attendue, _) = dossier.rendre(&[&choisir("b.txt"), MOLETTE]);
    assert!(
        zone(&image, PANNEAU) == zone(&attendue, PANNEAU),
        "le nouveau contenu, défilé comme avant"
    );
}

#[test]
fn un_autre_texte_repart_du_haut() {
    let dossier = Dossier::nouveau(&[
        ("a.txt", texte("ligne", 300)),
        ("b.txt", texte("ligne", 299)),
        ("c.md", markdown(120)),
        ("d.md", markdown(119)),
    ]);
    for (avant, apres) in [("a.txt", "b.txt"), ("c.md", "d.md")] {
        let (image, _) = dossier.rendre(&[&choisir(avant), MOLETTE, &choisir(apres)]);
        let (directe, _) = dossier.rendre(&[&choisir(apres)]);
        assert!(
            zone(&image, PANNEAU) == zone(&directe, PANNEAU),
            "{apres} après {avant}"
        );
    }
}

/// Un Markdown de trois liens, un par paragraphe : le web, un document, un programme.
fn liens() -> Dossier {
    Dossier::nouveau(&[
        (
            "a.md",
            "[adresse](https://exemple.fr)\n\n[document](fiche.txt)\n\n[programme](outil.exe)\n"
                .to_owned(),
        ),
        ("fiche.txt", texte("fiche", 3)),
        ("outil.exe", "MZ".to_owned()),
    ])
}

pub(super) fn lancements(journal: &str) -> Vec<&str> {
    journal
        .lines()
        .filter(|l| l.contains("Lancement fictif"))
        .collect()
}

#[test]
fn un_lien_ne_s_ouvre_que_sur_un_clic() {
    let dossier = liens();
    let (_, journal) = dossier.rendre(&[&choisir("a.md"), "{ survol = [1405, 118] }"]);
    assert!(lancements(&journal).is_empty(), "{journal}");
    let (_, journal) = dossier.rendre(&[&choisir("a.md"), "{ clic = [1405, 118] }"]);
    let vus = lancements(&journal);
    assert_eq!(vus.len(), 1, "{journal}");
    assert!(vus[0].contains("https://exemple.fr"), "{journal}");
    // En grand aussi, dans la colonne du milieu.
    let dossier = liens();
    let (_, journal) = dossier.rendre(&[&choisir("a.md"), ESPACE, "{ clic = [590, 84] }"]);
    let vus = lancements(&journal);
    assert_eq!(vus.len(), 1, "{journal}");
    assert!(vus[0].contains("fiche.txt"), "{journal}");
}

#[test]
fn un_lien_en_attente_part_avec_la_fenetre() {
    // La fenêtre se cache pendant que la cible se cherche : la réponse n'ouvre ni ne montre rien.
    for y in [118, 145, 172] {
        let dossier = liens();
        let clic = format!("{{ clic = [1405, {y}] }}");
        let cachee = "{ suspendre = true, aussitot = true }";
        let (image, journal) = dossier.rendre(&[&choisir("a.md"), &clic, cachee]);
        assert!(lancements(&journal).is_empty(), "à {y} px\n{journal}");
        let (sans, _) = liens().rendre(&[&choisir("a.md"), "{ suspendre = true }"]);
        // La liste, à hauteur de ses quatre premières lignes.
        let liste = |image: &Image| image.zone(120, 240, 600, 1300);
        assert!(liste(&image) == liste(&sans), "à {y} px, le choix a changé");
    }
}

#[test]
fn un_lien_vers_un_programme_le_montre_dans_la_liste() {
    let dossier = liens();
    let (image, journal) = dossier.rendre(&[&choisir("a.md"), "{ clic = [1405, 172] }"]);
    assert!(lancements(&journal).is_empty(), "{journal}");
    let (choisi, _) = dossier.rendre(&[&choisir("outil.exe")]);
    // La liste, sans la barre de titre ni l'anneau du clavier.
    let fond = |image: &Image| image.pixel(700, 190);
    assert_ne!(
        fond(&image),
        ECRAN_SOMBRE,
        "la ligne du programme est choisie"
    );
    assert_eq!(fond(&image), fond(&choisi));
}

/// Le bord gauche et le bord droit de ce qui est dessiné d'abord sur les lignes `haut..bas` du
/// panneau, jusqu'au premier blanc de quatre pixels.
fn premier_dessin(image: &Image, haut: u32, bas: u32) -> (u32, u32) {
    let encre = |x: u32| (haut..bas).any(|y| image.pixel(x, y) != ECRAN_SOMBRE);
    let gauche = (PANNEAU.2..PANNEAU.3).find(|&x| encre(x)).unwrap();
    let fin = (gauche..PANNEAU.3).find(|&x| (x..x + 4).all(|x| !encre(x)));
    (gauche, fin.unwrap())
}

#[test]
fn les_numeros_d_une_longue_liste_se_voient_en_entier() {
    // Le premier élément commence à 109 px ; chaque numéro se lit en entier, à gauche du texte.
    for (premier, chiffres) in [(1, 1), (10, 2), (2025, 4)] {
        let dossier = Dossier::nouveau(&[("a.md", format!("{premier}. a\n"))]);
        let (image, _) = dossier.rendre(&[&choisir("a.md")]);
        let (gauche, droite) = premier_dessin(&image, 109, 126);
        // Un chiffre avance de 6,6 px, le point de 3,4.
        let attendue = chiffres * 13 / 2;
        assert!(
            (attendue..=attendue + 5).contains(&(droite - gauche)),
            "« {premier}. » : {} px",
            droite - gauche
        );
    }
}

/// Une fonction d'une ligne, plus longue que le panneau.
fn longue_ligne() -> String {
    let mots: Vec<String> = (0..60).map(|n| format!("mot{n}")).collect();
    format!("{}\n", mots.join(" "))
}

#[test]
fn maj_molette_defile_en_largeur() {
    let molette = "{ molette = [1600, 118, -40], maj = true }";
    let code = longue_ligne();
    // Le texte d'un fichier commence après ses numéros ; celui d'un bloc, après son cadre.
    for (nom, contenu, zone) in [
        ("a.txt", code.clone(), (101, 121, 1440, 1800)),
        ("a.md", format!("```\n{code}```\n"), (112, 140, 1410, 1800)),
    ] {
        let dossier = Dossier::nouveau(&[(nom, contenu)]);
        let (avant, _) = dossier.rendre(&[&choisir(nom)]);
        let (apres, _) = dossier.rendre(&[&choisir(nom), molette]);
        let (haut, bas, gauche, droite) = zone;
        assert!(
            apres.zone(haut, bas, gauche, droite)
                == avant.zone(haut, bas, gauche + 40, droite + 40),
            "{nom} : 40 px plus loin"
        );
    }
}

#[test]
fn un_lien_s_ouvre_sur_toute_sa_longueur() {
    // « debut », « milieu » et « fin » du même lien.
    for x in [1405, 1440, 1480] {
        let dossier = Dossier::nouveau(&[(
            "a.md",
            "[debut *milieu* `code` fin du lien](https://exemple.fr)\n".to_owned(),
        )]);
        let clic = format!("{{ clic = [{x}, 118] }}");
        let (_, journal) = dossier.rendre(&[&choisir("a.md"), &clic]);
        assert_eq!(lancements(&journal).len(), 1, "à {x} px\n{journal}");
    }
}

#[test]
fn un_element_qui_commence_par_du_code_garde_sa_place() {
    let dossier = Dossier::nouveau(&[("a.md", "- ```\n  x\n  ```\n\nsuite\n".to_owned())]);
    let (image, _) = dossier.rendre(&[&choisir("a.md")]);
    // La puce, puis le cadre du code, puis la suite : trois bandes qui ne se touchent pas.
    let bandes = bandes(&image, (PANNEAU.2, PANNEAU.3), (PANNEAU.0, 260));
    assert_eq!(bandes.len(), 3, "{bandes:?}");
    assert!(bandes[0].1 - bandes[0].0 < 10, "la puce : {bandes:?}");
    assert!(bandes[1].1 - bandes[1].0 > 30, "le code : {bandes:?}");
}

/// Le dossier que montre l'onglet à la fin du rendu.
pub(super) fn onglet(journal: &str) -> &str {
    let ligne = journal
        .lines()
        .rfind(|l| l.contains("Onglet 1 (montré)"))
        .unwrap();
    ligne.rsplit("Onglet 1 (montré) : ").next().unwrap()
}

#[test]
fn un_lien_casse_le_dit_sans_changer_de_dossier() {
    for cible in ["parti.exe", "absent/outil.exe", "parti.txt"] {
        let dossier = Dossier::nouveau(&[("a.md", format!("[lien]({cible})\n"))]);
        let (sans, avant) = dossier.rendre(&[&choisir("a.md")]);
        let (image, apres) = dossier.rendre(&[&choisir("a.md"), "{ clic = [1405, 118] }"]);
        assert!(lancements(&apres).is_empty(), "{cible}\n{apres}");
        assert_eq!(onglet(&avant), onglet(&apres), "{cible}");
        assert!(
            image.barre_d_etat() != sans.barre_d_etat(),
            "{cible} : un avis"
        );
    }
}

/// La vue en grand couvre la barre d'état : sa tête dit l'avis à la place de l'aide (R497).
#[test]
fn un_lien_casse_se_dit_aussi_en_grand() {
    let dossier = Dossier::nouveau(&[
        ("a.md", "[lien](parti.txt)\n".to_owned()),
        ("b.txt", "b".to_owned()),
    ]);
    // La tête, de la fin des noms (courts) à la croix.
    let tete = |gestes: &[&str]| {
        let mut tous = vec!["{ choisir = 'a.md' }"];
        tous.extend(gestes);
        dossier.rendre(&tous).0.zone(4, 36, 400, 1876)
    };
    let clic = "{ clic = [590, 57] }";
    let aide = tete(&[ESPACE]);
    assert!(tete(&[ESPACE, clic]) != aide, "l'avis");
    // Il part avec le fichier, comme dans la barre d'état.
    let (droite, gauche) = (r#"{ touche = "Droite" }"#, r#"{ touche = "Gauche" }"#);
    assert!(tete(&[ESPACE, clic, droite, gauche]) == aide, "l'aide");
    // Dit avant l'ouverture, il s'est lu dans la barre d'état : la vue s'ouvre sur son aide.
    assert!(tete(&["{ avis = 'Copie arrêtée.' }", ESPACE]) == aide);
}

#[test]
fn un_dossier_au_nom_de_document_se_choisit_dans_la_liste() {
    let dossier = Dossier::nouveau(&[
        ("a.md", "[lien](x.pdf)\n".to_owned()),
        ("x.pdf/b.txt", "b".to_owned()),
    ]);
    let (image, journal) = dossier.rendre(&[&choisir("a.md"), "{ clic = [1405, 118] }"]);
    assert!(lancements(&journal).is_empty(), "{journal}");
    let (sans, _) = dossier.rendre(&[&choisir("a.md")]);
    // Le dossier est la première ligne de la liste.
    assert_eq!(sans.pixel(700, 130), ECRAN_SOMBRE);
    assert_ne!(image.pixel(700, 130), ECRAN_SOMBRE, "le dossier est choisi");
}
