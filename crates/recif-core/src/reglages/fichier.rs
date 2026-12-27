//! `reglages.toml`, lu clé par clé et réécrit sans rien y perdre : seule la tranche d'octets de la clé changée bouge
//! (R2831). Commentaires, ordre, clés inconnues, valeurs fausses, fins de ligne et marque d'ordre des octets restent.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::str;

use toml_edit::{Document, Item, TableLike};

use crate::groupes::{Groupement, Jour};
use crate::pages::Couleur;
use crate::tri::{Colonne, Tri};
use crate::vues::{Affichage, GenreVue, Vue, borner_la_mini};

use super::changement::trajet;
use super::{ChampDeVue, Changement, ChoixDuTheme, Favori, GesteDeFavori, Reglages};

mod empreinte;

pub use empreinte::lisibles;
mod tranches;

use tranches::{Texte, Valeur};

/// La version que ce Récif écrit, et la plus récente qu'il sait réécrire.
const VERSION: i64 = 1;
/// Au-delà, ce n'est pas un fichier de réglages : il ne se lit pas (R2847).
pub const TAILLE_MAX: usize = 1 << 20;
/// La marque d'ordre des octets que des éditeurs de Windows posent en tête.
const MARQUE: &[u8] = "\u{feff}".as_bytes();

/// Ce que vaut le fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constat {
    Bon,
    Absent,
    /// Ces clés ont une valeur fausse, qui y reste : chacune vaut son origine, elle seule (R2803). Une entrée d'une table se
    /// dit avec elle : « raccourcis.coller ».
    Fausses(Vec<String>),
    /// Mal écrit, à cette ligne (la première est 1) : tout vaut son origine, et il ne se réécrit pas (R2804).
    Abime {
        ligne: usize,
        /// Celle de ces octets : ce qu'on demande d'en faire ne vaut que pour eux.
        empreinte: u64,
    },
    /// D'un Récif plus récent : ce qui s'y comprend vaut, et il ne se réécrit pas.
    PlusRecent,
    /// Windows ne le laisse pas lire.
    Illisible,
}

mod cle {
    pub const VERSION: &str = "version";
    pub const THEME: &str = "theme";
    pub const DEPART: &str = "dossier_demarrage";
    pub const CACHES: &str = "voir_caches";
    pub const VUE: &str = "vue_par_defaut";
    pub const FAVORIS: &str = "favoris";
    pub const ROLES: &str = "roles_disques";
    pub const COULEURS: &str = "couleurs_disques";
    pub const HOTES: &str = "hotes_caches";
    pub const RACCOURCIS: &str = "raccourcis";
}

const THEMES: [(&str, ChoixDuTheme); 3] = [
    ("windows", ChoixDuTheme::CommeWindows),
    ("sombre", ChoixDuTheme::Sombre),
    ("clair", ChoixDuTheme::Clair),
];
const GENRES: [(&str, GenreVue); 3] = [
    ("details", GenreVue::Details),
    ("miniatures", GenreVue::Miniatures),
    ("compacte", GenreVue::Compacte),
];
const COLONNES: [(&str, Colonne); 4] = [
    ("nom", Colonne::Nom),
    ("modifie", Colonne::Modifie),
    ("type", Colonne::Type),
    ("taille", Colonne::Taille),
];

/// Les réglages de ces octets (`None` : pas de fichier), et ce que vaut le fichier.
pub fn lire(octets: Option<&[u8]>) -> (Reglages, Constat) {
    let Some(octets) = octets else {
        return (Reglages::default(), Constat::Absent);
    };
    match document(octets) {
        Ok((_, document)) => {
            let mut lecture = Lecture::default();
            let reglages = lecture.tout(document.as_table());
            let constat = match lecture {
                Lecture { recent: true, .. } => Constat::PlusRecent,
                Lecture { fausses, .. } if !fausses.is_empty() => Constat::Fausses(fausses),
                _ => Constat::Bon,
            };
            (reglages, constat)
        }
        Err(ligne) => {
            let mut empreinte = DefaultHasher::new();
            octets.hash(&mut empreinte);
            let empreinte = empreinte.finish();
            (Reglages::default(), Constat::Abime { ligne, empreinte })
        }
    }
}

/// Ces octets avec ces changements, dans l'ordre ; tout le reste y est à l'octet près. Une clé remise d'origine s'efface,
/// un fichier absent naît avec sa version. En erreur, il ne se réécrit pas : [`Constat::Abime`], [`Constat::PlusRecent`],
/// ou [`Constat::Fausses`] si cette clé est écrite d'une façon que Récif ne sait pas changer sans perte.
pub fn reecrire(octets: Option<&[u8]>, changements: &[Changement]) -> Result<Vec<u8>, Constat> {
    let (_, constat) = lire(octets);
    if matches!(constat, Constat::Abime { .. } | Constat::PlusRecent) {
        return Err(constat);
    }
    let octets = octets.unwrap_or_default();
    let (marque, corps) = sans_marque(octets);
    // `lire` vient de le comprendre.
    let corps = str::from_utf8(corps).unwrap_or_default();
    let mut texte = Texte::nouveau(corps);
    if matches!(constat, Constat::Absent) {
        texte.regler(
            None,
            cle::VERSION,
            &|c| c == cle::VERSION,
            Some(Valeur::Entier(VERSION)),
        );
    }
    for changement in changements {
        let quoi = changement.adresse();
        texte = un_changement(texte, changement).ok_or_else(|| Constat::Fausses(vec![quoi]))?;
    }
    Ok([marque, texte.comme_octets()].concat())
}

/// `texte` après ce changement ; `None` s'il ne sait pas s'y écrire.
fn un_changement(texte: Texte, changement: &Changement) -> Option<Texte> {
    let (avant, _) = lire(Some(texte.comme_octets()));
    let mut voulus = avant.clone();
    changement.appliquer(&mut voulus);
    let mut neuf = texte.clone();
    ecrire(&mut neuf, changement, &avant, &voulus)?;
    // La dernière garde : ce qui s'écrirait se relit, et ne change que ce qui devait.
    let (relus, constat) = lire(Some(neuf.comme_octets()));
    let abime = matches!(constat, Constat::Abime { .. } | Constat::PlusRecent);
    let entier = !abime && relus == voulus && neuf.meme_reste(&texte, |cle| changement.touche(cle));
    entier.then_some(neuf)
}

fn ecrire(
    texte: &mut Texte,
    changement: &Changement,
    avant: &Reglages,
    voulus: &Reglages,
) -> Option<()> {
    let origine = Reglages::default();
    let en_texte = |t: &str| Some(Valeur::Texte(t.to_owned()));
    let quoi = changement.cle();
    let mut seule = |voulu, origine| {
        let bouge = avant != voulus;
        poser(texte, (None, quoi), &|c| c == quoi, bouge, voulu, origine)
    };
    let depart = |r: &Reglages| en_texte(&r.dossier_demarrage);
    match changement {
        Changement::Theme(_) => seule(
            en_texte(nom_de(&THEMES, &voulus.theme)),
            en_texte(nom_de(&THEMES, &origine.theme)),
        ),
        Changement::Depart(_) => seule(depart(voulus), depart(&origine)),
        Changement::Caches(_) => seule(
            Some(Valeur::Booleen(voulus.voir_caches)),
            Some(Valeur::Booleen(origine.voir_caches)),
        ),
        Changement::Vue(champ) => {
            let [avant, voulu, origine] =
                [avant, voulus, &origine].map(|r| champ.valeur(&r.vue_par_defaut));
            let (nom, bouge) = (champ.nom(), avant != voulu);
            let ici = (Some(quoi), nom);
            poser(texte, ici, &|c| c == nom, bouge, Some(voulu), Some(origine))
        }
        Changement::Role(lettre, _) => {
            let role = |r: &Reglages| r.roles_disques.get(&lettre.to_ascii_uppercase()).cloned();
            let bouge = role(avant) != role(voulus);
            let voulu = role(voulus).map(Valeur::Texte);
            poser_un_disque(texte, (quoi, *lettre), bouge, voulu)
        }
        Changement::CouleurDuDisque(lettre, couleur) => {
            let couleur = couleur.and_then(|c| en_texte(c.nom()));
            poser_un_disque(texte, (quoi, *lettre), avant != voulus, couleur)
        }
        Changement::Raccourci(commande, touches) => {
            let touches = touches.as_deref().and_then(en_texte);
            let bouge = avant != voulus;
            poser(
                texte,
                (Some(quoi), commande),
                &|c| c == commande,
                bouge,
                touches,
                None,
            )
        }
        // Déjà ainsi : la valeur fausse est celle d'un autre.
        Changement::Hote(..) | Changement::Favoris(_) if avant == voulus => Some(()),
        Changement::Hote(hote, true) => {
            texte.ajouter_a_la_liste(quoi, &Valeur::Texte(hote.clone()))
        }
        Changement::Hote(hote, false) => texte.retirer_de_la_liste(quoi, hote),
        Changement::Favoris(geste) => {
            if depart(avant) != depart(voulus) {
                let (voulu, origine) = (depart(voulus), depart(&origine));
                let ici = (None, cle::DEPART);
                poser(texte, ici, &|c| c == cle::DEPART, true, voulu, origine)?;
            }
            match avant.favoris == voulus.favoris {
                true => Some(()),
                false => ecrire_les_favoris(texte, geste, avant, voulus),
            }
        }
    }
}

/// Donne à cette entrée (sa table et son nom ; `est_elle` reconnaît celles déjà écrites) sa valeur voulue ; celle
/// d'origine s'efface. Sans que rien `bouge`, seule une valeur fausse se remplace.
fn poser(
    texte: &mut Texte,
    (table, nom): (Option<&str>, &str),
    est_elle: &dyn Fn(&str) -> bool,
    bouge: bool,
    voulu: Option<Valeur>,
    origine: Option<Valeur>,
) -> Option<()> {
    if !bouge && texte.vaut(table, est_elle, voulu.as_ref()) {
        return Some(());
    }
    texte.regler(
        table,
        nom,
        est_elle,
        voulu.filter(|v| Some(v) != origine.as_ref()),
    )
}

fn poser_un_disque(
    texte: &mut Texte,
    (table, lettre): (&str, char),
    bouge: bool,
    voulu: Option<Valeur>,
) -> Option<()> {
    let lettre = lettre.to_ascii_uppercase();
    let nom = lettre.to_string();
    let est_elle = |c: &str| lettre_de(c) == Some(lettre);
    poser(texte, (Some(table), &nom), &est_elle, bouge, voulu, None)
}

/// Écrit ce que ce geste change des favoris. Sans liste dans le fichier, la voulue s'y écrit en entier ; revenue à celle
/// d'origine, elle s'en efface.
fn ecrire_les_favoris(
    texte: &mut Texte,
    geste: &GesteDeFavori,
    avant: &Reglages,
    voulus: &Reglages,
) -> Option<()> {
    let document = texte.document();
    let ecrits = match document.get(cle::FAVORIS).and_then(elements) {
        // Aucune, ou une valeur qui n'en est pas une.
        None => {
            return texte.poser_la_liste(
                cle::FAVORIS,
                &voulus.favoris.iter().map(champs).collect::<Vec<_>>(),
            );
        }
        Some(elements) => elements,
    };
    // Le rang dans le fichier de chaque favori compris : une valeur fausse y garde le sien.
    let rangs: Vec<usize> = (ecrits.iter().enumerate())
        .filter(|(_, e)| e.and_then(favori).is_some())
        .map(|(rang, _)| rang)
        .collect();
    let connus = ecrits.iter().all(|e| {
        e.and_then(favori).is_some()
            && e.is_some_and(|e| e.iter().all(|(c, _)| CHAMPS.contains(&c)))
    });
    if connus && voulus.favoris == Reglages::default().favoris && texte.effacer(cle::FAVORIS) {
        return Some(());
    }
    match geste {
        GesteDeFavori::Ajouter(favori) => texte.ajouter_un_element(cle::FAVORIS, &champs(favori)),
        GesteDeFavori::Retirer(vise) => {
            let rang = vise.rang(&avant.favoris)?;
            texte.retirer_un_element(cle::FAVORIS, rangs[rang])
        }
        GesteDeFavori::Remettre(retire) => {
            let place = retire.place(&avant.favoris)?;
            let neuf = ecrits.len();
            texte.ajouter_un_element(cle::FAVORIS, &champs(&retire.favori))?;
            // Du bout de la liste, de voisin en voisin.
            let mut dernier = neuf;
            for rang in rangs[place..].iter().rev() {
                texte.echanger(cle::FAVORIS, *rang, dernier)?;
                dernier = *rang;
            }
            Some(())
        }
        GesteDeFavori::Avancer(vise, places) => {
            let (de, vers) = trajet(&avant.favoris, vise, *places)?;
            // De voisin en voisin, pour que les autres gardent leur ordre.
            let pas: Vec<_> = match de < vers {
                true => (de..vers).map(|i| (i, i + 1)).collect(),
                false => (vers..de).rev().map(|i| (i, i + 1)).collect(),
            };
            for (a, b) in pas {
                texte.echanger(cle::FAVORIS, rangs[a], rangs[b])?;
            }
            Some(())
        }
        GesteDeFavori::Nommer(..) | GesteDeFavori::Suivre(_) | GesteDeFavori::SuivreDeVue(_) => {
            let restent = match geste {
                GesteDeFavori::Nommer(..) => voulus.favoris.iter().cloned().enumerate().collect(),
                _ => geste.suivis(&avant.favoris),
            };
            for (rang, voulu) in &restent {
                let (avant, voulu) = (champs(&avant.favoris[*rang]), champs(voulu));
                for (avant, (champ, voulu)) in avant.into_iter().zip(voulu) {
                    if avant.1 != voulu {
                        texte.regler_un_element(cle::FAVORIS, rangs[*rang], champ, &voulu)?;
                    }
                }
            }
            // Ceux qu'un autre a remplacés.
            for (rang, ecrit) in rangs.iter().enumerate().rev() {
                if restent.iter().all(|(reste, _)| *reste != rang) {
                    texte.retirer_un_element(cle::FAVORIS, *ecrit)?;
                }
            }
            Some(())
        }
    }
}

const CHAMPS: [&str; 3] = ["nom", "chemin", "picto"];

fn champs(favori: &Favori) -> [(&'static str, Valeur); 3] {
    let Favori { nom, chemin, picto } = favori.clone();
    let [n, c, p] = CHAMPS;
    [
        (n, Valeur::Texte(nom)),
        (c, Valeur::Texte(chemin)),
        (p, Valeur::Texte(picto)),
    ]
}

fn favori(element: &dyn TableLike) -> Option<Favori> {
    let champ = |nom| element.get(nom)?.as_str().map(str::to_owned);
    let [nom, chemin, picto] = CHAMPS.map(champ);
    Some(Favori {
        nom: nom?,
        chemin: chemin?,
        picto: picto?,
    })
}

/// Les éléments d'une liste, `[[favoris]]` ou `favoris = […]` ; `None` pour chacun qui n'est pas une table, et pour tout
/// si ce n'est pas une liste.
fn elements(item: &Item) -> Option<Vec<Option<&dyn TableLike>>> {
    match item {
        Item::ArrayOfTables(tables) => {
            Some(tables.iter().map(|t| Some(t as &dyn TableLike)).collect())
        }
        Item::Value(valeur) => {
            let elements = valeur.as_array()?.iter();
            Some(
                elements
                    .map(|v| v.as_inline_table().map(|t| t as &dyn TableLike))
                    .collect(),
            )
        }
        Item::None | Item::Table(_) => None,
    }
}

impl Changement {
    /// La clé du fichier que ce changement vise.
    pub fn cle(&self) -> &'static str {
        match self {
            Self::Theme(_) => cle::THEME,
            Self::Depart(_) => cle::DEPART,
            Self::Vue(_) => cle::VUE,
            Self::Caches(_) => cle::CACHES,
            Self::Favoris(_) => cle::FAVORIS,
            Self::Role(..) => cle::ROLES,
            Self::CouleurDuDisque(..) => cle::COULEURS,
            Self::Hote(..) => cle::HOTES,
            Self::Raccourci(..) => cle::RACCOURCIS,
        }
    }

    /// Vrai s'il peut changer cette clé.
    fn touche(&self, cle: &str) -> bool {
        let suit = matches!(
            self,
            Self::Favoris(GesteDeFavori::Suivre(_) | GesteDeFavori::SuivreDeVue(_))
        );
        cle == self.cle() || (suit && cle == cle::DEPART)
    }

    /// Ce qu'il y vise, comme [`Constat::Fausses`] le dit : l'entrée de sa table, ou la clé.
    pub fn adresse(&self) -> String {
        match self.entree() {
            Some(entree) => format!("{}.{entree}", self.cle()),
            None => self.cle().to_owned(),
        }
    }

    fn entree(&self) -> Option<String> {
        match self {
            Self::Vue(champ) => Some(champ.nom().to_owned()),
            Self::Role(lettre, _) | Self::CouleurDuDisque(lettre, _) => {
                Some(lettre.to_ascii_uppercase().to_string())
            }
            Self::Raccourci(commande, _) => Some(commande.clone()),
            _ => None,
        }
    }

    /// Vrai si l'une de ces clés fausses est ce qu'il change.
    pub fn vise_une_de(&self, fausses: &[String]) -> bool {
        let adresse = self.adresse();
        (fausses.iter()).any(|f| f == self.cle() || f.eq_ignore_ascii_case(&adresse))
    }
}

fn sans_marque(octets: &[u8]) -> (&[u8], &[u8]) {
    let marque = match octets.starts_with(MARQUE) {
        true => MARQUE.len(),
        false => 0,
    };
    octets.split_at(marque)
}

/// Le document de ces octets, ou la ligne où il est mal écrit.
fn document(octets: &[u8]) -> Result<(&str, Document<&str>), usize> {
    let (_, corps) = sans_marque(octets);
    if corps.len() > TAILLE_MAX {
        return Err(1);
    }
    let ligne = |jusqu_a: usize| {
        let avant = &corps[..jusqu_a.min(corps.len())];
        1 + avant.iter().filter(|&&o| o == b'\n').count()
    };
    let texte = str::from_utf8(corps).map_err(|e| ligne(e.valid_up_to()))?;
    match Document::parse(texte) {
        Ok(document) => Ok((texte, document)),
        Err(e) => Err(ligne(e.span().map_or(0, |span| span.start))),
    }
}

/// `c`, si c'est la lettre d'un disque, en majuscule.
fn lettre_de(c: &str) -> Option<char> {
    let mut lettres = c.chars();
    match (lettres.next(), lettres.next()) {
        (Some(l), None) if l.is_ascii_alphabetic() => Some(l.to_ascii_uppercase()),
        _ => None,
    }
}

fn valeur_de<T: Copy>(table: &[(&str, T)], nom: &str) -> Option<T> {
    table.iter().find(|(n, _)| *n == nom).map(|(_, v)| *v)
}

/// Vide pour une valeur que la table n'a pas : aucune ne se choisit.
fn nom_de<T: PartialEq>(table: &[(&'static str, T)], valeur: &T) -> &'static str {
    let trouve = table.iter().find(|(_, v)| v == valeur);
    trouve.map_or("", |(nom, _)| nom)
}

impl ChampDeVue {
    /// Sa clé dans `vue_par_defaut`.
    fn nom(self) -> &'static str {
        match self {
            Self::Genre(_) => "genre",
            Self::Mini(_) => "mini",
            Self::Colonne(_) => "colonne",
            Self::Croissant(_) => "decroissant",
            Self::Groupe(_) => "groupe",
            Self::DossiersDAbord(_) => "dossiers_melanges",
        }
    }

    /// Ce que ce champ vaut dans cet affichage.
    fn valeur(self, Affichage { vue, tri }: &Affichage) -> Valeur {
        let nom = |nom: &str| Valeur::Texte(nom.to_owned());
        match self {
            Self::Genre(_) => nom(nom_de(&GENRES, &vue.genre)),
            Self::Mini(_) => Valeur::Entier(vue.mini.into()),
            Self::Colonne(_) => nom(nom_de(&COLONNES, &tri.colonne)),
            Self::Croissant(_) => Valeur::Booleen(!tri.croissant),
            Self::Groupe(_) => nom(match tri.groupe {
                Groupement::Aucun => "aucun",
                Groupement::Type => "type",
                Groupement::Date(_) => "date",
            }),
            Self::DossiersDAbord(_) => Valeur::Booleen(!tri.dossiers_d_abord),
        }
    }
}

/// Une lecture en cours.
#[derive(Default)]
struct Lecture {
    fausses: Vec<String>,
    recent: bool,
}

impl Lecture {
    /// Ce que `lue` a compris de cette clé ; une valeur là, mais pas comprise, est fausse.
    fn valeur<'a, T>(
        &mut self,
        table: &'a dyn TableLike,
        (cle, dite): (&str, &str),
        lue: impl FnOnce(&'a Item) -> Option<T>,
    ) -> Option<T> {
        let item = table.get(cle)?;
        let lue = lue(item);
        if lue.is_none() {
            self.fausse(dite);
        }
        lue
    }

    fn fausse(&mut self, cle: &str) {
        if !self.fausses.iter().any(|f| f == cle) {
            self.fausses.push(cle.to_owned());
        }
    }

    /// Chaque entrée de la table `cle` que `lue` comprend.
    fn entrees<T>(
        &mut self,
        table: &dyn TableLike,
        cle: &str,
        lue: impl Fn(&str, &Item) -> Option<T>,
    ) -> Vec<T> {
        let Some(entrees) = self.valeur(table, (cle, cle), Item::as_table_like) else {
            return Vec::new();
        };
        let mut lues = Vec::new();
        for (c, item) in entrees.iter() {
            match lue(c, item) {
                Some(entree) => lues.push(entree),
                None => self.fausse(&format!("{cle}.{c}")),
            }
        }
        lues
    }

    fn tout(&mut self, table: &dyn TableLike) -> Reglages {
        let mut r = Reglages::default();
        let seule = |cle| (cle, cle);
        if let Some(version) = self.valeur(table, seule(cle::VERSION), Item::as_integer) {
            self.recent = version > VERSION;
        }
        if let Some(theme) = self.valeur(table, seule(cle::THEME), |i| {
            valeur_de(&THEMES, i.as_str()?)
        }) {
            r.theme = theme;
        }
        let depart = |i: &Item| {
            i.as_str()
                .filter(|d| !d.trim().is_empty())
                .map(str::to_owned)
        };
        if let Some(depart) = self.valeur(table, seule(cle::DEPART), depart) {
            r.dossier_demarrage = depart;
        }
        if let Some(voir) = self.valeur(table, seule(cle::CACHES), Item::as_bool) {
            r.voir_caches = voir;
        }
        if let Some(vue) = self.valeur(table, seule(cle::VUE), Item::as_table_like) {
            r.vue_par_defaut = self.vue(vue);
        }
        if let Some(ecrits) = self.valeur(table, seule(cle::FAVORIS), elements) {
            let lus: Vec<_> = ecrits.into_iter().map(|e| e.and_then(favori)).collect();
            if lus.iter().any(Option::is_none) {
                self.fausse(cle::FAVORIS);
            }
            r.favoris = lus.into_iter().flatten().collect();
        }
        let role = |c: &str, i: &Item| Some((lettre_de(c)?, i.as_str()?.trim().to_owned()));
        let roles = self.une_par_lettre(table, cle::ROLES, role).into_iter();
        r.roles_disques = roles.filter(|(_, role)| !role.is_empty()).collect();
        let couleur = |c: &str, i: &Item| Some((lettre_de(c)?, Couleur::de(i.as_str()?)?));
        r.couleurs_disques = (self.une_par_lettre(table, cle::COULEURS, couleur))
            .into_iter()
            .collect();
        if let Some(hotes) = self.valeur(table, seule(cle::HOTES), Item::as_array) {
            let lus: Vec<_> = hotes
                .iter()
                .map(|h| h.as_str().map(str::to_owned))
                .collect();
            if lus.iter().any(Option::is_none) {
                self.fausse(cle::HOTES);
            }
            r.hotes_caches = lus.into_iter().flatten().collect();
        }
        let raccourci = |c: &str, i: &Item| Some((c.to_owned(), i.as_str()?.to_owned()));
        r.raccourcis = (self.entrees(table, cle::RACCOURCIS, raccourci))
            .into_iter()
            .collect();
        r
    }

    /// [`Self::entrees`] par lettre de disque. `c` et `C` sont le même : la première écrite vaut, l'autre est fausse.
    fn une_par_lettre<T>(
        &mut self,
        table: &dyn TableLike,
        cle: &str,
        lue: impl Fn(&str, &Item) -> Option<(char, T)>,
    ) -> Vec<(char, T)> {
        let mut lettres: Vec<(char, T)> = Vec::new();
        let ecrite = |c: &str, item: &Item| Some((c.to_owned(), lue(c, item)?));
        for (ecrite, (lettre, valeur)) in self.entrees(table, cle, ecrite) {
            match lettres.iter().any(|(l, _)| *l == lettre) {
                true => self.fausse(&format!("{cle}.{ecrite}")),
                false => lettres.push((lettre, valeur)),
            }
        }
        lettres
    }

    fn vue(&mut self, table: &dyn TableLike) -> Affichage {
        let genre = self.valeur(table, ("genre", "vue_par_defaut.genre"), |i| {
            valeur_de(&GENRES, i.as_str()?)
        });
        let mini = self.valeur(table, ("mini", "vue_par_defaut.mini"), |i| {
            u16::try_from(i.as_integer()?).ok()
        });
        let colonne = self.valeur(table, ("colonne", "vue_par_defaut.colonne"), |i| {
            valeur_de(&COLONNES, i.as_str()?)
        });
        let decroissant = self.valeur(
            table,
            ("decroissant", "vue_par_defaut.decroissant"),
            Item::as_bool,
        );
        let groupe = self.valeur(table, ("groupe", "vue_par_defaut.groupe"), |i| {
            match i.as_str()? {
                "aucun" => Some(Groupement::Aucun),
                "type" => Some(Groupement::Type),
                "date" => Some(Groupement::Date(Jour::default())),
                _ => None,
            }
        });
        let melanges = self.valeur(
            table,
            ("dossiers_melanges", "vue_par_defaut.dossiers_melanges"),
            Item::as_bool,
        );
        let Affichage { vue, tri } = Affichage::default();
        Affichage {
            vue: Vue {
                genre: genre.unwrap_or(vue.genre),
                mini: mini.map_or(vue.mini, borner_la_mini),
            },
            tri: Tri {
                par_endroit: false,
                groupe: groupe.unwrap_or(tri.groupe),
                colonne: colonne.unwrap_or(tri.colonne),
                croissant: decroissant.map_or(tri.croissant, |d| !d),
                dossiers_d_abord: melanges.map_or(tri.dossiers_d_abord, |m| !m),
            },
        }
    }
}

#[cfg(test)]
mod tests;
