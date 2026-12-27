//! `outils/bancs.ps1` : le jugement d'une variante, et la lecture de ce que les bancs disent au journal.

use std::path::Path;
use std::process::Command;

/// Ce que rend `commande`, `bancs.ps1` chargé.
fn mener(commande: &str) -> String {
    let bancs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../outils/bancs.ps1");
    let rendu = Command::new("pwsh.exe")
        .args(["-NoLogo", "-NoProfile", "-Command"])
        .arg(format!(
            "$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = [Text.Encoding]::UTF8; . '{}'; {commande}",
            bancs.display()
        ))
        .output()
        .unwrap();
    let erreurs = String::from_utf8_lossy(&rendu.stderr);
    assert!(rendu.status.success(), "{commande} : {erreurs}");
    String::from_utf8(rendu.stdout).unwrap().trim().to_owned()
}

/// `n` passages des deux côtés, autour de `reference` et de `variante`, à `bruit` % près.
fn passages(n: usize, bruit: f64, reference: f64, variante: f64) -> [String; 2] {
    // Toujours le même hasard, indépendant des deux côtés.
    let mut etat = 12_u64;
    let mut tirer = || {
        etat = etat
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        1.0 + bruit / 100.0 * ((etat >> 33) as f64 / f64::from(1_u32 << 30) - 1.0)
    };
    let mut cotes = [Vec::new(), Vec::new()];
    for _ in 0..n {
        cotes[0].push((tirer() * reference).to_string());
        cotes[1].push((tirer() * variante).to_string());
    }
    cotes.map(|v| v.join(","))
}

/// Le jugement de l'écart seul, la variante plus lente de `perte` %.
fn juger(n: usize, bruit: f64, perte: f64) -> String {
    let [reference, variante] = passages(n, bruit, 100.0, 100.0 + perte);
    mener(&format!("(Get-Jugement @({reference}) @({variante})).Dit"))
}

#[test]
fn un_exe_compare_a_lui_meme_n_est_jamais_refuse() {
    assert_eq!(juger(8, 1.0, 0.0), "tenue");
    assert_eq!(juger(24, 2.0, 0.0), "tenue");
    // Trop de bruit, ou trop peu de passages : on ne sait pas, et on le dit.
    assert_eq!(juger(24, 30.0, 0.0), "indécis");
    assert_eq!(juger(6, 0.1, 0.0), "indécis");
}

#[test]
fn une_vraie_perte_se_refuse_et_un_gain_se_garde() {
    assert_eq!(juger(8, 1.0, 6.0), "perte");
    assert_eq!(juger(24, 4.0, 8.0), "perte");
    assert_eq!(juger(8, 1.0, -10.0), "tenue");
    // Tout près du seuil, le bruit cache la réponse.
    assert_eq!(juger(8, 2.0, 3.0), "indécis");
}

/// Le verdict d'une mesure dont l'objectif est 50, à 10 % de bruit.
fn verdict(reference: f64, variante: f64, seuil: &str) -> String {
    let [reference, variante] = passages(8, 10.0, reference, variante);
    mener(&format!(
        "(Get-Verdict @({reference}) @({variante}) 50 {seuil}).Dit"
    ))
}

#[test]
fn un_objectif_perdu_refuse() {
    assert_eq!(verdict(40.0, 60.0, "$DuDouble"), "objectif perdu");
    // Près de la limite, le même exe n'est jamais refusé.
    assert_eq!(verdict(49.0, 49.0, "$DuDouble"), "indécis");
    assert_eq!(verdict(49.0, 49.0, "3"), "indécis");
    // Un écart petit à coup sûr ne perd rien, même à cheval sur la limite.
    let [reference, variante] = passages(24, 1.0, 50.0, 50.0);
    let proche = format!("(Get-Verdict @({reference}) @({variante}) 50 3).Dit");
    assert_eq!(mener(&proche), "tenue");
}

#[test]
fn un_gros_recul_refuse_de_part_et_d_autre_de_l_objectif() {
    assert_eq!(verdict(60.0, 500.0, "$DuDouble"), "perte");
    assert_eq!(verdict(20.0, 49.0, "$DuDouble"), "perte");
    assert_eq!(verdict(20.0, 25.0, "$DuDouble"), "tenue");
    // Loin sous l'objectif, le double d'une valeur infime ne dit rien.
    assert_eq!(verdict(2.0, 6.0, "$DuDouble"), "tenue");
}

#[test]
fn un_passage_retient_sa_meilleure_duree_mais_pas_son_meilleur_arret() {
    assert_eq!(mener("Get-Retenue @(120, 101, 300) 3"), "101");
    assert_eq!(mener("Get-Retenue @(0, 2, 1) $DuDouble"), "1");
}

#[test]
fn la_conclusion_dit_ce_qui_manque() {
    let conclure = |dits: &str| mener(&format!("Get-Conclusion {dits}"));
    assert_eq!(
        conclure("@('tenue', 'indécis', 'objectif perdu')"),
        "refusée"
    );
    assert_eq!(conclure("@('tenue', 'perte') @('page')"), "refusée");
    assert_eq!(conclure("@('tenue', 'indécis')"), "indécise");
    assert_eq!(conclure("@('tenue', 'tenue')"), "gardée");
    assert_eq!(
        conclure("@('tenue', 'tenue') @('page')"),
        "gardée sur ces bancs"
    );
    assert_eq!(conclure("@()"), "indécise");
}

/// Les valeurs que `lire` trouve dans `journal`.
fn lire(lire: &str, journal: &str) -> Vec<f64> {
    let journal = journal.replace('\'', "''");
    let rendu = mener(&format!(
        "{} | ForEach-Object {{ $_.Valeur.ToString([cultureinfo]::InvariantCulture) }}",
        lire.replace("$t", &format!("'{journal}'"))
    ));
    rendu.lines().map(|l| l.trim().parse().unwrap()).collect()
}

#[test]
fn les_bancs_sans_fenetre_se_lisent() {
    let journal = "2026-12-27 15:36:50,114 INFO   Seuil du glisser : 4 px logiques à l'échelle 1\n\
        2026-12-27 15:36:51,364 INFO   Image écrite : x.png (1920 × 1030 px) en 1400 ms\n\
        2026-12-27 15:36:51,365 INFO   mémoire privée 12,0 Mo, 1 014,2 Mo au plus haut";
    assert_eq!(lire("Read-Rendu $t 'x'", journal), [1250.0, 1014.2]);
    let journal = "ESSAI outils archives : petits fichiers, 2,0 Mo : compresser 80,5 ms (80,0 ms à 90,0 ms), zip de 1,1 Mo, mémoire 3,0 Mo de plus\n\
        ESSAI outils archives : petits fichiers : extraire 210,0 ms (200,0 ms à 220,0 ms), mémoire 1,0 Mo de plus\n\
        ESSAI outils archives : un gros fichier, 32,0 Mo : compresser 700,5 ms (690,0 ms à 710,0 ms), zip de 17,0 Mo, mémoire 3,0 Mo de plus\n\
        ESSAI outils archives : un gros fichier : extraire 110,0 ms (100,0 ms à 120,0 ms), mémoire 1,0 Mo de plus";
    assert_eq!(
        lire("Read-Archives $t", journal),
        [80.5, 210.0, 700.5, 110.0]
    );
    let journal = "ESSAI lot, le déplacement : 1,25 s, arrêt le plus long 14,9 ms, 0 et 50 éléments dans les panneaux\n\
        ESSAI lot, l'annulation : 0,90 s, arrêt le plus long 9,1 ms, 50 et 0 éléments dans les panneaux";
    assert_eq!(lire("Read-Lot $t", journal), [1.25, 14.9, 0.9, 9.1]);
}

#[test]
fn les_bancs_avec_fenetre_se_lisent() {
    let images = "600 images, durée p50 4,20 / p95 6,10 / max 12,00 ms, 0 au-delà de 16,7 ms, écart max entre fins \
        17,90 ms, 2 écart(s) au-delà de 25 ms";
    let journal = format!(
        "ESSAI ouverture de D:\\x : 10008 lignes, première ligne après 45,1 ms, dernière vignette visible après 812,0 ms \
         (rien ne change ensuite), mémoire privée 40,0 Mo\n\
         ESSAI défilement moteur logiciel de D:\\x sur ECRAN (1920x1040 px, échelle 1) : {images} ; processeur \
         2 310,5 ms (23 % d'un cœur), mémoire privée 41,5 Mo, 60000 px parcourus"
    );
    assert_eq!(
        lire("Read-Defilement $t 'x'", &journal),
        [45.1, 812.0, 4.2, 6.1, 2.0, 41.5, 2310.5]
    );
    let journal = format!(
        "ESSAI page projets, à froid : 22 fiches, dont 0 fabriquées et 1 au disque muet ; première image 9,0 ms (avec 0 \
         fiches), complète 310,0 ms ; geste 2,0 ms, fil de l'interface pris 12,0 ms au plus\n\
         ESSAI page projets, retenue, 5 ouvertures : 22 fiches, dont 0 fabriquées ; première image 8,0 ms (9,5 ms au plus) \
         (avec 22 fiches au moins), complète 30,0 ms (33,0 ms au plus) ; geste 2,0 ms (3,0 ms au plus), fil\n\
         ESSAI page projets, défilement de 4000 px en allers et retours : {images} ; mémoire privée 39,0 Mo"
    );
    assert_eq!(
        lire("Read-Page $t", &journal),
        [310.0, 8.0, 30.0, 4.2, 6.1, 2.0, 39.0]
    );
    let journal = "Ouverte sur 20 s : processeur 31 ms (0,16 % d'un cœur), mémoire privée 41,0 Mo au début, 40,8 Mo à la fin, 41,2 Mo au plus";
    assert_eq!(lire("Read-Repos $t", journal), [40.8, 0.16]);
}
