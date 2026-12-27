//! Les licences de tout ce que Récif contient, prêtes à se lire (`liaison::boites::licences`) : le texte Markdown sans ses
//! signes, coupé en lignes d'une chasse fixe. Plus de douze mille lignes : une seule chaîne, et où chacune y est.

use std::ops::Range;

/// `LICENCES-TIERCES.md`, à la racine du dépôt. Sans lui, la rubrique « À propos » ne propose pas de le lire.
pub const TEXTE: Option<&str> = Some(include_str!("../../LICENCES-TIERCES.md"));

const _: () = assert!(
    !recif_pose::PUBLIE || TEXTE.is_some(),
    "RECIF_PUBLIE sans le texte des licences : voir app/src/licences.rs"
);

const SEPARATEUR: &str = " · ";

#[derive(Clone, Copy)]
struct Ligne {
    debut: u32,
    fin: u32,
    titre: bool,
}

pub struct Lisible {
    colonnes: usize,
    texte: String,
    lignes: Vec<Ligne>,
}

impl Lisible {
    /// `markdown`, en lignes de `colonnes` signes au plus. Les textes cités gardent leurs lignes ; les phrases se recoupent.
    pub fn nouveau(markdown: &str, colonnes: usize) -> Self {
        let colonnes = colonnes.max(1);
        let mut lisible = Self {
            colonnes,
            texte: String::with_capacity(markdown.len()),
            lignes: Vec::new(),
        };
        let mut phrase = String::new();
        // Les accents graves qui ouvrent un texte cité, jusqu'aux mêmes.
        let mut cite: Option<&str> = None;
        for ligne in markdown.lines() {
            let ligne = ligne.trim_end();
            if let Some(cloture) = cite {
                if ligne == cloture {
                    cite = None;
                } else {
                    lisible.ajouter(ligne, colonnes, false);
                }
                continue;
            }
            let titre = ligne.trim_start_matches('#');
            let accents = ligne.len() - ligne.trim_start_matches('`').len();
            let seule = ligne.is_empty()
                || accents >= 3
                || ligne.starts_with('|')
                || titre.len() < ligne.len();
            if !seule {
                if !phrase.is_empty() {
                    phrase.push(' ');
                }
                phrase.push_str(ligne);
                continue;
            }
            lisible.finir(&mut phrase, colonnes);
            if accents >= 3 {
                cite = Some(&ligne[..accents]);
            } else if ligne.starts_with('|') {
                if let Some(rangee) = rangee(ligne) {
                    lisible.ajouter(&rangee, colonnes, false);
                }
            } else {
                lisible.ajouter(&sans_signes(titre.trim()), colonnes, !titre.is_empty());
            }
        }
        lisible.finir(&mut phrase, colonnes);
        lisible
    }

    fn finir(&mut self, phrase: &mut String, colonnes: usize) {
        if !phrase.is_empty() {
            self.ajouter(&sans_signes(phrase), colonnes, false);
            phrase.clear();
        }
    }

    /// Coupe entre deux mots s'il y a de quoi, sinon dans le mot.
    fn ajouter(&mut self, ligne: &str, colonnes: usize, titre: bool) {
        // Un saut de page n'a pas de dessin.
        let ligne = ligne.replace('\t', "    ").replace('\u{c}', "");
        let mut reste = ligne.as_str();
        while let Some((trop, _)) = reste.char_indices().nth(colonnes) {
            // Le mot peut finir juste au bord.
            let jusque = trop + usize::from(reste[trop..].starts_with(' '));
            let retrait = reste.len() - reste.trim_start().len();
            let mot = reste[..jusque].rfind(' ').filter(|coupe| *coupe > retrait);
            self.poser(reste[..mot.unwrap_or(trop)].trim_end(), titre);
            reste = mot.map_or(&reste[trop..], |mot| reste[mot..].trim_start());
        }
        self.poser(reste, titre);
    }

    fn poser(&mut self, ligne: &str, titre: bool) {
        let debut = self.texte.len() as u32;
        self.texte.push_str(ligne);
        let fin = self.texte.len() as u32;
        self.lignes.push(Ligne { debut, fin, titre });
    }

    pub fn nombre(&self) -> usize {
        self.lignes.len()
    }

    /// Le texte de cette ligne, et si c'est un titre.
    pub fn ligne(&self, rang: usize) -> Option<(&str, bool)> {
        let Ligne { debut, fin, titre } = *self.lignes.get(rang)?;
        Some((&self.texte[debut as usize..fin as usize], titre))
    }

    /// Où est la première adresse de cette ligne ; aucune si elle y est coupée.
    pub fn adresse(&self, rang: usize) -> Option<Range<usize>> {
        let (ligne, _) = self.ligne(rang)?;
        let debut = [ligne.find("https://"), ligne.find("http://")]
            .into_iter()
            .flatten()
            .min()?;
        let reste = &ligne[debut..];
        let borne = |c: char| c.is_whitespace() || "<>()\"'`,;".contains(c);
        let entiere = reste.find(borne);
        if entiere.is_none() && ligne.chars().count() >= self.colonnes {
            return None;
        }
        let adresse = reste[..entiere.unwrap_or(reste.len())].trim_end_matches(['.', ':']);
        (!adresse.ends_with('/') || adresse.len() > "https://".len())
            .then(|| debut..debut + adresse.len())
    }
}

/// Une rangée d'un tableau ; aucune pour le trait sous son en-tête.
fn rangee(ligne: &str) -> Option<String> {
    let trait_ = |c: char| matches!(c, '|' | '-' | ':' | ' ');
    if ligne.chars().all(trait_) {
        return None;
    }
    let cases = ligne.trim_matches('|').split('|');
    let cases: Vec<_> = cases.map(|case| sans_signes(case.trim())).collect();
    Some(cases.join(SEPARATEUR))
}

/// Sans les accents graves ; un lien devient son adresse, après son nom s'il dit plus que « source ».
fn sans_signes(texte: &str) -> String {
    let mut propre = String::with_capacity(texte.len());
    let mut reste = texte;
    while let Some(ou) = reste.find(['`', '[', '<']) {
        propre.push_str(&reste[..ou]);
        reste = &reste[ou..];
        let lien = reste.strip_prefix('[').and_then(|apres| {
            let (nom, apres) = apres.split_once("](")?;
            let (adresse, apres) = apres.split_once(')')?;
            Some((nom, adresse, apres))
        });
        let adresse = (reste.strip_prefix('<'))
            .filter(|apres| apres.starts_with("http"))
            .and_then(|apres| apres.split_once('>'));
        reste = if let Some((nom, adresse, apres)) = lien {
            if nom == "source" {
                propre.push_str(adresse);
            } else {
                propre.push_str(&format!("{nom} ({adresse})"));
            }
            apres
        } else if let Some((adresse, apres)) = adresse {
            propre.push_str(adresse);
            apres
        } else {
            if !reste.starts_with('`') {
                propre.push_str(&reste[..1]);
            }
            &reste[1..]
        };
    }
    propre.push_str(reste);
    propre
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lignes(markdown: &str, colonnes: usize) -> Vec<String> {
        let lisible = Lisible::nouveau(markdown, colonnes);
        let lignes = (0..lisible.nombre()).map(|rang| {
            let (texte, titre) = lisible.ligne(rang).unwrap();
            format!("{}{texte}", if titre { "* " } else { "" })
        });
        lignes.collect()
    }

    #[test]
    fn le_markdown_perd_ses_signes() {
        let markdown = "# Licences\n\nRécif est sous\nlicence `MIT`, voir <https://exemple.fr>.\n\n\
            | Paquet | Origine |\n| --- | :-: |\n| `aes` | [source](https://exemple.fr/aes) |\n\n\
            ### Un [guide](https://exemple.fr/g)";
        let attendues = [
            "* Licences",
            "",
            "Récif est sous licence MIT, voir https://exemple.fr.",
            "",
            "Paquet · Origine",
            "aes · https://exemple.fr/aes",
            "",
            "* Un guide (https://exemple.fr/g)",
        ];
        assert_eq!(lignes(markdown, 80), attendues);
    }

    /// Un texte cité est à son auteur : rien n'y change, sauf une ligne trop longue.
    #[test]
    fn un_texte_cite_reste_tel_quel() {
        let markdown =
            "````text\n# pas un titre\n```\n| ni | un | tableau |\n  [a](b) `c`\n\n````\nfin";
        let attendues = [
            "# pas un titre",
            "```",
            "| ni | un | tableau |",
            "  [a](b) `c`",
            "",
            "fin",
        ];
        assert_eq!(lignes(markdown, 80), attendues);
    }

    #[test]
    fn une_ligne_trop_longue_se_coupe_entre_deux_mots() {
        assert_eq!(lignes("un deux trois", 7), ["un deux", "trois"]);
        assert_eq!(lignes("un deux trois", 9), ["un deux", "trois"]);
        assert_eq!(lignes("éééééééé", 3), ["ééé", "ééé", "éé"]);
        assert_eq!(
            lignes("```\n    unmottroplong\n```", 8),
            ["    unmo", "ttroplon", "g"]
        );
        assert_eq!(lignes("a", 0), ["a"]);
    }

    #[test]
    fn une_adresse_entiere_se_trouve() {
        let adresse = |ligne: &str, colonnes| {
            let lisible = Lisible::nouveau(ligne, colonnes);
            let place = lisible.adresse(0)?;
            Some(lisible.ligne(0).unwrap().0[place].to_owned())
        };
        for (ligne, attendue) in [
            (
                "aes · https://exemple.fr/aes",
                Some("https://exemple.fr/aes"),
            ),
            ("Voir (http://exemple.fr/a).", Some("http://exemple.fr/a")),
            ("Voir https://exemple.fr.", Some("https://exemple.fr")),
            ("https:// seul", None),
            ("rien ici", None),
        ] {
            assert_eq!(adresse(ligne, 80).as_deref(), attendue, "{ligne}");
        }
        assert_eq!(adresse("https://exemple.fr/coupee", 15), None);
    }

    /// Le vrai fichier : rien ne s'y perd.
    #[test]
    fn le_vrai_fichier_se_lit() {
        let markdown = TEXTE.unwrap();
        let debut = std::time::Instant::now();
        let lisible = Lisible::nouveau(markdown, 80);
        let duree = debut.elapsed();
        let octets = lisible.texte.capacity() + lisible.lignes.capacity() * size_of::<Ligne>();
        println!(
            "{} octets lus, {} lignes, {duree:?}, {octets} octets tenus",
            markdown.len(),
            lisible.nombre()
        );
        let mots = |texte: &str| {
            let lettres = texte.chars().filter(|c| c.is_alphanumeric());
            lettres.count()
        };
        let lues = (0..lisible.nombre()).map(|rang| lisible.ligne(rang).unwrap().0);
        assert!(lues.clone().all(|ligne| ligne.chars().count() <= 80));
        // Il ne manque que le langage des textes cités, et « source ».
        let manquent = mots(markdown) - lues.map(mots).sum::<usize>();
        assert!(manquent < 6_000, "{manquent}");
    }
}
