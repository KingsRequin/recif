use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};

use essais_par_regles::prelude::*;
use recif_core::distant::CheminDistant;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::CommandLineToArgvW;
use windows::core::PCWSTR;

use super::super::processus::ligne_de_commande;
use super::*;
use crate::liste::vers_wide;

const SSH: &str = r"C:\Windows\System32\OpenSSH\ssh.exe";

const PIEGES: [&str; 13] = [
    "l'été",
    "a;b",
    "a\\;b",
    "$(reboot)",
    "a\"b",
    "a\" & calc & \"",
    "%USERNAME%",
    "a\nreboot\n",
    "a\\",
    "-oProxyCommand=calc",
    "a b",
    "; new-tab calc",
    "\u{202E}\u{1b}]0;x\u{7}",
];

fn alias(texte: &str) -> Alias {
    Alias::new(texte).unwrap()
}

/// Ce que Windows fait d'une ligne de commande.
pub(in crate::ouvrir) fn decouper(ligne: &[u16]) -> Vec<OsString> {
    let ligne: Vec<u16> = ligne.iter().copied().chain([0]).collect();
    let mut nombre = 0;
    // SAFETY: une chaîne terminée par 0 ; la table rendue porte `nombre` chaînes, rendue une fois.
    unsafe {
        let table = CommandLineToArgvW(PCWSTR(ligne.as_ptr()), &mut nombre);
        let mots = std::slice::from_raw_parts(table, nombre as usize);
        let mots = mots.iter().map(|m| OsString::from_wide(m.as_wide()));
        let mots = mots.collect();
        LocalFree(Some(HLOCAL(table.cast())));
        mots
    }
}

fn developper(texte: &OsStr) -> OsString {
    let texte = vers_wide(texte);
    let mut place = vec![0; 1 << 16];
    // SAFETY: une chaîne terminée par 0, et une place dont la longueur est passée avec elle.
    let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(texte.as_ptr()), Some(&mut place)) };
    OsString::from_wide(&place[..n as usize - 1])
}

/// Ce que fait Windows Terminal 1.25 de ses arguments, d'après sa source : `_addCommandsForArg` coupe à chaque `;` sans `\`,
/// `AddArg` ôte ces `\`, `_getNewTerminalArgs` recolle les mots, entre guillemets s'ils portent une espace et sans rien
/// échapper, puis `ConptyConnection` développe les variables. Rend les mots que reçoit chaque programme lancé.
fn windows_terminal(arguments: &[OsString]) -> Vec<Vec<OsString>> {
    let mut commandes = vec![Vec::new()];
    for argument in arguments {
        let argument = argument.to_str().unwrap();
        let mut reste = String::new();
        for c in argument.chars() {
            if c != ';' {
                reste.push(c);
            } else if reste.ends_with('\\') {
                reste.pop();
                reste.push(';');
            } else {
                let avant = std::mem::take(&mut reste);
                if !avant.is_empty() {
                    commandes.last_mut().unwrap().push(avant);
                }
                commandes.push(Vec::new());
            }
        }
        commandes.last_mut().unwrap().push(reste);
    }
    let recoller = |mots: Vec<String>| {
        let mots = mots.iter().map(|mot| match mot.contains(' ') {
            true => format!("\"{mot}\""),
            false => mot.clone(),
        });
        let ligne = developper(mots.collect::<Vec<_>>().join(" ").as_ref());
        decouper(&ligne.encode_wide().collect::<Vec<_>>())
    };
    commandes.into_iter().map(recoller).collect()
}

/// Ce que reçoit `ssh.exe`, une fois la ligne passée par Windows, Windows Terminal, puis Windows encore.
#[track_caller]
fn recu_par_ssh(arguments: &[OsString]) -> Vec<OsString> {
    let ligne = ligne_de_commande(OsStr::new(r"C:\a b\wt.exe"), arguments).unwrap();
    let mut mots = decouper(&ligne[..ligne.len() - 1]);
    mots.remove(0);
    assert_eq!(mots, arguments);
    let mut lances = windows_terminal(&mots);
    assert_eq!(lances.len(), 1, "une seule commande");
    let mut lance = lances.remove(0);
    assert_eq!(lance[0], "--title");
    lance.drain(..2);
    lance
}

fn chez_alpha(quoi: &CommandeDeTerminal) -> Vec<OsString> {
    let arguments = arguments(Path::new(SSH), &alias("alpha"), quoi).unwrap();
    recu_par_ssh(&arguments)
}

const TETE: [&str; 6] = [SSH, "-t", "-o", "RemoteCommand=none", "--", "alpha"];

#[test]
fn chaque_ligne_au_signe_pres() {
    let connexion = arguments(
        Path::new(SSH),
        &alias("alpha"),
        &CommandeDeTerminal::Connexion,
    );
    let attendus = [&["--title", "alpha"], &TETE[..]].concat();
    assert_eq!(connexion.unwrap(), attendus);
    assert_eq!(chez_alpha(&CommandeDeTerminal::Connexion), TETE);
}

#[track_caller]
fn la_commande_arrive_intacte(dossier: &CheminDistant) {
    for quoi in [
        CommandeDeTerminal::Shell(dossier.clone()),
        CommandeDeTerminal::Claude(dossier.clone()),
        CommandeDeTerminal::Codex(dossier.clone()),
    ] {
        let recu = chez_alpha(&quoi);
        assert_eq!(recu[..6], TETE);
        assert_eq!(recu[6..], [OsString::from(quoi.ligne().unwrap())]);
    }
}

#[test]
fn un_dossier_piege_ne_change_rien_a_la_commande() {
    for piege in PIEGES {
        la_commande_arrive_intacte(&CheminDistant::new(format!("/srv/{piege}")).unwrap());
    }
}

/// Un argument quelconque arrive tel quel, ou ne part pas : la liste des commandes grandira.
#[track_caller]
fn intact_ou_refuse(texte: &str) -> bool {
    let Ok(echappe) = traverser(texte.into()) else {
        return false;
    };
    let arguments = ["--title".into(), "x".into(), SSH.into(), echappe];
    assert_eq!(recu_par_ssh(&arguments), [SSH, texte], "{texte:?}");
    true
}

#[test]
fn ce_que_windows_terminal_perdrait_ne_part_pas() {
    for part in [
        "a;b",
        ";",
        "a b;c d",
        r"a\;b",
        "l'été",
        "$(x) | y && z",
        r"C:\a",
    ] {
        assert!(intact_ou_refuse(part), "{part:?}");
    }
    for refuse in ["a\"b", "%USERNAME%", "%", "", r"a b\", "a\tb", "a\nb"] {
        assert!(!intact_ou_refuse(refuse), "{refuse:?}");
    }
}

/// Ce qui serait lu comme une option n'est pas un alias, et ce qui n'arriverait pas tel quel ne part pas.
#[test]
fn un_alias_ne_devient_jamais_une_option() {
    for texte in ["-oProxyCommand=calc", "--", "-", "a b", "a;b", "a\"b", ""] {
        assert!(Alias::new(texte).is_none(), "{texte:?}");
    }
    let quoi = CommandeDeTerminal::Connexion;
    for texte in ["a-t", "a=b", "moi+x", "%USERNAME%", "a%b"] {
        let Ok(arguments) = arguments(Path::new(SSH), &alias(texte), &quoi) else {
            assert!(texte.contains('%'), "{texte}");
            continue;
        };
        let recu = recu_par_ssh(&arguments);
        assert_eq!(recu[..5], TETE[..5]);
        assert_eq!(recu[5..], [texte]);
    }
}

#[test]
fn une_commande_trop_longue_ne_part_pas() {
    let dossier = |segments: usize| CheminDistant::new("/aaaaaaaaa".repeat(segments)).unwrap();
    la_commande_arrive_intacte(&dossier(400));
    let quoi = CommandeDeTerminal::Shell(dossier(4000));
    assert!(arguments(Path::new(SSH), &alias("alpha"), &quoi).is_err());
}

proptest! {
    #![proptest_config(reglages(500))]

    #[test]
    fn un_argument_quelconque_arrive_intact_ou_ne_part_pas(
        texte in prop_oneof!["[a;\\\\\" %é\\t]{0,12}", "\\PC{0,20}"],
    ) {
        intact_ou_refuse(&texte);
    }

    #[test]
    fn tout_dossier_laisse_la_commande_intacte(
        nom in prop::collection::vec(1..=255_u8, 1..40),
    ) {
        if let Some(dossier) = CheminDistant::new([b"/", &nom[..]].concat()) {
            la_commande_arrive_intacte(&dossier);
        }
    }
}
