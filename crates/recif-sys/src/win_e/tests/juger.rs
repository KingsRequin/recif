use super::super::juger::*;
use super::{RIEN, WIN};

fn dit(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Laisser => "laisser",
        Verdict::Prendre => "prendre",
        Verdict::Avaler => "avaler",
        Verdict::Finir => "finir",
    }
}

/// La table entière : les 2 sens, avalé ou non, les 32 façons de tenir les autres touches, les 2 applis de devant.
#[test]
fn la_table_de_juger() {
    let mut prises = 0;
    for cas in 0..256_u32 {
        let vrai = |bit: u32| cas & (1 << bit) != 0;
        let e = Evenement {
            sens: if vrai(0) {
                Sens::Appui
            } else {
                Sens::Relachement
            },
            avale: vrai(1),
        };
        let m = Modificateurs {
            windows: vrai(2),
            ctrl: vrai(3),
            maj: vrai(4),
            alt: vrai(5),
            e: vrai(6),
        };
        let devant = if vrai(7) {
            Devant::BureauADistance
        } else {
            Devant::Ordinaire
        };
        let attendu = match (vrai(6), vrai(1), vrai(0)) {
            // Windows voit E tenue : elle est passée, et passe jusqu'au bout.
            (true, _, _) => "laisser",
            (false, true, true) => "avaler",
            (false, true, false) => "finir",
            (false, false, false) => "laisser",
            // Windows seule, et une appli ordinaire devant.
            (false, false, true) if (cas >> 2) & 0b10_1111 == 1 => "prendre",
            (false, false, true) => "laisser",
        };
        assert_eq!(dit(juger(e, m, devant)), attendu, "cas {cas:08b}");
        prises += u32::from(attendu == "prendre");
    }
    assert_eq!(prises, 1);
}

/// Les cas que le plan nomme, en clair.
#[test]
fn les_cas_du_plan() {
    let appui = Evenement {
        sens: Sens::Appui,
        avale: false,
    };
    let ici = |e, m| dit(juger(e, m, Devant::Ordinaire));
    assert_eq!(ici(appui, RIEN), "laisser", "E seul");
    assert_eq!(ici(appui, WIN), "prendre", "Win+E");
    let win_maj = Modificateurs { maj: true, ..WIN };
    assert_eq!(ici(appui, win_maj), "laisser", "Win+Maj+E");
    let tenu = Evenement {
        avale: true,
        ..appui
    };
    assert_eq!(ici(tenu, WIN), "avaler", "répétition");
    assert_eq!(ici(tenu, RIEN), "avaler", "répétition, Windows relâchée");
    let fini = Evenement {
        sens: Sens::Relachement,
        avale: true,
    };
    assert_eq!(ici(fini, WIN), "finir", "E relâchée d'abord");
    assert_eq!(ici(fini, RIEN), "finir", "Windows relâchée d'abord");
    assert_eq!(
        dit(juger(appui, WIN, Devant::BureauADistance)),
        "laisser",
        "bureau à distance"
    );
}

#[test]
fn les_bureaux_a_distance_se_reconnaissent_a_leur_exe() {
    let a_distance = |chemin: &str| {
        let chemin: Vec<u16> = chemin.encode_utf16().collect();
        devant(&chemin) == Devant::BureauADistance
    };
    for chemin in [
        r"C:\Windows\System32\mstsc.exe",
        r"C:\Program Files (x86)\AnyDesk\AnyDesk.exe",
        r"C:\Program Files\RustDesk\rustdesk.exe",
        r"C:\Program Files\TeamViewer\TEAMVIEWER.EXE",
        "mstsc.exe",
    ] {
        assert!(a_distance(chemin), "{chemin}");
    }
    for chemin in [
        "",
        r"C:\",
        r"C:\Windows\explorer.exe",
        r"C:\Outils\pas-mstsc.exe",
        r"C:\mstsc.exe\jeu.exe",
        r"C:\Outils\mstsc.exe.bak",
        r"C:\Outils\mstsc",
    ] {
        assert!(!a_distance(chemin), "{chemin}");
    }
}

#[test]
fn le_retard_se_juge_meme_quand_l_horloge_repart_de_zero() {
    assert!(!en_retard(1_000, 1_000));
    assert!(!en_retard(1_000, 1_200), "200 ms tout juste");
    assert!(en_retard(1_000, 1_201));
    // 49,7 jours : l'événement date d'avant le retour à zéro, l'horloge d'après.
    assert!(!en_retard(u32::MAX - 50, 100), "151 ms");
    assert!(en_retard(u32::MAX - 50, 200), "251 ms");
    // L'heure de l'événement peut devancer l'horloge d'un pas, y compris autour du retour à zéro.
    assert!(!en_retard(1_016, 1_000));
    assert!(!en_retard(5, u32::MAX - 5));
    // Et au milieu, où le nombre signé change de signe.
    assert!(!en_retard(0x7FFF_FFFF, 0x8000_0010));
    assert!(en_retard(0x7FFF_FFFF, 0x8000_0100));
}
