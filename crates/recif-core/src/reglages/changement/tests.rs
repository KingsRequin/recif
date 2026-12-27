use super::*;

fn favori(nom: &str, chemin: &str) -> Favori {
    Favori::new(nom, chemin, "folder")
}

fn noms(favoris: &[Favori]) -> Vec<&str> {
    favoris.iter().map(|f| f.nom.as_str()).collect()
}

#[test]
fn un_favori_s_ajoute_une_fois_et_se_retire_par_son_chemin() {
    let mut favoris = vec![favori("A", r"D:\a")];
    assert!(!GesteDeFavori::Ajouter(favori("Bis", r"d:\A\")).appliquer(&mut favoris));
    assert!(GesteDeFavori::Ajouter(favori("B", r"D:\b")).appliquer(&mut favoris));
    assert!(!GesteDeFavori::Retirer(r"D:\absent".into()).appliquer(&mut favoris));
    assert!(GesteDeFavori::Retirer(r"D:\A".into()).appliquer(&mut favoris));
    assert_eq!(noms(&favoris), ["B"]);
}

#[test]
fn un_favori_avance_sans_sortir_de_la_liste() {
    let mut favoris: Vec<_> = ["A", "B", "C", "D"]
        .map(|n| favori(n, &format!(r"D:\{n}")))
        .to_vec();
    let mut avancer = |chemin: &str, places| {
        let bouge = GesteDeFavori::Avancer(chemin.into(), places).appliquer(&mut favoris);
        (bouge, noms(&favoris).concat())
    };
    assert_eq!(avancer(r"D:\B", 2), (true, "ACDB".into()));
    assert_eq!(avancer(r"D:\D", -9), (true, "DACB".into()));
    assert_eq!(avancer(r"D:\B", 1), (false, "DACB".into()));
    assert_eq!(avancer(r"D:\absent", 1), (false, "DACB".into()));
}

#[test]
fn un_favori_ne_perd_pas_son_nom() {
    let mut favoris = vec![favori("A", r"D:\a")];
    assert!(!GesteDeFavori::Nommer(r"D:\a".into(), "  ".into()).appliquer(&mut favoris));
    assert!(GesteDeFavori::Nommer(r"D:\a".into(), " Mes sons ".into()).appliquer(&mut favoris));
    assert_eq!(noms(&favoris), ["Mes sons"]);
}

#[test]
fn un_favori_suit_son_dossier_et_garde_sa_variable_tant_qu_il_y_est() {
    let profil = PathBuf::from(env::var("USERPROFILE").unwrap());
    let suivre = |ecrit: &str, ancien: PathBuf, nouveau: PathBuf| {
        let mut favoris = vec![favori("F", ecrit)];
        GesteDeFavori::Suivre(vec![(ancien, nouveau)]).appliquer(&mut favoris);
        favoris.remove(0).chemin
    };
    let bureau = r"%USERPROFILE%\Desktop";
    let vers = |nom: &str| (profil.join("Desktop"), profil.join(nom));
    let (ancien, nouveau) = vers("Bureau");
    assert_eq!(suivre(bureau, ancien, nouveau), r"%USERPROFILE%\Bureau");
    assert_eq!(
        suivre(bureau, profil.join("Desktop"), r"Q:\bureau".into()),
        r"Q:\bureau"
    );
    // Le dossier qui le contient, et la casse de Windows.
    assert_eq!(suivre(r"q:\a\b", r"Q:\A".into(), r"Q:\c".into()), r"Q:\c\b");
    assert_eq!(suivre(r"Q:\ab", r"Q:\a".into(), r"Q:\c".into()), r"Q:\ab");
}

/// Une opération échange deux dossiers épinglés ; la surveillance, elle, en voit un passer d'un nom à l'autre.
#[test]
fn deux_favoris_echangent_leurs_noms_et_un_autre_en_change_deux_fois() {
    let paires = |paires: [(&str, &str); 2]| paires.map(|(a, b)| (a.into(), b.into())).to_vec();
    let mut favoris = vec![favori("A", r"Q:\a"), favori("B", r"Q:\b")];
    let echange = GesteDeFavori::Suivre(paires([(r"Q:\a", r"Q:\b"), (r"Q:\b", r"Q:\a")]));
    assert!(echange.appliquer(&mut favoris));
    let chemins = |favoris: &[Favori]| favoris.iter().map(|f| f.chemin.clone()).collect::<Vec<_>>();
    assert_eq!(chemins(&favoris), [r"Q:\b", r"Q:\a"]);
    let suite = paires([(r"Q:\a", r"Q:\x"), (r"Q:\x", r"Q:\y")]);
    assert!(GesteDeFavori::SuivreDeVue(suite).appliquer(&mut favoris));
    assert_eq!(chemins(&favoris), [r"Q:\b", r"Q:\y"]);
}

/// Deux favoris qui se rejoignent n'en font plus qu'un, à la place du premier, avec le nom choisi à la main ; de deux, celui
/// du dossier renommé.
#[test]
fn un_favori_qui_arrive_sur_un_autre_le_remplace() {
    let tous = |renomme: &str, la: &str| {
        let mut favoris = vec![
            favori(renomme, r"Q:\neuf"),
            favori("X", r"Q:\x"),
            favori(la, r"Q:\projet"),
        ];
        let geste = GesteDeFavori::Suivre(vec![(r"Q:\neuf".into(), r"Q:\Projet".into())]);
        assert!(geste.appliquer(&mut favoris));
        assert_eq!(favoris[0].chemin.to_lowercase(), r"q:\projet");
        noms(&favoris).join(" ")
    };
    assert_eq!(tous("neuf", "projet"), "projet X");
    assert_eq!(tous("Le mien", "projet"), "Le mien X");
    assert_eq!(tous("neuf", "Le sien"), "Le sien X");
    assert_eq!(tous("Le mien", "Le sien"), "Le mien X");
    // Le premier des deux est celui qui attendait là.
    let mut favoris = vec![favori("Le sien", r"Q:\a"), favori("Le mien", r"Q:\b\c")];
    let geste = GesteDeFavori::SuivreDeVue(vec![(r"Q:\b\c".into(), r"Q:\a".into())]);
    assert!(geste.appliquer(&mut favoris));
    assert_eq!(favoris, [favori("Le mien", r"Q:\a")]);
}

/// Une liste doublée à la main le reste, quoi que devienne son dossier ; « Retirer » n'en enlève qu'un.
#[test]
fn une_liste_doublee_a_la_main_le_reste() {
    let mut favoris = vec![favori("A", r"Q:\a"), favori("Bis", r"Q:\A")];
    let geste = GesteDeFavori::Suivre(vec![(r"Q:\a".into(), r"Q:\b".into())]);
    assert!(geste.appliquer(&mut favoris));
    assert_eq!(noms(&favoris), ["A", "Bis"]);
    assert!(GesteDeFavori::Retirer(r"Q:\b".into()).appliquer(&mut favoris));
    assert_eq!(noms(&favoris), ["Bis"]);
}

/// De deux doubles, on désigne celui qu'on veut ; remis, il l'est à sa place, et une seule fois.
#[test]
fn chacun_de_deux_doubles_se_designe_et_se_remet() {
    let depart = vec![
        favori("A", r"Q:\a"),
        favori("X", r"Q:\x"),
        favori("Bis", r"Q:\A"),
    ];
    let vises = [0, 1, 2].map(|rang| FavoriVise::de(&depart, rang).unwrap());
    assert_eq!(vises.each_ref().map(|v| v.parmi), [Some(0), None, Some(1)]);
    for (rang, vise) in vises.into_iter().enumerate() {
        let mut favoris = depart.clone();
        let retire = FavoriRetire::de(&favoris, &vise).unwrap();
        assert!(GesteDeFavori::Retirer(vise).appliquer(&mut favoris));
        assert!(!noms(&favoris).contains(&&*depart[rang].nom));
        assert!(GesteDeFavori::Remettre(retire.clone()).appliquer(&mut favoris));
        assert_eq!(favoris, depart);
        assert!(!GesteDeFavori::Remettre(retire).appliquer(&mut favoris));
    }
    // Retirés l'un après l'autre avant que le fichier ne s'écrive, aucun des deux gestes n'efface l'autre.
    let retirer = |rang| {
        let vise = FavoriVise::de(&depart, rang).unwrap();
        Changement::Favoris(GesteDeFavori::Retirer(vise))
    };
    assert!(!retirer(0).remplace(&retirer(0), false, []));
    assert!(retirer(1).remplace(&retirer(1), false, []));
}

#[test]
fn ce_qui_est_deja_ainsi_ne_change_rien() {
    let mut r = Reglages::default();
    for changement in [
        Changement::Theme(ChoixDuTheme::CommeWindows),
        Changement::Depart(String::new()),
        Changement::Vue(ChampDeVue::Genre(GenreVue::Details)),
        Changement::Vue(ChampDeVue::Croissant(true)),
        Changement::Caches(false),
        Changement::Role('e', None),
        Changement::Role('Q', Some(" ".into())),
        Changement::CouleurDuDisque('E', None),
        Changement::Hote("alpha".into(), false),
        Changement::Raccourci("copier".into(), None),
    ] {
        assert!(!changement.appliquer(&mut r), "{changement:?}");
    }
    assert_eq!(r, Reglages::default());
}

#[test]
fn un_disque_prend_un_role_et_le_perd() {
    for sans in [None, Some(String::new())] {
        let mut r = Reglages::default();
        assert!(Changement::Role('e', Some(" Musique ".into())).appliquer(&mut r));
        assert_eq!(r.role_du_disque('E'), Some("Musique"));
        assert!(Changement::Role('E', sans).appliquer(&mut r));
        assert_eq!(r, Reglages::default());
    }
}

#[test]
fn la_vue_par_defaut_n_est_jamais_celle_d_un_lieu() {
    let mut r = Reglages::default();
    for champ in [
        ChampDeVue::Genre(GenreVue::Jeux),
        ChampDeVue::Colonne(Colonne::Supprime),
    ] {
        assert!(!Changement::Vue(champ).appliquer(&mut r));
    }
}

#[test]
fn un_geste_remplace_celui_qui_attendait_sur_la_meme_cle() {
    let raccourci = |c: &str| Changement::Raccourci(c.into(), None);
    let role = |l| Changement::Role(l, None);
    let vue = |champ| Changement::Vue(champ);
    let hote = |h: &str, cache| Changement::Hote(h.into(), cache);
    let (petites, grandes) = (ChampDeVue::Mini(100), ChampDeVue::Mini(200));
    for (neuf, ancien, remplace) in [
        (Changement::Caches(true), Changement::Caches(false), true),
        (Changement::Caches(true), role('E'), false),
        (role('e'), role('E'), true),
        (role('E'), role('F'), false),
        (role('E'), Changement::CouleurDuDisque('E', None), false),
        (raccourci("coller"), raccourci("coller"), true),
        (raccourci("coller"), raccourci("copier"), false),
        (vue(petites), vue(grandes), true),
        (vue(petites), vue(ChampDeVue::Croissant(false)), false),
        (hote("a", true), hote("a", false), true),
        (hote("a", true), hote("b", true), false),
    ] {
        assert_eq!(
            neuf.remplace(&ancien, false, []),
            remplace,
            "{neuf:?} {ancien:?}"
        );
    }
    let geste = |g| Changement::Favoris(g);
    let retirer = || geste(GesteDeFavori::Retirer(r"D:\a".into()));
    let ajouter = || geste(GesteDeFavori::Ajouter(favori("A", r"d:\A")));
    let nommer = |n: &str| geste(GesteDeFavori::Nommer(r"D:\a".into(), n.into()));
    let avancer = || geste(GesteDeFavori::Avancer(r"D:\a".into(), 1));
    let un_autre = || geste(GesteDeFavori::Retirer(r"D:\b".into()));
    // Ce qui attend, ce que le fichier a refusé.
    for (neuf, ancien, attendus) in [
        (retirer(), ajouter(), [true, true]),
        (retirer(), avancer(), [true, true]),
        (retirer(), un_autre(), [false, false]),
        (ajouter(), retirer(), [false, true]),
        (nommer("B"), nommer("C"), [true, true]),
        (avancer(), avancer(), [false, true]),
        (avancer(), nommer("B"), [false, false]),
        (retirer(), Changement::Caches(true), [false, false]),
    ] {
        let dits = [false, true].map(|refuse| neuf.remplace(&ancien, refuse, []));
        assert_eq!(dits, attendus, "{neuf:?} {ancien:?}");
    }
}
