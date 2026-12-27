//! Ce que dit le HTML d'un Markdown, que l'aperçu ne met pas en page.

/// Ce que dit un bloc de HTML, sans ses balises, ses commentaires ni ses scripts.
pub(super) fn texte(html: &str) -> String {
    let mut texte = String::new();
    let mut reste = html;
    while let Some(debut) = reste.find('<') {
        texte.push_str(&reste[..debut]);
        // Une balise sépare ce qu'elle entoure.
        texte.push(' ');
        reste = &reste[debut..];
        // Un script ou un style s'en va jusqu'à sa balise fermante, quelle que soit sa casse.
        if let Some((_, ferme)) = [("<script", "</script"), ("<style", "</style")]
            .iter()
            .find(|(ouvre, _)| {
                chercher(&reste[..reste.floor_char_boundary(ouvre.len())], ouvre).is_some()
            })
        {
            reste = chercher(reste, ferme).map_or("", |i| &reste[i..]);
        }
        let fin = if reste.starts_with("<!--") {
            "-->"
        } else {
            ">"
        };
        reste = reste.find(fin).map_or("", |i| &reste[i + fin.len()..]);
    }
    texte.push_str(reste);
    for (entite, signe) in [
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&amp;", "&"),
    ] {
        if texte.contains(entite) {
            texte = texte.replace(entite, signe);
        }
    }
    texte
}

/// Où commence `mot`, en ASCII, dans `texte`, majuscules et minuscules confondues.
fn chercher(texte: &str, mot: &str) -> Option<usize> {
    texte
        .as_bytes()
        .windows(mot.len())
        .position(|ici| ici.eq_ignore_ascii_case(mot.as_bytes()))
}

/// Le nom de `balise`, en minuscules : « br » pour `<br>`, `<BR />`, « sup » pour `</sup>`.
pub(super) fn nom_de_balise(balise: &str) -> String {
    let nom = balise.trim_start_matches(['<', '/']);
    let fin = nom.find(|c: char| !c.is_ascii_alphanumeric());
    nom[..fin.unwrap_or(nom.len())].to_ascii_lowercase()
}

/// `texte`, ses chiffres en exposant : « 10<sup>2</sup> » se lirait « 102 ».
pub(super) fn en_exposant(texte: &str) -> String {
    let exposants = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    texte
        .chars()
        .map(|c| c.to_digit(10).map_or(c, |n| exposants[n as usize]))
        .collect()
}
