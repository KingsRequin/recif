//! Les raccourcis en cours (R2818), les mêmes pour toutes les fenêtres : la table de `recif_core::raccourcis`, changée
//! par les réglages. Et la touche que dit Slint, ou qu'un réglage écrit, dans la disposition du clavier en cours (R2819,
//! R2869).

pub mod virtuelles;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};

use recif_core::distant::docker::PanneDocker;
use recif_core::raccourcis::{Code, Commande, Faute, Nommee, Portee, Raccourcis, Refus, Touche};
use recif_core::reglages::Changement;
use recif_sys::clavier::{disposition, place_du_signe};
use slint::platform::Key;

use crate::journal;
use crate::reglages::{self, Quoi};
use crate::vie::relais;

/// La disposition du clavier, ce que les réglages en disaient, et la table que cela donne.
type Lus = (usize, BTreeMap<String, String>, Rc<Raccourcis>);

thread_local! {
    static LUS: RefCell<Option<Lus>> = const { RefCell::new(None) };
}

/// Les raccourcis en cours. À ne pas appeler dans `reglages::avec`.
pub fn en_cours() -> Rc<Raccourcis> {
    let clavier = disposition();
    reglages::avec(|reglages| {
        let ecrits = &reglages.raccourcis;
        LUS.with_borrow_mut(|lus| match lus {
            Some((sur, avant, raccourcis)) if *sur == clavier && avant == ecrits => {
                Rc::clone(raccourcis)
            }
            _ => {
                let raccourcis = sur_ce_clavier(ecrits);
                prevenir(ecrits, &raccourcis);
                let raccourcis = Rc::new(raccourcis);
                *lus = Some((clavier, ecrits.clone(), Rc::clone(&raccourcis)));
                raccourcis
            }
        })
    })
}

/// La table que donnent ces réglages sur le clavier en cours.
fn sur_ce_clavier(ecrits: &BTreeMap<String, String>) -> Raccourcis {
    Raccourcis::sur_un_clavier(ecrits, |t| nommees(t, place_du_signe))
}

/// Garde `texte` jusqu'à la fin, une seule fois : une phrase qui dit une touche se rend comme celles qui n'en disent pas. Il
/// n'y en a jamais que ce que l'utilisateur a essayé de touches (R2880) : aucune ne porte de nom.
fn garder(texte: String) -> &'static str {
    static GARDES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut gardes = GARDES.lock().unwrap_or_else(PoisonError::into_inner);
    match gardes.get(&*texte) {
        Some(garde) => garde,
        None => {
            let garde = &*texte.leak();
            gardes.insert(garde);
            garde
        }
    }
}

/// Le raccourci de `commande` à montrer ; vide si elle n'en a pas.
pub fn texte(commande: Commande) -> &'static str {
    dire(commande, |touche| touche.unwrap_or_default().to_owned())
}

/// La phrase que fait `phrase` du raccourci de `commande`, ou de son absence.
pub fn dire(commande: Commande, phrase: impl FnOnce(Option<&str>) -> String) -> &'static str {
    garder(phrase(en_cours().texte(commande).as_deref()))
}

/// Toutes ses touches, pour la page des réglages ; vide si elle n'en a pas.
pub fn textes(commande: Commande) -> String {
    en_cours().textes(commande).join(", ")
}

/// `debut`, puis « F5 pour réessayer », ou « Actualise pour réessayer ». `debut` ne porte aucun nom : la phrase se garde.
pub fn pour_actualiser(debut: &'static str, quoi: &str) -> &'static str {
    garder(et_pour_actualiser(debut, quoi))
}

/// De même, à la suite de ce qui peut porter le nom d'un fichier, d'un serveur…
pub fn et_pour_actualiser(debut: &str, quoi: &str) -> String {
    let sans_touche = match debut.ends_with(':') {
        true => "actualise",
        false => "Actualise",
    };
    let raccourcis = en_cours();
    let touche = raccourcis.texte(Commande::Actualiser);
    format!(
        "{debut} {} pour {quoi}",
        touche.as_deref().unwrap_or(sans_touche)
    )
}

/// « Copie-le (F7) », ou « Copie-le ».
pub fn avec(texte: &str, commande: Commande) -> &'static str {
    dire(commande, |touche| match touche {
        Some(touche) => format!("{texte} ({touche})"),
        None => texte.to_owned(),
    })
}

/// Ce que l'utilisateur lit de `panne`, et comment relire la liste s'il le faut.
pub fn phrase_de_docker(panne: PanneDocker) -> &'static str {
    match panne.a_relire() {
        true => pour_actualiser(panne.phrase(), "voir."),
        false => panne.phrase(),
    }
}

/// Une autre disposition du clavier : une touche écrite par son signe n'y est plus la même (R2869). Tout la relit.
pub fn clavier_change() {
    relais::reglages_changes(Quoi {
        raccourcis: true,
        ..Quoi::default()
    });
}

/// Dit au constat des réglages les touches écrites qui ne servent pas sur ce clavier : illisibles, refusées ou déjà à une
/// autre commande (R2906). À redire quand elles changent ; hors de `reglages::avec`.
pub fn dire_les_faux() {
    let raccourcis = en_cours();
    let fausses = raccourcis.fausses().iter();
    reglages::dire_les_raccourcis_faux(fausses.map(|(commande, _)| commande.cle()));
}

/// Pourquoi `commande` n'a pas la touche écrite dans les réglages, ou plus celle d'origine ; rien si c'est voulu.
pub fn explication(commande: Commande) -> Option<String> {
    let raccourcis = en_cours();
    let sans_touche = raccourcis.texte(commande).is_none();
    let ecrite = reglages::avec(|r| r.raccourcis.get(commande.cle()).cloned());
    if ecrite
        .as_ref()
        .is_some_and(|ecrite| ecrite.trim().is_empty())
    {
        return None;
    }
    let fausses = raccourcis.fausses().iter();
    let mut fautes = fausses.filter(|(c, _)| *c == commande).map(|(_, f)| *f);
    let (touche, autre) = match fautes.next() {
        Some(Faute::DejaA(autre)) => {
            let ecrites = Touche::lire_toutes(ecrite.as_deref()?)?;
            let prise = |t: &Touche| {
                let mut touches = nommees(*t, place_du_signe).into_iter();
                touches.any(|t| raccourcis.prise_par(t, commande) == Some(autre))
            };
            (ecrites.into_iter().find(prise)?, autre)
        }
        Some(_) if !sans_touche => {
            return Some(
                "La touche écrite dans reglages.toml ne va pas : celle d'origine vaut.".to_owned(),
            );
        }
        _ if sans_touche => {
            let origine = commande.d_origine().next()?;
            (origine, raccourcis.prise_par(origine, commande)?)
        }
        _ => return None,
    };
    let texte = touche.texte();
    Some(format!("{texte} est déjà à « {} ».", autre.nom()))
}

/// Vrai si une touche écrite pour `commande` se comprend, mais est à une autre.
pub fn deja_prise(commande: Commande) -> bool {
    let raccourcis = en_cours();
    let mut fausses = raccourcis.fausses().iter();
    fausses.any(|(c, faute)| *c == commande && matches!(faute, Faute::DejaA(_)))
}

/// Ce que le journal dit de ce qui est écrit, sans le citer.
fn prevenir(ecrits: &BTreeMap<String, String>, raccourcis: &Raccourcis) {
    let fausses = raccourcis.fausses().iter();
    let fausses: Vec<_> = fausses.map(|(commande, _)| commande.cle()).collect();
    if !fausses.is_empty() {
        journal::avertissement(format_args!(
            "Réglage « raccourcis » : touche fausse, ou déjà prise : {}",
            fausses.join(", ")
        ));
    }
    let inconnues = Raccourcis::inconnues(ecrits);
    if inconnues > 0 {
        journal::avertissement(format_args!(
            "Réglage « raccourcis » : {inconnues} écrit pour aucune commande"
        ));
    }
}

/// La touche qu'on veut donner à une commande, ou toutes celles d'origine à la fois.
#[derive(Clone, Debug)]
pub struct Voulue {
    commande: Commande,
    /// Ce qui s'écrit ; `None` : plus rien, elle est d'origine.
    ecrite: Option<String>,
    /// La nouvelle ; `None` si toutes celles d'origine reviennent.
    nouvelle: Option<Touche>,
    /// Celles à prendre, sur ce clavier.
    touches: Vec<Touche>,
}

impl Voulue {
    /// `touche`, telle qu'une [`Frappe`] la dit, à la place de celle qui se montre : les autres restent (R2952), celles
    /// d'origine comme celles ajoutées à la main. Rien ne s'écrit si toutes sont exactement celles d'origine (R3062).
    pub fn touche(commande: Commande, touche: Touche) -> Result<Self, Refus> {
        Raccourcis::permise(touche)?;
        let touches = nommees(touche, place_du_signe);
        if !touches.contains(&touche) {
            return Err(Refus::PasSurCeClavier);
        }
        let raccourcis = en_cours();
        let montree = raccourcis.touches(commande).next();
        let intacte = reglages::avec(|r| !r.raccourcis.contains_key(commande.cle()));
        let restent = raccourcis.ecrites_sans(commande, |t| Some(t) == montree);
        // Une touche d'origine revient avec sa variante, si elle est libre ; déjà montrée, elle ne revient pas.
        let revient = |t: &Touche| {
            montree != Some(touche)
                && t.varie(&touche)
                && raccourcis.prise_par(*t, commande).is_none()
        };
        let mut toutes = vec![touche];
        for t in commande.d_origine().filter(revient).chain(restent) {
            if !toutes.contains(&t) {
                toutes.push(t);
            }
        }
        let d_origine = commande.d_origine().eq(toutes.iter().copied());
        let ecrite = !d_origine && !(intacte && montree == Some(touche));
        Ok(Self {
            commande,
            ecrite: ecrite.then(|| Touche::ecrire_toutes(&toutes)),
            nouvelle: Some(touche),
            touches,
        })
    }

    pub fn origine(commande: Commande) -> Self {
        Self {
            commande,
            ecrite: None,
            nouvelle: None,
            touches: commande.d_origine().collect(),
        }
    }

    pub fn commande(&self) -> Commande {
        self.commande
    }

    /// Ce qui se dispute, et les autres commandes qui l'ont ; `None` si elle est libre. Des touches d'origine, seulement
    /// celles qui sont prises.
    pub fn dispute(&self) -> Option<(String, Vec<Commande>)> {
        let autres = self.pour_les_autres();
        if autres.is_empty() {
            return None;
        }
        // Une autre peut la vouloir sans l'avoir, si le fichier l'écrit deux fois.
        let table = sur_ce_clavier(&self.ecrits_sans_elle());
        let est_prise = |t: &&Touche| table.prise_par(**t, self.commande).is_some();
        let prises = self.touches.iter().filter(est_prise).map(Touche::texte);
        let texte = match self.nouvelle {
            Some(nouvelle) => nouvelle.texte(),
            None => prises.collect::<Vec<_>>().join(", "),
        };
        Some((texte, autres.into_iter().map(|(autre, _)| autre).collect()))
    }

    /// De quoi la donner, et l'enlever à qui l'avait.
    pub fn changements(&self) -> Vec<Changement> {
        let autres = self.pour_les_autres().into_iter();
        let autres = autres.map(|(autre, reste)| (autre, Some(reste)));
        autres
            .chain([(self.commande, self.ecrite.clone())])
            .map(|(commande, ecrite)| Changement::Raccourci(commande.cle().to_owned(), ecrite))
            .collect()
    }

    /// Les réglages, la commande sans touche : chaque autre qui veut la même se voit, même après elle dans la table.
    fn ecrits_sans_elle(&self) -> BTreeMap<String, String> {
        let mut ecrits = reglages::avec(|r| r.raccourcis.clone());
        ecrits.insert(self.commande.cle().to_owned(), String::new());
        ecrits
    }

    /// Ce qui s'écrit pour les autres : les touches qui leur restent (R2921).
    fn pour_les_autres(&self) -> Vec<(Commande, String)> {
        let miennes = en_cours();
        if (self.touches.iter()).all(|t| miennes.touches(self.commande).any(|m| m == *t)) {
            return Vec::new();
        }
        let mut ecrits = self.ecrits_sans_elle();
        let mut autres: Vec<(Commande, String)> = Vec::new();
        loop {
            let table = sur_ce_clavier(&ecrits);
            let mut touches = self.touches.iter();
            let Some(autre) = touches.find_map(|t| table.prise_par(*t, self.commande)) else {
                return autres;
            };
            let deja = autres.iter().position(|(commande, _)| *commande == autre);
            let reste = match deja {
                Some(_) => String::new(),
                None => {
                    Touche::ecrire_toutes(&table.ecrites_sans(autre, |t| self.touches.contains(&t)))
                }
            };
            ecrits.insert(autre.cle().to_owned(), reste.clone());
            match deja {
                Some(rang) => autres[rang].1 = reste,
                None => autres.push((autre, reste)),
            }
        }
    }
}

/// Les touches de ce clavier que nomme `ecrite`, telles qu'une [`Frappe`] les dira, celle qui se montre d'abord (R2869) :
/// en QWERTY, « Ctrl+! » est Ctrl+Maj+1, et « Ctrl+Maj+= » Ctrl+Maj+plus. Aucune si rien n'y écrit ce signe.
/// `place_du_signe` : voir [`recif_sys::clavier::place_du_signe`].
fn nommees(ecrite: Touche, place_du_signe: impl Fn(char) -> Option<(u8, bool)>) -> Vec<Touche> {
    let signe = match ecrite.code {
        Code::Signe(c) => c,
        Code::Lettre(c) if !c.is_ascii() => c,
        _ => return vec![ecrite],
    };
    let Some((touche, avec_maj)) = place_du_signe(signe) else {
        return Vec::new();
    };
    let maj = ecrite.maj || avec_maj;
    let code = match touche {
        b'0'..=b'9' => Code::Chiffre(touche - b'0'),
        _ if maj == avec_maj => ecrite.code,
        // Maj en fait un autre signe.
        _ => ('!'..='~')
            .chain('\u{a1}'..='\u{ff}')
            .find(|c| place_du_signe(*c) == Some((touche, true)))
            .and_then(Code::du_signe)
            .unwrap_or(ecrite.code),
    };
    let du_clavier = Touche {
        maj,
        code,
        ..ecrite
    };
    // Le pavé numérique l'écrit sans Maj.
    if du_clavier != ecrite && !ecrite.maj && "+-*/.".contains(signe) {
        return vec![ecrite, du_clavier];
    }
    vec![du_clavier]
}

/// Une touche telle que Slint la donne : son texte ou sa [`Key`], et ce qui est tenu avec elle.
#[derive(Clone, Copy, Debug)]
pub struct Frappe<'a> {
    pub texte: &'a str,
    pub ctrl: bool,
    pub maj: bool,
    pub alt: bool,
}

impl Frappe<'_> {
    /// Son seul caractère ; `None` sinon.
    pub fn signe(self) -> Option<char> {
        let mut signes = self.texte.chars();
        signes.next().filter(|_| signes.next().is_none())
    }

    /// La touche ; `None` pour ce qu'aucun raccourci ne nomme (Ctrl seul, Pause). `touche_du_signe` : voir
    /// [`recif_sys::clavier::touche_du_signe`].
    pub fn touche(self, touche_du_signe: impl Fn(char) -> Option<u8>) -> Option<Touche> {
        Some(Touche {
            ctrl: self.ctrl,
            maj: self.maj,
            alt: self.alt,
            code: code_de(self.signe()?, touche_du_signe)?,
        })
    }

    /// La commande de cette touche dans `raccourcis`, pressée là.
    pub fn commande(
        self,
        raccourcis: &Raccourcis,
        portee: Portee,
        touche_du_signe: impl Fn(char) -> Option<u8>,
    ) -> Option<Commande> {
        raccourcis.commande(self.touche(touche_du_signe)?, portee)
    }
}

fn code_de(c: char, touche_du_signe: impl Fn(char) -> Option<u8>) -> Option<Code> {
    let nommees = [
        (Key::Delete, Nommee::Suppr),
        (Key::Insert, Nommee::Inser),
        (Key::PageUp, Nommee::PagePrec),
        (Key::PageDown, Nommee::PageSuiv),
        (Key::Space, Nommee::Espace),
        (Key::Return, Nommee::Entree),
        (Key::Escape, Nommee::Echap),
        (Key::Tab, Nommee::Tab),
        (Key::Backtab, Nommee::Tab),
        (Key::Backspace, Nommee::RetourArriere),
        (Key::Home, Nommee::Origine),
        (Key::End, Nommee::Fin),
        (Key::LeftArrow, Nommee::Gauche),
        (Key::RightArrow, Nommee::Droite),
        (Key::UpArrow, Nommee::Haut),
        (Key::DownArrow, Nommee::Bas),
        (Key::Menu, Nommee::Menu),
    ];
    if let Some((_, nommee)) = nommees.into_iter().find(|(k, _)| c == char::from(*k)) {
        return Some(Code::Nommee(nommee));
    }
    // F1 à F24 se suivent.
    if (char::from(Key::F1)..=char::from(Key::F24)).contains(&c) {
        let rang = u32::from(c) - u32::from(char::from(Key::F1));
        return u8::try_from(rang + 1).ok().map(Code::F);
    }
    if c.is_ascii_alphabetic() {
        return Code::du_signe(c);
    }
    // Un chiffre est à sa touche, quoi qu'elle écrive (R814). Le verrouillage majuscule peut donner une capitale
    // qu'aucune touche n'écrit seule : « É ».
    let minuscule = || c.to_lowercase().next().filter(|&minuscule| minuscule != c);
    match touche_du_signe(c).or_else(|| touche_du_signe(minuscule()?)) {
        Some(chiffre @ b'0'..=b'9') => Some(Code::Chiffre(chiffre - b'0')),
        _ => Code::du_signe(c),
    }
}

#[cfg(test)]
mod tests;
