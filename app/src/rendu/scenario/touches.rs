//! Les noms des touches d'un scénario.

use slint::platform::Key;

/// Le texte que Slint donne à la touche `nom` : une lettre, un chiffre ou une virgule, seuls, tels quels, sinon
/// le texte de la [`Key`] nommée (« Menu » : U+F735, « Suppr » : U+007F). `None` pour un nom
/// inconnu.
pub(super) fn texte_de_touche(nom: &str) -> Option<char> {
    let mut caracteres = nom.chars();
    if let (Some(c), None) = (caracteres.next(), caracteres.next())
        && (c.is_alphanumeric() || c == ',')
    {
        return Some(c);
    }
    let fonctions = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ];
    if let Some(n) = nom.strip_prefix('F').and_then(|n| n.parse::<usize>().ok())
        && (1..=fonctions.len()).contains(&n)
        && nom == format!("F{n}")
    {
        return Some(fonctions[n - 1].into());
    }
    let touche = match nom {
        "Entree" => Key::Return,
        "Echap" => Key::Escape,
        "Tab" => Key::Tab,
        "Espace" => Key::Space,
        "Retour" => Key::Backspace,
        "Suppr" => Key::Delete,
        "Haut" => Key::UpArrow,
        "Bas" => Key::DownArrow,
        "Gauche" => Key::LeftArrow,
        "Droite" => Key::RightArrow,
        "Debut" => Key::Home,
        "Fin" => Key::End,
        "PagePrec" => Key::PageUp,
        "PageSuiv" => Key::PageDown,
        "Menu" => Key::Menu,
        _ => return None,
    };
    Some(touche.into())
}
