//! Ce que fait un dépôt (copier, déplacer, lier) selon ce que la source permet, la cible et les
//! touches tenues, et les dépôts qu'on refuse d'avance ; ce qui reçoit un dépôt sous le pointeur
//! (la carte des cibles), et le défilement de la liste pendant son survol. Logique pure, aucun
//! accès au disque.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::rc::Rc;
use std::time::Duration;

use crate::chemin::{CleDeChemin, meme_chemin, memes_composants};
use crate::chrome::RectLogique;
use crate::disposition::Cote;
use crate::grille::Grille;

/// Un ensemble d'effets de dépôt : les valeurs de `DROPEFFECT`. (Le nom évite
/// `navigation::Effets`, déjà pris dans l'exe.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffetsDepot(pub u32);

impl EffetsDepot {
    pub const AUCUN: Self = Self(0);
    pub const COPIE: Self = Self(1);
    pub const DEPLACEMENT: Self = Self(2);
    pub const LIEN: Self = Self(4);
    pub const TOUS: Self = Self(7);
    /// Ceux qui laissent la source où elle est.
    pub const SANS_DEPLACER: Self = Self(5);

    /// Vrai si tous les effets de `autre` sont là (`AUCUN` est toujours contenu).
    pub fn contient(self, autre: Self) -> bool {
        self.0 & autre.0 == autre.0
    }

    /// Les effets communs aux deux ensembles.
    pub fn inter(self, autre: Self) -> Self {
        Self(self.0 & autre.0)
    }
}

/// Les touches tenues pendant le dépôt, et le bouton du glissé.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touches {
    pub ctrl: bool,
    pub maj: bool,
    pub alt: bool,
    /// Le glissé se fait au bouton droit : au dépôt, un menu propose les effets au lieu d'en
    /// choisir un (R209). L'effet par défaut, celui du bouton gauche, y est en gras.
    pub droit: bool,
}

/// Ce qui identifie le volume d'un chemin : sa lettre, ou son partage UNC, sans casse.
fn volume(chemin: &Path) -> Option<String> {
    match chemin.components().next() {
        Some(Component::Prefix(p)) => Some(cle_du_prefixe(p.kind(), p.as_os_str())),
        _ => None,
    }
}

/// La clé d'un préfixe, sans casse ni forme `\\?\` : `\\?\D:` vaut `D:`.
fn cle_du_prefixe(prefixe: Prefix<'_>, brut: &OsStr) -> String {
    let cle = |texte: &OsStr| texte.to_string_lossy().to_lowercase();
    match prefixe {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => {
            format!("{}:", char::from(l.to_ascii_lowercase()))
        }
        Prefix::UNC(serveur, partage) | Prefix::VerbatimUNC(serveur, partage) => {
            format!("\\\\{}\\{}", cle(serveur), cle(partage))
        }
        _ => cle(brut),
    }
}

/// Deux composants de chemin désignent la même chose : les préfixes par leur volume, les
/// autres sans casse.
fn meme_composant(a: Component<'_>, b: Component<'_>) -> bool {
    match (a, b) {
        (Component::Prefix(a), Component::Prefix(b)) => {
            cle_du_prefixe(a.kind(), a.as_os_str()) == cle_du_prefixe(b.kind(), b.as_os_str())
        }
        (Component::Prefix(_), _) | (_, Component::Prefix(_)) => false,
        (a, b) => meme_chemin(a.as_os_str(), b.as_os_str()),
    }
}

/// Vrai si les deux chemins sont sur le même volume (même lettre, ou même partage UNC).
/// Un chemin sans préfixe n'est sur aucun volume connu.
pub fn meme_volume(a: &Path, b: &Path) -> bool {
    match (volume(a), volume(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// L'effet d'un dépôt, comme l'explorateur : sans touche, déplacer sur le même volume et copier
/// ailleurs (ou l'autre effet permis, à défaut) ; Ctrl copie, Maj déplace ; Alt, Ctrl+Maj
/// demandent un raccourci, que Récif ne crée pas.
pub fn effet_du_depot(permis: EffetsDepot, touches: Touches, meme_volume: bool) -> EffetsDepot {
    use EffetsDepot as E;
    let voulu = match (touches.ctrl, touches.maj, touches.alt) {
        (_, _, true) | (true, true, _) => return E::AUCUN,
        (true, false, false) => E::COPIE,
        (false, true, false) => E::DEPLACEMENT,
        (false, false, false) => {
            let (premier, second) = if meme_volume {
                (E::DEPLACEMENT, E::COPIE)
            } else {
                (E::COPIE, E::DEPLACEMENT)
            };
            return [premier, second]
                .into_iter()
                .find(|e| permis.contient(*e))
                .unwrap_or(E::AUCUN);
        }
    };
    if permis.contient(voulu) {
        voulu
    } else {
        E::AUCUN
    }
}

/// Pourquoi un dépôt est refusé d'avance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refus {
    DansLuiMeme,
    DejaIci,
}

impl Refus {
    pub fn texte(self) -> &'static str {
        match self {
            Self::DansLuiMeme => "Un dossier ne peut pas être collé dans lui-même.",
            Self::DejaIci => "Ces éléments sont déjà ici.",
        }
    }
}

impl fmt::Display for Refus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.texte())
    }
}

/// Vrai si `chemin` est `dossier` ou se trouve dessous (casse ignorée, composant par composant ;
/// `\\?\D:` vaut `D:`). Aucune normalisation : `..` reste un composant comme un autre.
pub fn est_dans(chemin: &Path, dossier: &Path) -> bool {
    let mut dessous = chemin.components();
    dossier
        .components()
        .all(|d| dessous.next().is_some_and(|c| meme_composant(c, d)))
}

/// Des dossiers dont on demande, de beaucoup de chemins, s'ils sont dessous.
pub struct Dossiers(HashSet<CleDeChemin>);

impl Dossiers {
    pub fn de<'a>(chemins: impl IntoIterator<Item = &'a Path>) -> Self {
        Self((chemins.into_iter().map(CleDeChemin::des_composants)).collect())
    }

    /// Vrai si l'un d'eux contient `chemin`, à n'importe quelle profondeur ; aucun ne se contient
    /// lui-même.
    pub fn contiennent(&self, chemin: &Path) -> bool {
        let mut parents = chemin.ancestors().skip(1);
        !self.0.is_empty() && parents.any(|p| self.0.contains(&CleDeChemin::des_composants(p)))
    }
}

/// Le dépôt qu'on refuse sans rien tenter : un élément dans lui-même (ou dans l'un de ses
/// sous-dossiers), ou un déplacement vers le dossier où tout est déjà.
pub fn refus_du_depot(sources: &[PathBuf], cible: &Path, effet: EffetsDepot) -> Option<Refus> {
    if effet == EffetsDepot::AUCUN {
        return None;
    }
    if sources.iter().any(|s| est_dans(cible, s)) {
        return Some(Refus::DansLuiMeme);
    }
    let deja_ici = effet == EffetsDepot::DEPLACEMENT
        && !sources.is_empty()
        && sources.iter().all(|s| {
            s.parent()
                .is_some_and(|p| est_dans(p, cible) && est_dans(cible, p))
        });
    deja_ici.then_some(Refus::DejaIci)
}

/// Les effets que le menu d'un dépôt au bouton droit propose, dans son ordre (déplacer, puis
/// copier) : ceux que la source `permis` et qu'un dépôt de `sources` dans `cible` ne refuse pas.
/// Dans le dossier d'origine, seule la copie reste (elle y fait « x - Copie », R216).
pub fn effets_proposes(permis: EffetsDepot, sources: &[PathBuf], cible: &Path) -> Vec<EffetsDepot> {
    [EffetsDepot::DEPLACEMENT, EffetsDepot::COPIE]
        .into_iter()
        .filter(|&effet| permis.contient(effet) && refus_du_depot(sources, cible, effet).is_none())
        .collect()
}

/// L'effet d'un dépôt de `sources` dans `cible` ([`effet_du_depot`], sur le volume de la
/// première source), `AUCUN` s'il est refusé d'avance. Au bouton droit, faute de cet effet, le
/// premier que son menu propose : le survol montre qu'un dépôt est possible, et le menu met
/// l'effet rendu en gras.
pub fn effet_permis(
    permis: EffetsDepot,
    touches: Touches,
    sources: &[PathBuf],
    cible: &Path,
) -> EffetsDepot {
    let Some(premiere) = sources.first() else {
        return EffetsDepot::AUCUN;
    };
    let effet = effet_du_depot(permis, touches, meme_volume(premiere, cible));
    if effet != EffetsDepot::AUCUN && refus_du_depot(sources, cible, effet).is_none() {
        return effet;
    }
    if touches.droit {
        return effets_proposes(permis, sources, cible)
            .first()
            .copied()
            .unwrap_or(EffetsDepot::AUCUN);
    }
    EffetsDepot::AUCUN
}

/// Ce qui reçoit un dépôt dans une fenêtre ; dans un panneau, avec son côté.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cible {
    /// La liste elle-même : son en-tête, ou le vide sous sa dernière ligne.
    Liste(Cote),
    /// La ligne de ce rang (dans toutes les entrées du dossier, vues ou non).
    Ligne(Cote, usize),
    /// Le segment de ce rang dans le chemin de la barre d'adresse.
    Segment(Cote, usize),
    Onglet(Cote, usize),
    Favori(usize),
    /// Une page de la barre latérale : le dépôt s'y ajoute.
    Page(usize),
    /// Un lieu de la barre latérale (la corbeille) : rien ne s'y dépose, et le geste le dit.
    Lieu(usize),
    Disque(usize),
}

impl Cible {
    /// Le côté du panneau visé ; `None` dans la barre latérale.
    pub fn cote(self) -> Option<Cote> {
        match self {
            Cible::Liste(cote)
            | Cible::Ligne(cote, _)
            | Cible::Segment(cote, _)
            | Cible::Onglet(cote, _) => Some(cote),
            Cible::Favori(_) | Cible::Page(_) | Cible::Lieu(_) | Cible::Disque(_) => None,
        }
    }
}

/// Les zones où l'on dépose, en pixels logiques de la fenêtre, telles que Slint les annonce :
/// chacune ne couvre que la part visible de son élément (un onglet glissé hors de sa bande, un
/// favori défilé hors de la barre latérale n'en ont pas).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarteDesCibles {
    /// Par le rang de leur côté ; `None` pour un panneau qui ne se montre pas.
    pub panneaux: [Option<CarteDuPanneau>; 2],
    pub favoris: Vec<RectLogique>,
    pub pages: Vec<RectLogique>,
    pub lieux: Vec<RectLogique>,
    pub disques: Vec<RectLogique>,
}

/// Les zones d'un panneau.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarteDuPanneau {
    /// Les éléments : la vue de la liste, de toute la largeur de la liste.
    pub liste: Option<RectLogique>,
    /// Ce qui est au-dessus des lignes dans la liste : l'en-tête et son écart.
    pub entete: Option<RectLogique>,
    /// Le défilement de la vue, en pixels logiques depuis le haut du premier élément.
    pub defilement: f32,
    /// La place des éléments, et ce qui sépare de chaque côté le bord de `liste` du leur.
    pub grille: Rc<Grille>,
    pub retrait: f32,
    pub onglets: Vec<RectLogique>,
    pub segments: Vec<RectLogique>,
}

/// Le rang de la première de ces zones qui contient le point `(x, y)`.
fn zone_au_point(zones: &[RectLogique], echelle: f32, x: i32, y: i32) -> Option<usize> {
    zones.iter().position(|r| r.contient(echelle, x, y))
}

/// Ce qui reçoit un dépôt au point `(x, y)`, en pixels physiques du client, à l'`echelle` de la
/// fenêtre. Dans la liste, l'élément qui est sous le point ; entre deux, sous le dernier et dans
/// l'en-tête, la liste elle-même. `None` hors de toute zone.
pub fn cible_a(carte: &CarteDesCibles, echelle: f32, x: i32, y: i32) -> Option<Cible> {
    let dans = |zones: &[RectLogique]| zone_au_point(zones, echelle, x, y);
    (Cote::TOUS.into_iter())
        .find_map(|cote| {
            let panneau = carte.panneaux[cote.rang()].as_ref()?;
            cible_du_panneau(panneau, cote, echelle, x, y)
        })
        .or_else(|| dans(&carte.favoris).map(Cible::Favori))
        .or_else(|| dans(&carte.pages).map(Cible::Page))
        .or_else(|| dans(&carte.lieux).map(Cible::Lieu))
        .or_else(|| dans(&carte.disques).map(Cible::Disque))
}

/// Le même, dans le panneau de ce côté.
fn cible_du_panneau(
    carte: &CarteDuPanneau,
    cote: Cote,
    echelle: f32,
    x: i32,
    y: i32,
) -> Option<Cible> {
    if let Some(i) = zone_au_point(&carte.onglets, echelle, x, y) {
        return Some(Cible::Onglet(cote, i));
    }
    if let Some(i) = zone_au_point(&carte.segments, echelle, x, y) {
        return Some(Cible::Segment(cote, i));
    }
    if carte.entete.is_some_and(|r| r.contient(echelle, x, y)) {
        return Some(Cible::Liste(cote));
    }
    let liste = carte.liste.filter(|r| r.contient(echelle, x, y))?;
    // Le bord de la liste, à gauche et à droite, vaut l'élément qu'il touche.
    let largeur = (liste.largeur - 2.0 * carte.retrait).max(0.0);
    let dans_la_largeur = (x as f32 / echelle - liste.x - carte.retrait)
        .min(largeur.next_down())
        .max(0.0);
    let dans_le_contenu = y as f32 / echelle - liste.y + carte.defilement;
    let rang = carte.grille.rang_au_point(dans_la_largeur, dans_le_contenu);
    Some(rang.map_or(Cible::Liste(cote), |rang| Cible::Ligne(cote, rang)))
}

/// La bande, en pixels logiques, au haut et au bas des lignes où le survol d'un dépôt fait
/// défiler la liste, comme dans l'explorateur.
pub const BANDE_DE_DEFILEMENT: f32 = 30.0;
/// Ce dont la liste défile à chaque tic de ce défilement, en pixels logiques.
pub const PAS_DE_DEFILEMENT: f32 = 10.0;
/// La cadence de ces tics.
pub const TIC_DE_DEFILEMENT: Duration = Duration::from_millis(50);

/// Le sens d'un défilement pendant le survol d'un dépôt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Defilement {
    Haut,
    Bas,
}

/// Le défilement `haut` de la liste de `carte`, borné : son dernier élément au bas de la vue.
fn borner(carte: &CarteDuPanneau, haut: f32) -> f32 {
    let hauteur = carte.liste.map_or(0.0, |r| r.hauteur);
    carte.grille.borner(haut, hauteur)
}

/// Le côté et le sens où une liste défile quand un dépôt survole le point `(x, y)` (pixels
/// physiques du client) : dans la bande du haut des lignes, vers le haut ; dans celle du bas, vers le bas ;
/// une vue plus basse que deux bandes se partage en son milieu. `None` hors de ces bandes, hors
/// des lignes, et quand il ne reste rien à défiler de ce côté.
pub fn defilement_au_point(
    carte: &CarteDesCibles,
    echelle: f32,
    x: i32,
    y: i32,
) -> Option<(Cote, Defilement)> {
    Cote::TOUS.into_iter().find_map(|cote| {
        let panneau = carte.panneaux[cote.rang()].as_ref()?;
        Some((cote, defilement_du_panneau(panneau, echelle, x, y)?))
    })
}

/// Le même, dans un panneau.
fn defilement_du_panneau(
    carte: &CarteDuPanneau,
    echelle: f32,
    x: i32,
    y: i32,
) -> Option<Defilement> {
    let liste = carte.liste.filter(|r| r.contient(echelle, x, y))?;
    let dans_la_vue = y as f32 / echelle - liste.y;
    let bande = BANDE_DE_DEFILEMENT.min(liste.hauteur / 2.0);
    if dans_la_vue < bande {
        (carte.defilement > 0.0).then_some(Defilement::Haut)
    } else if dans_la_vue >= liste.hauteur - bande {
        (carte.defilement < borner(carte, f32::INFINITY)).then_some(Defilement::Bas)
    } else {
        None
    }
}

/// Le défilement après un tic dans `sens` : un pas fixe, borné au contenu (jamais au-dessus de
/// la première ligne, ni la dernière au-dessus du bas de la vue).
pub fn defilement_suivant(carte: &CarteDuPanneau, sens: Defilement) -> f32 {
    let pas = match sens {
        Defilement::Haut => -PAS_DE_DEFILEMENT,
        Defilement::Bas => PAS_DE_DEFILEMENT,
    };
    borner(carte, carte.defilement + pas)
}

/// Retire de `sources`, à déplacer dans `dossier`, celles qui viennent d'y arriver ; `arrives` : ce qui
/// a été déplacé, d'où vers où.
pub fn retirer_les_arrives(
    sources: &mut Vec<PathBuf>,
    dossier: &Path,
    arrives: &[(PathBuf, PathBuf)],
) {
    let ici = |apres: &Path| apres.parent().is_some_and(|d| memes_composants(d, dossier));
    let arrives: HashSet<_> = (arrives.iter())
        .filter(|(_, apres)| ici(apres))
        .map(|(avant, _)| CleDeChemin::des_composants(avant))
        .collect();
    sources.retain(|source| !arrives.contains(&CleDeChemin::des_composants(source)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chemin::REPLIS;
    use crate::grille::Forme;

    #[test]
    fn les_sources_arrivees_ne_se_redeplacent_pas() {
        let p = |chemin: &str| PathBuf::from(chemin);
        let mut sources = ["x", "y", "z"].map(|n| p(r"C:\a").join(n)).to_vec();
        let arrives = [
            (p(r"\\?\c:\A\X"), p(r"c:\B\x")),
            // Parti ailleurs.
            (p(r"C:\a\y"), p(r"C:\c\y")),
        ];
        retirer_les_arrives(&mut sources, Path::new(r"C:\b"), &arrives);
        assert_eq!(sources, [p(r"C:\a\y"), p(r"C:\a\z")]);
    }

    #[test]
    fn les_sources_arrivees_ne_se_comparent_pas_chacune_a_toutes() {
        let travail = |n: usize| {
            let nom = |i: usize| PathBuf::from(format!(r"C:\a\{i}"));
            let mut sources: Vec<_> = (0..2 * n).map(nom).collect();
            let arrives: Vec<_> = (n..2 * n)
                .map(|i| (nom(i), PathBuf::from(format!(r"C:\b\{i}"))))
                .collect();
            let avant = REPLIS.get();
            retirer_les_arrives(&mut sources, Path::new(r"C:\b"), &arrives);
            assert_eq!(sources.len(), n);
            REPLIS.get() - avant
        };
        assert_eq!(travail(200), 2 * travail(100));
    }

    #[test]
    fn effets_comme_l_explorateur() {
        use EffetsDepot as E;
        let tout = E(E::COPIE.0 | E::DEPLACEMENT.0 | E::LIEN.0);
        let sans = Touches::default();
        assert_eq!(effet_du_depot(tout, sans, true), E::DEPLACEMENT);
        assert_eq!(effet_du_depot(tout, sans, false), E::COPIE);
        assert_eq!(
            effet_du_depot(tout, Touches { ctrl: true, ..sans }, true),
            E::COPIE
        );
        assert_eq!(
            effet_du_depot(tout, Touches { maj: true, ..sans }, false),
            E::DEPLACEMENT
        );
        assert_eq!(
            effet_du_depot(tout, Touches { alt: true, ..sans }, true),
            E::AUCUN
        );
        let ctrl_maj = Touches {
            ctrl: true,
            maj: true,
            ..sans
        };
        assert_eq!(effet_du_depot(tout, ctrl_maj, true), E::AUCUN);
        assert_eq!(effet_du_depot(E::COPIE, sans, true), E::COPIE); // repli sans touche
        assert_eq!(effet_du_depot(E::DEPLACEMENT, sans, false), E::DEPLACEMENT);
        assert_eq!(effet_du_depot(E::LIEN, sans, true), E::AUCUN);
        assert_eq!(
            effet_du_depot(E::COPIE, Touches { maj: true, ..sans }, true),
            E::AUCUN
        );
    }

    #[test]
    fn ensembles_d_effets() {
        use EffetsDepot as E;
        let copie_lien = E(E::COPIE.0 | E::LIEN.0);
        assert!(copie_lien.contient(E::COPIE));
        assert!(!copie_lien.contient(E::DEPLACEMENT));
        assert_eq!(copie_lien.inter(E(E::COPIE.0 | E::DEPLACEMENT.0)), E::COPIE);
    }

    fn chemins(liste: &[&str]) -> Vec<PathBuf> {
        liste.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn depot_sur_soi() {
        use EffetsDepot as E;
        let photos = chemins(&[r"D:\a\Photos"]);
        for effet in [E::COPIE, E::DEPLACEMENT] {
            assert_eq!(
                refus_du_depot(&photos, Path::new(r"D:\a\Photos\2024"), effet),
                Some(Refus::DansLuiMeme)
            );
            assert_eq!(
                refus_du_depot(&photos, Path::new(r"D:\a\Photos"), effet),
                Some(Refus::DansLuiMeme)
            );
            // casse mêlée
            assert_eq!(
                refus_du_depot(&photos, Path::new(r"d:\A\photos\x"), effet),
                Some(Refus::DansLuiMeme)
            );
        }
        // un nom qui ne fait que commencer pareil n'est pas dedans
        assert_eq!(
            refus_du_depot(&photos, Path::new(r"D:\a\Photos2"), E::COPIE),
            None
        );
        let fichier = chemins(&[r"D:\a\x.txt"]);
        assert_eq!(
            refus_du_depot(&fichier, Path::new(r"D:\a"), E::DEPLACEMENT),
            Some(Refus::DejaIci)
        );
        assert_eq!(
            refus_du_depot(&fichier, Path::new(r"d:\A"), E::DEPLACEMENT),
            Some(Refus::DejaIci)
        );
        assert_eq!(refus_du_depot(&fichier, Path::new(r"D:\a"), E::COPIE), None);
        assert_eq!(refus_du_depot(&fichier, Path::new(r"D:\a"), E::LIEN), None);
        assert_eq!(refus_du_depot(&fichier, Path::new(r"D:\a"), E::AUCUN), None);
        // une source d'ailleurs : le déplacement a lieu d'être
        let mixte = chemins(&[r"D:\a\x.txt", r"D:\b\y.txt"]);
        assert_eq!(
            refus_du_depot(&mixte, Path::new(r"D:\a"), E::DEPLACEMENT),
            None
        );
    }

    #[test]
    fn depot_sur_soi_avec_des_formes_de_chemin_melees() {
        use EffetsDepot as E;
        let photos = chemins(&[r"\\?\D:\a\Photos"]);
        assert_eq!(
            refus_du_depot(&photos, Path::new(r"d:\A\photos\2024"), E::COPIE),
            Some(Refus::DansLuiMeme)
        );
        let fichier = chemins(&[r"D:\a\x.txt"]);
        assert_eq!(
            refus_du_depot(&fichier, Path::new(r"\\?\d:\a"), E::DEPLACEMENT),
            Some(Refus::DejaIci)
        );
        // un autre volume n'est jamais dedans
        assert_eq!(
            refus_du_depot(&photos, Path::new(r"E:\a\Photos"), E::COPIE),
            None
        );
    }

    #[test]
    fn effets_du_bouton_droit() {
        use EffetsDepot as E;
        let tout = E(E::COPIE.0 | E::DEPLACEMENT.0 | E::LIEN.0);
        let x = chemins(&[r"D:\a\x.txt"]);
        let ailleurs = Path::new(r"D:\b");
        let origine = Path::new(r"D:\a");
        let sans = Touches::default();
        let droit = Touches {
            droit: true,
            ..sans
        };
        // Le menu propose déplacer puis copier, ce que la source permet.
        assert_eq!(
            effets_proposes(tout, &x, ailleurs),
            [E::DEPLACEMENT, E::COPIE]
        );
        assert_eq!(effets_proposes(E::COPIE, &x, ailleurs), [E::COPIE]);
        // Dans le dossier d'origine, seule la copie reste (« x - Copie »).
        assert_eq!(effets_proposes(tout, &x, origine), [E::COPIE]);
        // Un dossier dans lui-même : rien.
        let a = chemins(&[r"D:\a"]);
        assert!(effets_proposes(tout, &a, Path::new(r"D:\a\sous")).is_empty());

        // L'effet du survol : celui du bouton gauche, refus compris…
        assert_eq!(effet_permis(tout, sans, &x, ailleurs), E::DEPLACEMENT);
        assert_eq!(effet_permis(tout, sans, &x, origine), E::AUCUN);
        let ctrl = Touches { ctrl: true, ..sans };
        assert_eq!(effet_permis(tout, ctrl, &x, origine), E::COPIE);
        // … et au bouton droit, faute de lui, le premier que le menu propose.
        assert_eq!(effet_permis(tout, droit, &x, ailleurs), E::DEPLACEMENT);
        assert_eq!(effet_permis(tout, droit, &x, origine), E::COPIE);
        let droit_alt = Touches { alt: true, ..droit };
        assert_eq!(effet_permis(tout, droit_alt, &x, ailleurs), E::DEPLACEMENT);
        assert_eq!(
            effet_permis(tout, droit, &a, Path::new(r"D:\a\s")),
            E::AUCUN
        );
        assert_eq!(effet_permis(tout, droit, &[], ailleurs), E::AUCUN);
    }

    #[cfg(windows)]
    #[test]
    fn depot_sur_soi_avec_une_unite_isolee() {
        use EffetsDepot as E;
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let mut unites: Vec<u16> = r"D:\a\Dossier".encode_utf16().collect();
        unites.push(0xD800); // unité haute sans sa basse : pas de l'Unicode valide
        let dossier = PathBuf::from(OsString::from_wide(&unites));
        let dedans = dossier.join("sous");
        assert!(dossier.to_str().is_none());
        assert_eq!(
            refus_du_depot(std::slice::from_ref(&dossier), &dedans, E::COPIE),
            Some(Refus::DansLuiMeme)
        );
        // même texte abîmé, autre unité : ce ne sont pas les mêmes noms
        let mut autres = unites.clone();
        *autres.last_mut().unwrap() = 0xD801;
        let autre = PathBuf::from(OsString::from_wide(&autres));
        assert_eq!(refus_du_depot(&[dossier], &autre, E::COPIE), None);
    }

    #[test]
    fn volumes() {
        let vol = |a: &str, b: &str| meme_volume(Path::new(a), Path::new(b));
        assert!(vol(r"C:\x", r"c:\y"));
        assert!(!vol(r"C:\", r"D:\"));
        assert!(vol(r"\\srv\a\x", r"\\SRV\A\y"));
        assert!(!vol(r"\\srv\a", r"\\srv\b"));
        assert!(vol(r"\\?\C:\x", r"C:\y"));
        assert!(!vol(r"C:\x", r"\\srv\a\x"));
        assert!(!vol("relatif", "autre"));
    }

    #[test]
    fn messages_de_refus() {
        assert_eq!(
            Refus::DansLuiMeme.to_string(),
            "Un dossier ne peut pas être collé dans lui-même."
        );
        assert_eq!(Refus::DejaIci.to_string(), "Ces éléments sont déjà ici.");
    }

    fn rect(x: f32, y: f32, largeur: f32, hauteur: f32) -> RectLogique {
        RectLogique {
            x,
            y,
            largeur,
            hauteur,
        }
    }

    /// Les Détails de `n` éléments, à 8 px des bords de leur zone de 800 px.
    fn grille(n: usize) -> Rc<Grille> {
        Rc::new(Grille::nouvelle(Forme::details(784.0), n, &[]))
    }

    /// L'en-tête à y = 88 (32 px), les lignes (la vue) à y = 120 sur 500 px, 30 px par ligne,
    /// 12 lignes, défilées de 45 px ; deux onglets, un segment.
    fn panneau_d_essai() -> CarteDuPanneau {
        CarteDuPanneau {
            liste: Some(rect(200.0, 120.0, 800.0, 500.0)),
            entete: Some(rect(200.0, 88.0, 800.0, 32.0)),
            defilement: 45.0,
            grille: grille(12),
            retrait: 8.0,
            onglets: vec![rect(260.0, 6.0, 180.0, 34.0), rect(442.0, 6.0, 180.0, 34.0)],
            segments: vec![rect(320.0, 54.0, 80.0, 26.0)],
        }
    }

    /// Un seul panneau, le premier.
    fn seul(panneau: CarteDuPanneau) -> CarteDesCibles {
        CarteDesCibles {
            panneaux: [Some(panneau), None],
            ..CarteDesCibles::default()
        }
    }

    /// Ce panneau, un favori et un disque.
    fn carte_d_essai() -> CarteDesCibles {
        CarteDesCibles {
            favoris: vec![rect(8.0, 80.0, 190.0, 30.0)],
            pages: vec![rect(8.0, 140.0, 190.0, 30.0)],
            lieux: vec![rect(8.0, 180.0, 190.0, 30.0)],
            disques: vec![rect(8.0, 200.0, 190.0, 40.0)],
            ..seul(panneau_d_essai())
        }
    }

    /// Deux panneaux côte à côte : le premier, et le même 900 px plus à droite, de 3 lignes, en
    /// haut de sa liste.
    fn carte_double() -> CarteDesCibles {
        let decale = |r: RectLogique| RectLogique {
            x: r.x + 900.0,
            ..r
        };
        let un = panneau_d_essai();
        let deux = CarteDuPanneau {
            liste: un.liste.map(decale),
            entete: un.entete.map(decale),
            defilement: 0.0,
            grille: grille(3),
            onglets: un.onglets.iter().copied().map(decale).collect(),
            segments: un.segments.iter().copied().map(decale).collect(),
            ..un
        };
        let mut carte = carte_d_essai();
        carte.panneaux[1] = Some(deux);
        carte
    }

    #[test]
    fn chaque_panneau_a_ses_cibles() {
        use Cote::{Premier, Second};
        let carte = carte_double();
        let a = |x, y| cible_a(&carte, 1.0, x, y);
        assert_eq!(a(400, 200), Some(Cible::Ligne(Premier, 4)));
        assert_eq!(a(1300, 200), Some(Cible::Ligne(Second, 2)));
        assert_eq!(a(1300, 100), Some(Cible::Liste(Second)));
        assert_eq!(a(1300, 300), Some(Cible::Liste(Second)));
        assert_eq!(a(300, 20), Some(Cible::Onglet(Premier, 0)));
        assert_eq!(a(1400, 20), Some(Cible::Onglet(Second, 1)));
        assert_eq!(a(1230, 60), Some(Cible::Segment(Second, 0)));
        // Entre les deux, rien ; la barre latérale n'est d'aucun côté.
        assert_eq!(a(1050, 200), None);
        assert_eq!(a(50, 90).map(Cible::cote), Some(None));
        assert_eq!(a(50, 150), Some(Cible::Page(0)));
        assert_eq!(a(50, 190), Some(Cible::Lieu(0)));
        assert_eq!(a(1300, 200).and_then(Cible::cote), Some(Second));
    }

    #[test]
    fn un_panneau_cache_n_a_pas_de_cible() {
        let mut carte = carte_double();
        carte.panneaux[0] = None;
        assert_eq!(cible_a(&carte, 1.0, 400, 200), None);
        assert_eq!(cible_a(&carte, 1.0, 300, 20), None);
        assert_eq!(
            cible_a(&carte, 1.0, 1300, 200),
            Some(Cible::Ligne(Cote::Second, 2))
        );
        assert_eq!(defilement_au_point(&carte, 1.0, 400, 125), None);
    }

    #[test]
    fn le_defilement_dit_son_cote() {
        let mut carte = carte_double();
        let sens = |carte: &CarteDesCibles, x, y| defilement_au_point(carte, 1.0, x, y);
        assert_eq!(
            sens(&carte, 400, 125),
            Some((Cote::Premier, Defilement::Haut))
        );
        // Le second tient dans sa vue : rien à défiler ; plus long, c'est lui qui défile.
        assert_eq!(sens(&carte, 1300, 619), None);
        if let Some(second) = &mut carte.panneaux[1] {
            second.grille = grille(40);
        }
        assert_eq!(
            sens(&carte, 1300, 619),
            Some((Cote::Second, Defilement::Bas))
        );
    }

    #[test]
    fn cible_sous_le_pointeur() {
        let carte = carte_d_essai();
        // (200 − 120 + 45) / 30 = 4,17 : la cinquième ligne.
        assert_eq!(
            cible_a(&carte, 1.0, 400, 200),
            Some(Cible::Ligne(Cote::Premier, 4))
        );
        assert_eq!(
            cible_a(&carte, 1.5, 600, 300),
            Some(Cible::Ligne(Cote::Premier, 4))
        );
        // Le haut de la vue montre la fin de la deuxième ligne.
        assert_eq!(
            cible_a(&carte, 1.0, 400, 120),
            Some(Cible::Ligne(Cote::Premier, 1))
        );
        // L'en-tête, et le vide sous la dernière ligne : la liste elle-même.
        assert_eq!(
            cible_a(&carte, 1.0, 400, 100),
            Some(Cible::Liste(Cote::Premier))
        );
        assert_eq!(
            cible_a(&carte, 1.0, 400, 500),
            Some(Cible::Liste(Cote::Premier))
        );
        assert_eq!(
            cible_a(&carte, 1.0, 300, 20),
            Some(Cible::Onglet(Cote::Premier, 0))
        );
        assert_eq!(
            cible_a(&carte, 1.0, 500, 20),
            Some(Cible::Onglet(Cote::Premier, 1))
        );
        assert_eq!(
            cible_a(&carte, 1.5, 510, 100),
            Some(Cible::Segment(Cote::Premier, 0))
        );
        assert_eq!(cible_a(&carte, 1.0, 50, 90), Some(Cible::Favori(0)));
        assert_eq!(cible_a(&carte, 1.0, 50, 239), Some(Cible::Disque(0)));
        // Hors de tout : la barre d'état, le vide de la barre latérale, le bord droit exclu.
        assert_eq!(cible_a(&carte, 1.0, 50, 700), None);
        assert_eq!(cible_a(&carte, 1.0, 50, 240), None);
        assert_eq!(cible_a(&carte, 1.0, 1000, 200), None);
        // Sans zones annoncées, rien ne reçoit.
        assert_eq!(cible_a(&CarteDesCibles::default(), 1.0, 400, 200), None);
    }

    #[test]
    fn le_bord_de_la_liste_vaut_l_element_qu_il_touche() {
        let carte = carte_d_essai();
        // La zone va de 200 à 1000, les lignes de 208 à 992 : leur marge est à elles.
        for x in [200, 207, 208, 991, 992, 999] {
            let cible = cible_a(&carte, 1.0, x, 200);
            assert_eq!(cible, Some(Cible::Ligne(Cote::Premier, 4)), "x = {x}");
        }
        assert_eq!(cible_a(&carte, 1.0, 1000, 200), None);
    }

    #[test]
    fn defilement_pendant_le_survol() {
        // 30 lignes de 30 px dans une vue de 300 px : 600 px à défiler.
        let carte = CarteDuPanneau {
            liste: Some(rect(200.0, 120.0, 800.0, 300.0)),
            grille: grille(30),
            retrait: 8.0,
            defilement: 45.0,
            ..CarteDuPanneau::default()
        };
        let sens = |carte: &CarteDuPanneau, echelle, x, y| {
            defilement_au_point(&seul(carte.clone()), echelle, x, y).map(|(_, sens)| sens)
        };
        // Les bandes de 30 px du haut et du bas de la vue, à toute échelle.
        assert_eq!(sens(&carte, 1.0, 400, 125), Some(Defilement::Haut));
        assert_eq!(sens(&carte, 1.0, 400, 149), Some(Defilement::Haut));
        assert_eq!(sens(&carte, 1.0, 400, 150), None);
        assert_eq!(sens(&carte, 1.0, 400, 389), None);
        assert_eq!(sens(&carte, 1.0, 400, 390), Some(Defilement::Bas));
        assert_eq!(sens(&carte, 1.0, 400, 419), Some(Defilement::Bas));
        assert_eq!(sens(&carte, 1.5, 600, 187), Some(Defilement::Haut));
        assert_eq!(sens(&carte, 1.5, 600, 600), Some(Defilement::Bas));
        // Hors de la vue : l'en-tête au-dessus, la barre d'état dessous, le côté.
        assert_eq!(sens(&carte, 1.0, 400, 110), None);
        assert_eq!(sens(&carte, 1.0, 400, 420), None);
        assert_eq!(sens(&carte, 1.0, 1000, 125), None);
        // Rien à défiler de ce côté : aucun défilement.
        let en_haut = CarteDuPanneau {
            defilement: 0.0,
            ..carte.clone()
        };
        assert_eq!(sens(&en_haut, 1.0, 400, 125), None);
        assert_eq!(sens(&en_haut, 1.0, 400, 400), Some(Defilement::Bas));
        let en_bas = CarteDuPanneau {
            defilement: 600.0,
            ..carte.clone()
        };
        assert_eq!(sens(&en_bas, 1.0, 400, 400), None);
        let courte = CarteDuPanneau {
            grille: grille(5),
            defilement: 0.0,
            ..carte.clone()
        };
        assert_eq!(sens(&courte, 1.0, 400, 400), None);
        // Une vue plus basse que deux bandes : sa moitié haute monte, sa moitié basse descend.
        let basse = CarteDuPanneau {
            liste: Some(rect(200.0, 120.0, 800.0, 40.0)),
            ..carte.clone()
        };
        assert_eq!(sens(&basse, 1.0, 400, 139), Some(Defilement::Haut));
        assert_eq!(sens(&basse, 1.0, 400, 140), Some(Defilement::Bas));

        // Un pas fixe, borné au contenu.
        assert_eq!(
            defilement_suivant(&carte, Defilement::Haut),
            45.0 - PAS_DE_DEFILEMENT
        );
        assert_eq!(
            defilement_suivant(&carte, Defilement::Bas),
            45.0 + PAS_DE_DEFILEMENT
        );
        let presque_en_haut = CarteDuPanneau {
            defilement: 3.0,
            ..carte.clone()
        };
        assert_eq!(defilement_suivant(&presque_en_haut, Defilement::Haut), 0.0);
        let presque_en_bas = CarteDuPanneau {
            defilement: 597.0,
            ..carte.clone()
        };
        assert_eq!(defilement_suivant(&presque_en_bas, Defilement::Bas), 600.0);
        assert_eq!(defilement_suivant(&courte, Defilement::Bas), 0.0);
    }

    #[test]
    fn des_dossiers_contiennent_ce_qui_est_dessous() {
        let dossiers = Dossiers::de([r"C:\a", r"sous\Été"].map(Path::new));
        for dessous in [r"C:\a\b", r"c:\A\b\c.txt", r"\\?\C:\a\b", r"SOUS\été\x"] {
            assert!(dossiers.contiennent(Path::new(dessous)), "{dessous}");
        }
        for ailleurs in [
            r"C:\a",
            r"C:\ab\c",
            r"D:\a\b",
            r"sous\ete\x",
            r"sous\Été",
            "x",
        ] {
            assert!(!dossiers.contiennent(Path::new(ailleurs)), "{ailleurs}");
        }
        assert!(!Dossiers::de([]).contiennent(Path::new(r"C:\a\b")));
    }
}
