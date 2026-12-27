//! Lancer un programme comme l'explorateur de Windows : avec l'environnement actuel de
//! l'utilisateur, sans rien lui léguer de Récif.
//!
//! Récif démarre avec la session et tourne des jours : son environnement, PATH compris, est
//! figé depuis son démarrage, et un outil installé ensuite y serait introuvable. Chaque
//! lancement bâtit donc l'environnement de l'utilisateur à neuf (`CreateEnvironmentBlock`), y
//! cherche le programme, et le lui donne (R170). Le processus naît par `CreateProcessW`, sans
//! aucune poignée héritée (R171).

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::{env, ptr};

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::erreurs::erreur_io;
use crate::incidents::signaler;
use crate::jeton::Jeton;
use crate::liste::{attributs_du_chemin, vers_wide};

/// L'environnement d'un programme lancé : celui de l'utilisateur à cet instant, comme
/// l'explorateur le donne aux siens ; à défaut (bloc refusé par Windows), celui de Récif.
pub(super) struct Environnement {
    /// Le bloc de l'utilisateur, recopié (`NOM=valeur`, chacune terminée par 0, puis un 0) ;
    /// `None` : celui de Récif.
    bloc: Option<Vec<u16>>,
}

impl Environnement {
    /// L'environnement de l'utilisateur, bâti maintenant pour un lancement vers `cible`. S'il ne
    /// peut pas l'être, celui de Récif, et le journal le dit, sans la cible : elle peut venir de l'historique.
    pub(super) fn actuel() -> Self {
        match bloc_de_l_utilisateur() {
            Ok(bloc) => Self { bloc: Some(bloc) },
            Err(e) => {
                signaler(format_args!(
                    "Lancement : environnement de l'utilisateur impossible à bâtir ({e}) ; le \
                     programme reçoit celui de Récif, figé depuis son démarrage"
                ));
                Self { bloc: None }
            }
        }
    }

    /// Le PATH de cet environnement, où chercher les programmes.
    pub(super) fn path(&self) -> Option<OsString> {
        match &self.bloc {
            Some(bloc) => variable_du_bloc(bloc, "Path"),
            None => env::var_os("PATH"),
        }
    }
}

/// Bâtit le bloc d'environnement de l'utilisateur de Récif, sans rien reprendre du sien
/// (`bInherit` à faux : les variables système, puis celles de l'utilisateur, lues à l'instant),
/// et le recopie avant de le rendre à Windows.
pub(super) fn bloc_de_l_utilisateur() -> io::Result<Vec<u16>> {
    let jeton = Jeton::du_processus(TOKEN_QUERY | TOKEN_DUPLICATE).map_err(erreur_io)?;
    let mut bloc: *mut c_void = ptr::null_mut();
    // SAFETY: `bloc` reçoit un bloc alloué par Windows, rendu par `DestroyEnvironmentBlock`
    // ci-dessous ; le jeton primaire a TOKEN_QUERY et TOKEN_DUPLICATE, comme demandé.
    unsafe { CreateEnvironmentBlock(&mut bloc, Some(jeton.0), false) }.map_err(erreur_io)?;
    // SAFETY: bloc rendu à l'instant par Windows : une suite de chaînes UTF-16 terminées par 0,
    // close par une chaîne vide.
    let unites = unsafe { recopier_le_bloc(bloc.cast::<u16>()) };
    // SAFETY: le bloc vient de `CreateEnvironmentBlock` et n'est plus lu après.
    if let Err(e) = unsafe { DestroyEnvironmentBlock(bloc) } {
        signaler(format_args!(
            "Bloc d'environnement non rendu à Windows : {e}"
        ));
    }
    Ok(unites)
}

/// Recopie le bloc d'environnement qui commence à `debut`, jusqu'à sa chaîne vide finale
/// comprise (deux 0 de suite).
///
/// # Safety
/// `debut` désigne un bloc d'environnement valide, lisible jusqu'à ses deux 0 finaux.
unsafe fn recopier_le_bloc(debut: *const u16) -> Vec<u16> {
    let mut longueur = 0;
    // SAFETY: le bloc est lisible jusqu'à ses deux 0 finaux, que la boucle ne dépasse pas.
    while unsafe { (*debut.add(longueur), *debut.add(longueur + 1)) } != (0, 0) {
        longueur += 1;
    }
    // SAFETY: les `longueur + 2` unités viennent d'être lues une à une.
    unsafe { std::slice::from_raw_parts(debut, longueur + 2) }.to_vec()
}

/// Les variables d'un bloc d'environnement, dans l'ordre : chaque `NOM=valeur` jusqu'à la
/// chaîne vide qui le clôt. Le nom s'arrête au premier « = » après son premier caractère (un nom
/// caché comme `=C:` commence par « = ») ; une chaîne sans « = » n'est pas une variable.
pub(super) fn decouper_le_bloc(bloc: &[u16]) -> Vec<(OsString, OsString)> {
    const EGAL: u16 = b'=' as u16;
    bloc.split(|&u| u == 0)
        .take_while(|chaine| !chaine.is_empty())
        .filter_map(|chaine| {
            let egal = 1 + chaine.get(1..)?.iter().position(|&u| u == EGAL)?;
            Some((
                OsString::from_wide(&chaine[..egal]),
                OsString::from_wide(&chaine[egal + 1..]),
            ))
        })
        .collect()
}

/// La valeur de la variable `nom` du bloc, le nom comparé sans casse comme sous Windows.
pub(super) fn variable_du_bloc(bloc: &[u16], nom: &str) -> Option<OsString> {
    decouper_le_bloc(bloc)
        .into_iter()
        .find(|(n, _)| meme_nom(n, nom))
        .map(|(_, valeur)| valeur)
}

/// Vrai si deux noms de variables sont les mêmes, sans casse.
pub(super) fn meme_nom(nom: &OsStr, autre: &str) -> bool {
    nom.to_string_lossy().to_lowercase() == autre.to_lowercase()
}

/// Le premier fichier `nom` des dossiers de `path`, dans l'ordre, comme Windows chercherait la
/// commande (voir [`candidats`]).
pub(super) fn trouver_dans(path: &OsStr, nom: &str) -> Option<PathBuf> {
    candidats(path, nom).next()
}

/// Chaque fichier `nom` des dossiers de `path`, dans l'ordre. Les dossiers vides ou relatifs
/// ne comptent pas : ils dépendraient du dossier courant. Un alias d'exécution (`wt.exe` de
/// Windows Terminal, un point d'analyse) compte pour un fichier : ses attributs se lisent sans
/// l'ouvrir.
pub(super) fn candidats<'a>(path: &'a OsStr, nom: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    env::split_paths(path)
        .filter(|dossier| dossier.is_absolute())
        .map(move |dossier| dossier.join(nom))
        .filter(|candidat| est_un_fichier(candidat))
}

/// Vrai si `chemin` existe et n'est pas un dossier.
pub(super) fn est_un_fichier(chemin: &Path) -> bool {
    attributs_du_chemin(chemin.as_os_str())
        .is_some_and(|attributs| attributs & FILE_ATTRIBUTE_DIRECTORY.0 == 0)
}

/// Lance `programme` (son chemin complet) avec `arguments`, dans le dossier de travail
/// `dossier` et l'environnement `environnement`. Rien n'est hérité de Récif : aucune poignée,
/// ni son dossier courant. Le programme garde sa fenêtre (pas de `CREATE_NO_WINDOW`) ; Récif ne
/// l'attend pas et lâche aussitôt ses poignées. Un dossier de travail au-delà de MAX_PATH passe
/// en noms courts quand le volume en garde, comme le chemin donné au shell : un dossier courant
/// trop long peut être refusé à un programme qui ne les accepte pas. En essai, le garde-fou des
/// lancements panique juste avant `CreateProcessW`.
pub(super) fn creer(
    programme: &Path,
    arguments: &[OsString],
    dossier: &Path,
    environnement: &Environnement,
) -> io::Result<()> {
    super::refuser_un_nom_change(programme)?;
    super::refuser_un_nom_change(dossier)?;
    let application = vers_wide(programme.as_os_str());
    let mut ligne = ligne_de_commande(programme.as_os_str(), arguments)?;
    let dossier = vers_wide(&super::chemin_pour_le_shell(dossier));
    let demarrage = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut processus = PROCESS_INFORMATION::default();
    let bloc = environnement
        .bloc
        .as_ref()
        .map(|bloc| bloc.as_ptr().cast::<c_void>());
    #[cfg(any(test, feature = "garde-essais"))]
    super::garde_des_lancements(programme.display());
    // SAFETY: chaînes terminées par 0, vivantes pendant l'appel ; `ligne` est modifiable comme
    // CreateProcessW l'exige ; le bloc est un bloc UTF-16 complet (CREATE_UNICODE_ENVIRONMENT) ;
    // `processus` reçoit deux poignées à nous, fermées ci-dessous.
    unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(ligne.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT,
            bloc,
            PCWSTR(dossier.as_ptr()),
            &demarrage,
            &mut processus,
        )
    }
    .map_err(erreur_io)?;
    // SAFETY: poignées rendues par CreateProcessW, fermées une seule fois ; le programme vit
    // sans elles.
    unsafe {
        let _ = CloseHandle(processus.hThread);
        let _ = CloseHandle(processus.hProcess);
    }
    Ok(())
}

/// La ligne de commande de `programme` et de ses `arguments`, terminée par 0, citée selon les
/// règles de la bibliothèque C de Microsoft, comme `std::process::Command` la bâtit (le dossier
/// n'est jamais collé tel quel dans une chaîne) : le programme toujours entre guillemets, un
/// argument seulement s'il est vide ou contient une espace ou une tabulation ; les « \ » qui
/// précèdent un « " » sont doublés et le « " » échappé ; ceux qui finissent un argument cité
/// sont doublés (« "D:\Mes dossiers\\" »). Un 0 dans un argument est refusé.
pub(crate) fn ligne_de_commande(programme: &OsStr, arguments: &[OsString]) -> io::Result<Vec<u16>> {
    // Un chemin de programme ne contient jamais de « " » : rien à y échapper.
    let mut ligne = vec![GUILLEMET];
    ligne.extend(sans_zero(programme)?);
    ligne.push(GUILLEMET);
    if !arguments.is_empty() {
        ligne.push(ESPACE);
    }
    ligne.extend(ligne_des_arguments(arguments)?);
    Ok(ligne)
}

const GUILLEMET: u16 = b'"' as u16;
const ESPACE: u16 = b' ' as u16;

fn sans_zero(texte: &OsStr) -> io::Result<Vec<u16>> {
    let unites: Vec<u16> = texte.encode_wide().collect();
    if unites.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "un argument du programme contient un caractère nul",
        ));
    }
    Ok(unites)
}

/// Les seuls arguments de [`ligne_de_commande`], sans le programme, terminés par 0.
pub(super) fn ligne_des_arguments(arguments: &[OsString]) -> io::Result<Vec<u16>> {
    const BARRE: u16 = b'\\' as u16;
    const TABULATION: u16 = b'\t' as u16;
    let mut ligne = Vec::new();
    for (rang, argument) in arguments.iter().enumerate() {
        let unites = sans_zero(argument)?;
        if rang > 0 {
            ligne.push(ESPACE);
        }
        let citer = unites.is_empty() || unites.contains(&ESPACE) || unites.contains(&TABULATION);
        if citer {
            ligne.push(GUILLEMET);
        }
        let mut barres = 0;
        for unite in unites {
            if unite == BARRE {
                barres += 1;
            } else {
                if unite == GUILLEMET {
                    // n barres devant un « " » en deviennent 2n + 1.
                    ligne.extend(std::iter::repeat_n(BARRE, barres + 1));
                }
                barres = 0;
            }
            ligne.push(unite);
        }
        if citer {
            // n barres devant le « " » final en deviennent 2n.
            ligne.extend(std::iter::repeat_n(BARRE, barres));
            ligne.push(GUILLEMET);
        }
    }
    ligne.push(0);
    Ok(ligne)
}

#[cfg(test)]
mod tests {
    use super::super::GARDE_FOU_DES_LANCEMENTS;
    use super::*;
    use crate::incidents::message_de_panique;

    fn unites(texte: &str) -> Vec<u16> {
        texte.encode_utf16().collect()
    }

    #[test]
    fn bloc_decoupe_en_variables() {
        // `=C:` est un nom caché qui commence par « = » ; « SANS_EGAL » n'est pas une variable ;
        // la chaîne vide clôt le bloc, ce qui la suit n'en fait pas partie.
        let mut bloc = Vec::new();
        for chaine in [
            "=C:=C:\\Users",
            "Path=C:\\Windows;C:\\outils",
            "SANS_EGAL",
            "VIDE=",
            "EGAL=a=b",
            "",
            "APRES=non",
        ] {
            bloc.extend(unites(chaine));
            bloc.push(0);
        }
        bloc.push(0);
        let variables: Vec<(String, String)> = decouper_le_bloc(&bloc)
            .into_iter()
            .map(|(n, v)| (n.into_string().unwrap(), v.into_string().unwrap()))
            .collect();
        let attendu = [
            ("=C:", "C:\\Users"),
            ("Path", "C:\\Windows;C:\\outils"),
            ("VIDE", ""),
            ("EGAL", "a=b"),
        ]
        .map(|(n, v)| (n.to_owned(), v.to_owned()));
        assert_eq!(variables, attendu);
        assert_eq!(
            variable_du_bloc(&bloc, "PATH").as_deref(),
            Some(OsStr::new("C:\\Windows;C:\\outils"))
        );
        assert_eq!(variable_du_bloc(&bloc, "APRES"), None);
        // Un nom hors Unicode garde ses unités dans la valeur.
        let casse = [unites("X="), vec![0xD800], vec![0, 0]].concat();
        assert_eq!(
            variable_du_bloc(&casse, "x"),
            Some(OsString::from_wide(&[0xD800]))
        );
    }

    #[test]
    fn le_bloc_de_l_utilisateur_porte_path_et_systemroot() {
        // Bâti par Windows à l'instant ; rien n'est lancé.
        let bloc = bloc_de_l_utilisateur().expect("bloc de l'utilisateur");
        assert_eq!(bloc[bloc.len() - 2..], [0, 0], "clos par deux 0");
        let noms: Vec<OsString> = decouper_le_bloc(&bloc)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        for cherche in ["Path", "SystemRoot"] {
            assert!(
                noms.iter().any(|n| meme_nom(n, cherche)),
                "{cherche} absent de {noms:?}"
            );
        }
        assert!(Environnement { bloc: Some(bloc) }.path().is_some());
    }

    #[test]
    fn le_garde_fou_arrete_creer() {
        // Un programme absent : même si le garde-fou manquait, rien ne partirait. Il panique
        // avant CreateProcessW.
        let racine = tempfile::tempdir().unwrap();
        let absent = racine.path().join("absent.exe");
        let panique = std::panic::catch_unwind(|| {
            creer(&absent, &[], racine.path(), &Environnement { bloc: None })
        })
        .expect_err("le garde-fou panique");
        let message = message_de_panique(&*panique);
        assert!(
            message.starts_with(GARDE_FOU_DES_LANCEMENTS) && message.contains("absent.exe"),
            "{message}"
        );
    }

    #[test]
    fn programme_cherche_dans_le_path() {
        let racine = tempfile::tempdir().unwrap();
        let premier = racine.path().join("premier");
        let second = racine.path().join("second outil");
        std::fs::create_dir_all(premier.join("wt.exe")).unwrap(); // un dossier : ne compte pas
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(second.join("wt.exe"), "").unwrap();
        // Un dossier relatif (« . ») et une entrée vide ne comptent pas ; une entrée entre
        // guillemets, oui.
        let mut path = OsString::from(".;;");
        path.push(premier.as_os_str());
        path.push(";\"");
        path.push(second.as_os_str());
        path.push("\"");
        assert_eq!(trouver_dans(&path, "wt.exe"), Some(second.join("wt.exe")));
        assert_eq!(trouver_dans(&path, "absent.exe"), None);
        assert_eq!(trouver_dans(OsStr::new(""), "wt.exe"), None);
    }

    #[test]
    fn les_arguments_seuls_sont_ceux_de_la_ligne() {
        let ligne = |arguments: &[&str]| {
            let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
            String::from_utf16(&ligne_des_arguments(&arguments).unwrap()).unwrap()
        };
        assert_eq!(ligne(&[]), "\0");
        assert_eq!(ligne(&["/jeu=12"]), "/jeu=12\0");
        assert_eq!(
            ligne(&["-d", r"D:\Un jeu\", ""]),
            "-d \"D:\\Un jeu\\\\\" \"\"\0"
        );
    }

    #[test]
    fn ligne_citee_comme_par_command() {
        let ligne = |programme: &str, arguments: &[&str]| {
            let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
            String::from_utf16(&ligne_de_commande(OsStr::new(programme), &arguments).unwrap())
                .unwrap()
        };
        assert_eq!(
            ligne(
                r"C:\Users\Essai\AppData\Local\Microsoft\WindowsApps\wt.exe",
                &["-d", r"D:\Mes dossiers\", "claude"]
            ),
            "\"C:\\Users\\Essai\\AppData\\Local\\Microsoft\\WindowsApps\\wt.exe\" -d \
             \"D:\\Mes dossiers\\\\\" claude\0"
        );
        // Sans espace, rien n'est cité ; la racine d'un disque reste telle quelle.
        assert_eq!(
            ligne(r"C:\a.exe", &[r"D:\", r"E:\a\;b"]),
            "\"C:\\a.exe\" D:\\ E:\\a\\;b\0"
        );
        // Vide, tabulation, guillemets et barres qui les précèdent.
        assert_eq!(
            ligne(r"C:\a.exe", &["", "a\tb", r#"a"b"#, r#"a\"b"#, r"a\\b"]),
            "\"C:\\a.exe\" \"\" \"a\tb\" a\\\"b a\\\\\\\"b a\\\\b\0"
        );
        // Un nom hors Unicode garde ses unités.
        let casse = OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        let rendue = ligne_de_commande(OsStr::new(r"C:\a.exe"), &[casse]).unwrap();
        assert_eq!(rendue[rendue.len() - 3..], [u16::from(b'a'), 0xD800, 0]);
        // Un 0 est refusé.
        let nul = OsString::from_wide(&[u16::from(b'a'), 0, u16::from(b'b')]);
        assert_eq!(
            ligne_de_commande(OsStr::new(r"C:\a.exe"), &[nul])
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
