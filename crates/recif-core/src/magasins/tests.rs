use std::fmt::Debug;

use super::*;

/// Le même texte en UTF-16, comme le Bloc-notes l'enregistre.
pub(super) fn utf16(texte: &str) -> Vec<u8> {
    let unites = [0xFEFF].into_iter().chain(texte.encode_utf16());
    unites.flat_map(u16::to_le_bytes).collect()
}

/// Coupé à n'importe quel octet, un fichier s'écarte ; ou il se lit comme entier, s'il n'y manque qu'une fin de
/// ligne. Jamais un jeu à moitié lu.
pub(super) fn tronque_partout<T: Debug + PartialEq>(
    fichier: &[u8],
    lire: impl Fn(&[u8]) -> Result<T, Raison>,
) {
    let entier = lire(fichier).expect("entier, il se lit");
    let mut ecartes = 0;
    for fin in 0..fichier.len() {
        match lire(&fichier[..fin]) {
            Ok(lu) => assert_eq!(lu, entier, "coupé à {fin}"),
            Err(_) => ecartes += 1,
        }
    }
    assert!(ecartes + 3 >= fichier.len(), "{ecartes} écartés");
}

fn un_jeu(source: Magasin, id: &str, dossier: &str) -> Jeu {
    Jeu {
        source,
        id: id.into(),
        nom: format!("{source:?} {id}"),
        dossier: dossier.into(),
        lancement: Lancement::Steam(NumeroSteam::lire("1").unwrap()),
        programme: None,
        a_mettre_a_jour: false,
    }
}

fn noms(jeux: Vec<(Jeu, Presence)>) -> Vec<String> {
    jeux.into_iter().map(|(jeu, _)| jeu.nom).collect()
}

fn rassembler(
    jeux: impl IntoIterator<Item = Jeu>,
    presence: impl Fn(&Path) -> Presence,
) -> Vec<(Jeu, Presence)> {
    let jeux = jeux.into_iter().map(|jeu| {
        let presence = presence(&jeu.dossier);
        (jeu, presence)
    });
    un_par_dossier(jeux.collect(), |(jeu, presence)| (jeu, *presence))
}

fn tous_la(_: &Path) -> Presence {
    Presence::Presente
}

#[test]
fn un_dossier_une_fiche_dans_l_ordre_des_magasins() {
    use Magasin::*;
    let ordre = [Steam, Epic, Xbox, Gog, Ea, Ubisoft];
    for debut in 0..ordre.len() {
        // Rangés à l'envers, le premier de l'ordre l'emporte quand même.
        let jeux = ordre[debut..].iter().rev();
        let jeux = jeux.map(|&source| un_jeu(source, "1", r"D:\Jeux\Phare"));
        assert_eq!(
            noms(rassembler(jeux, tous_la)),
            [format!("{:?} 1", ordre[debut])]
        );
    }
}

#[test]
fn un_meme_dossier_s_ecrit_de_plusieurs_facons() {
    for autre in [
        r"d:\JEUX\phare été",
        r"D:\Jeux\Phare Été\",
        "D:/Jeux/Phare Été//",
        r"D:\Jeux\\Phare ÉTÉ",
    ] {
        let jeux = [
            un_jeu(Magasin::Ubisoft, "1", autre),
            un_jeu(Magasin::Steam, "2", r"D:\Jeux\Phare Été"),
        ];
        assert_eq!(noms(rassembler(jeux, tous_la)), ["Steam 2"], "{autre}");
    }
}

#[test]
fn des_jeux_differents_restent() {
    let jeux = [
        un_jeu(Magasin::Epic, "1", r"D:\Jeux\Phare"),
        un_jeu(Magasin::Steam, "1", r"D:\Jeux\Phare2"),
        un_jeu(Magasin::Steam, "2", r"D:\Jeux"),
        un_jeu(Magasin::Steam, "3", r"E:\Jeux\Phare"),
        un_jeu(Magasin::Steam, "4", r"D:\Jeux\Pharé"),
    ];
    let attendus = ["Steam 1", "Steam 2", "Steam 3", "Steam 4", "Epic 1"];
    assert_eq!(noms(rassembler(jeux, tous_la)), attendus);
}

/// Un disque muet ne cache pas l'exemplaire du jeu qui est bien là ; seul, il garde le sien.
#[test]
fn un_dossier_pas_encore_su_passe_apres_un_dossier_present() {
    let jeux = [
        un_jeu(Magasin::Steam, "1", r"D:\Jeux\Phare"),
        un_jeu(Magasin::Steam, "1", r"E:\Jeux\Phare"),
        un_jeu(Magasin::Steam, "2", r"D:\Jeux\Rivage"),
    ];
    let reste = rassembler(jeux, |dossier| {
        let muet = dossier.starts_with(r"D:\");
        if muet {
            Presence::PasSue
        } else {
            Presence::Presente
        }
    });
    let presences: Vec<_> = (reste.iter())
        .map(|(jeu, presence)| (jeu.dossier.to_str().unwrap(), *presence))
        .collect();
    let attendu = [
        (r"E:\Jeux\Phare", Presence::Presente),
        (r"D:\Jeux\Rivage", Presence::PasSue),
    ];
    assert_eq!(presences, attendu);
}

/// Un jeu déplacé d'un disque à l'autre peut garder ses deux manifestes : masquer l'un masquerait l'autre.
#[test]
fn un_magasin_ne_donne_pas_deux_fois_le_meme_jeu() {
    let jeux = [
        un_jeu(Magasin::Steam, "1", r"D:\Jeux\Phare"),
        un_jeu(Magasin::Steam, "1", r"E:\Jeux\Phare"),
        un_jeu(Magasin::Ubisoft, "1", r"F:\Jeux\Phare"),
    ];
    let reste = rassembler(jeux, tous_la);
    assert_eq!(reste[0].0.dossier, Path::new(r"D:\Jeux\Phare"));
    assert_eq!(noms(reste), ["Steam 1", "Ubisoft 1"]);
}

#[test]
fn un_nom_tient_sur_une_ligne() {
    let dossier = Path::new(r"D:\Jeux\Phare");
    let nom = |nom| nom_lisible(Some(nom), dossier);
    assert_eq!(nom("  Le \r\n\t Phare\0 "), "Le Phare");
    assert_eq!(nom(" \n "), "Phare");
    assert_eq!(nom_lisible(None, dossier), "Phare");
    assert_eq!(nom(&"é".repeat(5000)).chars().count(), 200);
    // Windows admet ces caractères dans un nom de dossier.
    let etrange = Path::new("D:\\Jeux\\Le\u{8d}Phare");
    assert_eq!(nom_lisible(None, etrange), "Le Phare");
    assert_eq!(
        nom_lisible(None, Path::new("D:\\Jeux\\\u{8d}")),
        "D:\\Jeux\\"
    );
}

#[test]
fn une_raison_se_dit() {
    assert_eq!(Raison::Manque("appid").to_string(), "appid absent");
    assert_eq!(Raison::Refuse("path").to_string(), "path refusé");
}
