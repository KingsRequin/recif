//! Un chemin tapé dans la barre d'adresse.

/// Remplace chaque `%VAR%` connu du rappel ; les inconnus restent tels quels.
fn developper(texte: &str, variable: &dyn Fn(&str) -> Option<String>) -> String {
    let mut sortie = String::new();
    let mut reste = texte;
    while let Some(debut) = reste.find('%') {
        sortie.push_str(&reste[..debut]);
        let apres = &reste[debut + 1..];
        match apres.find('%') {
            Some(fin) => match variable(&apres[..fin]) {
                Some(valeur) if fin > 0 => {
                    sortie.push_str(&valeur);
                    reste = &apres[fin + 1..];
                }
                _ => {
                    sortie.push('%');
                    reste = apres;
                }
            },
            None => {
                sortie.push('%');
                reste = apres;
            }
        }
    }
    sortie.push_str(reste);
    sortie
}

/// Nettoie ce que l'utilisateur a tapé dans la barre d'adresse : guillemets, `/`, variables,
/// lettre du disque en majuscule (aussi après `\\?\`), et plus de `\` final, sauf celui d'une
/// racine (`C:\`, `\\?\C:\`, `\`) ou du début d'un partage (`\\`).
pub fn normaliser_saisie(texte: &str, variable: &dyn Fn(&str) -> Option<String>) -> String {
    let sans_guillemets: String = texte.trim().chars().filter(|&c| c != '"').collect();
    let chemin = developper(&sans_guillemets.trim().replace('/', r"\"), variable);
    let (prefixe, mut reste) = match chemin.strip_prefix(r"\\?\") {
        Some(reste) => (r"\\?\", reste.to_string()),
        None => ("", chemin),
    };
    let mut c = reste.chars();
    let lettre = match (c.next(), c.next()) {
        (Some(l), Some(':')) if l.is_ascii_alphabetic() => Some(l),
        _ => None,
    };
    // Ce que la barre finale ne peut pas quitter : la racine d'un disque, `\\` d'un partage.
    let racine = if let Some(l) = lettre {
        reste.replace_range(..1, &l.to_ascii_uppercase().to_string());
        // Une lettre seule désigne la racine du disque.
        if reste.len() == 2 {
            reste.push('\\');
        }
        3
    } else if prefixe.is_empty() && reste.starts_with(r"\\") {
        2
    } else if prefixe.is_empty() && reste.starts_with('\\') {
        1
    } else {
        0
    };
    while reste.len() > racine && reste.ends_with('\\') {
        reste.pop();
    }
    format!("{prefixe}{reste}")
}
