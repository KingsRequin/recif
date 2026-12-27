//! Le thème qui change sous un geste en cours (R2825) : ce qui est ouvert le reste, et l'image est celle qu'aurait
//! donnée ce thème dès le départ, au pixel près. Rien ne garde une couleur de l'autre.

use super::*;

const VERS: [(&str, &str); 2] = [("sombre", "clair"), ("clair", "sombre")];

/// `contenu`, un scénario qui finit par ses gestes, rendu dans chaque thème, puis en passant de l'un à l'autre
/// après le dernier geste.
#[track_caller]
fn change_comme_si_de_rien_n_etait(nom: &str, contenu: &str) {
    let essai = Essai::nouveau();
    let (avant, _) = contenu.rsplit_once(']').expect("des gestes");
    for (de, vers) in VERS {
        let rendre = |contenu: &str, theme: &str| {
            // Le même nom : le dossier d'essai le porte, et l'image le montre.
            let scenario = essai.dossier.path().join(format!("{nom}.toml"));
            std::fs::write(&scenario, contenu).unwrap();
            let rendu = essai.rendre(&scenario, &format!("{nom}.png"), &["--theme", theme]);
            rendu.reussi();
            Image::lire(&rendu.image)
        };
        let attendue = rendre(contenu, vers);
        let depart = rendre(contenu, de);
        assert!(depart.pixels != attendue.pixels);
        let change = rendre(&format!("{avant} {{ theme = \"{vers}\" }},\n]\n"), de);
        let autres = attendue.pixels.chunks(3).zip(change.pixels.chunks(3));
        let autres = autres.filter(|(a, b)| a != b).count();
        assert_eq!(autres, 0, "{nom}, de {de} à {vers} : pixels qui diffèrent");
    }
}

#[test]
fn un_menu_ouvert_change_de_theme() {
    let menu = include_str!("../../../outils/rendus/menu-fichier.toml");
    change_comme_si_de_rien_n_etait("menu-fichier", menu);
}

#[test]
fn une_boite_ouverte_change_de_theme() {
    let boite = include_str!("../../../outils/rendus/page-supprimer.toml");
    change_comme_si_de_rien_n_etait("page-supprimer", boite);
}

#[test]
fn un_onglet_qu_on_glisse_change_de_theme() {
    let glisse = "largeur = 900\nhauteur = 500\napercu = false\nfichiers = [\"Photos/\", \"notes.txt:12\"]\n\
                  gestes = [\n{ touche = \"T\", ctrl = true },\n{ touche = \"T\", ctrl = true },\n\
                  { appui = [94.0, 24.0] },\n{ survol = [304.0, 26.0] },\n]\n";
    change_comme_si_de_rien_n_etait("onglet-glisse", glisse);
}
