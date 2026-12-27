use super::*;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

#[test]
fn la_cle_des_composants_suit_memes_composants() {
    let chemins = [
        r"C:\a\x",
        r"c:/A//X\",
        r"\\?\C:\a\x",
        r"C:a\x",
        r"\a\x",
        r"a\x",
        r"D:\a\x",
        r"C:\ax",
        r"C:\",
        r"C:",
        r"\\s\p\a",
        r"\\S\P\A",
        r"\\?\UNC\s\p\a",
        r"\\s\pa",
        r"C:\été",
        r"C:\Été",
        r"C:\ete",
        "",
        r"C:",
        r".\a\..\b",
        r"\\?\Volume{0B5C}\a",
    ]
    .map(PathBuf::from);
    // Un composant hors de l'Unicode ne ressemble qu'à lui-même ; les autres se replient.
    let casse = |nom: &[u16]| Path::new(r"C:\A").join(OsString::from_wide(nom)).join("X");
    let hors_unicode = [
        casse(&[0x61, 0xD800]),
        casse(&[0x41, 0xD800]),
        PathBuf::from(casse(&[0x61, 0xD800]).to_string_lossy().to_uppercase()),
        Path::new(r"c:\a")
            .join(OsString::from_wide(&[0x61, 0xD800]))
            .join("x"),
    ];
    let chemins: Vec<&Path> = (chemins.iter().chain(&hors_unicode))
        .map(|c| &**c)
        .collect();
    for &a in &chemins {
        let des_ancetres: Vec<_> = a.ancestors().map(CleDeChemin::des_composants).collect();
        let branche = ClesDesAncetres::de(a);
        let branche: Vec<_> = branche
            .iter()
            .map(|cle| CleDeChemin(cle.to_vec()))
            .collect();
        assert_eq!(branche, des_ancetres, "{a:?}");
        for &b in &chemins {
            let memes = CleDeChemin::des_composants(a) == CleDeChemin::des_composants(b);
            assert_eq!(memes, memes_composants(a, b), "{a:?} et {b:?}");
        }
    }
}

fn noms(s: Vec<Segment>) -> Vec<String> {
    s.into_iter().map(|x| x.nom).collect()
}

#[test]
fn prefixe_etendu_retire() {
    let sans = |chemin: &str| sans_prefixe_etendu(Path::new(chemin));
    let p = |chemin: &str| Some(PathBuf::from(chemin));
    assert_eq!(sans(r"\\?\E:\a\b.txt"), p(r"E:\a\b.txt"));
    assert_eq!(sans(r"\\?\E:\"), p(r"E:\"));
    assert_eq!(sans(r"\\?\UNC\nas\srv\a"), p(r"\\nas\srv\a"));
    for sans_effet in [r"E:\a", r"\\nas\srv\a", r"\\?\Volume{0b5c}\a", "a"] {
        assert_eq!(sans(sans_effet), None, "{sans_effet}");
    }
}

#[test]
fn meme_chemin_sans_casse_mais_avec_accents() {
    assert!(meme_chemin(r"E:\Visuels", r"e:\visuels"));
    assert!(meme_chemin(r"E:\ÉTÉ", r"E:\été"));
    assert!(!meme_chemin(r"E:\Ete", r"E:\Été"));
    assert!(!meme_chemin(r"E:\Visuels", r"E:\Visuels\a"));
}

#[test]
fn segments_d_un_chemin_de_disque() {
    assert_eq!(
        noms(segments(Path::new(r"E:\Visuels\PetitRenard-Logo"))),
        ["E:", "Visuels", "PetitRenard-Logo"]
    );
    assert_eq!(
        segments(Path::new(r"E:\Visuels"))[0].chemin,
        Path::new(r"E:\")
    );
    assert_eq!(
        segments(Path::new(r"E:\Visuels\PetitRenard-Logo"))[1].chemin,
        Path::new(r"E:\Visuels")
    );
}

#[test]
fn segments_d_un_partage_reseau() {
    assert_eq!(
        noms(segments(Path::new(r"\\nas\srv\www"))),
        [r"\\nas\srv", "www"]
    );
    assert_eq!(
        segments(Path::new(r"\\nas\srv\www"))[1].chemin,
        Path::new(r"\\nas\srv\www")
    );
}

#[test]
fn segments_masquent_le_prefixe_long_mais_le_gardent_dans_les_chemins() {
    assert_eq!(
        noms(segments(Path::new(r"\\?\C:\long\x"))),
        ["C:", "long", "x"]
    );
    assert_eq!(
        segments(Path::new(r"\\?\C:\long\x"))[2].chemin,
        Path::new(r"\\?\C:\long\x")
    );
    assert_eq!(
        segments(Path::new(r"\\?\C:\long\x"))[0].chemin,
        Path::new(r"\\?\C:\")
    );
}

#[test]
fn un_chemin_sans_disque_part_de_sa_racine() {
    let s = segments(Path::new(r"\Images\Été"));
    let chemins: Vec<_> = s.iter().map(|s| s.chemin.as_os_str()).collect();
    assert_eq!(chemins, [r"\", r"\Images", r"\Images\Été"]);
    assert_eq!(noms(s), [r"\", "Images", "Été"]);
    assert_eq!(parent(Path::new(r"\Images")), Some(r"\".into()));
    assert_eq!(parent(Path::new(r"\")), None);
}

#[test]
fn un_chemin_relatif_a_un_disque_prend_la_racine_du_disque() {
    // `C:foo` (relatif au dossier courant du disque) est montré comme `C:\foo` : le
    // segment de la racine porte la barre, par choix (aucun emplacement de Récif n'est
    // relatif : le lancement et la saisie rendent des chemins absolus).
    let s = segments(Path::new("C:foo"));
    assert_eq!(noms(s.clone()), ["C:", "foo"]);
    assert_eq!(s[1].chemin, Path::new(r"C:\foo"));
}

#[test]
fn segments_ignore_le_separateur_final() {
    assert_eq!(noms(segments(Path::new(r"E:\Visuels\"))), ["E:", "Visuels"]);
    assert!(segments(Path::new("")).is_empty());
}

#[test]
fn parent_d_un_dossier_et_de_la_racine() {
    assert_eq!(
        parent(Path::new(r"E:\Visuels")),
        Some(PathBuf::from(r"E:\"))
    );
    assert_eq!(parent(Path::new(r"E:\")), None);
    assert_eq!(parent(Path::new(r"E:\a\b")), Some(PathBuf::from(r"E:\a")));
    assert_eq!(
        parent(Path::new(r"\\nas\srv\www")),
        Some(PathBuf::from(r"\\nas\srv"))
    );
    assert_eq!(parent(Path::new(r"\\nas\srv")), None);
}

#[cfg(windows)]
#[test]
fn segments_gardent_les_unites_isolees_dans_les_chemins() {
    let casse = OsString::from_wide(&[0x61, 0xD800, 0x62]);
    let chemin = Path::new(r"E:\Visuels").join(&casse).join("x");
    let s = segments(&chemin);
    assert_eq!(noms(s.clone()), ["E:", "Visuels", "a\u{FFFD}b", "x"]);
    // Le chemin du segment cliqué est le vrai, pas celui du texte affiché.
    assert_eq!(s[2].chemin, Path::new(r"E:\Visuels").join(&casse));
    assert_ne!(s[2].chemin, Path::new("E:\\Visuels\\a\u{FFFD}b"));
    assert_eq!(parent(&chemin), Some(s[2].chemin.clone()));
}

#[cfg(windows)]
#[test]
fn meme_chemin_ne_confond_pas_deux_noms_hors_unicode() {
    let (a, b) = (
        PathBuf::from(OsString::from_wide(&[0x61, 0xD800])),
        PathBuf::from(OsString::from_wide(&[0x61, 0xD801])),
    );
    assert!(meme_chemin(&a, &a));
    assert!(!meme_chemin(&a, &b));
    let seul = std::slice::from_ref(&a);
    assert!(memes_chemins(seul, seul));
    assert!(!memes_chemins(seul, &[b]));
}

#[test]
fn memes_chemins_en_ensemble_sans_casse() {
    let liste = |chemins: &[&str]| chemins.iter().map(PathBuf::from).collect::<Vec<_>>();
    let collee = liste(&[r"E:\Été\a.txt", r"E:\b"]);
    assert!(memes_chemins(&collee, &liste(&[r"e:\B", r"E:\ÉTÉ\A.TXT"])));
    assert!(memes_chemins(
        &collee,
        &liste(&[r"E:\b", r"E:\b", r"E:\Été\a.txt"])
    ));
    assert!(!memes_chemins(&collee, &liste(&[r"E:\Ete\a.txt", r"E:\b"])));
    assert!(!memes_chemins(&collee, &liste(&[r"E:\b"])));
    assert!(!memes_chemins(
        &collee,
        &liste(&[r"E:\b", r"E:\Été\a.txt", r"E:\c"])
    ));
    assert!(memes_chemins(&[], &[]));
}

#[test]
fn la_cle_d_un_chemin_suit_meme_chemin() {
    let chemins = [
        r"E:\Visuels",
        r"e:\visuels",
        r"E:\ÉTÉ",
        r"E:\été",
        r"E:\Ete",
        r"E:\Visuels\a",
        r"E:\ǅ",
        r"E:\ǆ",
        "E:\\\u{130}",
        r"E:\i̇",
    ];
    for a in chemins {
        for b in chemins {
            assert_eq!(
                CleDeChemin::de(a) == CleDeChemin::de(b),
                meme_chemin(a, b),
                "{a} et {b}"
            );
        }
    }
    let coupes: std::collections::HashSet<_> =
        [r"E:\Été\a.txt", r"E:\b"].map(CleDeChemin::de).into();
    assert!(coupes.contains(&CleDeChemin::de(r"e:\ÉTÉ\A.TXT")));
    assert!(!coupes.contains(&CleDeChemin::de(r"E:\Ete\a.txt")));
}

#[cfg(windows)]
#[test]
fn la_cle_d_un_chemin_hors_unicode_ne_ressemble_qu_a_lui() {
    let (a, b) = (
        PathBuf::from(OsString::from_wide(&[0x61, 0xD800])),
        PathBuf::from(OsString::from_wide(&[0x41, 0xD800])),
    );
    assert_eq!(CleDeChemin::de(&a), CleDeChemin::de(a.clone()));
    assert_ne!(CleDeChemin::de(&a), CleDeChemin::de(&b), "pas de repli");
    assert_ne!(CleDeChemin::de(&a), CleDeChemin::de("a\u{FFFD}"));
}

#[cfg(windows)]
#[test]
fn lettre_d_un_chemin_hors_unicode() {
    let chemin = Path::new(r"d:\Jeux").join(OsString::from_wide(&[0xD800]));
    assert_eq!(lettre_du_chemin(&chemin), Some('D'));
}

#[test]
fn rebaser_sous_l_ancien() {
    assert_eq!(
        rebaser(
            Path::new(r"D:\A\b\c"),
            Path::new(r"d:\a"),
            Path::new(r"D:\Z")
        ),
        Some(PathBuf::from(r"D:\Z\b\c"))
    );
    assert_eq!(
        rebaser(Path::new(r"D:\Ab"), Path::new(r"D:\A"), Path::new(r"D:\Z")),
        None
    );
}

#[test]
fn rebaser_l_ancien_lui_meme_et_ses_ecritures() {
    let rebase = |chemin: &str, ancien: &str, nouveau: &str| {
        rebaser(Path::new(chemin), Path::new(ancien), Path::new(nouveau))
    };
    // L'ancien lui-même devient le nouveau, sans barre ajoutée au bout.
    assert_eq!(
        rebase(r"D:\A", r"D:\A", r"E:\Z"),
        Some(PathBuf::from(r"E:\Z"))
    );
    // Un disque ou un partage s'écrivent avec ou sans `\\?\` ; la casse ne compte pas.
    assert_eq!(
        rebase(r"\\?\D:\A\b", r"d:\a", r"D:\Z"),
        Some(PathBuf::from(r"D:\Z\b"))
    );
    assert_eq!(
        rebase(
            r"\\Serveur\Partage\A\b",
            r"\\?\UNC\serveur\partage\a",
            r"\\serveur\partage\Z"
        ),
        Some(PathBuf::from(r"\\serveur\partage\Z\b"))
    );
    // Les accents comptent : « Été » n'est pas « Ete ».
    assert_eq!(
        rebase(r"D:\ÉTÉ\x", r"D:\été", r"D:\Z"),
        Some(PathBuf::from(r"D:\Z\x"))
    );
    assert_eq!(rebase(r"D:\Ete\x", r"D:\Été", r"D:\Z"), None);
    // Un autre disque, un parent, un voisin, un autre partage : rien.
    assert_eq!(rebase(r"E:\A\b", r"D:\A", r"D:\Z"), None);
    assert_eq!(rebase(r"D:\", r"D:\A", r"D:\Z"), None);
    assert_eq!(rebase(r"D:\B\A", r"D:\A", r"D:\Z"), None);
    assert_eq!(
        rebase(r"\\serveur\autre\A", r"\\serveur\partage\A", r"D:\Z"),
        None
    );
}

#[cfg(windows)]
#[test]
fn rebaser_garde_les_unites_isolees() {
    let casse = OsString::from_wide(&[0x61, 0xD800]);
    let chemin = Path::new(r"D:\A").join(&casse).join("x");
    assert_eq!(
        rebaser(&chemin, Path::new(r"D:\A"), Path::new(r"D:\Z")),
        Some(Path::new(r"D:\Z").join(&casse).join("x"))
    );
    // Un nom hors Unicode ne ressemble qu'à lui-même : pas de repli de la casse.
    let majuscule = OsString::from_wide(&[0x41, 0xD800]);
    assert_eq!(
        rebaser(
            &chemin,
            &Path::new(r"D:\A").join(majuscule),
            Path::new(r"D:\Z")
        ),
        None
    );
}

/// Le chemin affiché d'un dossier suivi, après le déplacement de son chemin réel.
fn suivi(affiche: &str, avant: &str, apres: &str) -> PathBuf {
    affiche_apres_deplacement(Path::new(affiche), Path::new(avant), Path::new(apres))
}

#[test]
fn chemin_affiche_d_un_dossier_deplace_simple() {
    // Le chemin affiché est le chemin réel, à la casse près : il devient le nouveau.
    assert_eq!(
        suivi(r"d:\atelier\a", r"D:\ATELIER\a", r"D:\ATELIER\b"),
        Path::new(r"D:\ATELIER\b")
    );
    assert_eq!(
        suivi(r"D:\ATELIER\a", r"D:\ATELIER\a", r"E:\Archives\a"),
        Path::new(r"E:\Archives\a")
    );
    // Seule la casse a changé : c'est un déplacement, le chemin prend la nouvelle casse.
    assert_eq!(
        suivi(r"D:\ATELIER\a", r"D:\ATELIER\a", r"D:\ATELIER\A"),
        Path::new(r"D:\ATELIER\A")
    );
}

#[test]
fn chemin_affiche_d_un_dossier_deplace_par_un_lecteur_reseau() {
    // Z: monte \\serveur\partage : Windows rend le chemin réel en UNC.
    let avant = r"\\serveur\partage\docs\a";
    assert_eq!(
        suivi(r"Z:\docs\a", avant, r"\\serveur\partage\docs\b"),
        Path::new(r"Z:\docs\b"),
        "renommé : le lecteur reste"
    );
    assert_eq!(
        suivi(r"Z:\docs\a", avant, r"\\serveur\partage\docs\A"),
        Path::new(r"Z:\docs\A"),
        "casse seule"
    );
    assert_eq!(
        suivi(r"Z:\docs\a", avant, r"\\serveur\partage\archives\a"),
        Path::new(r"\\serveur\partage\archives\a"),
        "déplacé ailleurs : le chemin réel"
    );
    assert_eq!(
        suivi(r"Z:\docs\a", avant, r"\\serveur\partage\vieux\a"),
        Path::new(r"\\serveur\partage\vieux\a"),
        "un parent renommé : le chemin réel"
    );
}

#[test]
fn chemin_affiche_d_un_dossier_deplace_par_un_lecteur_subst() {
    // S: est le `subst` de D:\Chantiers\Explo : le chemin réel est sous D:.
    assert_eq!(
        suivi(
            r"S:\sous",
            r"D:\Chantiers\Explo\sous",
            r"D:\Chantiers\Explo\neuf"
        ),
        Path::new(r"S:\neuf")
    );
    // La racine du lecteur elle-même renommée : elle n'a pas de nom à elle.
    assert_eq!(
        suivi(r"S:\", r"D:\Chantiers\Explo", r"D:\Chantiers\Explo2"),
        Path::new(r"D:\Chantiers\Explo2")
    );
}

#[test]
fn chemin_affiche_d_un_dossier_deplace_par_une_jonction() {
    // C:\Lien est une jonction vers D:\Cible : le chemin réel est sous la cible.
    assert_eq!(
        suivi(r"C:\Lien\sous", r"D:\Cible\sous", r"D:\Cible\neuf"),
        Path::new(r"C:\Lien\neuf")
    );
    // La cible elle-même renommée : le nom montré est celui de la jonction, pas le sien ;
    // `C:\Cible2` ne mènerait nulle part.
    assert_eq!(
        suivi(r"C:\Lien", r"D:\Cible", r"D:\Cible2"),
        Path::new(r"D:\Cible2")
    );
}

#[test]
fn chemin_affiche_qui_ne_mene_plus_au_dossier_immobile() {
    // Le chemin réel n'a pas bougé : c'est la jonction `D:\vue\a`, du même nom que le
    // dossier, qui a été renommée (R239). Le chemin affiché ne mène plus au dossier : le
    // chemin réel, même si le nom affiché est encore celui du dossier.
    assert_eq!(
        suivi(r"D:\vue\a", r"D:\reel\a", r"D:\reel\a"),
        Path::new(r"D:\reel\a")
    );
    // Un lecteur réseau réaffecté, de même.
    assert_eq!(
        suivi(r"Z:\docs", r"\\srv\p\docs", r"\\srv\p\docs"),
        Path::new(r"\\srv\p\docs")
    );
}

#[test]
fn saisie_avec_guillemets_barres_et_variable() {
    assert_eq!(
        normaliser_saisie("\"%APPDATA%/Recif/\"", &|v| (v == "APPDATA")
            .then(|| r"C:\Users\u\AppData\Roaming".into())),
        r"C:\Users\u\AppData\Roaming\Recif"
    );
}

#[test]
fn saisie_d_une_lettre_de_disque() {
    assert_eq!(normaliser_saisie("e:", &|_| None), r"E:\");
    assert_eq!(normaliser_saisie(r"e:\Visuels\", &|_| None), r"E:\Visuels");
    assert_eq!(normaliser_saisie(r"E:\", &|_| None), r"E:\");
}

#[test]
fn saisie_d_une_racine_garde_sa_barre() {
    let saisie = |t: &str| normaliser_saisie(t, &|_| None);
    // Chemin étendu : la racine du disque garde sa barre, la lettre passe en majuscule.
    assert_eq!(saisie(r"\\?\C:\"), r"\\?\C:\");
    assert_eq!(saisie(r"\\?\c:"), r"\\?\C:\");
    assert_eq!(saisie(r"\\?\c:\Jeux\"), r"\\?\C:\Jeux");
    assert_eq!(saisie(r"\\?\UNC\nas\srv\"), r"\\?\UNC\nas\srv");
    // Le début d'un partage réseau, ou la racine du disque courant : rien à retirer.
    assert_eq!(saisie(r"\\"), r"\\");
    assert_eq!(saisie("//"), r"\\");
    assert_eq!(saisie(r"\"), r"\");
    assert_eq!(saisie(r"\Images\"), r"\Images");
    assert_eq!(saisie(r"Images\"), "Images");
}

#[test]
fn lettre_du_disque_d_un_chemin() {
    assert_eq!(lettre_du_chemin(r"E:\Visuels"), Some('E'));
    assert_eq!(lettre_du_chemin(r"d:\"), Some('D'));
    assert_eq!(lettre_du_chemin("c:"), Some('C'));
    assert_eq!(lettre_du_chemin(r"\\?\E:\très long"), Some('E'));
    assert_eq!(lettre_du_chemin(r"\\nas\srv"), None);
    assert_eq!(lettre_du_chemin("Images"), None);
    assert_eq!(lettre_du_chemin(""), None);
    assert_eq!(lettre_du_chemin("é:"), None);
}

#[test]
fn saisie_vide_unc_et_variable_inconnue() {
    assert_eq!(normaliser_saisie("  ", &|_| None), "");
    assert_eq!(
        normaliser_saisie("//nas/srv/www/", &|_| None),
        r"\\nas\srv\www"
    );
    assert_eq!(normaliser_saisie(r"C:\100%\x", &|_| None), r"C:\100%\x");
    assert_eq!(normaliser_saisie(r"C:\%NUL%\x", &|_| None), r"C:\%NUL%\x");
}

#[test]
fn repli_rien_quand_tout_tient() {
    let r = replier(&[40.0, 80.0, 120.0], 240.0, 28.0);
    assert_eq!(r.replies, [false, false, false]);
    assert_eq!(r.dernier, None);
    assert!(!r.plis());
}

#[test]
fn repli_des_dossiers_du_milieu_d_abord_le_plus_haut() {
    // 40 + 80 + 60 + 120 = 300 > 250 ; sans « Images » : 220 + 28 = 248.
    let r = replier(&[40.0, 80.0, 60.0, 120.0], 250.0, 28.0);
    assert_eq!(r.replies, [false, true, false, false]);
    assert_eq!(r.dernier, None);
    assert!(r.plis());
    // Le bouton « … » compte : 248 ne tient pas dans 247, le suivant part aussi.
    let r = replier(&[40.0, 80.0, 60.0, 120.0], 247.0, 28.0);
    assert_eq!(r.replies, [false, true, true, false]);
}

#[test]
fn repli_de_la_racine_apres_le_milieu() {
    // Sans le milieu : 40 + 120 + 28 = 188 > 160 ; sans la racine : 148.
    let r = replier(&[40.0, 80.0, 60.0, 120.0], 160.0, 28.0);
    assert_eq!(r.replies, [true, true, true, false]);
    assert_eq!(r.dernier, None);
}

#[test]
fn le_dossier_courant_reste_et_se_raccourcit() {
    let r = replier(&[40.0, 80.0, 200.0], 100.0, 28.0);
    assert_eq!(r.replies, [true, true, false]);
    assert_eq!(r.dernier, Some(72.0));
    // Un seul segment (la racine d'un disque) ne se replie jamais.
    let r = replier(&[200.0], 100.0, 28.0);
    assert_eq!(r.replies, [false]);
    assert_eq!(r.dernier, Some(100.0));
    // Jamais de largeur négative.
    assert_eq!(replier(&[40.0, 200.0], 10.0, 28.0).dernier, Some(0.0));
}

#[test]
fn repli_d_un_chemin_vide() {
    let r = replier(&[], 100.0, 28.0);
    assert!(r.replies.is_empty());
    assert_eq!(r.dernier, None);
}

#[test]
fn un_chemin_exact_se_prend_a_la_lettre() {
    let exact = |chemin: &str| chemin_exact(Path::new(chemin)).into_os_string();
    assert_eq!(exact(r"D:\a.\b "), r"\\?\D:\a.\b ");
    assert_eq!(exact(r"D:/a/./b\"), r"\\?\D:\a\b");
    assert_eq!(exact(r"D:\"), r"\\?\D:\");
    assert_eq!(exact(r"\\s\p\a."), r"\\?\UNC\s\p\a.");
    // Windows ne résout plus les « .. » après le préfixe.
    assert_eq!(exact(r"D:\a.\x\..\..\b"), r"\\?\D:\b");
    assert_eq!(exact(r"D:\a\..\.."), r"\\?\D:\");
    assert_eq!(exact(r"\\s\p\a\..\.."), r"\\?\UNC\s\p\");
    for tel_quel in [
        r"\\?\D:\a.",
        r"\\?\UNC\s\p",
        r"\\.\COM1",
        r"D:a",
        r"a\b",
        r"a\..\b",
    ] {
        assert_eq!(exact(tel_quel), tel_quel);
    }
}
