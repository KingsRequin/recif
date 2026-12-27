//! Les images que Steam garde de ses jeux.

use std::fs;
use std::time::{Duration, SystemTime};

use recif_core::chemin::meme_chemin;
use recif_core::magasins::Magasin;
use recif_core::magasins::releve::{Jaquette, Releve};

use super::super::{Cause, Ecart, Resultat};
use super::banc::Banc;

const CACHE: &str = "c/Steam/appcache/librarycache";

fn grille(compte: &str, nom: &str) -> String {
    format!("c/Steam/userdata/{compte}/config/grid/{nom}")
}

/// Écrit une image datée d'il y a tant de secondes.
fn image(banc: &Banc, relatif: &str, age: u64) {
    banc.fichier(relatif, "image");
    let fichier = fs::File::options()
        .write(true)
        .open(banc.chemin(relatif))
        .unwrap();
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000_000 - age);
    fichier.set_modified(date).unwrap();
}

/// Steam et ces jeux, sur `c`.
fn steam(ids: &[&str]) -> Banc {
    let mut banc = Banc::nouveau();
    banc.steam(&["c"]);
    for id in ids {
        banc.jeu_de_steam("c", id, &format!("Jeu{id}"));
    }
    banc
}

fn jaquette<'a>(resultat: &'a Resultat, id: &str) -> &'a Jaquette {
    let mut trouves = resultat.trouvaille.jeux.iter();
    &trouves.find(|t| t.jeu.id == id).unwrap().jaquette
}

/// Vérifie la jaquette de ces jeux. Steam écrit son dossier en minuscules dans le registre.
fn verifier(banc: &Banc, resultat: &Resultat, attendues: &[(&str, Option<String>)]) {
    for (id, attendue) in attendues {
        let attendue = attendue.as_deref().map(|relatif| banc.chemin(relatif));
        let lue = jaquette(resultat, id);
        let la_meme = match (lue, attendue.as_deref()) {
            (Jaquette::Connue(Some(lue)), Some(attendue)) => meme_chemin(lue, attendue),
            (Jaquette::Connue(None), None) => true,
            _ => false,
        };
        assert!(la_meme, "{id} : {lue:?}, attendu {attendue:?}");
    }
}

#[test]
fn les_jaquettes_de_steam_dans_les_deux_rangements() {
    let banc = steam(&["1", "2", "3", "4", "5"]);
    image(&banc, &format!("{CACHE}/1/library_600x900.jpg"), 0);
    // Une icône à nom d'empreinte n'est pas une jaquette.
    image(&banc, &format!("{CACHE}/1/0a1b2c.jpg"), 0);
    image(&banc, &format!("{CACHE}/2/0a1b/library_capsule.jpg"), 0);
    image(&banc, &format!("{CACHE}/2/0a1b/library_hero.jpg"), 0);
    // La plus récente ; une image vide n'en est pas une.
    image(&banc, &format!("{CACHE}/3/vieille/library_capsule.jpg"), 90);
    image(&banc, &format!("{CACHE}/3/neuve/library_capsule.jpg"), 10);
    banc.fichier(&format!("{CACHE}/3/library_600x900.jpg"), "");
    banc.dossier(&format!("{CACHE}/4/vide"));
    let attendues = [
        ("1", Some("1/library_600x900.jpg")),
        ("2", Some("2/0a1b/library_capsule.jpg")),
        ("3", Some("3/neuve/library_capsule.jpg")),
        ("4", None),
        ("5", None),
    ];
    let attendues =
        attendues.map(|(id, image)| (id, image.map(|relatif| format!("{CACHE}/{relatif}"))));
    verifier(&banc, &banc.chercher(), &attendues);
}

#[test]
fn l_image_choisie_dans_steam_passe_d_abord() {
    let banc = steam(&["1", "2", "3"]);
    let du_cache = |id| format!("{CACHE}/{id}/library_600x900.jpg");
    for id in ["1", "2", "3"] {
        image(&banc, &du_cache(id), 0);
    }
    image(&banc, &grille("100", "1p.png"), 500);
    // Deux comptes : la dernière choisie.
    image(&banc, &grille("100", "2p.jpg"), 500);
    image(&banc, &grille("200", "2p.png"), 400);
    // Ni une bannière, ni un logo, ni une image d'un dossier qui n'est pas un compte.
    for nom in ["3.png", "3_hero.png", "3_logo.png", "3p.txt"] {
        image(&banc, &grille("100", nom), 0);
    }
    image(&banc, &grille("autre", "3p.png"), 0);
    let attendues = [
        ("1", Some(grille("100", "1p.png"))),
        ("2", Some(grille("200", "2p.png"))),
        ("3", Some(du_cache("3"))),
    ];
    verifier(&banc, &banc.chercher(), &attendues);
}

/// Les images du compte 100 ne se lisent pas : celles de l'autre, et celles du magasin, restent.
#[test]
fn un_compte_illisible_ne_perd_que_ses_images() {
    let banc = steam(&["1", "2", "3"]);
    image(&banc, &grille("100", "1p.png"), 0);
    image(&banc, &grille("200", "1p.png"), 500);
    let du_cache = format!("{CACHE}/2/library_600x900.jpg");
    image(&banc, &du_cache, 0);
    banc.refuser("c/Steam/userdata/100/config/grid", 5);
    let resultat = banc.chercher();
    let attendues = [("1", Some(grille("200", "1p.png"))), ("2", Some(du_cache))];
    verifier(&banc, &resultat, &attendues);
    // Celui-là en avait peut-être une là-bas.
    assert_eq!(jaquette(&resultat, "3"), &Jaquette::PasSue);
    let refus = Ecart {
        magasin: Magasin::Steam,
        cause: Cause::Windows(5),
    };
    assert_eq!(resultat.ecarts, [refus]);
}

/// Sinon, un compte lent ferait passer la page par l'image du magasin à chaque relevé.
#[test]
fn l_image_choisie_d_avant_reste_tant_que_son_compte_ne_dit_rien() {
    let banc = steam(&["1", "2"]);
    let choisie = grille("100", "1p.png");
    image(&banc, &choisie, 0);
    let du_cache = ["1", "2"].map(|id| format!("{CACHE}/{id}/library_600x900.jpg"));
    du_cache.iter().for_each(|relatif| image(&banc, relatif, 0));
    let avant = Releve::default().suivi_de(banc.chercher().trouvaille);
    banc.refuser("c/Steam/userdata/100/config/grid", 5);
    let resultat = banc.chercher_apres(&avant, |_| {});
    let [du_un, du_deux] = du_cache;
    verifier(
        &banc,
        &resultat,
        &[("1", Some(choisie)), ("2", Some(du_deux))],
    );
    fs::remove_dir_all(banc.chemin("c/Steam/userdata")).unwrap();
    let resultat = banc.chercher_apres(&avant, |_| {});
    // Le compte n'est plus là : son image non plus.
    verifier(&banc, &resultat, &[("1", Some(du_un))]);
}

#[test]
fn un_rangement_illisible_ne_cache_pas_l_image_de_l_autre() {
    let banc = steam(&["1", "2"]);
    let lisible = format!("{CACHE}/1/vieille/library_capsule.jpg");
    image(&banc, &lisible, 90);
    for refuse in ["1/neuve", "2/seule"] {
        image(&banc, &format!("{CACHE}/{refuse}/library_capsule.jpg"), 0);
        banc.refuser(&format!("{CACHE}/{refuse}"), 5);
    }
    let resultat = banc.chercher();
    verifier(&banc, &resultat, &[("1", Some(lisible))]);
    assert_eq!(jaquette(&resultat, "2"), &Jaquette::PasSue);
}

/// Un compte garde ses images sur un disque qui se tait, un jeu aussi : ni les autres images, ni les jeux n'attendent.
#[test]
fn des_images_sur_un_disque_muet_ne_retiennent_qu_elles() {
    let banc = steam(&["1", "2", "3"]);
    image(&banc, &grille("200", "1p.png"), 0);
    let du_cache = format!("{CACHE}/2/library_600x900.jpg");
    image(&banc, &du_cache, 0);
    image(&banc, "z/Images/library_capsule.jpg", 0);
    banc.dossier("c/Steam/userdata/100/config");
    banc.dossier(&format!("{CACHE}/3"));
    let liens = ["c/Steam/userdata/100/config/grid", &format!("{CACHE}/3/0a")];
    for lien in liens {
        crate::essais::jonction(&banc.chemin(lien), &banc.chemin("z/Images"));
    }
    banc.faire_taire("z");
    let resultat = banc.chercher();
    let attendues = [("1", Some(grille("200", "1p.png"))), ("2", Some(du_cache))];
    verifier(&banc, &resultat, &attendues);
    assert_eq!(jaquette(&resultat, "3"), &Jaquette::PasSue);
    let xbox = |i: &recif_core::magasins::releve::Inconnu| i.magasin == Magasin::Xbox;
    assert!(resultat.trouvaille.inconnus.iter().all(xbox));
}

/// Son image est un lien : elle ne se lit pas ici, et rien ne dit qu'elle existe.
#[test]
fn une_image_qui_est_un_lien_ne_compte_pas() {
    let banc = steam(&["1"]);
    let lien = grille("100", "1p.png");
    image(&banc, &lien, 0);
    image(&banc, "z/1p.png", 0);
    banc.lier(&lien, "z/1p.png");
    banc.faire_taire("z");
    verifier(&banc, &banc.chercher(), &[("1", None)]);
}
