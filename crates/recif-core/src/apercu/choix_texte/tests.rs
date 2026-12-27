//! Le choix dans un texte : les signes et leurs colonnes, ce qu'un geste choisit, ce qui se copie.

use essais_par_regles::prelude::*;

use super::*;
use crate::apercu::texte::{borner, colonnes};

/// Des lignes de fichier ; celle qui commence par « # » est un bloc, sans son « # ».
struct Essai(Vec<String>);

impl Essai {
    fn de(texte: &str) -> Self {
        Self(texte.split('\n').map(str::to_owned).collect())
    }
}

impl Lignes for Essai {
    fn nombre(&self) -> usize {
        self.0.len()
    }

    fn signes(&self, ligne: usize) -> Option<&str> {
        Some(self.0[ligne].as_str()).filter(|l| !l.starts_with('#'))
    }

    fn bloc(&self, ligne: usize) -> String {
        self.0[ligne][1..].to_owned()
    }

    fn apres(&self, _: usize) -> &'static str {
        "\r\n"
    }
}

fn place(ligne: usize, colonne: usize) -> Place {
    Place { ligne, colonne }
}

fn choix(ancre: (usize, usize), tete: (usize, usize)) -> Choix {
    Choix {
        ancre: place(ancre.0, ancre.1),
        tete: place(tete.0, tete.1),
    }
}

/// Glisse d'un point (ligne, colonne à virgule) à l'autre.
fn glisser(lignes: &Essai, grain: Grain, de: (usize, f32), a: (usize, f32)) -> Choix {
    Geste::au_point(lignes, de.0, de.1, grain).jusqu_au_point(lignes, a.0, a.1)
}

fn copie(lignes: &Essai, grain: Grain, de: (usize, f32), a: (usize, f32)) -> String {
    texte(lignes, &glisser(lignes, grain, de, a))
}

#[test]
fn les_tabulations_reviennent() {
    let lignes = Essai::de("a\tb\n\t\tfin");
    assert_eq!(texte(&lignes, &tout(&lignes)), "a\tb\r\n\t\tfin");
    // La tabulation va de la colonne 1 à la 4, et « b » la suit.
    assert_eq!(copie(&lignes, Grain::Signe, (0, 0.0), (0, 4.0)), "a\t");
    assert_eq!(copie(&lignes, Grain::Signe, (0, 4.1), (0, 9.0)), "b");
    // Un point au milieu d'elle va à son bord le plus proche.
    assert_eq!(copie(&lignes, Grain::Signe, (0, 0.0), (0, 2.0)), "a");
    assert_eq!(copie(&lignes, Grain::Signe, (0, 0.0), (0, 3.0)), "a\t");
}

#[test]
fn un_signe_large_se_prend_entier() {
    let lignes = Essai::de("日本 🦈!");
    // Deux colonnes chacun : 日 0-2, 本 2-4, l'espace 4-5, 🦈 5-7, « ! » 7-8.
    let bords: Vec<_> = signes(&lignes.0[0]).map(|s| s.colonnes).collect();
    assert_eq!(bords, [0..2, 2..4, 4..5, 5..7, 7..8]);
    assert_eq!(copie(&lignes, Grain::Signe, (0, 0.9), (0, 3.1)), "日本");
    assert_eq!(copie(&lignes, Grain::Signe, (0, 1.1), (0, 2.9)), "");
    assert_eq!(copie(&lignes, Grain::Signe, (0, 5.2), (0, 6.2)), "🦈");
}

#[test]
fn un_emoji_compose_ne_se_coupe_pas() {
    // Une famille (trois émojis joints), un pouce à la peau foncée, un avertissement coloré, un accent.
    // Puis une touche numérotée, deux drapeaux, une syllabe coréenne décomposée, une lettre hébraïque et une
    // thaïe avec leurs voyelles.
    for signe in [
        "👨\u{200D}👩\u{200D}👧",
        "👍🏿",
        "⚠\u{FE0F}",
        "e\u{301}",
        "1\u{FE0F}\u{20E3}",
        "🇫🇷",
        "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
        "\u{1112}\u{1161}\u{11AB}",
        "ש\u{5C1}\u{5B8}",
        "ท\u{E35}\u{E48}",
    ] {
        let ligne = format!("a{signe}b");
        let vus: Vec<_> = signes(&ligne).map(|s| &ligne[s.octets]).collect();
        assert_eq!(vus, ["a", signe, "b"]);
        let fin = signes(&ligne).last().unwrap().colonnes.end;
        assert_eq!(fin, colonnes(&ligne), "{signe}");
    }
}

#[test]
fn un_choix_vers_le_haut_copie_dans_l_ordre() {
    let lignes = Essai::de("premiere\nseconde\ntroisieme");
    let vers_le_haut = glisser(&lignes, Grain::Signe, (2, 5.0), (0, 3.0));
    assert_eq!(vers_le_haut, choix((2, 5), (0, 3)));
    assert_eq!(texte(&lignes, &vers_le_haut), "miere\r\nseconde\r\ntrois");
    let vers_le_bas = glisser(&lignes, Grain::Signe, (0, 3.0), (2, 5.0));
    assert_eq!(
        texte(&lignes, &vers_le_bas),
        texte(&lignes, &vers_le_haut),
        "dans les deux sens"
    );
}

#[test]
fn un_mot_puis_une_ligne() {
    let lignes = Essai::de("let l'été_2 = f(x);\n\nfin");
    let mot = |colonne| copie(&lignes, Grain::Mot, (0, colonne), (0, colonne));
    assert_eq!(mot(1.0), "let");
    assert_eq!(
        mot(7.5),
        "été_2",
        "les accents, les chiffres et « _ » en sont"
    );
    assert_eq!(mot(3.2), " ");
    assert_eq!(mot(16.5), "x");
    assert_eq!(mot(99.0), ");", "après la fin, ce qui finit la ligne");
    let ligne = |ligne| copie(&lignes, Grain::Ligne, (ligne, 2.0), (ligne, 2.0));
    assert_eq!(ligne(0), "let l'été_2 = f(x);");
    assert_eq!(ligne(1), "");
}

#[test]
fn glisser_apres_un_double_clic_prend_des_mots_entiers() {
    let lignes = Essai::de("un deux trois quatre");
    let depuis_deux = |a| copie(&lignes, Grain::Mot, (0, 4.0), (0, a));
    assert_eq!(depuis_deux(9.0), "deux trois");
    assert_eq!(
        depuis_deux(0.5),
        "un deux",
        "vers la gauche, « deux » reste"
    );
}

#[test]
fn un_bloc_se_prend_tout_entier() {
    let lignes = Essai::de("#titre\ncode ici\n#suite");
    // Un simple appui ne choisit rien : c'est peut-être un clic sur un lien.
    assert!(
        Geste::au_point(&lignes, 0, 3.0, Grain::Signe)
            .choix()
            .est_vide()
    );
    assert_eq!(copie(&lignes, Grain::Signe, (0, 3.0), (0, 3.4)), "titre");
    assert_eq!(copie(&lignes, Grain::Mot, (0, 3.0), (0, 3.0)), "titre");
    assert_eq!(
        copie(&lignes, Grain::Signe, (1, 4.0), (0, 9.0)),
        "titre\r\ncode"
    );
    assert_eq!(
        copie(&lignes, Grain::Signe, (2, 0.0), (1, 5.0)),
        "ici\r\nsuite",
        "le bloc de départ reste choisi"
    );
}

#[test]
fn maj_clic_garde_l_ancre() {
    let lignes = Essai::de("abcdef\nghijkl");
    let geste = Geste::au_point(&lignes, 0, 2.0, Grain::Signe);
    assert_eq!(
        texte(&lignes, &geste.jusqu_au_point(&lignes, 1, 3.0)),
        "cdef\r\nghi"
    );
    assert_eq!(texte(&lignes, &geste.jusqu_au_point(&lignes, 0, 0.0)), "ab");
}

#[test]
fn une_ligne_coupee_se_copie_entiere_avec_sa_marque() {
    let longue = "x".repeat(2500);
    let lignes = Essai(vec![longue.clone()]);
    assert_eq!(
        texte(&lignes, &tout(&lignes)),
        longue,
        "« … » vaut toute la suite"
    );
    let sans_la_marque = copie(&lignes, Grain::Signe, (0, 0.0), (0, 2000.0));
    assert_eq!(sans_la_marque.len(), 2000);
}

/// La ligne montrée s'arrête au 2 000e caractère, même au milieu d'un signe : « … » vaut sa fin et la suite.
#[test]
fn une_ligne_se_coupe_au_milieu_d_un_signe() {
    let avant = "x".repeat(1999);
    let ligne = format!("{avant}🇫🇷 fin");
    let vus: Vec<_> = signes(&ligne).skip(1999).collect();
    assert_eq!(vus.len(), 2);
    assert_eq!(vus[0].colonnes, 1999..2000);
    assert_eq!(&ligne[vus[0].octets.clone()], "🇫");
    assert_eq!(vus[1].colonnes, 2000..2001);
    assert_eq!(&ligne[vus[1].octets.clone()], "🇷 fin");
}

#[test]
fn ce_qui_n_a_pas_de_largeur_suit_le_signe_d_avant() {
    // Une espace sans largeur, qui n'est pas du même graphème.
    let ligne = "a\u{200B}b";
    let vus: Vec<_> = signes(ligne).map(|s| (s.colonnes, s.octets)).collect();
    assert_eq!(vus, [(0..1, 0..4), (1..2, 4..5)]);
}

/// La ligne montrée a des espaces au lieu de la tabulation : une voyelle s'y joint, dans l'origine aussi.
#[test]
fn une_marque_apres_une_tabulation_ne_decale_rien() {
    let ligne = "a\t\u{E35}b";
    let vus: Vec<_> = signes(ligne).map(|s| (s.colonnes, s.octets)).collect();
    assert_eq!(vus, [(0..1, 0..1), (1..4, 1..5), (4..5, 5..6)]);
    assert_eq!(borner(ligne, true).lignes, ["a   \u{E35}b"]);
}

#[test]
fn un_nul_ne_coupe_pas_la_copie() {
    let lignes = Essai::de("avant\0apres");
    assert_eq!(texte(&lignes, &tout(&lignes)), "avant apres");
}

#[test]
fn toucher_la_fin() {
    let lignes = Essai::de("a\nb\nc");
    assert!(touche_la_fin(&lignes, &tout(&lignes)));
    assert!(touche_la_fin(&lignes, &choix((2, 1), (0, 0))));
    assert!(!touche_la_fin(&lignes, &choix((0, 0), (1, 1))));
    let vide = Essai(Vec::new());
    assert!(tout(&vide).est_vide());
    assert_eq!(texte(&vide, &tout(&vide)), "");
}

#[test]
fn une_rangee_se_retrouve_quel_que_soit_le_defilement() {
    let mut rangees = Rangees::default();
    assert_eq!(rangees.viser(10.0), None);
    let rangee = |hauteur| Rangee {
        hauteur,
        lignes: 0.0,
    };
    for (rang, haut, hauteur) in [(3, 60.0, 20.0), (4, 80.0, 50.0), (5, 130.0, 20.0)] {
        rangees.poser(rang, haut, rangee(hauteur));
    }
    assert_eq!(rangees.viser(65.0), Some((3, 5.0, rangee(20.0))));
    assert_eq!(rangees.viser(129.0), Some((4, 49.0, rangee(50.0))));
    // Au-delà de ce qui se connaît, le bout le plus proche.
    assert_eq!(rangees.viser(10.0), Some((3, -50.0, rangee(20.0))));
    assert_eq!(rangees.viser(400.0), Some((5, 270.0, rangee(20.0))));
    // La `ListView` revoit la hauteur moyenne : tout descend de 9 px, dit par la seule rangée 4.
    rangees.poser(4, 89.0, rangee(50.0));
    assert_eq!(rangees.viser(74.0), Some((3, 5.0, rangee(20.0))));
    assert_eq!(rangees.viser(140.0), Some((5, 1.0, rangee(20.0))));
}

proptest::proptest! {
    #![proptest_config(reglages(400))]

    /// Les signes couvrent la ligne d'origine sans trou, et finissent où finit la ligne montrée.
    #[test]
    fn les_signes_suivent_la_ligne_montree(
        ligne in "[a\t é日🦈\u{200D}\u{200B}\u{FE0F}\u{301}⚠\u{1}\u{2028}1\u{20E3}🇫🇷\u{1112}\u{1161}\u{5B8}\u{E35}👍\u{1F3FF}\u{600}]{0,60}",
    ) {
        let montree = borner(&ligne, true).lignes.pop().unwrap_or_default();
        let signes: Vec<_> = signes(&ligne).collect();
        let (mut octet, mut colonne) = (0, 0);
        for s in &signes {
            prop_assert_eq!((s.octets.start, s.colonnes.start), (octet, colonne));
            (octet, colonne) = (s.octets.end, s.colonnes.end);
        }
        prop_assert_eq!(octet, ligne.len());
        prop_assert_eq!(colonne, colonnes(&montree));
    }

    /// Où que mène le geste, copier de l'un à l'autre puis de l'autre à l'un rend le même texte.
    #[test]
    fn le_sens_ne_change_pas_la_copie(
        contenu in "[a\t 日🦈\n]{1,40}",
        de in (0usize..5, 0.0f32..20.0),
        a in (0usize..5, 0.0f32..20.0),
    ) {
        let lignes = Essai::de(&contenu);
        let dans = |(ligne, x): (usize, f32)| (ligne.min(lignes.0.len() - 1), x);
        let (de, a) = (dans(de), dans(a));
        for grain in [Grain::Signe, Grain::Mot, Grain::Ligne] {
            prop_assert_eq!(copie(&lignes, grain, de, a), copie(&lignes, grain, a, de));
        }
    }
}
