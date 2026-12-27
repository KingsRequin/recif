//! Montrer le menu ne touche à aucun fichier, même sur un serveur injoignable, et relire le choix au registre n'y change rien : c'est pourquoi `GetState` répond tout de
//! suite, sans `E_PENDING`. Un seul essai dans ce programme : le compteur est celui de tout le processus, et le lanceur
//! écrit à la fin de chaque essai.

use std::time::{Duration, Instant};
use std::{env, fs, process};

use recif_core::assistants::Assistant;
use recif_lien::reglages::RACINE_POUR_L_ESSAI;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{CreateBindCtx, IServiceProvider};
use windows::Win32::System::Ole::IObjectWithSite;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};
use windows::Win32::UI::Shell::{
    ECS_ENABLED, IFileSystemBindData, IFileSystemBindData_Impl, IShellItem, IShellItemArray,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromShellItem, STR_FILE_SYS_BIND_DATA,
};
use windows::core::{HSTRING, Interface, Result, implement};

use commun::fenetre::Fenetre;
use commun::{Dll, texte};

mod commun;

/// « C'est un dossier » : Windows en fait un élément sans aller voir, comme pour celui qu'une fenêtre montre déjà.
#[implement(IFileSystemBindData, Agile = false)]
struct UnDossier;

impl IFileSystemBindData_Impl for UnDossier_Impl {
    fn SetFindData(&self, _: *const WIN32_FIND_DATAW) -> Result<()> {
        Ok(())
    }
    fn GetFindData(&self, sortie: *mut WIN32_FIND_DATAW) -> Result<()> {
        let trouve = WIN32_FIND_DATAW {
            dwFileAttributes: FILE_ATTRIBUTE_DIRECTORY.0,
            ..Default::default()
        };
        // SAFETY: sortie de l'appelant, valide.
        unsafe { sortie.write(trouve) };
        Ok(())
    }
}

fn dossier_sans_aller_voir(chemin: &str) -> IShellItem {
    let donnees: IFileSystemBindData = UnDossier.into();
    // SAFETY: chaînes terminées par 0 et objets valides.
    unsafe {
        let contexte = CreateBindCtx(0).unwrap();
        contexte
            .RegisterObjectParam(STR_FILE_SYS_BIND_DATA, &donnees)
            .unwrap();
        SHCreateItemFromParsingName(&HSTRING::from(chemin), &contexte).unwrap()
    }
}

/// Les accès de ce processus aux fichiers, ouvertures comprises.
fn acces() -> u64 {
    let mut comptes = IO_COUNTERS::default();
    // SAFETY: pseudo-poignée du processus ; sortie locale.
    unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut comptes) }.unwrap();
    comptes.ReadOperationCount + comptes.WriteOperationCount + comptes.OtherOperationCount
}

#[test]
fn montrer_le_menu_ne_touche_pas_au_disque() {
    const FOIS: usize = 1000;
    // Une racine d'essai où rien n'est écrit : la lecture est la vraie.
    // SAFETY: le seul essai de ce programme, avant tout autre fil.
    unsafe { env::set_var(RACINE_POUR_L_ESSAI, process::id().to_string()) };
    let dll = Dll::posee();
    let dossier = tempfile::tempdir().unwrap();
    let local = dossier.path().to_str().unwrap();
    // 192.0.2.1 est une adresse de documentation (RFC 5737) : personne n'y répond.
    let lieux = [
        local,
        r"\\192.0.2.1\partage\dossier",
        r"\\192.0.2.1\partage",
    ];
    let mut premiers = Vec::new();
    let mut temps = Vec::new();
    for tour in 0..FOIS {
        for lieu in lieux {
            for par_la_fenetre in [false, true] {
                // Comme à chaque clic droit, tout est neuf : l'entrée, et le choix ou la fenêtre.
                let element = dossier_sans_aller_voir(lieu);
                let entree = dll.entree(Assistant::TOUS[tour % 2]);
                // SAFETY: appels ordinaires de COM.
                let choisi: Option<IShellItemArray> = (!par_la_fenetre)
                    .then(|| unsafe { SHCreateShellItemArrayFromShellItem(&element) }.unwrap());
                if par_la_fenetre {
                    let fenetre: IServiceProvider = Fenetre(element).into();
                    let a_site: IObjectWithSite = entree.cast().unwrap();
                    // SAFETY: de même.
                    unsafe { a_site.SetSite(&fenetre) }.unwrap();
                }

                let avant = acces();
                let debut = Instant::now();
                // SAFETY: de même.
                let etat = unsafe { entree.GetState(choisi.as_ref(), false) };
                let etat_rendu = debut.elapsed();
                // SAFETY: de même.
                let titre = unsafe { entree.GetTitle(choisi.as_ref()) };
                let titre_rendu = debut.elapsed();
                // SAFETY: de même.
                let icone = unsafe { entree.GetIcon(choisi.as_ref()) };
                let icone_rendue = debut.elapsed();
                assert_eq!(
                    acces(),
                    avant,
                    "le menu a touché à un fichier : {lieu}, tour {tour}"
                );

                assert_eq!(etat.unwrap(), ECS_ENABLED.0 as u32, "{lieu}");
                texte(titre.unwrap());
                texte(icone.unwrap());
                let siens = [
                    etat_rendu,
                    titre_rendu - etat_rendu,
                    icone_rendue - titre_rendu,
                ];
                if tour == 0 {
                    premiers.push((lieu, par_la_fenetre, siens));
                } else {
                    temps.push(siens);
                }
            }
        }
    }
    // Le compteur voit bien une simple ouverture.
    let avant = acces();
    fs::metadata(dossier.path()).unwrap();
    assert!(acces() > avant);

    for (lieu, par_la_fenetre, siens) in premiers {
        println!("premier, {lieu}, par la fenêtre {par_la_fenetre} : {siens:?}");
    }
    for (rang, quoi) in ["GetState", "GetTitle", "GetIcon"].iter().enumerate() {
        let mut siens: Vec<Duration> = temps.iter().map(|t| t[rang]).collect();
        siens.sort();
        let (milieu, pire) = (siens[siens.len() / 2], siens[siens.len() - 1]);
        println!("{quoi} : médiane {milieu:?}, pire {pire:?}");
    }
    dll.enlever();
}
