use super::super::boucle::{Minuterie, Signal};
use super::super::juger::Modificateurs;
use super::super::rappel::{Brut, E, Etat, OUBLI_MS, recevoir};
use super::{Fait, Faux, RIEN, WIN};

const ARME: Fait = Fait::Arme(Minuterie::Oubli, OUBLI_MS);
const DESARME: Fait = Fait::Desarme(Minuterie::Oubli);
const DEMANDE: Fait = Fait::Poste(Signal::WinE);
const RELEVE: Fait = Fait::Poste(Signal::Relever);

/// Win+E tenu : l'appui est avalé, une demande est partie.
fn win_e_pris() -> (Faux, Etat) {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    faux.tenues.set(WIN);
    assert!(recevoir(&etat, &faux, &faux.appui()));
    assert_eq!(faux.faits(), [ARME, DEMANDE]);
    (faux, etat)
}

#[test]
fn win_e_est_avale_en_entier_dans_les_deux_ordres_de_relachement() {
    for windows_d_abord in [false, true] {
        let (faux, etat) = win_e_pris();
        assert!(recevoir(&etat, &faux, &faux.appui()), "répétition");
        if windows_d_abord {
            assert!(!recevoir(&etat, &faux, &faux.brut(0x5B, true)));
            faux.tenues.set(RIEN);
            assert!(recevoir(&etat, &faux, &faux.appui()), "répétition");
        }
        faux.faits();
        assert!(recevoir(&etat, &faux, &faux.relachement()));
        assert_eq!(faux.faits(), [DESARME]);
        assert!(!etat.avale.get());
        // Et le E suivant s'écrit.
        faux.tenues.set(RIEN);
        assert!(!recevoir(&etat, &faux, &faux.appui()));
        assert!(!recevoir(&etat, &faux, &faux.relachement()));
        assert_eq!(faux.faits(), []);
    }
}

#[test]
fn une_seule_demande_par_appui() {
    let (faux, etat) = win_e_pris();
    for _ in 0..50 {
        assert!(recevoir(&etat, &faux, &faux.appui()));
    }
    assert!(!faux.faits().contains(&DEMANDE));
    recevoir(&etat, &faux, &faux.relachement());
    // Windows toujours tenue, un second appui est une seconde demande.
    assert!(recevoir(&etat, &faux, &faux.appui()));
    assert!(faux.faits().contains(&DEMANDE));
}

#[test]
fn les_deux_touches_windows_passent_toujours() {
    let (faux, etat) = win_e_pris();
    for touche in [0x5B, 0x5C] {
        for relachement in [false, true] {
            assert!(!recevoir(&etat, &faux, &faux.brut(touche, relachement)));
        }
    }
}

/// Win+Maj+E est à Windows. Maj relâchée, les répétitions de E ressemblent à Win+E ; les prendre ferait avaler le
/// relâchement d'une touche que Windows croit tenue.
#[test]
fn un_e_passe_a_l_appui_n_est_pas_pris_en_route() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    faux.tenues.set(Modificateurs { maj: true, ..WIN });
    assert!(!recevoir(&etat, &faux, &faux.appui()));
    faux.tenues.set(Modificateurs { e: true, ..WIN });
    assert!(!recevoir(&etat, &faux, &faux.appui()));
    assert!(!recevoir(&etat, &faux, &faux.relachement()));
    assert_eq!(faux.faits(), []);
}

/// Une fenêtre d'administrateur a reçu des répétitions de ce E, sans que le crochet les voie : Windows le croit
/// tenu, et doit en voir le relâchement.
#[test]
fn un_e_avale_que_windows_voit_tenu_lui_est_rendu() {
    for relachement in [false, true] {
        let (faux, etat) = win_e_pris();
        faux.tenues.set(Modificateurs { e: true, ..WIN });
        assert!(!recevoir(&etat, &faux, &faux.brut(E, relachement)));
        assert!(!etat.avale.get());
        assert_eq!(faux.faits(), [DESARME]);
    }
}

#[test]
fn le_nom_de_l_appli_de_devant_ne_se_lit_qu_a_win_e() {
    let (faux, etat) = win_e_pris();
    assert_eq!(faux.lectures_de_l_exe.get(), 1);
    recevoir(&etat, &faux, &faux.appui());
    recevoir(&etat, &faux, &faux.relachement());
    faux.tenues.set(RIEN);
    recevoir(&etat, &faux, &faux.appui());
    recevoir(&etat, &faux, &faux.brut(0x41, false));
    assert_eq!(faux.lectures_de_l_exe.get(), 1);
}

#[test]
fn win_e_passe_a_l_autre_pc() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    faux.tenues.set(WIN);
    faux.exe.set(r"C:\Program Files\AnyDesk\AnyDesk.exe");
    assert!(!recevoir(&etat, &faux, &faux.appui()));
    assert!(!recevoir(&etat, &faux, &faux.relachement()));
    assert_eq!(faux.faits(), []);
}

/// Sans demande partie, avaler E n'ouvrirait rien : il reste à Windows.
#[test]
fn une_demande_qui_ne_part_pas_laisse_win_e_a_windows() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    faux.tenues.set(WIN);
    faux.poste_echoue.set(true);
    assert!(!recevoir(&etat, &faux, &faux.appui()));
    assert!(!etat.avale.get());
    assert_eq!(faux.faits(), [ARME, DESARME]);
}

/// Sans la minuterie de l'oubli, un relâchement perdu ferait avaler le « e » suivant.
#[test]
fn sans_minuterie_win_e_reste_a_windows() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    faux.tenues.set(WIN);
    faux.armer_echoue.set(true);
    assert!(!recevoir(&etat, &faux, &faux.appui()));
    assert!(!etat.avale.get());
    assert!(!faux.faits().contains(&DEMANDE));
}

#[test]
fn un_evenement_en_retard_demande_une_releve_et_une_seule() {
    let (faux, etat) = (Faux::nouveau(), Etat::nouveau());
    let tardif = |touche| Brut {
        heure: faux.heure.get() - 201,
        ..faux.brut(touche, false)
    };
    assert!(!recevoir(&etat, &faux, &tardif(0x41)));
    assert!(!recevoir(&etat, &faux, &tardif(0x42)));
    assert_eq!(faux.faits(), [RELEVE]);
    // À l'heure, rien ; simulé par un programme, qui choisit l'heure, rien non plus.
    let etat = Etat::nouveau();
    assert!(!recevoir(&etat, &faux, &faux.brut(0x41, false)));
    let simule = Brut {
        simule: true,
        ..tardif(0x41)
    };
    assert!(!recevoir(&etat, &faux, &simule));
    assert_eq!(faux.faits(), []);
}

#[test]
fn une_releve_demandee_pendant_un_e_avale_repart_a_son_relachement() {
    let (faux, etat) = win_e_pris();
    etat.releve.set(true);
    recevoir(&etat, &faux, &faux.appui());
    assert_eq!(faux.faits(), [ARME]);
    assert!(recevoir(&etat, &faux, &faux.relachement()));
    assert_eq!(faux.faits(), [DESARME, RELEVE]);
}

/// La panique ne sort pas du rappel, la touche passe, et rien n'est plus tenté : une panique par touche écrirait au
/// journal une ligne par touche.
#[test]
fn une_panique_laisse_passer_la_touche_et_arrete_le_rappel() {
    let (faux, etat) = win_e_pris();
    faux.panique.set(true);
    assert!(!recevoir(&etat, &faux, &faux.appui()));
    assert_eq!(faux.faits(), [Fait::Poste(Signal::Panne)]);
    assert!(!etat.avale.get(), "le relâchement doit passer aussi");
    faux.panique.set(true);
    assert!(!recevoir(&etat, &faux, &faux.relachement()));
    assert!(!recevoir(&etat, &faux, &faux.appui()));
    assert!(faux.panique.get(), "le rappel en panne ne lit plus rien");
    assert_eq!(faux.faits(), []);
}
