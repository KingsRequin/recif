use windows::core::Interface;

use super::*;

#[test]
fn initialise_puis_se_rend_sur_son_fil() {
    std::thread::spawn(|| {
        let premiere = ComDuFil::initialiser().expect("MTA");
        // Une seconde garde sur le même fil réussit (S_FALSE) et s'équilibre seule.
        let seconde = ComDuFil::initialiser().expect("MTA, déjà initialisé");
        drop(seconde);
        drop(premiere);
    })
    .join()
    .expect("le fil ne panique pas");
}

#[test]
fn une_fabrique_wic_par_fil_rendue_avec_la_garde() {
    std::thread::spawn(|| {
        let garde = ComDuFil::initialiser().expect("MTA");
        let premiere = fabrique_wic().expect("fabrique");
        let seconde = fabrique_wic().expect("fabrique");
        assert_eq!(premiere.as_raw(), seconde.as_raw(), "la même fabrique");
        drop((premiere, seconde));
        drop(garde);
        assert!(
            FABRIQUE_WIC.with(|gardee| gardee.borrow().is_none()),
            "rendue avant la sortie de COM"
        );
    })
    .join()
    .expect("le fil ne panique pas");
}

#[test]
fn refuse_un_fil_deja_en_appartement_unique() {
    std::thread::spawn(|| {
        // SAFETY: appel sans pointeur, équilibré plus bas.
        let sta =
            unsafe { CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        assert!(sta.is_ok());
        assert!(ComDuFil::initialiser().is_err());
        // SAFETY: rend l'initialisation réussie ci-dessus.
        unsafe { CoUninitialize() };
    })
    .join()
    .expect("le fil ne panique pas");
}
