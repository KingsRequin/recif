//! La syntaxe de PowerShell (R384). Celle de `two-face` demande Oniguruma, une bibliothèque en C
//! que R271 écarte : sans elle, `two-face` n'en a pas. Celle-ci, propre à Récif, dit l'essentiel :
//! commentaires, chaînes, mots-clés, fonctions, commandes, types, attributs et nombres.

use std::collections::HashMap;

use serde_json::json;
use syntect::parsing::syntax_definition::{
    Context, ContextReference, MatchOperation, MatchPattern, Pattern, SyntaxDefinition,
};
use syntect::parsing::{ParseScopeError, Scope, SyntaxSet, SyntaxSetBuilder};

pub(super) const NOM: &str = "PowerShell";
const EXTENSIONS: [&str; 3] = ["ps1", "psm1", "psd1"];
const PORTEE: &str = "source.powershell";

/// Ce que fait un motif du contexte où l'on est.
enum Suite {
    Reste,
    Entre(&'static str),
    Sort,
}

/// Une expression, la portée de ce qu'elle trouve, et la suite.
type Motif = (&'static str, &'static str, Suite);

/// Le code, hors des chaînes et des commentaires : le premier motif qui convient l'emporte.
const CODE: &[Motif] = &[
    (r"<#", "comment.block", Suite::Entre("commentaire")),
    (r"(?<![\w`$])#.*", "comment.line", Suite::Reste),
    (r#"@"\s*$"#, "string.quoted", Suite::Entre("bloc")),
    (r"@'\s*$", "string.quoted", Suite::Entre("bloc_brut")),
    (r#"""#, "string.quoted", Suite::Entre("chaine")),
    (r"'", "string.quoted", Suite::Entre("chaine_brute")),
    (
        r"(?i)\$(?:true|false|null)\b",
        "constant.language",
        Suite::Reste,
    ),
    (
        r"\$(?:\{[^}]*\}|[\w:]+|[$?^])",
        "variable.other",
        Suite::Reste,
    ),
    (
        r"(?i)(?<=\[)[a-z][\w.]*(?=\()",
        "meta.attribute",
        Suite::Reste,
    ),
    (
        r"(?i)(?<=\[)[a-z][\w.]*(?=(?:\[[\w.,]*\])?\])",
        "support.type",
        Suite::Reste,
    ),
    (
        r"(?i)(?<=\bfunction )[\w:-]+|(?<=\bfilter )[\w:-]+",
        "entity.name.function",
        Suite::Reste,
    ),
    (
        r"(?i)(?<![\w.$-])(?:begin|break|catch|class|continue|data|do|dynamicparam|else|elseif|end|enum|exit|filter|finally|for|foreach|function|hidden|if|in|param|process|return|static|switch|throw|trap|try|until|using|while)(?![\w-])",
        "keyword.control",
        Suite::Reste,
    ),
    (
        r"(?i)(?<![\w-])-(?:not|and|or|xor|band|bor|bnot|bxor|shl|shr|is|isnot|as|f|join|[ci]?(?:eq|ne|gt|ge|lt|le|like|notlike|match|notmatch|contains|notcontains|in|notin|replace|split))(?![\w-])",
        "keyword.operator",
        Suite::Reste,
    ),
    // Une commande : « Get-ChildItem ».
    (
        r"(?i)(?<![\w.$-])[a-z]+-[a-z]\w*",
        "support.function",
        Suite::Reste,
    ),
    (
        r"(?i)(?<![\w.-])(?:0x[0-9a-f]+|\d+(?:\.\d+)?)(?:kb|mb|gb|tb|pb)?\b",
        "constant.numeric",
        Suite::Reste,
    ),
    // Un nom d'un seul tenant : ses chiffres et ses tirets ne sont pas relus.
    (r"[\w-]+", "source.powershell", Suite::Reste),
];

const COMMENTAIRE: &[Motif] = &[(r"#>", "comment.block", Suite::Sort)];
const CHAINE: &[Motif] = &[
    (r#"`.|"""#, "constant.character.escape", Suite::Reste),
    (r#"""#, "string.quoted", Suite::Sort),
];
const CHAINE_BRUTE: &[Motif] = &[
    (r"''", "constant.character.escape", Suite::Reste),
    (r"'", "string.quoted", Suite::Sort),
];
const BLOC: &[Motif] = &[
    (r#"^"@"#, "string.quoted", Suite::Sort),
    (r"`.", "constant.character.escape", Suite::Reste),
];
const BLOC_BRUT: &[Motif] = &[(r"^'@", "string.quoted", Suite::Sort)];

/// Les contextes : leur nom, la portée de tout ce qu'ils contiennent, leurs motifs.
const CONTEXTES: [(&str, Option<&str>, &[Motif]); 6] = [
    ("main", None, CODE),
    ("commentaire", Some("comment.block"), COMMENTAIRE),
    ("chaine", Some("string.quoted"), CHAINE),
    ("chaine_brute", Some("string.quoted"), CHAINE_BRUTE),
    ("bloc", Some("string.quoted"), BLOC),
    ("bloc_brut", Some("string.quoted"), BLOC_BRUT),
];

/// Un jeu d'une seule syntaxe, à part de celles de bat : l'ajouter aux leurs les relierait toutes
/// de nouveau.
pub(super) fn syntaxes() -> SyntaxSet {
    let mut jeu = SyntaxSetBuilder::new();
    // Les portées et les noms de ce fichier sont fixes : un essai les construit.
    if let Ok(definition) = definition() {
        jeu.add(definition);
    }
    jeu.build()
}

fn definition() -> Result<SyntaxDefinition, ParseScopeError> {
    let racine = Scope::new(PORTEE)?;
    let mut contextes = HashMap::new();
    for (nom, dedans, motifs) in CONTEXTES {
        let mut contexte = Context::new(true);
        contexte.meta_content_scope = vec![match dedans {
            Some(portee) => Scope::new(portee)?,
            None => racine,
        }];
        for (expression, portee, suite) in motifs {
            let operation = match suite {
                Suite::Reste => MatchOperation::None,
                Suite::Entre(vers) => MatchOperation::Push(vers_le_contexte(vers)),
                Suite::Sort => MatchOperation::Pop,
            };
            contexte.patterns.push(Pattern::Match(MatchPattern::new(
                false,
                (*expression).to_owned(),
                vec![Scope::new(portee)?],
                None,
                operation,
                None,
            )));
        }
        contextes.insert(nom.to_owned(), contexte);
    }
    // Les deux contextes que `syntect` attend au départ de toute syntaxe.
    let mut depart = Context::new(true);
    depart.meta_content_scope = vec![racine];
    depart.patterns.push(Pattern::Match(MatchPattern::new(
        false,
        String::new(),
        Vec::new(),
        None,
        MatchOperation::Push(vers_le_contexte("main")),
        None,
    )));
    contextes.insert("__start".to_owned(), depart);
    Ok(SyntaxDefinition {
        name: NOM.to_owned(),
        file_extensions: EXTENSIONS.map(str::to_owned).to_vec(),
        scope: racine,
        first_line_match: None,
        hidden: false,
        variables: HashMap::new(),
        contexts: contextes,
    })
}

/// Le renvoi au contexte `nom`. `syntect` n'en laisse construire un qu'en le lisant.
fn vers_le_contexte(nom: &str) -> Vec<ContextReference> {
    serde_json::from_value(json!([{ "Named": nom }])).unwrap_or_default()
}
