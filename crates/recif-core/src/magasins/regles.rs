//! Des fichiers de magasins abîmés ou hostiles, tirés au hasard : rien ne panique, et tout jeu accepté a un
//! dossier et un lancement sûrs.

use std::path::Component;

use essais_par_regles::prelude::*;

use super::chemins::{chemin_entier, chemin_relatif, nom_simple};
use super::*;

/// Un exemple de chaque fichier, et ce qui le lit.
type Lecteur = fn(&[u8]) -> Vec<Jeu>;

fn fichiers() -> [(Vec<u8>, Lecteur); 6] {
    let un = |texte: &str| texte.as_bytes().to_vec();
    [
        (un(steam::tests::MANIFESTE), |o| {
            steam::jeu(o, Path::new(r"D:\Jeux")).into_iter().collect()
        }),
        (un(steam::tests::BIBLIOTHEQUES), |o| {
            let (dossiers, _) = steam::bibliotheques(o, Path::new(r"C:\Steam"));
            assert!(dossiers.iter().all(|d| est_sur(d)), "{dossiers:?}");
            vec![]
        }),
        (un(epic::tests::MANIFESTE), |o| {
            epic::jeu(o).into_iter().collect()
        }),
        (un(xbox::tests::DESCRIPTION), |o| {
            xbox::jeu(o, Path::new(r"D:\Jeux\Phare"))
                .into_iter()
                .collect()
        }),
        (xbox::tests::racine(2, &["Jeux", r"Autres\Xbox"]), |o| {
            let (dossiers, _) = xbox::dossiers_de_jeux(Some(o), Path::new(r"D:\"));
            assert!(dossiers.iter().all(|d| est_sur(d)), "{dossiers:?}");
            vec![]
        }),
        (un(ea::tests::DESCRIPTION), |o| {
            ea::jeu(ea::tests::PHARE, o).into_iter().collect()
        }),
    ]
}

/// Entier, sur un disque à lettre, sans `..`, et rien qu'une ligne de commande lirait autrement.
fn est_sur(chemin: &Path) -> bool {
    let texte = chemin.to_str().unwrap();
    let (disque, reste) = texte.split_at(3);
    disque.as_bytes()[0].is_ascii_uppercase()
        && disque.ends_with(r":\")
        && !reste.contains(['"', '/', ':', '<', '>', '|', '?', '*'])
        && !reste.contains(|c: char| c < ' ')
        && !reste.ends_with('\\')
        && (chemin.components().skip(2)).all(|c| matches!(c, Component::Normal(_)))
}

/// Rien que ce que Récif y a mis : ni espace, ni guillemet, ni paramètre de plus.
fn se_lance_surement(lancement: &Lancement) -> bool {
    let simple = |texte: &str, permis: &str| {
        !texte.is_empty()
            && (texte.chars()).all(|c| c.is_ascii_alphanumeric() || permis.contains(c))
    };
    match lancement.cible() {
        Cible::Adresse(adresse) => {
            if let Some(id) = adresse.strip_prefix("steam://rungameid/") {
                simple(id, "")
            } else if let Some(reste) = adresse.strip_prefix("com.epicgames.launcher://apps/") {
                let article = reste.strip_suffix("?action=launch&silent=true").unwrap();
                article.split("%3A").count() == 3
                    && article.split("%3A").all(|partie| simple(partie, "-_."))
            } else if let Some(id) = adresse.strip_prefix("origin2://game/launch?offerIds=") {
                simple(id, "-_.:")
            } else {
                let id = adresse.strip_prefix("uplay://launch/").unwrap();
                simple(id.strip_suffix("/0").unwrap(), "")
            }
        }
        Cible::Application(id) => id.split('!').count() == 2 && simple(&id, "!._-"),
        Cible::Programme {
            programme, dossier, ..
        } => est_sur(&programme) && est_sur(&dossier),
    }
}

/// Du texte où se mêlent ce qui est permis et ce qui casse une adresse, une citation ou un chemin.
fn texte_hostile() -> impl Strategy<Value = String> {
    let morceau = prop_oneof![
        6 => "[a-c0-9]{1,3}",
        4 => prop::sample::select(vec![
            "\"", "'", " ", "&", "?", "#", "%", "%2F", "/", "\\", "\\\\", ":", ";", "|", "!", "-", "_", ".",
            "..", "\n", "\r", "\0", "\t", "\u{202e}", "é", "１", "D:\\", "\\\\?\\", "NUL", "<", "{", "}",
        ]).prop_map(String::from),
        1 => "\\PC{0,4}",
    ];
    vec(morceau, 0..8).prop_map(|morceaux| morceaux.concat())
}

/// Un geste sur un fichier : écrase, insère ou retire des octets à cette place.
fn blessure() -> impl Strategy<Value = (usize, usize, Vec<u8>)> {
    let octets = prop_oneof![
        3 => vec(prop::sample::select(b"\"\\{}/<>&[]:,0\n\0".to_vec()), 0..4),
        2 => texte_hostile().prop_map(String::into_bytes),
        1 => vec(any::<u8>(), 0..6),
    ];
    (any::<usize>(), 0..12_usize, octets)
}

fn cite_vdf(texte: &str) -> String {
    format!("\"{}\"", texte.replace('\\', r"\\").replace('"', "\\\""))
}

proptest! {
    #![proptest_config(reglages(2000))]

    #[test]
    fn un_fichier_blesse_ne_donne_que_des_jeux_surs(
        rang in 0..6_usize,
        blessures in vec(blessure(), 1..5),
    ) {
        let (mut octets, lire) = fichiers()[rang].clone();
        for (place, retires, ajoutes) in blessures {
            let debut = place % (octets.len() + 1);
            let fin = (debut + retires).min(octets.len());
            octets.splice(debut..fin, ajoutes);
        }
        for jeu in lire(&octets) {
            prop_assert!(est_sur(&jeu.dossier), "{:?}", jeu.dossier);
            prop_assert!(se_lance_surement(&jeu.lancement), "{:?}", jeu.lancement);
            prop_assert!(!jeu.nom.is_empty() && !jeu.nom.contains(char::is_control));
            if let Some(programme) = &jeu.programme {
                prop_assert!(est_sur(programme), "{:?}", programme);
            }
        }
    }

    #[test]
    fn n_importe_quels_octets_se_lisent_sans_panique(octets in vec(any::<u8>(), 0..200)) {
        for (_, lire) in fichiers() {
            prop_assert_eq!(lire(&octets).len(), 0);
        }
    }

    #[test]
    fn un_identifiant_accepte_est_sur(a in texte_hostile(), b in texte_hostile(), c in texte_hostile()) {
        let lancements = [
            NumeroSteam::lire(&a).map(Lancement::Steam),
            Numero::lire(&a).map(Lancement::Ubisoft),
            ArticleEpic::lire(&a, &b, &c).map(Lancement::Epic),
            LogicielXbox::lire(&a, &b, &c).map(Lancement::Xbox),
            ContenuEa::lire(&a).map(Lancement::Ea),
        ];
        for lancement in lancements.into_iter().flatten() {
            prop_assert!(se_lance_surement(&lancement), "{:?}", lancement);
        }
    }

    #[test]
    fn un_chemin_accepte_est_sur_et_ne_change_plus(texte in texte_hostile(), racine in any::<bool>()) {
        let texte = if racine { format!(r"D:\{texte}") } else { texte };
        if let Some(chemin) = chemin_entier(&texte) {
            prop_assert!(est_sur(&chemin), "{:?}", chemin);
            prop_assert_eq!(chemin_entier(chemin.to_str().unwrap()), Some(chemin));
        }
        let nom = nom_simple(&texte).map(PathBuf::from);
        for sous in chemin_relatif(&texte).into_iter().chain(nom) {
            let pose = Path::new(r"D:\Jeux").join(sous);
            prop_assert!(est_sur(&pose) && pose.starts_with(r"D:\Jeux"), "{:?}", pose);
        }
    }

    /// Ce que Steam écrit se relit à l'identique, quels que soient le nom et la place du jeu.
    #[test]
    fn un_manifeste_de_steam_se_relit(
        id in 1..u32::MAX,
        nom in "[a-zéÀ0-9™\"\\\\{}/:&]{1,20}",
        // Le « y » final : ni espace à la fin, ni nom réservé (« aux »), qui se refusent.
        dossier in "[a-zéÀ0-9 ™{}&\\[]{0,20}y",
        drapeaux in any::<u32>(),
    ) {
        prop_assume!(!steam::OUTILS.contains(&id.to_string().as_str()));
        let texte = format!(
            "\"AppState\"\n{{\n\"appid\" \"{id}\"\n\"name\" {}\n\"StateFlags\" \"{drapeaux}\"\n\"installdir\" {}\n}}\n",
            cite_vdf(&nom), cite_vdf(&dossier),
        );
        match steam::jeu(texte.as_bytes(), Path::new(r"D:\Jeux")) {
            Ok(jeu) => {
                prop_assert!(drapeaux & 4 != 0);
                prop_assert_eq!(jeu.a_mettre_a_jour, drapeaux & (2 | 256 | 512 | 1024) != 0);
                prop_assert_eq!(jeu.id, id.to_string());
                prop_assert_eq!(jeu.nom, nom);
                prop_assert_eq!(jeu.dossier, Path::new(r"D:\Jeux\steamapps\common").join(dossier));
            }
            Err(raison) => {
                prop_assert_eq!(raison, Raison::PasInstalle);
                prop_assert!(drapeaux & 4 == 0);
            }
        }
    }
}
