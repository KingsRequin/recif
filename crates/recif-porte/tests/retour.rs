//! L'interrupteur « Ouvrir les dossiers de Windows dans Récif », allumé puis rendu par chaque chemin, à la main : sous une racine
//! d'essai du registre, que Windows ne lit pas, et dans un dossier temporaire.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output};
use std::sync::{Mutex, MutexGuard, PoisonError};

use recif_core::assistants::Assistants;
use recif_lien::cles::{Brut, Valeur};
use recif_lien::essais::RacineDEssai;
use recif_lien::explorateur::{Interrupteur, SansVue};
use recif_lien::faux::PaquetsFaux;
use recif_lien::installation::{Compte, Installation, Lieux};
use recif_lien::pose::Etat;
use recif_lien::registre::RegistreEcrit;
use recif_lien::reglages::Reglages;
use tempfile::TempDir;

const PORTE: &str = env!("CARGO_BIN_EXE_recif-porte");

/// Un essai à la fois : ils partagent la racine d'essai de ce processus.
static SEUL: Mutex<()> = Mutex::new(());

/// Un chemin de retour : son nom, et ce qu'il fait.
type Chemin = (&'static str, fn(&Banc));

struct Banc {
    essai: RacineDEssai,
    /// Son chemin en noms longs : les scripts allongent les noms courts, et les clés disent le chemin.
    racine: PathBuf,
    _temporaire: TempDir,
    _seul: MutexGuard<'static, ()>,
}

impl Banc {
    /// Une porte posée, et au registre ce qu'un autre logiciel y a mis.
    fn nouveau() -> Self {
        let _seul = SEUL.lock().unwrap_or_else(PoisonError::into_inner);
        let temporaire = tempfile::tempdir().unwrap();
        let longue = fs::canonicalize(temporaire.path()).unwrap();
        let longue = longue.to_str().unwrap().trim_start_matches(r"\\?\");
        let banc = Self {
            essai: RacineDEssai::nouvelle(),
            racine: Path::new(longue).join("à moi [1]"),
            _temporaire: temporaire,
            _seul,
        };
        let compagnons = banc.racine.join("compagnons");
        fs::create_dir_all(&compagnons).unwrap();
        fs::create_dir(banc.racine.join("menu")).unwrap();
        fs::copy(PORTE, compagnons.join("recif-porte.exe")).unwrap();
        fs::write(compagnons.join("rendre-windows.ps1"), "un faux").unwrap();
        banc.poser();
        let ailleurs = Valeur::nouvelle(r"Folder\shell\autre\command", "");
        let registre = &banc.essai.0;
        registre
            .ecrire(&ailleurs, &Brut::texte("autre.exe"))
            .unwrap();
        banc
    }

    fn poser(&self) {
        fs::create_dir_all(self.porte()).unwrap();
        fs::copy(PORTE, self.porte().join("recif-porte.exe")).unwrap();
    }

    fn porte(&self) -> PathBuf {
        self.racine.join("Recif").join("porte")
    }

    fn demander(&self, demande: &str) -> Output {
        Command::new(self.porte().join("recif-porte.exe"))
            .args([demande, "--essai", &process::id().to_string()])
            .output()
            .unwrap()
    }

    fn etat(&self) -> String {
        let rendu = self.demander("--etat");
        assert!(rendu.status.success(), "{rendu:?}");
        String::from_utf8(rendu.stdout).unwrap().trim().to_owned()
    }

    fn allumer(&self) {
        let rendu = self.demander("--allumer");
        assert!(rendu.status.success(), "{rendu:?}");
        assert_eq!(self.etat(), "allume");
    }

    /// Tout ce que porte la racine d'essai, sauf les réglages : le secours les éteint, et le dit.
    fn image(&self) -> String {
        let ici = format!(r"HKCU\Software\Recif-Essais\{}", process::id());
        let rendu = Command::new("reg.exe")
            .args(["query", &ici, "/s"])
            .output()
            .unwrap();
        let tout = String::from_utf8_lossy(&rendu.stdout).into_owned();
        let blocs = tout.split("\r\n\r\n");
        let blocs = blocs.filter(|bloc| !bloc.contains(r"\Reglages") && !bloc.trim().is_empty());
        let blocs: Vec<_> = blocs.map(|bloc| bloc.trim_matches(['\r', '\n'])).collect();
        blocs.join("\n\n")
    }

    fn script(&self, pwsh: &str, nom: &str, suite: &[&str]) -> Option<i32> {
        self.script_qui_dit(pwsh, nom, suite).0
    }

    /// Son code, et tout ce qu'il a dit.
    fn script_qui_dit(&self, pwsh: &str, nom: &str, suite: &[&str]) -> (Option<i32>, String) {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\scripts");
        let rendu = Command::new(pwsh)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script.join(nom))
            .args(["-Essai", &process::id().to_string()])
            .args(suite)
            .env("LOCALAPPDATA", &self.racine)
            .output()
            .unwrap();
        let dit = [rendu.stdout, rendu.stderr].concat();
        let dit = String::from_utf8_lossy(&dit).into_owned();
        println!("--- {pwsh} {nom} {suite:?}\n{dit}");
        (rendu.status.code(), dit)
    }

    /// L'installation, sans la DLL du menu : les assistants vont dans les clés simples.
    fn installation(&self, geste: fn(&Installation) -> Compte) {
        let (essai, a_cote) = (&self.essai.0, |nom| self.racine.join(nom));
        let compte = geste(&Installation {
            classes: essai,
            reglages: essai,
            demarrage: essai,
            vue: &SansVue,
            paquets: &PaquetsFaux::default(),
            raccourci: &|lien, _| fs::write(lien, ""),
            ranger_les_copies: &|_| 0,
            lieux: Lieux {
                exe: a_cote(r"Programs\Recif\recif.exe"),
                compagnons: a_cote("compagnons"),
                porte: self.porte(),
                menu_demarrer: Some(a_cote("menu")),
                nuanceurs: a_cote("nuanceurs"),
                maj: a_cote("maj"),
                apercus: a_cote("apercus"),
                copies: a_cote("ailleurs"),
            },
            installes: Assistants::TOUS,
            naissance: None,
            premier_niveau: true,
            allume: false,
        });
        assert!(compte.manques.is_empty(), "{compte:?}");
    }

    /// Ôte à l'utilisateur, ou lui rend, le droit d'écrire dans cette clé d'essai.
    fn refuser(&self, cle: &str, refuser: bool) {
        let geste = if refuser {
            "AddAccessRule"
        } else {
            "RemoveAccessRule"
        };
        let commande = format!(
            "$ErrorActionPreference = 'Stop'; $cle = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($env:CLE, 'ReadWriteSubTree', 'ChangePermissions, ReadPermissions'); \
             $droits = $cle.GetAccessControl(); $moi = [Security.Principal.WindowsIdentity]::GetCurrent().User; \
             $null = $droits.{geste}([Security.AccessControl.RegistryAccessRule]::new($moi, 'SetValue', 'Deny')); $cle.SetAccessControl($droits)"
        );
        let cle = format!(r"Software\Recif-Essais\{}\{cle}", process::id());
        let rendu = Command::new("pwsh.exe")
            .args(["-NoLogo", "-NoProfile", "-Command", &commande])
            .env("CLE", cle)
            .output()
            .unwrap();
        assert!(rendu.status.success(), "{rendu:?}");
    }

    /// Les commandes de Windows qui visent la porte.
    fn visent_la_porte(&self) -> usize {
        self.image().matches("recif-porte.exe").count()
    }
}

#[test]
#[ignore = "écrit au registre, sous Software\\Recif-Essais, et lance pwsh"]
fn chaque_chemin_de_retour_rend_le_registre() {
    let chemins: [Chemin; 5] = [
        ("l'interrupteur", |b| {
            let interrupteur = Interrupteur {
                registre: &b.essai.0,
                vue: &SansVue,
                dossier: &b.porte(),
            };
            assert!(matches!(interrupteur.etat(), Ok(Etat::Allume)));
            interrupteur.eteindre().unwrap();
        }),
        ("la désinstallation", |b| {
            b.installation(|i| i.desinstaller(|| Ok(())));
            assert!(!b.porte().exists());
            b.poser();
        }),
        // Celui de la version d'avant, et de la porte sans Récif (`recif_parti_les_cles_se_rendent_avant_tout`).
        ("la porte", |b| {
            assert!(b.demander("--rendre").status.success());
        }),
        ("le secours", |b| {
            assert_eq!(b.script("pwsh.exe", "rendre-windows.ps1", &[]), Some(0));
        }),
        ("le secours, sans PowerShell 7 ni porte", |b| {
            fs::remove_dir_all(b.porte()).unwrap();
            let code = b.script("powershell.exe", "rendre-windows.ps1", &[]);
            assert_eq!(code, Some(0));
            b.poser();
        }),
    ];
    for (nom, rendre) in chemins {
        let banc = Banc::nouveau();
        let avant = banc.image();
        assert!(avant.contains("autre.exe"));
        banc.allumer();
        assert_eq!(banc.visent_la_porte(), 2);
        rendre(&banc);
        assert_eq!(banc.image(), avant, "{nom}");
        // Il se rallume, et se rend encore.
        banc.allumer();
        assert!(banc.demander("--rendre").status.success());
        assert_eq!((banc.image(), &*banc.etat()), (avant, "eteint"), "{nom}");
    }
}

/// Ce qu'un autre logiciel a repris reste à lui.
#[test]
#[ignore = "écrit au registre, sous Software\\Recif-Essais, et lance pwsh"]
fn le_secours_ne_touche_que_la_porte() {
    let banc = Banc::nouveau();
    banc.allumer();
    let reprise = Valeur::nouvelle(r"Folder\shell\open\command", "");
    let autre = Brut::texte(r#""C:\autre.exe" "%1""#);
    banc.essai.0.ecrire(&reprise, &autre).unwrap();
    for pwsh in ["pwsh.exe", "powershell.exe"] {
        assert_eq!(banc.script(pwsh, "rendre-windows.ps1", &[]), Some(0));
        assert_eq!(banc.visent_la_porte(), 0);
        assert_eq!(banc.essai.0.lire(&reprise).unwrap(), Some(autre.clone()));
    }
}

/// Coupé en route, le secours a laissé une clé à moitié rendue ; relancé, il la finit. Un verbe refusé ne retient pas les
/// autres, et se dit.
#[test]
#[ignore = "écrit au registre, sous Software\\Recif-Essais, et lance pwsh"]
fn le_secours_finit_ce_qui_a_ete_coupe_et_passe_un_refus() {
    const VERBES: [&str; 2] = [
        r"Folder\shell\open\command",
        r"Folder\shell\explore\command",
    ];
    for pwsh in ["pwsh.exe", "powershell.exe"] {
        let banc = Banc::nouveau();
        let avant = banc.image();
        // Sans sa commande, une clé garde `DelegateExecute` et le témoin, puis le témoin seul.
        for restes in [1, 2] {
            banc.allumer();
            for verbe in VERBES {
                for nom in ["", "DelegateExecute"].iter().take(restes) {
                    let valeur = Valeur::nouvelle(verbe, nom);
                    banc.essai.0.supprimer(&valeur).unwrap();
                }
            }
            assert_eq!(banc.script(pwsh, "rendre-windows.ps1", &[]), Some(0));
            assert_eq!(banc.image(), avant, "{pwsh}, {restes}");
        }

        banc.allumer();
        banc.refuser(VERBES[0], true);
        let code = banc.script(pwsh, "rendre-windows.ps1", &[]);
        banc.refuser(VERBES[0], false);
        assert_eq!(code, Some(1), "{pwsh}");
        assert_eq!(banc.visent_la_porte(), 1, "{pwsh} : l'autre est rendu");
        assert_eq!(banc.script(pwsh, "rendre-windows.ps1", &[]), Some(0));
        assert_eq!(banc.image(), avant, "{pwsh}");
    }
}

/// Le secours retire les deux assistants du clic droit, éteint les trois réglages, et ne touche pas au voisin.
#[test]
#[ignore = "écrit au registre, sous Software\\Recif-Essais, et lance pwsh"]
fn le_secours_retire_les_assistants_et_win_e() {
    for pwsh in ["pwsh.exe", "powershell.exe"] {
        let banc = Banc::nouveau();
        let voisin = Valeur::nouvelle(r"Directory\shell\Autre\command", "");
        let sienne = Brut::texte("autre.exe");
        banc.essai.0.ecrire(&voisin, &sienne).unwrap();
        banc.installation(|i| i.installer(true));
        let posees = banc.image();
        assert!(posees.contains("Recif.ClaudeCode") && posees.contains("Recif.Codex"));
        let (code, dit) = banc.script_qui_dit(pwsh, "rendre-windows.ps1", &[]);
        assert_eq!(code, Some(0));
        assert!(dit.contains("Ctrl+virgule"), "{dit}");
        let image = banc.image();
        assert!(!image.contains(r"\shell\Recif."), "{image}");
        assert_eq!(banc.essai.0.lire(&voisin).unwrap(), Some(sienne));
        let lus = Reglages(&banc.essai.0).lire().unwrap();
        assert_eq!((lus.voulus, lus.win_e), (Assistants::AUCUN, false));
        assert_eq!(lus.au_clic_droit, Assistants::AUCUN);
        // Une installation qui suit respecte ce choix.
        banc.installation(|i| i.installer(true));
        assert!(!banc.image().contains(r"\shell\Recif."));
        banc.installation(|i| i.desinstaller(|| Ok(())));
        // Lancé après une désinstallation, il ne remet rien.
        let (code, dit) = banc.script_qui_dit(pwsh, "rendre-windows.ps1", &[]);
        assert_eq!(code, Some(0));
        assert!(!dit.contains("Ctrl+virgule"), "{dit}");
        assert_eq!(banc.essai.0.sous_cles("Reglages").unwrap(), None);
    }
}

/// `recif.exe` parti (un antivirus, l'utilisateur) : la désinstallation rend quand même Windows, avec la porte ou sans elle, et ne
/// se dit faite que si elle l'est.
#[test]
#[ignore = "écrit au registre, sous Software\\Recif-Essais, et lance pwsh"]
fn sans_recif_la_desinstallation_rend_windows() {
    const FAITE: &str = "et son journal sont";
    let run = Valeur::nouvelle("Run", "Recif");
    for sans_porte in [false, true] {
        let banc = Banc::nouveau();
        let avant = banc.image();
        banc.installation(|i| i.installer(true));
        banc.allumer();
        assert!(banc.essai.0.lire(&run).unwrap().is_some());
        fs::create_dir_all(banc.racine.join(r"Programs\Recif\compagnons")).unwrap();
        fs::create_dir_all(banc.racine.join(r"Recif\nuanceurs")).unwrap();
        if sans_porte {
            fs::remove_file(banc.porte().join("recif-porte.exe")).unwrap();
        } else {
            // Des clés refusées : rien de plus ne part, et cela se dit.
            let verbe = r"Folder\shell\open\command";
            banc.refuser(verbe, true);
            let (code, dit) = banc.script_qui_dit("pwsh.exe", "uninstall.ps1", &[]);
            banc.refuser(verbe, false);
            assert!(code != Some(0) && !dit.contains(FAITE), "{dit}");
            assert!(banc.porte().join("recif-porte.exe").is_file());
            assert!(banc.essai.0.lire(&run).unwrap().is_some());
        }
        for _ in 0..2 {
            let (code, dit) = banc.script_qui_dit("pwsh.exe", "uninstall.ps1", &[]);
            assert!(code == Some(0) && dit.contains(FAITE), "{dit}");
        }
        assert!(!banc.racine.join("Recif").exists());
        assert!(!banc.racine.join(r"Programs\Recif").exists());
        assert_eq!(fs::read_dir(banc.racine.join("menu")).unwrap().count(), 0);
        assert_eq!(banc.essai.0.sous_cles("Reglages").unwrap(), None);
        assert_eq!(banc.essai.0.lire(&run).unwrap(), None);
        if sans_porte {
            assert!(!banc.image().contains("ecif."), "{}", banc.image());
        } else {
            assert_eq!(banc.image(), avant);
        }
    }
}
