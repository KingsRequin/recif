//! Les essais des objets de données, tous en mémoire : aucun ne touche au presse-papiers de
//! l'utilisateur, qui s'en sert pendant les tests.

use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{
    CLIPBRD_E_CANT_OPEN, CO_E_OBJNOTCONNECTED, DV_E_FORMATETC, DV_E_TYMED, E_FAIL,
    OLE_E_ADVISENOTSUPPORTED, RPC_E_DISCONNECTED, RPC_E_SERVER_DIED, RPC_E_SERVER_DIED_DNE,
    S_FALSE, S_OK,
};
use windows::Win32::System::Com::{DATADIR_GET, DATADIR_SET, TYMED_ISTREAM};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::CFSTR_SHELLIDLIST;

use super::*;
use crate::com::OleSta;
use crate::erreurs::message_de_windows;
use crate::essais::{nom_casse, nom_long};

/// OLE pour le fil du test : le shell et les objets de données le demandent.
fn ole() -> OleSta {
    OleSta::initialiser().expect("OLE sur le fil du test")
}

/// Des chemins qui n'existent pas : construire et lire un objet en mémoire ne touche pas au
/// disque.
fn a() -> PathBuf {
    PathBuf::from(r"C:\essai récif\a.txt")
}

fn b() -> PathBuf {
    PathBuf::from(r"\\serveur\partage\b")
}

/// Pose `octets` dans `format` par `SetData`, comme le ferait une autre appli : bloc cédé à
/// l'objet (`fRelease` vrai) ou prêté, puis libéré ici.
fn poser_brut(donnees: &IDataObject, format: u16, octets: &[u8], cede: bool) {
    let bloc = Bloc::de_octets(octets).unwrap();
    let support = support_hglobal(bloc.0);
    // SAFETY: format et support valides pendant l'appel ; le bloc n'est cédé qu'après réussite.
    unsafe { donnees.SetData(&format_hglobal(format), &support, cede) }.unwrap();
    if cede {
        bloc.ceder();
    }
}

/// Les unités UTF-16 de `CF_UNICODETEXT`, jusqu'au 0 final.
fn unites_du_texte(donnees: &IDataObject) -> Option<Vec<u16>> {
    let octets = obtenir(donnees, &format_hglobal(CF_UNICODETEXT.0))
        .ok()?
        .octets()?;
    Some(
        octets
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&paire| u16::from_le_bytes(paire))
            .take_while(|&unite| unite != 0)
            .collect(),
    )
}

/// Le texte de `CF_UNICODETEXT`, s'il est de l'Unicode valide.
fn texte_de(donnees: &IDataObject) -> Option<String> {
    String::from_utf16(&unites_du_texte(donnees)?).ok()
}

fn unites(chemin: &Path) -> Vec<u16> {
    chemin.as_os_str().encode_wide().collect()
}

#[test]
fn fichiers_aller_retour() {
    let _ole = ole();
    let coupes = donnees_de_fichiers(&[a(), b()], EffetsDepot::DEPLACEMENT);
    assert!(porte_des_fichiers(&coupes));
    assert_eq!(
        lire_fichiers(&coupes),
        Ok(Some(Fichiers {
            chemins: vec![a(), b()],
            coupes: true,
            d_ailleurs: false
        }))
    );
    assert_eq!(
        lire_effet(&coupes, FormatEffet::Prefere),
        Some(EffetsDepot::DEPLACEMENT)
    );

    // Copier : COPIE|LIEN, comme l'explorateur.
    let copies = donnees_de_fichiers(&[a(), b()], EffetsDepot::COPIE);
    assert_eq!(
        lire_fichiers(&copies),
        Ok(Some(Fichiers {
            chemins: vec![a(), b()],
            coupes: false,
            d_ailleurs: false
        }))
    );
    assert_eq!(
        lire_effet(&copies, FormatEffet::Prefere),
        Some(COPIE_OU_LIEN)
    );
}

#[test]
fn nom_casse_aller_retour() {
    let _ole = ole();
    let casse = PathBuf::from(r"C:\essai").join(nom_casse());
    let donnees = donnees_de_fichiers(std::slice::from_ref(&casse), EffetsDepot::COPIE);
    let lus = lire_fichiers(&donnees).unwrap().unwrap().chemins;
    assert_eq!(
        lus.iter().map(|c| unites(c)).collect::<Vec<_>>(),
        vec![unites(&casse)],
        "unité pour unité"
    );
}

#[test]
fn cf_hdrop_seul_vaut_une_copie() {
    let _ole = ole();
    // Comme d'autres applis : une liste de fichiers seule, sans « Preferred DropEffect ».
    let donnees: IDataObject = DonneesEnMemoire::new().into();
    poser_brut(&donnees, CF_HDROP.0, &liste_de_depot(&[a()]), true);
    assert_eq!(lire_effet(&donnees, FormatEffet::Prefere), None);
    assert_eq!(
        lire_fichiers(&donnees),
        Ok(Some(Fichiers {
            chemins: vec![a()],
            coupes: false,
            d_ailleurs: true
        }))
    );

    // Une liste ANSI (`fWide` faux) d'une vieille appli : l'en-tête de 20 octets, puis les noms.
    let mut ansi = liste_de_depot(&[])[..20].to_vec();
    ansi[16..20].copy_from_slice(&0u32.to_le_bytes());
    ansi.extend(b"C:\\ansi\\c.txt\0\0");
    poser_brut(&donnees, CF_HDROP.0, &ansi, true);
    assert_eq!(
        lire_fichiers(&donnees).map(|f| f.map(|f| f.chemins)),
        Ok(Some(vec![PathBuf::from(r"C:\ansi\c.txt")]))
    );
}

#[test]
fn donnees_gardees_selon_frelease() {
    let _ole = ole();
    let donnees: IDataObject = DonneesEnMemoire::new().into();
    // Prêté (`fRelease` faux) : l'objet en garde une copie, l'appelant libère son bloc.
    poser_brut(
        &donnees,
        CF_UNICODETEXT.0,
        &texte_large(OsStr::new("prêté")),
        false,
    );
    assert_eq!(texte_de(&donnees).as_deref(), Some("prêté"));
    // Cédé (`fRelease` vrai) : l'objet garde le bloc, qui remplace le précédent.
    poser_brut(
        &donnees,
        CF_UNICODETEXT.0,
        &texte_large(OsStr::new("cédé")),
        true,
    );
    assert_eq!(texte_de(&donnees).as_deref(), Some("cédé"));
}

#[test]
fn effets_poses_et_relus() {
    let _ole = ole();
    let donnees = donnees_de_fichiers(&[a()], EffetsDepot::DEPLACEMENT);
    for format in [
        FormatEffet::Accompli,
        FormatEffet::Logique,
        FormatEffet::CollageReussi,
    ] {
        assert_eq!(
            lire_effet(&donnees, format),
            None,
            "{format:?} absent d'abord"
        );
        poser_effet(&donnees, format, EffetsDepot::DEPLACEMENT).unwrap();
        assert_eq!(
            lire_effet(&donnees, format),
            Some(EffetsDepot::DEPLACEMENT),
            "{format:?}"
        );
    }
    // Un effet reposé remplace le précédent ; les fichiers et l'effet préféré restent.
    poser_effet(&donnees, FormatEffet::Accompli, EffetsDepot::AUCUN).unwrap();
    assert_eq!(
        lire_effet(&donnees, FormatEffet::Accompli),
        Some(EffetsDepot::AUCUN)
    );
    assert_eq!(
        lire_fichiers(&donnees),
        Ok(Some(Fichiers {
            chemins: vec![a()],
            coupes: true,
            d_ailleurs: false
        }))
    );
}

#[test]
fn texte_sans_fichiers() {
    let _ole = ole();
    let donnees = donnees_de_texte("x");
    assert!(!porte_des_fichiers(&donnees));
    assert_eq!(lire_fichiers(&donnees), Ok(None));
    assert_eq!(texte_de(&donnees).as_deref(), Some("x"));
}

#[test]
fn texte_hors_unicode_garde_ses_unites() {
    let _ole = ole();
    let mut texte = OsString::from("\"C:\\d\\");
    texte.push(nom_casse());
    texte.push("\"");
    let donnees = donnees_de_texte(&texte);
    assert_eq!(
        unites_du_texte(&donnees),
        Some(texte.encode_wide().collect::<Vec<u16>>()),
        "la moitié de paire isolée passe telle quelle"
    );
}

#[test]
fn erreurs_du_presse_papiers() {
    use ErreurPressePapiers::{Autre, Injoignable, Occupe};
    let occupe = erreur_du_presse_papiers(CLIPBRD_E_CANT_OPEN);
    assert_eq!(occupe, Occupe);
    assert_eq!(
        occupe.to_string(),
        "Le presse-papiers est occupé par une autre appli. Réessayer dans un instant."
    );
    for h in [
        RPC_E_DISCONNECTED,
        RPC_E_SERVER_DIED,
        RPC_E_SERVER_DIED_DNE,
        CO_E_OBJNOTCONNECTED,
        HRESULT(0x800706BA_u32 as i32),
    ] {
        assert_eq!(erreur_du_presse_papiers(h), Injoignable, "{h:?}");
    }
    assert_eq!(
        Injoignable.to_string(),
        "Les fichiers copiés ne sont plus disponibles : l'appli qui les a copiés a été fermée."
    );
    let autre = erreur_du_presse_papiers(E_FAIL);
    assert_eq!(autre, Autre(message_de_windows(E_FAIL)));
    assert_eq!(
        Autre("m".to_string()).to_string(),
        "Presse-papiers illisible : m"
    );
}

#[test]
fn source_disparue() {
    let _ole = ole();
    let fermee = fichiers_en_memoire(&[a()], EffetsDepot::COPIE);
    fermee.en_panne(RPC_E_DISCONNECTED);
    let donnees: IDataObject = fermee.into();
    // Les formats sont encore annoncés, mais la lecture échoue : la source est fermée.
    assert!(porte_des_fichiers(&donnees));
    assert_eq!(
        lire_fichiers(&donnees),
        Err(ErreurPressePapiers::Injoignable)
    );

    let occupee = fichiers_en_memoire(&[a()], EffetsDepot::COPIE);
    occupee.en_panne(E_FAIL);
    let donnees: IDataObject = occupee.into();
    assert_eq!(
        lire_fichiers(&donnees),
        Err(ErreurPressePapiers::Autre(message_de_windows(E_FAIL)))
    );
}

#[test]
fn formats_enumeres_et_le_reste_refuse() {
    let _ole = ole();
    let donnees = donnees_de_fichiers(&[a()], EffetsDepot::COPIE);
    // SAFETY (bloc) : appels sur un objet valide, tableaux et formats vivants pendant l'appel.
    unsafe {
        let liste = donnees.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap();
        let mut formats = [FORMATETC::default(); 4];
        let mut nombre = 0;
        let _ = liste.Next(&mut formats, Some(&mut nombre));
        let formats = &formats[..nombre as usize];
        assert_eq!(
            formats.iter().map(|f| f.cfFormat).collect::<Vec<_>>(),
            [
                CF_HDROP.0,
                FormatEffet::Prefere.numero().unwrap(),
                inscrire(MARQUE).unwrap()
            ]
        );
        assert!(formats.iter().all(|f| *f == format_hglobal(f.cfFormat)));

        let mut flux = format_hglobal(CF_HDROP.0);
        flux.tymed = TYMED_ISTREAM.0 as u32;
        assert_eq!(donnees.QueryGetData(&flux), DV_E_TYMED);
        assert_eq!(
            donnees.QueryGetData(&format_hglobal(CF_UNICODETEXT.0)),
            DV_E_FORMATETC
        );
        assert_eq!(
            donnees
                .EnumFormatEtc(DATADIR_SET.0 as u32)
                .unwrap_err()
                .code(),
            E_NOTIMPL
        );
        assert_eq!(
            donnees.EnumDAdvise().unwrap_err().code(),
            OLE_E_ADVISENOTSUPPORTED
        );
    }
}

#[test]
fn objet_sans_format_enumere_rien() {
    let _ole = ole();
    let vide: IDataObject = DonneesEnMemoire::new().into();
    // SAFETY (bloc) : objet valide, tableau et compte vivants pendant l'appel.
    unsafe {
        let liste = vide.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap();
        let mut formats = [FORMATETC::default(); 2];
        let mut nombre = 7;
        assert_eq!(liste.Next(&mut formats, Some(&mut nombre)), S_FALSE);
        assert_eq!(nombre, 0);
    }
}

#[test]
fn collage_marque_selon_la_sorte() {
    let _ole = ole();
    // Couper-coller : Récif a déplacé lui-même (déplacement optimisé), la source n'efface rien,
    // et le presse-papiers est à vider.
    let coupes = donnees_de_fichiers(&[a()], EffetsDepot::DEPLACEMENT);
    assert!(marquer_le_collage(&coupes, &[a()], true).unwrap());
    assert_eq!(
        lire_effet(&coupes, FormatEffet::Accompli),
        Some(EffetsDepot::AUCUN)
    );
    for format in [FormatEffet::Logique, FormatEffet::CollageReussi] {
        assert_eq!(
            lire_effet(&coupes, format),
            Some(EffetsDepot::DEPLACEMENT),
            "{format:?}"
        );
    }

    // Copier-coller : rien à vider.
    let copies = donnees_de_fichiers(&[a()], EffetsDepot::COPIE);
    assert!(!marquer_le_collage(&copies, &[a()], false).unwrap());
    for format in [
        FormatEffet::Accompli,
        FormatEffet::Logique,
        FormatEffet::CollageReussi,
    ] {
        assert_eq!(
            lire_effet(&copies, format),
            Some(EffetsDepot::COPIE),
            "{format:?}"
        );
    }

    // Le presse-papiers a changé depuis le collage (du texte, ou les mêmes fichiers copiés là où
    // l'on a collé une coupe) : il n'est ni marqué ni vidé.
    let texte = donnees_de_texte("x");
    assert!(!marquer_le_collage(&texte, &[a()], true).unwrap());
    assert_eq!(lire_effet(&texte, FormatEffet::CollageReussi), None);
    let recopies = donnees_de_fichiers(&[a()], EffetsDepot::COPIE);
    assert!(!marquer_le_collage(&recopies, &[a()], true).unwrap());
    assert_eq!(lire_effet(&recopies, FormatEffet::CollageReussi), None);
}

#[test]
fn coupe_d_un_autre_ensemble_pendant_le_collage() {
    let _ole = ole();
    // L'utilisateur colle A (coupé) ; pendant l'opération, il coupe B dans l'explorateur. À la fin,
    // l'objet de B n'est ni marqué « collé » ni à vider : sa coupe reste.
    let coupe_de_b = donnees_de_fichiers(&[b()], EffetsDepot::DEPLACEMENT);
    assert!(!marquer_le_collage(&coupe_de_b, &[a()], true).unwrap());
    for format in [
        FormatEffet::Accompli,
        FormatEffet::Logique,
        FormatEffet::CollageReussi,
    ] {
        assert_eq!(lire_effet(&coupe_de_b, format), None, "{format:?}");
    }
    // Une partie seulement des fichiers collés, ou davantage : un autre ensemble aussi.
    let plus = donnees_de_fichiers(&[a(), b()], EffetsDepot::DEPLACEMENT);
    assert!(!marquer_le_collage(&plus, &[a()], true).unwrap());
    assert_eq!(lire_effet(&plus, FormatEffet::CollageReussi), None);

    // Les mêmes fichiers, dans un autre ordre et une autre casse : c'est bien la coupe collée.
    let meme_coupe = donnees_de_fichiers(&[a(), b()], EffetsDepot::DEPLACEMENT);
    let collee = [
        PathBuf::from(r"\\SERVEUR\Partage\B"),
        PathBuf::from(r"c:\ESSAI RÉCIF\A.TXT"),
    ];
    assert!(marquer_le_collage(&meme_coupe, &collee, true).unwrap());
    assert_eq!(
        lire_effet(&meme_coupe, FormatEffet::CollageReussi),
        Some(EffetsDepot::DEPLACEMENT)
    );
}

#[test]
fn donnees_du_shell_portent_les_fichiers() {
    let _ole = ole();
    let dossier = tempfile::Builder::new()
        .prefix("recif-essai-")
        .tempdir()
        .unwrap();
    let racine = nom_long(dossier.path());
    let chemins = vec![racine.join("un.txt"), racine.join("deux.txt")];
    for chemin in &chemins {
        fs::write(chemin, "x").unwrap();
    }
    // Sans noms à rendre, un glisser prend l'objet du shell entier.
    let donnees = donnees_a_glisser(&chemins, &[]).unwrap();
    assert!(porte_des_fichiers(&donnees));
    assert_eq!(
        lire_fichiers(&donnees).map(|f| f.map(|f| f.chemins)),
        Ok(Some(chemins))
    );
    let liste_du_shell = format_hglobal(inscrire(CFSTR_SHELLIDLIST).unwrap());
    // SAFETY: objet valide, format vivant pendant l'appel.
    assert_eq!(unsafe { donnees.QueryGetData(&liste_du_shell) }, S_OK);

    // Rien à donner, ou un élément introuvable : une erreur, jamais un objet vide.
    assert_eq!(
        donnees_du_shell(&[]).err().map(|e| e.kind()),
        Some(io::ErrorKind::InvalidInput)
    );
    assert!(donnees_du_shell(&[racine.join("absent.txt")]).is_err());
}

#[test]
fn les_fichiers_de_recif_se_reconnaissent() {
    let _ole = ole();
    let d_ailleurs = |donnees: &IDataObject| lire_fichiers(donnees).unwrap().unwrap().d_ailleurs;
    let dossier = tempfile::Builder::new()
        .prefix("recif-essai-")
        .tempdir()
        .unwrap();
    // Copiés, coupés, glissés.
    let ici = nom_long(dossier.path());
    assert!(!d_ailleurs(&donnees_de_fichiers(
        &[a()],
        EffetsDepot::COPIE
    )));
    assert!(!d_ailleurs(&donnees_de_fichiers(
        &[a()],
        EffetsDepot::DEPLACEMENT
    )));
    assert!(!d_ailleurs(&donnees_du_shell(&[ici]).unwrap()));
    assert!(d_ailleurs(&fichiers_d_un_autre(&[a()])));
}

#[test]
fn donnees_du_shell_de_plusieurs_dossiers() {
    // Une vue à plat glisse des fichiers de plusieurs sous-dossiers, parfois du même nom.
    let _ole = ole();
    let dossier = tempfile::Builder::new()
        .prefix("recif-essai-")
        .tempdir()
        .unwrap();
    let racine = nom_long(dossier.path());
    let chemins: Vec<PathBuf> = ["note.txt", r"un\note.txt", r"deux\trois\note.txt"]
        .iter()
        .map(|nom| racine.join(nom))
        .collect();
    for chemin in &chemins {
        fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        fs::write(chemin, "x").unwrap();
    }
    let donnees = donnees_du_shell(&chemins).unwrap();
    assert_eq!(
        lire_fichiers(&donnees).map(|f| f.map(|f| f.chemins)),
        Ok(Some(chemins))
    );
}

/// Des éléments distants : la marque de Récif, et rien qu'un autre programme sache lire. Sans rien du tout, c'est une erreur.
#[test]
fn des_elements_sans_chemin_ne_portent_que_la_marque() {
    let _ole = ole();
    let donnees = donnees_a_glisser(&[], &["a.txt".into()]).unwrap();
    assert!(est_de_recif(&donnees));
    assert_eq!(lire_fichiers(&donnees), Ok(None));
    assert!(lire_format(&donnees, CFSTR_SHELLIDLIST).is_none());
    assert!(lire_format(&donnees, CFSTR_FILENAMEMAPW).is_none());
    assert!(!est_de_recif(&donnees_de_texte("a")));
    assert!(donnees_a_glisser(&[], &[]).is_err());
}

/// Un élément d'un lieu distant, copié : le format de Récif et rien d'autre. Un programme qui colle n'y trouve ni fichier, ni
/// texte, ni effet, ni fichier virtuel, sous aucune forme.
#[test]
fn coller_dans_l_explorateur_ne_donne_rien_de_faux() {
    let donnees = donnees_d_ailleurs(b"{}").unwrap();
    // SAFETY: objet valide ; l'énumérateur et ses formats ne servent qu'ici.
    let formats: Vec<u16> = unsafe {
        let enumerateur = donnees.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap();
        let mut formats = [FORMATETC::default(); 16];
        let mut combien = 0;
        let _ = enumerateur.Next(&mut formats, Some(&mut combien));
        formats[..combien as usize]
            .iter()
            .map(|f| f.cfFormat)
            .collect()
    };
    assert_eq!(formats, [numero_d_ailleurs().unwrap()]);
    assert_eq!(lire_fichiers(&donnees), Ok(None));
    assert_eq!(lire_effet(&donnees, FormatEffet::Prefere), None);
    let lus = lire_ailleurs(&donnees).unwrap().unwrap();
    assert!(lus.starts_with(b"{}"));
    // Des fichiers, eux, n'annoncent rien d'un lieu distant.
    let fichiers = donnees_de_fichiers(&[r"C:\a.txt".into()], EffetsDepot::COPIE);
    assert_eq!(lire_ailleurs(&fichiers), Ok(None));
}
