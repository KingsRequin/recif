//! Un texte TOML qui se change par tranches : `toml_edit` dit où est chaque clé et chaque valeur, et rien d'autre ne se
//! réécrit. Son propre rendu perdrait les fins de ligne de Windows, et le commentaire au-dessus d'une clé qu'il retire
//! (R2831). Chaque geste rend `None` sur une forme qu'il ne sait pas changer sans perte.

use std::ops::Range;

use toml_edit::{Array, Document, InlineTable, Item, Table, TableLike, Value};

type Tranche = Range<usize>;

/// Une valeur à écrire.
#[derive(Debug, Clone, PartialEq)]
pub enum Valeur {
    Texte(String),
    Entier(i64),
    Booleen(bool),
}

impl Valeur {
    fn ecrite(&self) -> String {
        match self {
            Self::Texte(texte) => texte_ecrit(texte),
            Self::Entier(entier) => entier.to_string(),
            Self::Booleen(booleen) => booleen.to_string(),
        }
    }

    fn est(&self, item: &Item) -> bool {
        match self {
            Self::Texte(texte) => item.as_str() == Some(texte),
            Self::Entier(entier) => item.as_integer() == Some(*entier),
            Self::Booleen(booleen) => item.as_bool() == Some(*booleen),
        }
    }
}

/// Un chemin se lit mieux entre apostrophes, où `\` est lui-même ; le reste entre guillemets, sur une ligne.
fn texte_ecrit(texte: &str) -> String {
    let nu = |c: char| c != '\'' && !c.is_control();
    if texte.contains('\\') && texte.chars().all(nu) {
        return format!("'{texte}'");
    }
    // Les échappements de JSON sont tous de TOML ; un caractère lui manque.
    let ecrit = serde_json::to_string(texte).unwrap_or_default();
    ecrit.replace('\u{7f}', "\\u007F")
}

fn cle_ecrite(cle: &str) -> String {
    let nue = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    match !cle.is_empty() && cle.chars().all(nue) {
        true => cle.to_owned(),
        false => texte_ecrit(cle),
    }
}

#[derive(Debug, Clone)]
pub struct Texte {
    texte: String,
    fin: &'static str,
}

impl Texte {
    /// Ce texte, de l'UTF-8 sans marque ; ce qui s'y ajoute prend sa fin de ligne.
    pub fn nouveau(texte: &str) -> Self {
        let fin = match texte.find('\n') {
            Some(ici) if texte[..ici].ends_with('\r') => "\r\n",
            _ => "\n",
        };
        Self {
            texte: texte.to_owned(),
            fin,
        }
    }

    pub fn comme_octets(&self) -> &[u8] {
        self.texte.as_bytes()
    }

    /// Le document, avec ses tranches ; vide si le texte est mal écrit, ce que l'appelant relit après chaque geste.
    pub fn document(&self) -> Document<String> {
        let vide = || Document::parse(String::new()).expect("un texte vide se lit");
        Document::parse(self.texte.clone()).unwrap_or_else(|_| vide())
    }

    /// Vrai si, les clés que `sauf` reconnaît à part, les deux disent la même chose.
    pub fn meme_reste(&self, autre: &Self, sauf: impl Fn(&str) -> bool) -> bool {
        let reste = |texte: &str| {
            let mut table: toml::Table = toml::from_str(texte).ok()?;
            table.retain(|cle, _| !sauf(cle));
            Some(table)
        };
        match (reste(&self.texte), reste(&autre.texte)) {
            (Some(a), Some(b)) => memes_tables(&a, &b),
            _ => false,
        }
    }

    /// Vrai si l'entrée de `table` (ou de la racine) que `est_elle` reconnaît vaut `voulu` ; `None` : il n'y en a pas.
    pub fn vaut(
        &self,
        table: Option<&str>,
        est_elle: &dyn Fn(&str) -> bool,
        voulu: Option<&Valeur>,
    ) -> bool {
        let document = self.document();
        let entrees: Option<&dyn TableLike> = match table {
            None => Some(document.as_table()),
            Some(table) => match document.get(table) {
                Some(item) => match item.as_table_like() {
                    Some(entrees) => Some(entrees),
                    None => return false,
                },
                None => None,
            },
        };
        let trouvee = entrees.and_then(|t| t.iter().find(|(c, _)| est_elle(c)));
        match (trouvee, voulu) {
            (Some((_, item)), Some(voulu)) => voulu.est(item),
            (trouvee, voulu) => trouvee.is_none() && voulu.is_none(),
        }
    }

    /// Écrit `nom = voulu` dans `table` (ou à la racine), à la place de l'entrée que `est_elle` reconnaît ; `None` : retire
    /// chacune, et la table avec la dernière.
    pub fn regler(
        &mut self,
        table: Option<&str>,
        nom: &str,
        est_elle: &dyn Fn(&str) -> bool,
        voulu: Option<Valeur>,
    ) -> Option<()> {
        match voulu {
            Some(voulu) => self.ecrire(table, nom, est_elle, &voulu.ecrite()),
            None => self.effacer_les_entrees(table, est_elle),
        }
    }

    fn ecrire(
        &mut self,
        table: Option<&str>,
        nom: &str,
        est_elle: &dyn Fn(&str) -> bool,
        ecrit: &str,
    ) -> Option<()> {
        let document = self.document();
        let racine = document.as_table();
        let item = match table {
            None => return self.ecrire_dans(racine, None, nom, est_elle, ecrit),
            Some(table) => racine.get(table),
        };
        let table = table?;
        let entree = format!("{} = {ecrit}", cle_ecrite(nom));
        match item {
            Some(Item::Table(t)) => self.ecrire_dans(t, Some(table), nom, est_elle, ecrit),
            Some(Item::Value(Value::InlineTable(t))) => match t.iter().find(|(c, _)| est_elle(c)) {
                Some((_, valeur)) => self.remplacer(valeur, ecrit),
                None => {
                    let suite = Suite::de_la_table(t)?;
                    self.ajouter_a_la_suite(&suite, &entree)
                }
            },
            // Une valeur qui n'est pas une table : la clé devient celle qu'elle aurait dû être.
            Some(Item::Value(fausse)) => self.remplacer(fausse, &format!("{{ {entree} }}")),
            Some(Item::ArrayOfTables(_)) => None,
            None | Some(Item::None) => {
                self.ajouter_a_la_fin(&[format!("[{}]", cle_ecrite(table)), entree]);
                Some(())
            }
        }
    }

    /// [`Self::ecrire`] dans une table à en-tête, à clés pointées, ou la racine (sans `chemin`).
    fn ecrire_dans(
        &mut self,
        table: &Table,
        chemin: Option<&str>,
        nom: &str,
        est_elle: &dyn Fn(&str) -> bool,
        ecrit: &str,
    ) -> Option<()> {
        if let Some((_, item)) = table.iter().find(|(c, _)| est_elle(c)) {
            return match item {
                Item::Value(valeur) => self.remplacer(valeur, ecrit),
                // Une table là où il faut une valeur : elle peut être n'importe où.
                _ => None,
            };
        }
        let nom = match chemin.filter(|_| table.is_dotted()) {
            Some(chemin) => format!("{}.{}", cle_ecrite(chemin), cle_ecrite(nom)),
            None => cle_ecrite(nom),
        };
        let entree = format!("{nom} = {ecrit}");
        let mut feuilles = Vec::new();
        entrees_de(table, &mut feuilles);
        if let Some(derniere) = feuilles.iter().max_by_key(|t| t.end) {
            let retrait = self.retrait(derniere.start).to_owned();
            return self.ajouter_la_ligne(derniere.end, &format!("{retrait}{entree}"));
        }
        let Some(chemin) = chemin else {
            return self.ajouter_en_tete(table, &entree);
        };
        if table.is_implicit() {
            self.ajouter_a_la_fin(&[format!("[{}]", cle_ecrite(chemin)), entree]);
            return Some(());
        }
        self.ajouter_la_ligne(table.span()?.end, &entree)
    }

    fn effacer_les_entrees(
        &mut self,
        table: Option<&str>,
        est_elle: &dyn Fn(&str) -> bool,
    ) -> Option<()> {
        // Une par une : chaque retrait déplace les tranches des autres.
        loop {
            let document = self.document();
            let racine = document.as_table();
            let entrees: &dyn TableLike = match table {
                None => racine,
                Some(table) => match racine.get(table) {
                    None => return Some(()),
                    Some(Item::Value(fausse)) if fausse.as_inline_table().is_none() => {
                        return Some(());
                    }
                    Some(item) => item.as_table_like()?,
                },
            };
            let Some(rang) = entrees.iter().position(|(c, _)| est_elle(c)) else {
                return Some(());
            };
            match table.and_then(|t| racine.get(t)) {
                Some(Item::Value(Value::InlineTable(t))) => {
                    if self.a_un_commentaire(t.iter().nth(rang)?.1) {
                        return None;
                    }
                    self.retirer_de_la_suite(&Suite::de_la_table(t)?, rang)?;
                }
                _ => {
                    let (cle, item) = entrees.iter().nth(rang)?;
                    let valeur = item.as_value()?;
                    if self.a_un_commentaire(valeur) {
                        return None;
                    }
                    let valeur = valeur.span()?;
                    let debut = entrees.key(cle)?.span()?.start;
                    self.retirer_la_ligne(debut..valeur.end);
                }
            }
            if let Some(table) = table {
                self.effacer_si_vide(table);
            }
        }
    }

    /// Retire cette table si elle n'a plus rien.
    fn effacer_si_vide(&mut self, cle: &str) {
        let document = self.document();
        match document.get(cle) {
            Some(Item::Table(t)) if t.is_empty() && !t.is_dotted() => {
                if let Some(en_tete) = t.span() {
                    self.retirer_la_ligne(en_tete);
                }
            }
            Some(Item::Value(v)) if est_vide(v) => {
                self.effacer(cle);
            }
            _ => {}
        }
    }

    /// Retire cette clé, écrite en valeur ou en `[[…]]` ; faux, sans rien faire, si un commentaire partirait avec elle.
    pub fn effacer(&mut self, cle: &str) -> bool {
        let document = self.document();
        match document.as_table().get_key_value(cle) {
            Some((nom, Item::Value(valeur))) => {
                let (Some(nom), Some(tranche)) = (nom.span(), valeur.span()) else {
                    return false;
                };
                if self.a_un_commentaire(valeur) {
                    return false;
                }
                self.retirer_la_ligne(nom.start..tranche.end);
                true
            }
            Some((_, Item::ArrayOfTables(tables))) => {
                if tables.iter().any(|t| self.commente_dedans(t)) {
                    return false;
                }
                let mut lignes = Vec::new();
                for table in tables {
                    lignes_de(table, &mut lignes);
                }
                self.retirer_les_lignes(lignes);
                true
            }
            _ => false,
        }
    }

    // Les listes.

    pub fn ajouter_a_la_liste(&mut self, cle: &str, valeur: &Valeur) -> Option<()> {
        let ecrit = valeur.ecrite();
        let document = self.document();
        match document.get(cle) {
            Some(Item::Value(Value::Array(liste))) => {
                self.ajouter_a_la_suite(&Suite::de_la_liste(liste)?, &ecrit)
            }
            Some(Item::Value(fausse)) => self.remplacer(fausse, &format!("[{ecrit}]")),
            Some(Item::Table(_) | Item::ArrayOfTables(_)) => None,
            None | Some(Item::None) => {
                let entree = format!("{} = [{ecrit}]", cle_ecrite(cle));
                self.ajouter_a_la_racine(&entree)
            }
        }
    }

    /// Retire de la liste chaque élément qui est ce texte, et la clé avec le dernier.
    pub fn retirer_de_la_liste(&mut self, cle: &str, texte: &str) -> Option<()> {
        loop {
            let document = self.document();
            let liste = document.get(cle)?.as_array()?;
            let Some(rang) = liste.iter().position(|v| v.as_str() == Some(texte)) else {
                self.effacer_si_vide(cle);
                return Some(());
            };
            self.retirer_de_la_suite(&Suite::de_la_liste(liste)?, rang)?;
        }
    }

    /// Écrit la liste de tables `cle` en entier, là où il n'y en a pas, ou à la place d'une valeur qui n'en est pas une.
    pub fn poser_la_liste<const N: usize>(
        &mut self,
        cle: &str,
        elements: &[[(&str, Valeur); N]],
    ) -> Option<()> {
        let document = self.document();
        match document.get(cle) {
            Some(Item::Value(fausse)) => {
                let elements: Vec<_> = elements.iter().map(|e| en_ligne(e)).collect();
                self.remplacer(fausse, &format!("[{}]", elements.join(", ")))
            }
            Some(Item::Table(_) | Item::ArrayOfTables(_)) => None,
            None | Some(Item::None) if elements.is_empty() => {
                self.ajouter_a_la_racine(&format!("{} = []", cle_ecrite(cle)))
            }
            None | Some(Item::None) => {
                for element in elements {
                    self.ajouter_a_la_fin(&en_lignes(cle, element));
                }
                Some(())
            }
        }
    }

    pub fn ajouter_un_element(&mut self, cle: &str, element: &[(&str, Valeur)]) -> Option<()> {
        let document = self.document();
        match document.get(cle)? {
            Item::ArrayOfTables(tables) => {
                let mut lignes = Vec::new();
                tables.iter().for_each(|t| lignes_de(t, &mut lignes));
                let fin = lignes.iter().map(|l| l.end).max()?;
                let bloc = en_lignes(cle, element).join(self.fin);
                self.ajouter_la_ligne(fin, &format!("{}{bloc}", self.fin))
            }
            Item::Value(Value::Array(liste)) => {
                self.ajouter_a_la_suite(&Suite::de_la_liste(liste)?, &en_ligne(element))
            }
            _ => None,
        }
    }

    /// Retire l'élément `rang` ; les commentaires d'un `[[…]]` restent, et une liste vidée s'écrit `[]`.
    pub fn retirer_un_element(&mut self, cle: &str, rang: usize) -> Option<()> {
        let document = self.document();
        match document.get(cle)? {
            Item::ArrayOfTables(tables) => {
                let table = tables.get(rang)?;
                if self.commente_dedans(table) {
                    return None;
                }
                let mut lignes = Vec::new();
                lignes_de(table, &mut lignes);
                self.retirer_les_lignes(lignes);
                match tables.len() {
                    1 => self.ajouter_a_la_racine(&format!("{} = []", cle_ecrite(cle))),
                    _ => Some(()),
                }
            }
            Item::Value(Value::Array(liste)) => {
                if self.a_un_commentaire(liste.get(rang)?) {
                    return None;
                }
                self.retirer_de_la_suite(&Suite::de_la_liste(liste)?, rang)
            }
            _ => None,
        }
    }

    /// Change une valeur de l'élément `rang`.
    pub fn regler_un_element(
        &mut self,
        cle: &str,
        rang: usize,
        champ: &str,
        voulu: &Valeur,
    ) -> Option<()> {
        let document = self.document();
        let element: &dyn TableLike = match document.get(cle)? {
            Item::ArrayOfTables(tables) => tables.get(rang)?,
            Item::Value(Value::Array(liste)) => liste.get(rang)?.as_inline_table()?,
            _ => return None,
        };
        self.remplacer(element.get(champ)?.as_value()?, &voulu.ecrite())
    }

    /// Échange les éléments `a` et `b`, `a` écrit avant `b`. Ce qui est écrit entre eux ne bouge pas ; les commentaires
    /// juste au-dessus d'un `[[…]]`, et dedans, le suivent.
    pub fn echanger(&mut self, cle: &str, a: usize, b: usize) -> Option<()> {
        if !self.texte.ends_with('\n') {
            self.texte.push_str(self.fin);
        }
        let document = self.document();
        let tranche = |rang: usize| match document.get(cle)? {
            Item::ArrayOfTables(tables) => {
                let mut lignes = Vec::new();
                lignes_de(tables.get(rang)?, &mut lignes);
                let debut = lignes.iter().map(|l| l.start).min()?;
                let fin = lignes.iter().map(|l| l.end).max()?;
                Some(self.avec_ses_commentaires(debut)..self.fin_de_ligne(fin))
            }
            Item::Value(Value::Array(liste)) => liste.get(rang)?.span(),
            _ => None,
        };
        let (a, b) = (tranche(a)?, tranche(b)?);
        if a.end > b.start {
            return None;
        }
        let t = &self.texte;
        self.texte = [
            &t[..a.start],
            &t[b.clone()],
            &t[a.end..b.start],
            &t[a.clone()],
            &t[b.end..],
        ]
        .concat();
        Some(())
    }

    // Les tranches.

    /// Refuse de remplacer une valeur qui porte un commentaire (R2844).
    fn remplacer(&mut self, valeur: &Value, par: &str) -> Option<()> {
        if self.a_un_commentaire(valeur) {
            return None;
        }
        self.texte.replace_range(valeur.span()?, par);
        Some(())
    }

    fn debut_de_ligne(&self, ici: usize) -> usize {
        self.texte[..ici].rfind('\n').map_or(0, |n| n + 1)
    }

    /// Après la fin de cette ligne.
    fn fin_de_ligne(&self, ici: usize) -> usize {
        let fin = self.texte[ici..].find('\n');
        fin.map_or(self.texte.len(), |n| ici + n + 1)
    }

    fn retrait(&self, ici: usize) -> &str {
        let ligne = &self.texte[self.debut_de_ligne(ici)..ici];
        &ligne[..ligne.len() - ligne.trim_start_matches([' ', '\t']).len()]
    }

    /// Le début du commentaire collé au-dessus de la ligne d'`ici`, ou celui de la ligne.
    fn avec_ses_commentaires(&self, ici: usize) -> usize {
        let mut debut = self.debut_de_ligne(ici);
        while debut > 0 {
            let dessus = self.debut_de_ligne(debut - 1);
            if !self.texte[dessus..debut].trim_start().starts_with('#') {
                break;
            }
            debut = dessus;
        }
        debut
    }

    /// Écrit `ligne` sous celle d'`ici`.
    fn ajouter_la_ligne(&mut self, ici: usize, ligne: &str) -> Option<()> {
        if !self.texte.ends_with('\n') && self.fin_de_ligne(ici) == self.texte.len() {
            self.texte.push_str(self.fin);
        }
        let sous = self.fin_de_ligne(ici);
        self.texte.insert_str(sous, &format!("{ligne}{}", self.fin));
        Some(())
    }

    /// Écrit ces lignes au bout, après une ligne vide.
    fn ajouter_a_la_fin(&mut self, lignes: &[String]) {
        if !self.texte.is_empty() {
            if !self.texte.ends_with('\n') {
                self.texte.push_str(self.fin);
            }
            self.texte.push_str(self.fin);
        }
        for ligne in lignes {
            self.texte.push_str(ligne);
            self.texte.push_str(self.fin);
        }
    }

    fn ajouter_a_la_racine(&mut self, entree: &str) -> Option<()> {
        let document = self.document();
        let mut feuilles = Vec::new();
        entrees_de(document.as_table(), &mut feuilles);
        match feuilles.iter().map(|t| t.end).max() {
            Some(fin) => self.ajouter_la_ligne(fin, entree),
            None => self.ajouter_en_tete(document.as_table(), entree),
        }
    }

    /// Écrit la première entrée de la racine : avant toute table, sous les commentaires de tête qu'une ligne vide suit.
    fn ajouter_en_tete(&mut self, racine: &Table, entree: &str) -> Option<()> {
        if racine.is_empty() {
            if !self.texte.is_empty() && !self.texte.ends_with('\n') {
                self.texte.push_str(self.fin);
            }
            self.texte.push_str(entree);
            self.texte.push_str(self.fin);
            return Some(());
        }
        let mut ici = 0;
        while self.texte[ici..]
            .trim_start_matches([' ', '\t'])
            .starts_with('#')
        {
            ici = self.fin_de_ligne(ici);
        }
        let sous = self.fin_de_ligne(ici);
        let ici = match self.texte[ici..sous].trim().is_empty() {
            true => sous,
            false => 0,
        };
        let entree = format!("{entree}{0}{0}", self.fin);
        self.texte.insert_str(ici, &entree);
        Some(())
    }

    /// Retire la ligne de cette tranche ; le commentaire à son bout reste.
    fn retirer_la_ligne(&mut self, tranche: Tranche) {
        self.retirer_les_lignes(vec![tranche]);
    }

    fn retirer_les_lignes(&mut self, mut tranches: Vec<Tranche>) {
        // Du bas vers le haut : les autres tranches restent justes.
        tranches.sort_by_key(|t| std::cmp::Reverse(t.start));
        for tranche in tranches {
            let debut = self.debut_de_ligne(tranche.start);
            let fin = self.fin_de_ligne(tranche.end);
            let bout = &self.texte[tranche.end..fin];
            match bout.find('#') {
                Some(commentaire) => {
                    let retrait = debut + self.retrait(tranche.start).len();
                    self.texte
                        .replace_range(retrait..tranche.end + commentaire, "");
                }
                None => self.texte.replace_range(debut..fin, ""),
            }
        }
    }

    // Ce qui est entre crochets ou accolades.

    fn a_un_commentaire(&self, valeur: &Value) -> bool {
        let (suite, dedans): (_, Vec<&Value>) = match valeur {
            Value::Array(liste) => (Suite::de_la_liste(liste), liste.iter().collect()),
            Value::InlineTable(table) => (
                Suite::de_la_table(table),
                table.iter().map(|(_, v)| v).collect(),
            ),
            _ => return false,
        };
        // Une forme que `Suite` ne sait pas dire : dans le doute, oui.
        let Some(Suite { dans, elements }) = suite else {
            return true;
        };
        let mut ici = dans.start;
        let bout = dans.end..dans.end;
        let bouts = elements.iter().chain([&bout]);
        let entre = bouts.map(|e| std::mem::replace(&mut ici, e.end)..e.start);
        entre.into_iter().any(|t| self.texte[t].contains('#'))
            || dedans.iter().any(|v| self.a_un_commentaire(v))
    }

    /// Vrai si une valeur de cette table, ou d'une table dedans, a un commentaire en elle.
    fn commente_dedans(&self, table: &Table) -> bool {
        table.iter().any(|(_, item)| match item {
            Item::Value(valeur) => self.a_un_commentaire(valeur),
            Item::Table(table) => self.commente_dedans(table),
            Item::ArrayOfTables(tables) => tables.iter().any(|t| self.commente_dedans(t)),
            Item::None => false,
        })
    }

    /// La virgule entre `ici` et `limite`, où il n'y a que des blancs, des commentaires et elle.
    fn virgule(&self, ici: usize, limite: usize) -> Option<usize> {
        let mut commentaire = false;
        for (rang, c) in self.texte[ici..limite].char_indices() {
            match c {
                '\n' => commentaire = false,
                '#' => commentaire = true,
                ',' if !commentaire => return Some(ici + rang),
                _ => {}
            }
        }
        None
    }

    fn ajouter_a_la_suite(&mut self, suite: &Suite, element: &str) -> Option<()> {
        let Suite { dans, elements } = suite;
        let Some(dernier) = elements.last() else {
            self.texte.insert_str(dans.start, element);
            return Some(());
        };
        let debut = self.debut_de_ligne(dernier.start);
        let seul = debut > dans.start && self.texte[debut..dernier.start].trim().is_empty();
        if !seul {
            self.texte.insert_str(dernier.end, &format!(", {element}"));
            return Some(());
        }
        let retrait = self.retrait(dernier.start).to_owned();
        let virgule = self.virgule(dernier.end, dans.end);
        // Sous le commentaire du dernier, qui reste au bout de sa ligne (R2845).
        let sous = self.fin_de_ligne(virgule.unwrap_or(dernier.end));
        if sous > dans.end {
            let separe = format!(",{}{retrait}", self.fin);
            self.texte
                .insert_str(dernier.end, &format!("{separe}{element}"));
            return Some(());
        }
        let bout = if virgule.is_some() { "," } else { "" };
        let ligne = format!("{retrait}{element}{bout}{}", self.fin);
        self.texte.insert_str(sous, &ligne);
        if virgule.is_none() {
            self.texte.insert(dernier.end, ',');
        }
        Some(())
    }

    /// Retire l'élément `rang` et une de ses virgules ; ce qui est écrit autour reste.
    fn retirer_de_la_suite(&mut self, suite: &Suite, rang: usize) -> Option<()> {
        let Suite { dans, elements } = suite;
        let element = elements.get(rang)?.clone();
        let suivant = elements.get(rang + 1).map_or(dans.end, |e| e.start);
        let avant = (rang.checked_sub(1)).map(|r| elements[r].end);
        // La plus lointaine d'abord : l'autre reste juste.
        let mut tranches = vec![element.clone()];
        if let Some(virgule) = self.virgule(element.end, suivant) {
            tranches.insert(0, virgule..virgule + 1);
        } else if let Some(virgule) = avant.and_then(|fin| self.virgule(fin, element.start)) {
            tranches.push(virgule..virgule + 1);
        }
        // D'une pièce, avec ses blancs, quand rien n'est écrit entre l'élément et sa virgule.
        let debut = tranches.iter().map(|t| t.start).min()?;
        let fin = tranches.iter().map(|t| t.end).max()?;
        let mut entre = tranches
            .windows(2)
            .map(|t| &self.texte[t[1].end..t[0].start]);
        if entre.all(|t| t.chars().all(|c| c == ' ' || c == '\t')) {
            tranches = vec![self.avec_ses_blancs(debut..fin, dans)];
        }
        for tranche in tranches {
            self.texte.replace_range(tranche, "");
        }
        Some(())
    }

    /// Cette tranche et la ligne qu'elle laisserait vide, ou les espaces qui la suivent.
    fn avec_ses_blancs(&self, tranche: Tranche, dans: &Tranche) -> Tranche {
        let debut = self.debut_de_ligne(tranche.start);
        let fin = self.fin_de_ligne(tranche.end);
        let vide = |t: Tranche| self.texte[t].trim().is_empty();
        if debut > dans.start
            && fin <= dans.end
            && vide(debut..tranche.start)
            && vide(tranche.end..fin)
        {
            return debut..fin;
        }
        let apres = &self.texte[tranche.end..dans.end];
        let blancs = apres.len() - apres.trim_start_matches([' ', '\t']).len();
        let suivi = blancs < apres.len() && !apres[blancs..].starts_with(['\r', '\n']);
        match suivi && debut <= dans.start {
            true => tranche.start..tranche.end + blancs,
            false => tranche,
        }
    }
}

/// Un nombre qui n'en est pas un est ici le même que lui (R2846).
fn memes_tables(a: &toml::Table, b: &toml::Table) -> bool {
    let memes = |((ca, a), (cb, b)): ((&String, _), (&String, _))| ca == cb && memes_valeurs(a, b);
    a.len() == b.len() && a.iter().zip(b).all(memes)
}

fn memes_valeurs(a: &toml::Value, b: &toml::Value) -> bool {
    match (a, b) {
        (toml::Value::Float(a), toml::Value::Float(b)) => a.to_bits() == b.to_bits(),
        (toml::Value::Array(a), toml::Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| memes_valeurs(a, b))
        }
        (toml::Value::Table(a), toml::Value::Table(b)) => memes_tables(a, b),
        _ => a == b,
    }
}

fn est_vide(valeur: &Value) -> bool {
    match valeur {
        Value::Array(liste) => liste.is_empty(),
        Value::InlineTable(table) => table.is_empty(),
        _ => false,
    }
}

fn en_ligne(element: &[(&str, Valeur)]) -> String {
    let champs: Vec<_> = (element.iter())
        .map(|(c, v)| format!("{} = {}", cle_ecrite(c), v.ecrite()))
        .collect();
    format!("{{ {} }}", champs.join(", "))
}

fn en_lignes(cle: &str, element: &[(&str, Valeur)]) -> Vec<String> {
    let champs = (element.iter()).map(|(c, v)| format!("{} = {}", cle_ecrite(c), v.ecrite()));
    std::iter::once(format!("[[{}]]", cle_ecrite(cle)))
        .chain(champs)
        .collect()
}

/// Chaque entrée écrite dans cette table même, clés pointées comprises : de son nom à la fin de sa valeur.
fn entrees_de(table: &Table, vers: &mut Vec<Tranche>) {
    for (cle, item) in table.iter() {
        match item {
            Item::Value(valeur) => {
                let debut = table.key(cle).and_then(|c| c.span());
                if let (Some(debut), Some(fin)) = (debut, valeur.span()) {
                    vers.push(debut.start..fin.end);
                }
            }
            Item::Table(dessous) if dessous.is_dotted() => entrees_de(dessous, vers),
            _ => {}
        }
    }
}

/// Les lignes d'un élément `[[…]]` : son en-tête, ses entrées, et les tables qu'il contient.
fn lignes_de(table: &Table, vers: &mut Vec<Tranche>) {
    if !table.is_implicit() && !table.is_dotted() {
        vers.extend(table.span());
    }
    entrees_de(table, vers);
    for (_, item) in table.iter() {
        match item {
            Item::Table(dessous) if !dessous.is_dotted() => lignes_de(dessous, vers),
            Item::ArrayOfTables(tables) => tables.iter().for_each(|t| lignes_de(t, vers)),
            _ => {}
        }
    }
}

/// Une liste ou une table en ligne : ce qu'il y a entre ses crochets, et chaque élément, dans l'ordre.
struct Suite {
    dans: Tranche,
    elements: Vec<Tranche>,
}

impl Suite {
    fn de_la_liste(liste: &Array) -> Option<Self> {
        let elements = liste.iter().map(Value::span).collect::<Option<_>>()?;
        Some(Self::dans(liste.span()?, elements))
    }

    /// `None` si une clé y est pointée : ses morceaux n'ont pas de tranche commune.
    fn de_la_table(table: &InlineTable) -> Option<Self> {
        let entree = |(cle, valeur): (&str, &Value)| {
            let pointee = valeur.as_inline_table().is_some_and(InlineTable::is_dotted);
            let debut = table.key(cle)?.span()?.start;
            (!pointee).then_some(debut..valeur.span()?.end)
        };
        let elements = table.iter().map(entree).collect::<Option<_>>()?;
        Some(Self::dans(table.span()?, elements))
    }

    fn dans(tranche: Tranche, elements: Vec<Tranche>) -> Self {
        Self {
            dans: tranche.start + 1..tranche.end - 1,
            elements,
        }
    }
}
