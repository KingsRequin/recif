//! L'adresse d'un lieu distant dans la barre d'adresse : ses segments, le texte qui s'y change, et celui qui s'y tape.

use std::cell::RefCell;

use recif_core::distant::noms::{a_saisir, depuis_la_saisie, en_liste};
use recif_core::distant::{Ailleurs, Alias, CheminDistant, Hote, LieuDistant, Multimedia, Serie};
use recif_core::historique::Lieu;

use crate::sous_dossiers::Destination;

/// Comme les autres explorateurs écrivent un serveur joint par SSH.
const SFTP: &str = "sftp://";

/// Le téléphone, dont le nom ne se lit que sur un geste.
pub const TELEPHONE: &str = "Téléphone";

/// Le lieu des conteneurs d'un serveur.
pub const DOCKER: &str = "Docker";

/// Comment un hôte se nomme à l'écran.
pub fn nom_de_l_hote(hote: &Hote) -> &str {
    match hote {
        Hote::Serveur(alias) => alias.texte(),
        Hote::Telephone(_) => TELEPHONE,
        Hote::Multimedia(nom) => nom.texte(),
    }
}

thread_local! {
    /// Le nom de chaque téléphone vu depuis le lancement.
    static TELEPHONES: RefCell<Vec<(Serie, String)>> = const { RefCell::new(Vec::new()) };
}

/// Ces téléphones sont branchés : dès qu'il y en a eu deux, une phrase dit lequel.
pub fn retenir_les_telephones(vus: impl Iterator<Item = (Serie, String)>) {
    TELEPHONES.with_borrow_mut(|connus| {
        for (serie, nom) in vus {
            connus.retain(|(sienne, _)| *sienne != serie);
            connus.push((serie, nom));
        }
    });
}

/// Comment une phrase nomme un hôte : un téléphone parmi plusieurs, par son nom à lui.
pub fn hote_cite(hote: &Hote) -> String {
    let Hote::Telephone(serie) = hote else {
        return nom_de_l_hote(hote).to_owned();
    };
    TELEPHONES.with_borrow(|connus| {
        let sien = connus.iter().find(|(sienne, _)| sienne == serie);
        let sien = sien.filter(|(_, nom)| connus.len() > 1 && !nom.is_empty());
        sien.map_or(TELEPHONE, |(_, nom)| nom).to_owned()
    })
}

/// L'hôte, puis chaque dossier jusqu'à `lieu`.
pub fn segments(lieu: &LieuDistant) -> Vec<Destination> {
    let racine = lieu.avec(CheminDistant::racine());
    let mut segments = vec![Destination {
        nom: nom_de_l_hote(&lieu.hote).to_owned(),
        lieu: Lieu::ailleurs(racine.clone()),
    }];
    let mut ici = racine;
    for nom in lieu.chemin.segments() {
        ici = ici.joindre(&nom);
        segments.push(Destination {
            nom: nom.affiche(),
            lieu: Lieu::ailleurs(ici.clone()),
        });
    }
    segments
}

/// Le serveur, puis « Docker ».
pub fn segments_de_docker(alias: &Alias) -> Vec<Destination> {
    let racine = LieuDistant {
        hote: Hote::Serveur(alias.clone()),
        chemin: CheminDistant::racine(),
    };
    let mut segments = segments(&racine);
    segments.push(Destination {
        nom: DOCKER.to_owned(),
        lieu: Lieu::ailleurs(Ailleurs::Docker(alias.clone())),
    });
    segments
}

/// Le texte où l'adresse de `lieu` se change : [`lire`] en rend le lieu exact tant qu'il n'est pas touché.
pub fn a_changer(lieu: &LieuDistant) -> String {
    if lieu.hote.est_multimedia() {
        return lieu.affiche();
    }
    let noms = lieu.chemin.segments().map(|nom| a_saisir(&en_liste(&nom)));
    let racine = lieu.avec(CheminDistant::racine()).affiche();
    racine + &noms.collect::<Vec<_>>().join("/")
}

/// Le lieu distant que dit une adresse tapée depuis `ici` ; `None` si elle n'en dit aucun. Un chemin seul est un dossier
/// de l'hôte où l'on est déjà.
pub fn lire(texte: &str, ici: Option<&Ailleurs>) -> Option<Ailleurs> {
    let dossier_d_ici = ici.and_then(Ailleurs::dossier);
    if dossier_d_ici.is_some_and(|lieu| texte == a_changer(lieu)) {
        return ici.cloned();
    }
    let texte = texte.trim();
    if let Some(reste) = sans_le_debut(texte, r"Ce PC\") {
        let (nom, chemin) = reste.split_once('\\').unwrap_or((reste, ""));
        let hote = Hote::Multimedia(Multimedia::new(nom)?);
        return dossier(hote, &chemin.replace('\\', "/"));
    }
    if let Some(reste) = sans_le_debut(texte, SFTP) {
        let (hote, chemin) = reste.split_at(reste.find('/').unwrap_or(reste.len()));
        let hote = serveur(entre_crochets(hote).unwrap_or(hote))?;
        return match chemin {
            "" => Some(Ailleurs::Depart(hote)),
            _ => dossier(hote, chemin),
        };
    }
    // Deux barres : un partage de Windows, ou l'adresse d'un site.
    let est_un_chemin = |texte: &str| texte.starts_with('/') && !texte.starts_with("//");
    if est_un_chemin(texte) {
        return dossier(ici?.hote()?, texte);
    }
    let (hote, chemin) = match texte.strip_prefix('[') {
        Some(reste) => reste.split_once("]:")?,
        // Une lettre seule est un disque (R2253).
        None => texte.split_once(':').filter(|(hote, _)| hote.len() > 1)?,
    };
    if !est_un_chemin(chemin) {
        return None;
    }
    dossier(serveur(hote)?, chemin)
}

fn sans_le_debut<'a>(texte: &'a str, debut: &str) -> Option<&'a str> {
    let (tete, reste) = texte.split_at_checked(debut.len())?;
    tete.eq_ignore_ascii_case(debut).then_some(reste)
}

fn entre_crochets(texte: &str) -> Option<&str> {
    texte.strip_prefix('[')?.strip_suffix(']')
}

fn serveur(alias: &str) -> Option<Hote> {
    Alias::new(alias).map(Hote::Serveur)
}

/// `.` et `..` se résolvent dans le texte, comme sur ce PC (R241) : le parent est le dossier qui le précède.
fn dossier(hote: Hote, chemin: &str) -> Option<Ailleurs> {
    let mut dossier = CheminDistant::racine();
    for nom in chemin.split('/') {
        dossier = match nom {
            "" | "." => dossier,
            ".." => dossier.parent().unwrap_or(dossier),
            _ => dossier.joindre(&depuis_la_saisie(nom)?),
        };
    }
    let chemin = dossier;
    if hote.est_multimedia() && !Multimedia::chemin_valide(chemin.octets()) {
        return None;
    }
    Some(LieuDistant { hote, chemin }.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lieu(alias: &str, chemin: impl AsRef<[u8]>) -> LieuDistant {
        LieuDistant {
            hote: serveur(alias).unwrap(),
            chemin: CheminDistant::new(chemin).unwrap(),
        }
    }

    /// Seul, un téléphone n'a pas besoin de son nom ; à deux, la question dit lequel.
    #[test]
    fn deux_telephones_se_distinguent() {
        let [a, b] = ["A-1", "B-2"].map(|serie| Serie::new(serie).unwrap());
        let cite = |serie: &Serie| hote_cite(&Hote::Telephone(serie.clone()));
        retenir_les_telephones([(a.clone(), "Essai A".to_owned())].into_iter());
        assert_eq!(cite(&a), TELEPHONE);
        let deux = [
            (a.clone(), "Essai A".to_owned()),
            (b.clone(), String::new()),
        ];
        retenir_les_telephones(deux.into_iter());
        assert_eq!([cite(&a), cite(&b)], ["Essai A", TELEPHONE]);
        assert_eq!(hote_cite(&serveur("alpha").unwrap()), "alpha");
    }

    #[test]
    fn les_adresses_de_ce_pc_se_collent_depuis_un_disque_local() {
        for texte in [r"Ce PC\Maison", r"Ce PC\Maison\Fichiers\Disque partagé\Été"] {
            let lu = lire(texte, None).unwrap();
            let lieu = lu.dossier().unwrap();
            assert!(lieu.hote.est_multimedia());
            assert_eq!(a_changer(lieu), texte);
            assert_eq!(lieu.a_copier().as_deref(), Some(texte));
        }
        assert!(lire(r"Ce PC\\Partage\Photos", None).is_none());
        assert!(lire("Ce PC\\Maison\\nom\ninvalide", None).is_none());
    }

    #[test]
    fn une_adresse_distante_se_tape() {
        let ici = Ailleurs::from(lieu("alpha", "/etc"));
        for (texte, alias, chemin) in [
            ("beta:/srv", "beta", "/srv"),
            (" beta:/srv/ ", "beta", "/srv"),
            ("beta:/", "beta", "/"),
            ("sftp://beta/srv/x", "beta", "/srv/x"),
            ("SFTP://beta/", "beta", "/"),
            ("sftp://d/srv", "d", "/srv"),
            ("sftp://[a:b]/srv", "a:b", "/srv"),
            ("[d]:/srv", "d", "/srv"),
            ("[a:b]:/srv", "a:b", "/srv"),
            ("/srv", "alpha", "/srv"),
            ("/srv/./app/../jeux", "alpha", "/srv/jeux"),
            ("/../..", "alpha", "/"),
            (r"beta:/srv/a\b", "beta", r"/srv/a\b"),
            ("beta:/srv/a]:/b", "beta", "/srv/a]:/b"),
        ] {
            let lu = lire(texte, Some(&ici));
            assert!(lu == Some(lieu(alias, chemin).into()), "{texte}");
        }
        let depart = Ailleurs::Depart(serveur("beta").unwrap());
        assert!(lire("sftp://beta", None).as_ref() == Some(&depart));
        // Pas encore connecté, l'hôte est déjà le bon.
        assert!(lire("/srv", Some(&depart)) == Some(lieu("beta", "/srv").into()));
    }

    #[test]
    fn ce_qui_est_de_ce_pc_le_reste() {
        let ici = Ailleurs::from(lieu("alpha", "/etc"));
        for texte in [
            "",
            "d:/srv",
            r"d:\srv",
            "D:",
            r"\\machine\partage",
            "//machine/partage",
            "https://exemple.fr/a",
            "projets",
            "beta:srv",
            "-oProxyCommand=x:/srv",
            "be ta:/srv",
            "sftp://",
            "sftp://moi@beta/srv",
            "[]:/srv",
            r"%USERPROFILE%\a",
        ] {
            assert!(lire(texte, Some(&ici)).is_none(), "{texte}");
        }
        assert!(lire("/srv", None).is_none(), "chez personne");
    }

    #[test]
    fn une_adresse_rendue_telle_quelle_mene_au_meme_dossier() {
        for (alias, chemin, dit) in [
            ("alpha", &b"/"[..], "alpha:/"),
            ("alpha", b"/srv/a b", "alpha:/srv/a b"),
            ("d", b"/srv", "[d]:/srv"),
            ("alpha", br"/srv/a\b", r"alpha:/srv/a\b"),
        ] {
            let ici = lieu(alias, chemin);
            assert_eq!(a_changer(&ici), dit);
            assert!(lire(dit, None) == Some(ici.into()), "{dit}");
        }
        for chemin in [&b"/srv/\xff\n"[..], b"/fin ", b"/\xe2\x80\xae"] {
            let ici = lieu("alpha", chemin);
            let ici_meme = Ailleurs::from(ici.clone());
            assert!(lire(&a_changer(&ici), Some(&ici_meme)) == Some(ici_meme));
        }
    }

    #[test]
    fn les_segments_menent_chacun_a_leur_dossier() {
        let vus = |lieu: &LieuDistant| -> Vec<(String, String)> {
            let segments = segments(lieu).into_iter();
            segments
                .map(|s| (s.nom, s.lieu.ailleurs.unwrap().dossier().unwrap().affiche()))
                .collect()
        };
        let paire = |nom: &str, ou: &str| (nom.to_owned(), ou.to_owned());
        assert_eq!(
            vus(&lieu("alpha", "/srv/jeux")),
            [
                paire("alpha", "alpha:/"),
                paire("srv", "alpha:/srv"),
                paire("jeux", "alpha:/srv/jeux"),
            ]
        );
        assert_eq!(vus(&lieu("d", "/")), [paire("d", "[d]:/")]);
    }
}
