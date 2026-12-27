//! Les serveurs que nomme `~/.ssh/config` (R2202) : le texte se lit ici, le fichier ailleurs.
//!
//! Il ne sert qu'à **nommer** : `ssh.exe` relit tout lui-même, et lui seul décide de ce qui vaut. Une ligne mal comprise ici
//! ne fait donc que mal ranger un nom.

use std::rc::Rc;

use super::Alias;

/// Jusqu'où un fichier peut en inclure un autre.
const NIVEAUX: usize = 8;

/// Combien de fichiers inclus se cherchent en tout, trouvés ou non : huit niveaux qui s'incluent l'un l'autre n'en
/// finiraient pas.
const INCLUS_MAX: usize = 256;

/// Un serveur, et les autres alias qui mènent au même compte de la même adresse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nomme {
    pub alias: Alias,
    pub autres: Vec<Alias>,
    /// Son compte, si la configuration le dit.
    pub compte: Option<String>,
    /// Le nom sous lequel `ssh` range sa clé dans `known_hosts` ; `None` si la configuration la fait ranger ailleurs.
    pub sous: Option<String>,
}

/// Le contenu de chaque fichier d'un `Include`, lu seulement quand il se demande ; `None` s'il ne se lit pas.
pub type Inclus = Box<dyn Iterator<Item = Option<String>>>;

/// Les serveurs que nomme `texte`, dans son ordre. `inclure` trouve ce que désigne la valeur d'un `Include`.
pub fn serveurs(texte: &str, inclure: &mut dyn FnMut(&str) -> Inclus) -> Vec<Nomme> {
    let mut releve = Releve {
        inclure,
        inclus: 0,
        nommes: Vec::new(),
        reglages: Vec::new(),
    };
    releve.fichier(texte, 0, &mut Vec::new());
    let Releve {
        nommes, reglages, ..
    } = releve;
    let mut serveurs: Vec<(Nomme, Adresse)> = Vec::new();
    for alias in nommes {
        let adresse = Adresse::de(alias.texte(), &reglages);
        let connu = |s: &Nomme| s.alias == alias || s.autres.contains(&alias);
        if serveurs.iter().any(|(serveur, _)| connu(serveur)) {
            continue;
        }
        match serveurs.iter_mut().find(|(_, autre)| *autre == adresse) {
            Some((serveur, _)) => serveur.autres.push(alias),
            None => serveurs.push((
                Nomme {
                    compte: adresse.compte.clone(),
                    sous: range_sous(alias.texte(), &reglages),
                    alias,
                    autres: Vec::new(),
                },
                adresse,
            )),
        }
    }
    serveurs.into_iter().map(|(serveur, _)| serveur).collect()
}

/// À qui s'applique un bloc : l'un des motifs, et aucun de ceux que précède `!`.
type Motifs = Rc<[String]>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cle {
    Adresse,
    Port,
    Compte,
    /// Par où passer : la même adresse vue d'ailleurs est une autre machine.
    Rebond,
    Commande,
    /// Le nom de sa clé d'hôte, au lieu de son adresse.
    AliasDHote,
    /// Un autre `known_hosts`.
    Connus,
}

/// Une valeur, et les blocs qui la portent, du plus large au plus étroit : elle ne vaut que si tous s'appliquent.
struct Reglage {
    blocs: Vec<Motifs>,
    cle: Cle,
    valeur: String,
}

struct Releve<'a> {
    inclure: &'a mut dyn FnMut(&str) -> Inclus,
    inclus: usize,
    nommes: Vec<Alias>,
    reglages: Vec<Reglage>,
}

impl Releve<'_> {
    /// `blocs` : ceux d'où ce fichier est inclus.
    fn fichier(&mut self, texte: &str, niveau: usize, dehors: &mut Vec<Motifs>) {
        let profondeur = dehors.len();
        for ligne in texte.trim_start_matches('\u{FEFF}').lines() {
            let mut mots = mots(ligne).into_iter();
            let Some(cle) = mots.next() else {
                continue;
            };
            let cle = match cle.to_ascii_lowercase().as_str() {
                "host" => {
                    dehors.truncate(profondeur);
                    let motifs: Motifs = mots.collect();
                    self.nommer(&motifs, dehors);
                    dehors.push(motifs);
                    continue;
                }
                "match" => {
                    // Ses conditions ne se jugent pas ici : seul `Match all` s'applique à coup sûr.
                    let tout = mots.next().is_some_and(|m| m.eq_ignore_ascii_case("all"));
                    let motif = tout.then(|| "*".to_owned());
                    dehors.truncate(profondeur);
                    dehors.push(motif.into_iter().collect());
                    continue;
                }
                "include" => {
                    mots.for_each(|motif| self.inclure(&motif, niveau, dehors));
                    continue;
                }
                "hostname" => Cle::Adresse,
                "port" => Cle::Port,
                "user" => Cle::Compte,
                "proxyjump" => Cle::Rebond,
                "proxycommand" => Cle::Commande,
                "hostkeyalias" => Cle::AliasDHote,
                "userknownhostsfile" => Cle::Connus,
                _ => continue,
            };
            // Une commande a plusieurs mots ; les autres valeurs, un seul.
            let valeur = match cle {
                Cle::Commande => Some(mots.collect::<Vec<_>>().join(" ")),
                _ => mots.next(),
            };
            if let Some(valeur) = valeur {
                self.reglages.push(Reglage {
                    blocs: dehors.clone(),
                    cle,
                    valeur,
                });
            }
        }
        dehors.truncate(profondeur);
    }

    fn inclure(&mut self, motif: &str, niveau: usize, dehors: &mut Vec<Motifs>) {
        if niveau == NIVEAUX || self.inclus >= INCLUS_MAX {
            return;
        }
        // Chercher compte aussi : un motif qui ne trouve rien a lu un dossier.
        self.inclus += 1;
        let mut fichiers = (self.inclure)(motif);
        while self.inclus < INCLUS_MAX
            && let Some(texte) = fichiers.next()
        {
            self.inclus += 1;
            if let Some(texte) = texte {
                self.fichier(&texte, niveau + 1, dehors);
            }
        }
    }

    /// Un alias à motif n'est pas un serveur ; celui d'un fichier inclus dans le bloc d'un autre ne vaudrait jamais.
    fn nommer(&mut self, motifs: &Motifs, dehors: &[Motifs]) {
        let alias = motifs.iter().filter_map(|motif| Alias::new(motif));
        let alias = alias.filter(|alias| !alias.texte().contains(char::REPLACEMENT_CHARACTER));
        let valables = alias.filter(|alias| {
            let texte = alias.texte();
            s_applique(motifs, texte) && dehors.iter().all(|bloc| s_applique(bloc, texte))
        });
        self.nommes.extend(valables);
    }
}

/// Où mène un alias, comme le lirait `ssh.exe` : la première valeur obtenue gagne.
#[derive(PartialEq, Eq)]
struct Adresse {
    adresse: String,
    port: u16,
    compte: Option<String>,
    rebond: Option<String>,
    commande: Option<String>,
}

/// La valeur de `cle` pour `alias` : la première obtenue gagne.
fn valeur_de<'a>(cle: Cle, alias: &str, reglages: &'a [Reglage]) -> Option<&'a str> {
    let vaut = |r: &&Reglage| r.cle == cle && r.blocs.iter().all(|b| s_applique(b, alias));
    reglages.iter().find(vaut).map(|r| r.valeur.as_str())
}

/// Voir [`Nomme::sous`].
fn range_sous(alias: &str, reglages: &[Reglage]) -> Option<String> {
    if valeur_de(Cle::Connus, alias, reglages).is_some() {
        return None;
    }
    if let Some(nom) = valeur_de(Cle::AliasDHote, alias, reglages) {
        return Some(nom.to_lowercase());
    }
    let Adresse { adresse, port, .. } = Adresse::de(alias, reglages);
    Some(match port {
        22 => adresse,
        _ => format!("[{adresse}]:{port}"),
    })
}

impl Adresse {
    fn de(alias: &str, reglages: &[Reglage]) -> Self {
        let valeur = |cle| valeur_de(cle, alias, reglages);
        let par_ailleurs = |chemin: &&str| !chemin.eq_ignore_ascii_case("none");
        let adresse = valeur(Cle::Adresse).map(|adresse| adresse.replace("%h", alias));
        Self {
            adresse: adresse
                .unwrap_or_else(|| alias.to_owned())
                .to_ascii_lowercase(),
            port: valeur(Cle::Port).and_then(|p| p.parse().ok()).unwrap_or(22),
            compte: valeur(Cle::Compte).map(str::to_owned),
            rebond: valeur(Cle::Rebond).filter(par_ailleurs).map(str::to_owned),
            commande: valeur(Cle::Commande)
                .filter(par_ailleurs)
                .map(str::to_owned),
        }
    }
}

fn s_applique(motifs: &[String], alias: &str) -> bool {
    let refuse = |motif: &String| motif.strip_prefix('!').is_some_and(|m| suit(m, alias));
    !motifs.iter().any(refuse) && motifs.iter().any(|motif| suit(motif, alias))
}

/// `*` : n'importe quoi ; `?` : un caractère. Sans retour en arrière de plus que la dernière étoile : un motif hostile
/// reste rapide.
pub fn suit(motif: &str, texte: &str) -> bool {
    let (motif, texte): (Vec<char>, Vec<char>) = (motif.chars().collect(), texte.chars().collect());
    let (mut m, mut t, mut etoile) = (0, 0, None);
    while t < texte.len() {
        match motif.get(m) {
            Some('*') => {
                etoile = Some((m, t));
                m += 1;
            }
            Some(&c) if c == '?' || c == texte[t] => {
                m += 1;
                t += 1;
            }
            _ => match &mut etoile {
                Some((place, debut)) => {
                    *debut += 1;
                    (m, t) = (*place + 1, *debut);
                }
                None => return false,
            },
        }
    }
    motif[m..].iter().all(|&c| c == '*')
}

/// Les mots d'une ligne, la clé d'abord ; elle peut être suivie d'un `=`. Un `#` en tête d'un mot finit la ligne.
fn mots(ligne: &str) -> Vec<String> {
    let ligne = ligne.trim();
    let coupe = ligne.find(|c: char| c.is_whitespace() || c == '=');
    let (cle, reste) = ligne.split_at(coupe.unwrap_or(ligne.len()));
    if cle.is_empty() || cle.starts_with('#') {
        return Vec::new();
    }
    let reste = reste.trim_start();
    let mut mots = vec![cle.trim_matches('"').to_owned()];
    let mut signes = reste.strip_prefix('=').unwrap_or(reste).chars().peekable();
    loop {
        while signes.next_if(|c| c.is_whitespace()).is_some() {}
        if matches!(signes.peek(), None | Some('#')) {
            return mots;
        }
        let (mut mot, mut entre) = (String::new(), None);
        while let Some(c) = signes.next_if(|c| entre.is_some() || !c.is_whitespace()) {
            // Devant autre chose, `\` est un `\` : un chemin de Windows s'écrit tel quel.
            let echappe =
                |c: &char| matches!(c, '"' | '\'' | '\\') || (*c == ' ' && entre.is_none());
            match c {
                '\\' => mot.push(signes.next_if(echappe).unwrap_or('\\')),
                '"' | '\'' if entre == Some(c) => entre = None,
                '"' | '\'' if entre.is_none() => entre = Some(c),
                _ => mot.push(c),
            }
        }
        mots.push(mot);
    }
}

#[cfg(test)]
mod tests;
