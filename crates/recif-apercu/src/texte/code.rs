//! La coloration du code (R271) : les syntaxes de bat (`two-face`) lues par `syntect`, chaque
//! portée ramenée à l'un des rôles de `Role`. Une syntaxe qui échoue laisse le texte simple.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::{Arc, Mutex, PoisonError};

use recif_core::apercu::Jeton;
use recif_core::apercu::texte::est_coupee;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use super::{LigneColoree, Role, powershell};
use crate::reserve::Reserve;
use crate::{Echec, memoire};

/// Au-delà de ces octets colorés, la suite d'un fichier garde la couleur du texte (R386) : 2 000
/// lignes de code y tiennent, un fichier minifié non.
pub(super) const COLORES_MAX: usize = 192 * 1024;

/// Au plus ces morceaux par ligne : la fin d'une ligne minifiée garde la couleur du texte.
pub(super) const MORCEAUX_MAX: usize = 200;

/// Les syntaxes, chargées à la première lecture de code, sur l'ouvrier, et gardées avec les
/// expressions que `syntect` y compile à mesure qu'un langage s'en sert.
static DE_BAT: Reserve<Jeu> = Reserve::nouvelle(|| Jeu::neuf(two_face::syntax::extra_newlines()));
static POWERSHELL: Reserve<Jeu> = Reserve::nouvelle(|| Jeu::neuf(powershell::syntaxes()));

/// Un langage qui n'a pas encore servi peut prendre 100 Mo d'expressions (le TSX). Quand Récif dépasse déjà
/// ceci à l'ouverture d'un fichier, ceux d'avant se lâchent d'abord : l'ensemble tient d'ordinaire dans les
/// 200 Mo d'une fenêtre ouverte (R508, R510).
const DEJA_LOURD: u64 = 100 * 1024 * 1024;

/// Lâche les syntaxes et leurs expressions ; la prochaine lecture les refait.
pub(crate) fn lacher_les_syntaxes() {
    DE_BAT.lacher();
    POWERSHELL.lacher();
}

/// Lâche celles dont aucune lecture ne se sert ; faux s'il en reste une.
pub(crate) fn lacher_les_syntaxes_libres() -> bool {
    DE_BAT.lacher_si_libre() & POWERSHELL.lacher_si_libre()
}

/// Un jeu de syntaxes, et le rang de celles qui ont servi, dont les expressions sont gardées.
struct Jeu {
    syntaxes: SyntaxSet,
    servies: Mutex<HashSet<usize>>,
}

impl Jeu {
    fn neuf(syntaxes: SyntaxSet) -> Self {
        Self {
            syntaxes,
            servies: Mutex::default(),
        }
    }
}

/// Les extensions que les syntaxes de bat ignorent, ou prennent pour un langage plus rare, et
/// celle qui les lit.
const ALIAS: [(&str, &str); 4] = [("mjs", "js"), ("cjs", "js"), ("jsx", "tsx"), ("h", "c")];

/// Les portées qui ont un rôle ; la première qui convient l'emporte.
const PORTEES: [(&str, Role); 21] = [
    ("comment", Role::Commentaire),
    ("string", Role::Chaine),
    ("constant.numeric", Role::Nombre),
    ("constant", Role::Constante),
    ("keyword", Role::MotCle),
    ("storage", Role::MotCle),
    ("entity.name.type", Role::Type),
    ("entity.name.class", Role::Type),
    ("entity.name.struct", Role::Type),
    ("support.type", Role::Type),
    ("support.class", Role::Type),
    ("entity.name.function", Role::Fonction),
    ("support.function", Role::Fonction),
    ("variable.function", Role::Fonction),
    ("entity.other.attribute-name", Role::Attribut),
    ("meta.attribute", Role::Attribut),
    ("support.macro", Role::Attribut),
    ("entity.name.macro", Role::Attribut),
    ("entity.name.tag", Role::Attribut),
    // Les mêmes, telles que d'autres syntaxes les écrivent.
    ("entity.name.enum", Role::Type),
    ("entity.name.namespace", Role::Type),
];

/// Le rôle de la portée `portee`, si elle en a un.
fn role_de(portee: &str) -> Option<Role> {
    PORTEES
        .iter()
        .find(|(debut, _)| {
            portee
                .strip_prefix(debut)
                .is_some_and(|suite| suite.is_empty() || suite.starts_with('.'))
        })
        .map(|&(_, role)| role)
}

/// Le rôle d'un point du code dans les portées `portees`, de la plus large à la plus profonde : la
/// plus profonde qui en a un l'emporte.
pub fn role_de_portee(portees: &[&str]) -> Role {
    portees
        .iter()
        .rev()
        .find_map(|p| role_de(p))
        .unwrap_or(Role::Defaut)
}

/// Une syntaxe : le jeu qui la contient, et son rang dedans.
#[derive(Clone)]
pub(super) struct Syntaxe {
    jeu: Arc<Jeu>,
    rang: usize,
}

impl Syntaxe {
    /// Celle du fichier nommé `nom`, à défaut celle que dit sa première ligne (`#!`).
    pub(super) fn du_fichier(nom: &str, premiere: &str) -> Option<Self> {
        let extension = nom.rsplit_once('.').map_or("", |(_, e)| e);
        // Un nom entier en est une aussi : « Makefile ».
        Self::cherchee(true, |jeu| {
            jeu.find_syntax_by_extension(nom)
                .or_else(|| jeu.find_syntax_by_extension(sans_alias(extension)))
        })
        .or_else(|| Self::cherchee(true, |jeu| jeu.find_syntax_by_first_line(premiere)))
    }

    /// Celle qu'un bloc de code nomme (« rust », « js »), `premiere` du fichier ou non. La borne ne vaut que
    /// pour elle : un Markdown qui alterne les langages ne compile chacun qu'une fois (R510).
    pub(super) fn nommee(nom: &str, premiere: bool) -> Option<Self> {
        Self::cherchee(premiere, |jeu| jeu.find_syntax_by_token(sans_alias(nom)))
    }

    /// Ce que `trouver` rend dans l'un des jeux ; le texte brut ne se colore pas. Un langage de plus
    /// lâche d'abord les autres si `borner` et si Récif est [`DEJA_LOURD`].
    fn cherchee(
        borner: bool,
        trouver: impl Fn(&SyntaxSet) -> Option<&SyntaxReference>,
    ) -> Option<Self> {
        let syntaxe = Self::dans_les_jeux(&trouver)?;
        if !syntaxe.vient_apres_d_autres() || !borner || !deja_lourd() {
            return Some(syntaxe);
        }
        drop(syntaxe);
        lacher_les_syntaxes();
        Self::dans_les_jeux(&trouver).inspect(|s| {
            s.vient_apres_d_autres();
        })
    }

    /// Note que cette syntaxe sert ; vrai si c'est la première fois, et que d'autres du jeu ont déjà servi.
    fn vient_apres_d_autres(&self) -> bool {
        let mut servies = self
            .jeu
            .servies
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let d_autres = !servies.is_empty();
        servies.insert(self.rang) && d_autres
    }

    fn dans_les_jeux(trouver: impl Fn(&SyntaxSet) -> Option<&SyntaxReference>) -> Option<Self> {
        [&POWERSHELL, &DE_BAT]
            .into_iter()
            .find_map(|reserve| {
                let jeu = reserve.prendre();
                let trouvee = trouver(&jeu.syntaxes)?;
                let rang = jeu
                    .syntaxes
                    .syntaxes()
                    .iter()
                    .position(|s| ptr::eq(s, trouvee))?;
                Some(Self { jeu, rang })
            })
            .filter(|s| s.nom() != "Plain Text")
    }

    fn reference(&self) -> &SyntaxReference {
        &self.jeu.syntaxes.syntaxes()[self.rang]
    }

    pub(super) fn nom(&self) -> &str {
        &self.reference().name
    }
}

/// Vrai si Récif dépasse [`DEJA_LOURD`].
fn deja_lourd() -> bool {
    #[cfg(test)]
    if essais::lacher_de_plus() {
        return true;
    }
    memoire::du_processus().is_ok_and(|(privee, _)| privee > DEJA_LOURD)
}

fn sans_alias(extension: &str) -> &str {
    ALIAS
        .iter()
        .find(|(alias, _)| extension.eq_ignore_ascii_case(alias))
        .map_or(extension, |(_, vraie)| vraie)
}

/// Colore `lignes`, rendues par `borner`, avec `syntaxe` ; `reste` compte les octets que l'on peut
/// encore colorer. Une syntaxe en échec laisse toutes les lignes en texte simple. Le jeton se
/// consulte à chaque ligne.
pub(super) fn colorer(
    lignes: Vec<String>,
    syntaxe: &Syntaxe,
    reste: &mut usize,
    jeton: &Jeton,
) -> Result<Vec<LigneColoree>, Echec> {
    // `syntect` compile ses expressions au premier usage et panique si l'une est fausse.
    let morceaux = catch_unwind(AssertUnwindSafe(|| {
        morceaux_de(&lignes, syntaxe, reste, jeton)
    }))
    .unwrap_or(Ok(None))?;
    Ok(match morceaux {
        Some(morceaux) => lignes
            .into_iter()
            .zip(morceaux)
            .map(|(texte, morceaux)| LigneColoree {
                texte,
                morceaux,
                origine: None,
            })
            .collect(),
        None => lignes.into_iter().map(LigneColoree::simple).collect(),
    })
}

type Morceaux = Vec<(Range<usize>, Role)>;

/// Les morceaux de chacune des `lignes` ; `None` si la syntaxe échoue.
fn morceaux_de(
    lignes: &[String],
    syntaxe: &Syntaxe,
    reste: &mut usize,
    jeton: &Jeton,
) -> Result<Option<Vec<Morceaux>>, Echec> {
    let mut etat = ParseState::new(syntaxe.reference());
    let mut roles = Roles::default();
    let mut toutes = Vec::with_capacity(lignes.len());
    let mut avec_fin = String::new();
    for ligne in lignes {
        if jeton.perime() {
            return Err(Echec::Annule);
        }
        if ligne.len() > *reste {
            // Plus rien ne se colore : une ligne sautée fausserait l'état des suivantes.
            *reste = 0;
            toutes.push(une_seule_couleur(ligne));
            continue;
        }
        *reste -= ligne.len();
        // La fin d'une ligne coupée n'est pas là pour fermer ce qu'elle ouvre : la suivante
        // reprend l'état d'avant elle.
        let avant = est_coupee(ligne).then(|| (etat.clone(), roles.pile.clone()));
        avec_fin.clear();
        avec_fin.push_str(ligne);
        avec_fin.push('\n');
        let Ok(changements) = etat.parse_line(&avec_fin, &syntaxe.jeu.syntaxes) else {
            return Ok(None);
        };
        let mut morceaux = Decoupe::new(ligne);
        for (ou, changement) in changements {
            morceaux.jusqu_a(ou, roles.courant());
            if roles.pile.apply(&changement).is_err() {
                return Ok(None);
            }
        }
        toutes.push(morceaux.finir(roles.courant()));
        if let Some((etat_d_avant, pile)) = avant {
            etat = etat_d_avant;
            roles.pile = pile;
        }
    }
    Ok(Some(toutes))
}

/// Toute la ligne dans la couleur du texte.
fn une_seule_couleur(ligne: &str) -> Morceaux {
    if ligne.is_empty() {
        Vec::new()
    } else {
        vec![(0..ligne.len(), Role::Defaut)]
    }
}

/// La pile des portées, et le rôle de chacune, demandé une seule fois.
#[derive(Default)]
struct Roles {
    pile: ScopeStack,
    connus: HashMap<Scope, Option<Role>>,
}

impl Roles {
    /// Le rôle du point où en est la lecture (la règle de [`role_de_portee`]).
    fn courant(&mut self) -> Role {
        let connus = &mut self.connus;
        self.pile
            .as_slice()
            .iter()
            .rev()
            .find_map(|&portee| {
                *connus
                    .entry(portee)
                    .or_insert_with(|| role_de(&portee.build_string()))
            })
            .unwrap_or(Role::Defaut)
    }
}

/// Une ligne coupée en morceaux d'une couleur, qui la couvrent sans trou.
struct Decoupe<'a> {
    ligne: &'a str,
    ou: usize,
    morceaux: Morceaux,
}

impl<'a> Decoupe<'a> {
    fn new(ligne: &'a str) -> Self {
        Self {
            ligne,
            ou: 0,
            morceaux: Vec::new(),
        }
    }

    /// Donne `role` à ce qui va d'ici à `fin`. Des blancs, ou le même rôle, prolongent le morceau
    /// d'avant.
    fn jusqu_a(&mut self, fin: usize, role: Role) {
        let fin = fin.min(self.ligne.len());
        if fin <= self.ou {
            return;
        }
        let blanc = self.ligne[self.ou..fin].trim_start().is_empty();
        let plein = self.morceaux.len() >= MORCEAUX_MAX;
        match self.morceaux.last_mut() {
            Some((plage, dernier)) if blanc || plein || *dernier == role => plage.end = fin,
            _ => {
                // Le dernier morceau permis va jusqu'au bout, dans la couleur du texte.
                let role = if self.morceaux.len() + 1 == MORCEAUX_MAX {
                    Role::Defaut
                } else {
                    role
                };
                self.morceaux.push((self.ou..fin, role));
            }
        }
        self.ou = fin;
    }

    fn finir(mut self, role: Role) -> Morceaux {
        self.jusqu_a(self.ligne.len(), role);
        self.morceaux
    }
}

/// Un essai qui se dit lourd, sans l'être, et compte les lâchers de son fil.
#[cfg(test)]
pub(super) mod essais {
    use std::cell::Cell;

    thread_local! {
        static LACHERS: Cell<Option<usize>> = const { Cell::new(None) };
    }

    /// Le nombre de lâchers pendant `lecture`, toujours lourde.
    pub(in crate::texte) fn lachers_de(lecture: impl FnOnce()) -> usize {
        LACHERS.set(Some(0));
        lecture();
        LACHERS.take().unwrap_or_default()
    }

    /// Compte un lâcher ; faux hors de [`lachers_de`].
    pub(super) fn lacher_de_plus() -> bool {
        let compte = LACHERS.get().map(|n| n + 1);
        LACHERS.set(compte);
        compte.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_langage_de_plus_ne_se_compte_qu_une_fois() {
        let jeu = Arc::new(Jeu::neuf(powershell::syntaxes()));
        let syntaxe = |rang| Syntaxe {
            jeu: Arc::clone(&jeu),
            rang,
        };
        assert!(
            !syntaxe(3).vient_apres_d_autres(),
            "rien à lâcher avant lui"
        );
        assert!(
            !syntaxe(3).vient_apres_d_autres(),
            "ses expressions sont là"
        );
        assert!(syntaxe(5).vient_apres_d_autres());
        assert!(!syntaxe(5).vient_apres_d_autres());
        assert!(
            !syntaxe(3).vient_apres_d_autres(),
            "passer de l'un à l'autre ne lâche rien"
        );
    }
}
