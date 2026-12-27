use super::*;

/// Des disques inventés, et chaque question qu'on leur a posée.
#[derive(Default)]
struct Fausse {
    lettres: Vec<(char, &'static str)>,
    volumes: Vec<(&'static str, Option<bool>)>,
    liens: Vec<(&'static str, &'static str)>,
    questions: Vec<String>,
}

impl Carte for Fausse {
    fn designe(&mut self, lettre: char) -> Option<String> {
        let sienne = self.lettres.iter().find(|(l, _)| *l == lettre);
        sienne.map(|(_, cible)| (*cible).to_owned())
    }

    fn tourne(&mut self, volume: &str) -> Option<bool> {
        self.questions.push(volume.to_owned());
        self.volumes.iter().find(|(nom, _)| *nom == volume)?.1
    }

    fn lien(&mut self, dossier: &Path) -> io::Result<Option<PathBuf>> {
        self.questions.push(dossier.display().to_string());
        let sien = self.liens.iter().find(|(d, _)| Path::new(d) == dossier);
        Ok(sien.map(|(_, cible)| PathBuf::from(cible)))
    }
}

const DISQUE: &str = r"\Device\HarddiskVolume3";
const MONTE: &str = r"\\?\Volume{11111111-2222-3333-4444-555555555555}";

/// `C:` tourne, `D:` est arrêté.
fn fausse() -> Fausse {
    Fausse {
        lettres: vec![('C', DISQUE), ('D', DISQUE)],
        volumes: vec![(r"\\.\C:", Some(true)), (r"\\.\D:", Some(false))],
        ..Fausse::default()
    }
}

fn repond(carte: &mut Fausse, chemin: &str) -> bool {
    SansReveil::default().suivre(carte, chemin.into())
}

/// Le disque de l'essai vient de servir : Windows doit savoir qu'il tourne, pas seulement se taire.
#[test]
fn le_disque_du_systeme_dit_qu_il_tourne() {
    let lettre = lettre_du_chemin(std::env::var_os("SystemRoot").unwrap()).unwrap();
    assert_eq!(Windows.tourne(&format!(r"\\.\{lettre}:")), Some(true));
    assert!(SansReveil::default().repond(&std::env::temp_dir().join("a.txt")));
}

#[test]
fn un_partage_n_est_jamais_demande() {
    // Aucun de ces deux-là n'existe : une demande au réseau durerait des secondes.
    for chemin in [r"\\essai-recif\p\a.txt", r"\\?\UNC\essai-recif\p"] {
        let mut carte = fausse();
        assert!(!repond(&mut carte, chemin));
        assert_eq!(carte.questions, Vec::<String>::new());
        assert!(!SansReveil::default().repond(Path::new(chemin)));
    }
    let mut carte = Fausse {
        lettres: vec![('Z', r"\Device\LanmanRedirector\;Z:0\serveur\p")],
        ..fausse()
    };
    assert!(!repond(&mut carte, r"Z:\a.txt"));
    assert_eq!(carte.questions, Vec::<String>::new());
}

#[test]
fn d_un_disque_arrete_ou_muet_rien_ne_se_lit() {
    for etat in [Some(false), None] {
        let mut carte = fausse();
        carte.volumes = vec![(r"\\.\D:", etat)];
        assert!(!repond(&mut carte, r"D:\b\c\a.txt"), "{etat:?}");
        assert_eq!(carte.questions, [r"\\.\D:"], "{etat:?}");
    }
    assert!(!repond(&mut fausse(), r"Q:\a.txt"), "aucune lettre");
}

#[test]
fn une_lettre_de_subst_mene_a_son_vrai_disque() {
    let mut carte = fausse();
    carte.lettres.extend([
        ('S', r"\??\C:\projets"),
        ('T', r"\??\D:\films"),
        ('U', r"\??\UNC\serveur\p"),
        ('V', r"\??\V:\"),
    ]);
    assert!(repond(&mut carte, r"S:\b\a.txt"));
    assert_eq!(
        carte.questions,
        [r"\\.\C:", r"C:\projets", r"C:\projets\b"],
        "le vrai chemin"
    );
    assert!(!repond(&mut carte, r"T:\a.txt"));
    assert!(!repond(&mut carte, r"U:\a.txt"));
    assert!(!repond(&mut carte, r"V:\a.txt"), "elle tourne en rond");
}

#[test]
fn un_dossier_qui_mene_a_un_disque_arrete_ne_se_lit_pas() {
    let monter = |tourne| Fausse {
        volumes: vec![(r"\\.\C:", Some(true)), (MONTE, Some(tourne))],
        liens: vec![
            (
                r"C:\monté",
                r"\\?\Volume{11111111-2222-3333-4444-555555555555}\",
            ),
            (r"C:\jonction", r"D:\ailleurs"),
            (r"C:\ici\voisin", r"..\vrai"),
        ],
        ..fausse()
    };
    assert!(repond(&mut monter(true), r"C:\monté\b\a.txt"));
    let mut arrete = monter(false);
    assert!(!repond(&mut arrete, r"C:\monté\b\a.txt"));
    assert_eq!(arrete.questions, [r"\\.\C:", r"C:\monté", MONTE]);
    assert!(!repond(&mut arrete, r"C:\jonction\a.txt"));
    // Le lien lui-même se lit : il est sur `C:`.
    assert!(repond(&mut arrete, r"C:\jonction"));
    let mut voisin = monter(false);
    assert!(repond(&mut voisin, r"C:\ici\voisin\a.txt"));
    assert_eq!(voisin.questions.last().unwrap(), r"C:\vrai");
}

#[test]
fn un_disque_et_un_dossier_ne_se_demandent_qu_une_fois() {
    let (mut carte, mut su) = (fausse(), SansReveil::default());
    for nom in ["a.txt", "b.txt"] {
        assert!(su.suivre(&mut carte, Path::new(r"C:\ici").join(nom)));
    }
    assert_eq!(carte.questions, [r"\\.\C:", r"C:\ici"]);
}

/// Une vraie jonction, vers un vrai dossier : Windows dit où elle mène.
#[test]
fn une_vraie_jonction_se_suit() {
    let tmp = tempfile::tempdir().unwrap();
    let (cible, lien) = (tmp.path().join("cible"), tmp.path().join("lien"));
    std::fs::create_dir(&cible).unwrap();
    crate::jonction::creer(&lien, &cible).unwrap();
    let mene = Windows.lien(&lien).unwrap().unwrap();
    assert!(mene.ends_with("cible"), "{mene:?}");
    assert!(lettre_du_chemin(&mene).is_some(), "{mene:?}");
    assert!(SansReveil::default().repond(&lien.join("a.txt")));
    assert_eq!(Windows.lien(&cible).unwrap(), None);
    assert_eq!(Windows.lien(&tmp.path().join("absent")).unwrap(), None);
}

#[test]
fn une_lettre_dit_si_son_disque_est_a_ce_pc() {
    let designe = |lettre| {
        let cible = match lettre {
            'C' => r"\Device\HarddiskVolume3",
            'D' => r"\Device\CdRom0",
            'E' => r"\Device\VeraCryptVolumeE",
            'S' => r"\??\C:\Sons",
            'T' => r"\??\Z:\sons",
            'U' => r"\??\UNC\serveur\partage",
            'W' => r"\Device\WebDavRedirector\;W:00000000000abcde\exemple.fr\sons",
            'X' => r"\??\X:\rond",
            'Y' => r"\Device\Mup\serveur\partage",
            'Z' => r"\Device\LanmanRedirector\;Z:00000000000abcde\serveur\partage",
            _ => return None,
        };
        Some(cible.to_owned())
    };
    let a_ce_pc = |chemin: &str| lettre_a_ce_pc(Path::new(chemin), designe);
    for oui in [
        r"C:\a.mp3",
        r"c:\a.mp3",
        r"D:\a.mp3",
        r"E:\a.mp3",
        r"S:\a.mp3",
    ] {
        assert!(a_ce_pc(oui), "{oui}");
    }
    for non in [
        r"T:\",
        r"U:\",
        r"W:\",
        r"X:\",
        r"Y:\",
        r"Z:\",
        r"Q:\",
        r"\\serveur\p\a.mp3",
        "a.mp3",
    ] {
        assert!(!a_ce_pc(non), "{non}");
    }
    assert!(est_a_ce_pc(&std::env::temp_dir()), "le vrai disque");
}
