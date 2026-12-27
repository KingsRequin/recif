use super::*;
use crate::cles::CLES;
use crate::essais::*;

fn refus(octets: &[u8], signature: &str) -> Refus {
    lire(octets, signature, &CLES, version("0.1.0")).unwrap_err()
}

#[test]
fn bien_signe_il_se_lit() {
    let lu = lire(MANIFESTE, USUELLE, &CLES, version("0.1.0")).unwrap();
    assert_eq!(lu.version, version("0.2.0"));
    let noms: Vec<_> = lu.fichiers.iter().map(|f| &*f.nom).collect();
    assert_eq!(
        noms,
        ["libmpv-0123456789ab.dll", "recif-porte.exe", "recif.exe"]
    );
    assert_eq!(lu.fichiers[2].taille, 11);
}

#[test]
fn la_cle_de_secours_vaut_l_usuelle() {
    let lire = |signature, cles: &[Cle]| lire(MANIFESTE, signature, cles, version("0.1.0"));
    assert_eq!(lire(SECOURS, &CLES), lire(USUELLE, &CLES));
    // Chacune suffit seule, et ne vaut pas pour l'autre.
    assert!(lire(SECOURS, &CLES[1..]).is_ok());
    assert_eq!(lire(SECOURS, &CLES[..1]), Err(Refus::Signature));
    assert_eq!(lire(USUELLE, &CLES[1..]), Err(Refus::Signature));
}

#[test]
fn signature_fausse_ou_absente_elle_se_refuse() {
    let ancienne_forme = USUELLE.replace("RUS", "RWS");
    let commentaire_change = USUELLE.replace("version 0.2.0", "version 0.3.0");
    for fausse in [
        "",
        "x",
        ETRANGERE,
        VIEUX_SIGNE,
        &ancienne_forme,
        &commentaire_change,
    ] {
        assert_eq!(refus(MANIFESTE, fausse), Refus::Signature, "{fausse}");
    }
    assert_eq!(
        lire(MANIFESTE, USUELLE, &[], version("0.1.0")),
        Err(Refus::Signature)
    );
    // Une clé absente (« ») ne vaut pas toutes les signatures.
    assert_eq!(
        lire(MANIFESTE, USUELLE, &[Cle("")], version("0.1.0")),
        Err(Refus::Signature)
    );
}

/// La seconde signature ne sert que si la première vient d'une clé inconnue.
#[test]
fn la_seconde_signature_ne_rattrape_pas_une_fausse() {
    let juger = |premiere: &str, seconde: &str| {
        let deux = format!("{premiere}{seconde}");
        lire(MANIFESTE, &deux, &CLES, version("0.1.0")).map(|lu| lu.version)
    };
    let bonne = Ok(version("0.2.0"));
    assert_eq!(juger(ETRANGERE, USUELLE), bonne);
    assert_eq!(juger(ETRANGERE, SECOURS), bonne);
    // La première suffit, quoi qu'il y ait derrière.
    for seconde in [ETRANGERE, VIEUX_SIGNE, "x"] {
        assert_eq!(juger(USUELLE, seconde), bonne, "{seconde}");
    }
    // D'une clé connue mais fausse, ou illisible : la seconde, juste, n'y change rien.
    let commentaire_change = USUELLE.replace("version 0.2.0", "version 0.3.0");
    let ancienne_forme = USUELLE.replace("RUS", "RWS");
    for premiere in [
        VIEUX_SIGNE,
        &commentaire_change,
        &ancienne_forme,
        "a\nb\nc\nd\n",
    ] {
        assert_eq!(
            juger(premiere, SECOURS),
            Err(Refus::Signature),
            "{premiere}"
        );
    }
    // Deux inconnues, une seconde fausse, et une troisième que personne ne lit.
    for seconde in [SUIVANTE, VIEUX_SIGNE, "x", &format!("{SUIVANTE}{USUELLE}")] {
        assert_eq!(
            juger(ETRANGERE, seconde),
            Err(Refus::Signature),
            "{seconde}"
        );
    }
}

/// Trois versions, deux changements de clé (R3196). Chacune est signée par sa clé, puis par une que tous connaissent.
#[test]
fn un_recif_qui_a_manque_deux_changements_de_cle_suit_encore() {
    let [usuelle, secours] = CLES;
    let premier = [usuelle, secours];
    let deuxieme = [CLE_ETRANGERE, secours];
    let troisieme = [CLE_SUIVANTE, secours];
    let suit = |octets: &[u8], signatures: &[&str], cles: &[Cle], actuelle: &str| {
        lire(octets, &signatures.concat(), cles, version(actuelle)).is_ok()
    };
    // Au premier changement, l'ancienne clé suffit.
    let passage = [VIEUX_SIGNE_ETRANGERE, VIEUX_SIGNE];
    assert!(suit(VIEUX, &passage, &premier, "0.0.1"));
    assert!(suit(VIEUX, &passage, &deuxieme, "0.0.1"));
    // Au second, celle de secours : le premier Récif, qui a tout manqué, suit aussi.
    let derniere = [SUIVANTE, SECOURS];
    for (cles, actuelle) in [
        (&premier, "0.0.1"),
        (&deuxieme, "0.0.9"),
        (&troisieme, "0.1.0"),
    ] {
        assert!(suit(MANIFESTE, &derniere, cles, actuelle), "{actuelle}");
    }
    // Celle du premier changement seulement : il serait perdu. D'où la règle de R3196.
    let mauvaise = [SUIVANTE, ETRANGERE];
    assert!(suit(MANIFESTE, &mauvaise, &deuxieme, "0.0.9"));
    assert!(!suit(MANIFESTE, &mauvaise, &premier, "0.0.1"));
}

/// Chaque octet du manifeste compte.
#[test]
fn un_octet_change_est_refuse() {
    for i in 0..MANIFESTE.len() {
        let mut change = MANIFESTE.to_vec();
        change[i] ^= 1;
        assert_eq!(refus(&change, USUELLE), Refus::Signature, "octet {i}");
    }
    assert_eq!(
        refus(&MANIFESTE[..MANIFESTE.len() - 1], USUELLE),
        Refus::Signature
    );
}

#[test]
fn une_version_plus_ancienne_bien_signee_est_refusee() {
    assert_eq!(
        refus(VIEUX, VIEUX_SIGNE),
        Refus::PasPlusRecente(version("0.0.9"))
    );
    // La même non plus.
    let meme = lire(MANIFESTE, USUELLE, &CLES, version("0.2.0"));
    assert_eq!(meme, Err(Refus::PasPlusRecente(version("0.2.0"))));
}

#[test]
fn les_versions_se_comparent_par_nombres() {
    assert!(version("0.10.0") > version("0.9.9"));
    assert!(version("1.0.0") > version("0.99.99"));
    assert_eq!(version("1.20.3").to_string(), "1.20.3");
    for faux in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "v1.2.3",
        "1.2.3-rc",
        "01.2.3",
        "1. 2.3",
        "+1.2.3",
        "1.2.4294967296",
    ] {
        assert!(faux.parse::<Version>().is_err(), "{faux}");
    }
}

#[test]
fn un_manifeste_bien_signe_mais_insense_se_refuse() {
    let un = |nom: &str, taille: u64, sha: &str| {
        let bon = "0123456789abcdef".repeat(4);
        format!(
            r#"{{"nom":"{nom}","taille":{taille},"sha256":"{sha}","comprime":{{"taille":1,"sha256":"{bon}"}}}}"#
        )
    };
    let sha = "0123456789abcdef".repeat(4);
    let comprime = |de: &str, en: &str| un("a.dll", 1, &sha).replace(de, en);
    let lire = |fichiers: &[String]| {
        analyser(
            format!(
                r#"{{"version":"1.0.0","fichiers":[{}]}}"#,
                fichiers.join(",")
            )
            .as_bytes(),
        )
    };
    let exe = un("recif.exe", 1, &sha);
    assert!(lire(&[exe.clone(), un("recif_menu-1.dll", 1, &sha)]).is_ok());
    for nom in [
        r"..\\recif.dll",
        "../a.dll",
        "a/b.dll",
        "C:a.dll",
        "a.dll:b.dll",
        "a.dll.",
        "a.dll ",
        "",
        ".dll",
        "CON.dll",
        "com1.x.dll",
        "é.dll",
        "RECIF.EXE",
        "recif.json",
        "a.exe.precedent",
        "sans-point",
    ] {
        assert!(lire(&[exe.clone(), un(nom, 1, &sha)]).is_err(), "{nom}");
    }
    let enorme = un("a.dll", TAILLE_D_UN_FICHIER + 1, &sha);
    for fichiers in [
        &[][..],
        &[un("a.dll", 1, &sha)],
        &[exe.clone(), exe.clone()],
        &[exe.clone(), un("a.dll", 1, &sha), un("A.DLL", 1, &sha)],
        &[exe.clone(), un("a.dll", 0, &sha)],
        &[exe.clone(), enorme],
        &[exe.clone(), un("a.dll", 1, &sha.to_uppercase())],
        &[exe.clone(), un("a.dll", 1, &sha[1..])],
        &[exe.clone(), comprime(r#"{"taille":1"#, r#"{"taille":0"#)],
        &[
            exe.clone(),
            comprime(r#"{"taille":1"#, r#"{"taille":999999999"#),
        ],
        &[exe.clone(), comprime("cdef\"}}", "cde\"}}")],
        &[exe.clone(), comprime(r#""comprime""#, r#""autre""#)],
    ] {
        assert!(lire(fichiers).is_err(), "{fichiers:?}");
    }
    let trop: Vec<_> = (0..FICHIERS)
        .map(|i| un(&format!("f{i}.dll"), 1, &sha))
        .collect();
    assert!(lire(&[&[exe], &trop[..]].concat()).is_err());
    for illisible in [
        "",
        "[]",
        r#"{"version":"1.0.0"}"#,
        r#"{"version":"1.0","fichiers":[]}"#,
    ] {
        assert!(analyser(illisible.as_bytes()).is_err(), "{illisible}");
    }
}
