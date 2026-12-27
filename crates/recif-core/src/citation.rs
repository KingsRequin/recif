//! Les noms cités dans les avis : « nom ». Un nom peut être aussi long qu'on veut ; faute de
//! place, la barre d'état n'abrège que lui, au milieu (« début…fin.ext »), et la fin de la
//! phrase, qui dit ce qui s'est passé, se lit toujours en entier (R167).
//!
//! Pour le retrouver sans ambiguïté, quoi qu'il contienne (guillemets, ponctuation, espaces),
//! un nom cité est délimité par les isolats Unicode FSI et PDI, invisibles : [`citer`] les pose,
//! [`decouper`] s'en sert et les retire, [`sans_delimiteurs`] les retire d'un texte à écrire tel
//! quel (journal).

use unicode_segmentation::UnicodeSegmentation;

/// Ouvre un nom cité (FIRST STRONG ISOLATE).
pub const DEBUT: char = '\u{2068}';
/// Ferme un nom cité (POP DIRECTIONAL ISOLATE).
pub const FIN: char = '\u{2069}';

/// Ce que garde la fin d'un nom abrégé, avant son extension : assez pour reconnaître un
/// numéro, une version, une date (« …ive 2.docx », « …(12).jpg »).
const FIN_GARDEE: usize = 6;
/// Une extension plus longue (ou qui contient une espace) n'en est pas une : « Rapport. Version
/// finale » n'a pas d'extension.
const EXTENSION_MAX: usize = 10;

/// `nom` cité : « nom », délimité par [`DEBUT`] et [`FIN`] (retirés du nom s'il en contient).
pub fn citer(nom: &str) -> String {
    let nom: String = nom.chars().filter(|&c| c != DEBUT && c != FIN).collect();
    format!("« {DEBUT}{nom}{FIN} »")
}

/// `phrase`, à la suite de deux points ou d'un nom ; elle commence peut-être par un nom, qui garde sa majuscule.
pub fn minuscule(phrase: &str) -> String {
    let nommee = ["Récif", "Windows", "Android", "Docker"]
        .iter()
        .any(|nom| phrase.starts_with(nom));
    if nommee {
        return phrase.to_owned();
    }
    let mut lettres = phrase.chars();
    let premiere = lettres.next().into_iter().flat_map(char::to_lowercase);
    premiere.chain(lettres).collect()
}

/// `texte` sans les délimiteurs de ses noms cités.
pub fn sans_delimiteurs(texte: &str) -> String {
    texte.chars().filter(|&c| c != DEBUT && c != FIN).collect()
}

/// `texte` sans les noms qu'il cite (« … ») : une ligne du journal ne sait pas s'ils viennent de la corbeille.
pub fn sans_noms(texte: &str) -> String {
    let mut morceaux = texte.split(DEBUT);
    let mut sortie = morceaux.next().unwrap_or_default().to_owned();
    for morceau in morceaux {
        sortie.push('…');
        sortie.push_str(morceau.split_once(FIN).map_or("", |(_, apres)| apres));
    }
    sortie
}

/// Les formes de `texte` à montrer, de la plus courte à la plus longue : son premier nom cité
/// abrégé au milieu, un début de plus en plus long, « … », puis sa fin entière (« début…fin.ext »,
/// [`couper_le_nom`]), jusqu'au texte entier ; toutes sans délimiteurs. Le reste du texte n'y
/// change jamais. Sans nom cité (ou d'un nom trop court pour s'abréger), le texte seul.
/// L'affichage montre la plus longue qui tient dans sa place (R167).
pub fn abreges(texte: &str) -> Vec<String> {
    let entier = sans_delimiteurs(texte);
    let Some((avant, suite)) = texte.split_once(DEBUT) else {
        return vec![entier];
    };
    let (nom, apres) = suite.split_once(FIN).unwrap_or((suite, ""));
    let (avant, apres) = (sans_delimiteurs(avant), sans_delimiteurs(apres));
    let (tete, queue) = couper_le_nom(nom);
    if tete.is_empty() {
        return vec![entier];
    }
    debuts(tete)
        .into_iter()
        .map(|debut| format!("{avant}{debut}{queue}{apres}"))
        .collect()
}

/// Les formes d'un chemin à montrer sur une ligne, de la plus courte à la plus longue : coupé
/// au milieu, un début de plus en plus long, « … », puis son dernier élément entier
/// (« E:\…\Vacances ») ; la dernière est le chemin entier. Un chemin sans rien avant son dernier
/// élément (« C:\ », « notes ») est entier seul. L'aperçu montre la plus longue qui tient
/// (R328).
pub fn abreges_d_un_chemin(chemin: &str) -> Vec<String> {
    let Some((tete, queue)) = couper_le_chemin(chemin) else {
        return vec![chemin.to_owned()];
    };
    if tete.graphemes(true).count() < 2 {
        return vec![chemin.to_owned()];
    }
    debuts(tete)
        .into_iter()
        .map(|debut| format!("{debut}{queue}"))
        .collect()
}

/// Un dossier tel qu'il se montre : la racine d'un partage perd sa barre finale (« \\nas\films »), celle d'un
/// disque la garde (« C:\ »).
pub fn sans_barre_finale(dossier: &str) -> &str {
    match dossier.strip_suffix('\\') {
        Some(sans) if dossier.starts_with(r"\\") && !sans.ends_with(':') => sans,
        _ => dossier,
    }
}

/// Un chemin en deux parts : ce qui précède son dernier élément, puis « \ » et lui. `None` s'il n'y a rien
/// avant (« C:\ », « notes »).
pub fn couper_le_chemin(chemin: &str) -> Option<(&str, &str)> {
    let separateurs = ['\\', '/'];
    let coupe = chemin.trim_end_matches(separateurs).rfind(separateurs)?;
    Some(chemin.split_at(coupe))
}

/// Les formes d'un dossier trouvé n'importe où, de la plus courte à la plus longue : son disque et son
/// dernier dossier restent, ce qui les sépare s'abrège (« C:\…\Vacances », « C:\Util…\Vacances »).
pub fn abreges_par_le_milieu(chemin: &str) -> Vec<String> {
    let milieu = couper_le_chemin(chemin).and_then(|(tete, queue)| {
        let (disque, milieu) = tete.split_at_checked(fin_du_disque(chemin))?;
        (milieu.graphemes(true).count() > 1).then_some((disque, milieu, queue))
    });
    let Some((disque, milieu, queue)) = milieu else {
        return vec![chemin.to_owned()];
    };
    debuts(milieu)
        .into_iter()
        .map(|debut| format!("{disque}{debut}{queue}"))
        .collect()
}

/// Où finit le disque d'un chemin entier, son « \ » compris : « C:\ », « \\nas\films\ ».
fn fin_du_disque(chemin: &str) -> usize {
    let separateurs = if chemin.starts_with(r"\\") { 4 } else { 1 };
    (chemin.match_indices('\\').nth(separateurs - 1)).map_or(chemin.len(), |(rang, _)| rang + 1)
}

/// Le nom en deux parts, `tete` puis `queue` : la queue est l'extension (le dernier point, sauf
/// en tête) et les [`FIN_GARDEE`] derniers graphèmes qui la précèdent. Un nom trop court pour
/// qu'il en reste au moins autant devant est entier dans `tete`. Les graphèmes ne sont jamais
/// coupés (un accent combinant reste sur sa lettre).
pub fn couper_le_nom(nom: &str) -> (&str, &str) {
    let extension = match nom.rfind('.') {
        Some(point) if point > 0 => {
            let ext = &nom[point + 1..];
            let longueur = ext.graphemes(true).count();
            if (1..=EXTENSION_MAX).contains(&longueur) && !ext.contains(char::is_whitespace) {
                nom.len() - point
            } else {
                0
            }
        }
        _ => 0,
    };
    let radical = &nom[..nom.len() - extension];
    let bords: Vec<usize> = radical.grapheme_indices(true).map(|(i, _)| i).collect();
    if bords.len() < 2 * FIN_GARDEE {
        return (nom, "");
    }
    nom.split_at(bords[bords.len() - FIN_GARDEE])
}

/// Les débuts possibles d'un nom abrégé, du plus court au plus long : « … » seul, puis chaque
/// début de `tete` (graphème par graphème, sans espace finale) suivi de « … », puis `tete`
/// entier, sans « … ». Un pas d'un graphème : le nom montre tout ce qui tient.
fn debuts(tete: &str) -> Vec<String> {
    let mut debuts = vec!["…".to_owned()];
    for (fin, _) in tete.grapheme_indices(true).skip(1) {
        let debut = format!("{}…", tete[..fin].trim_end());
        if debuts.last() != Some(&debut) {
            debuts.push(debut);
        }
    }
    if !tete.is_empty() {
        debuts.push(tete.to_owned());
    }
    debuts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citer_puis_retirer_les_delimiteurs() {
        let cite = citer("notes.txt");
        assert_eq!(cite, "« \u{2068}notes.txt\u{2069} »");
        assert_eq!(sans_delimiteurs(&cite), "« notes.txt »");
        let deux = format!("{cite} et {} : refusés.", citer("a"));
        assert_eq!(sans_noms(&deux), "« … » et « … » : refusés.");
        assert_eq!(sans_noms("Rien à dire."), "Rien à dire.");
        // Un nom qui contient déjà un délimiteur ne fausse pas la découpe.
        assert_eq!(citer("a\u{2069}b"), "« \u{2068}ab\u{2069} »");
    }

    #[test]
    fn le_nom_s_abrege_au_milieu_et_lui_seul() {
        let nom = "Rapport annuel de la direction financière version définitive.docx";
        let texte = format!(
            "{} a changé pendant le renommage : rien n'a été renommé.",
            citer(nom)
        );
        let formes = abreges(&texte);
        let fin = " a changé pendant le renommage : rien n'a été renommé.";
        assert_eq!(formes[0], format!("« …nitive.docx »{fin}"));
        assert_eq!(formes[1], format!("« R…nitive.docx »{fin}"));
        // Pas d'espace devant « … » : « Rapport… », pas « Rapport … ».
        assert!(formes.contains(&format!("« Rapport…nitive.docx »{fin}")));
        assert_eq!(formes.last(), Some(&sans_delimiteurs(&texte)));
        // Du plus court au plus long, le reste du texte toujours entier.
        for (a, b) in formes.iter().zip(&formes[1..]) {
            assert!(a.chars().count() <= b.chars().count(), "{a} / {b}");
        }
        assert!(
            formes
                .iter()
                .all(|f| f.starts_with("« ") && f.ends_with(fin))
        );
    }

    #[test]
    fn un_chemin_se_coupe_avant_son_dernier_element() {
        let coupe = |chemin| couper_le_chemin(chemin);
        assert_eq!(coupe(r"C:\Images\Été"), Some((r"C:\Images", r"\Été")));
        assert_eq!(coupe(r"C:\Images"), Some(("C:", r"\Images")));
        assert_eq!(coupe(r"C:\"), None);
        assert_eq!(coupe("notes"), None);
    }

    #[test]
    fn seule_la_racine_d_un_partage_perd_sa_barre() {
        for (dossier, montre) in [
            (r"\\nas\partage\", r"\\nas\partage"),
            (r"\\nas\partage\a", r"\\nas\partage\a"),
            (r"C:\", r"C:\"),
            (r"\\?\C:\", r"\\?\C:\"),
            ("", ""),
        ] {
            assert_eq!(sans_barre_finale(dossier), montre);
        }
    }

    #[test]
    fn un_dossier_s_abrege_entre_son_disque_et_son_nom() {
        let formes = abreges_par_le_milieu(r"C:\Images\2026\Été");
        assert_eq!(formes[0], r"C:\…\Été");
        assert_eq!(formes[1], r"C:\I…\Été");
        assert_eq!(formes.last().unwrap(), r"C:\Images\2026\Été");
        assert!(
            formes
                .iter()
                .all(|f| f.starts_with(r"C:\") && f.ends_with(r"\Été"))
        );
        // Le serveur et son partage sont un disque.
        let formes = abreges_par_le_milieu(r"\\nas\films\Vieux\1950\Noir");
        assert_eq!(formes[0], r"\\nas\films\…\Noir");
        // Rien à abréger entre les deux.
        for court in [r"C:\", r"C:\Images", r"\\nas\films", r"\\nas\films\Vieux"] {
            assert_eq!(abreges_par_le_milieu(court), [court]);
        }
    }

    #[test]
    fn sans_nom_cite_ou_d_un_nom_vide_le_texte_seul() {
        assert_eq!(abreges("Rien à annuler."), ["Rien à annuler."]);
        assert_eq!(
            abreges(&format!("{} est vide.", citer(""))),
            ["«  » est vide."]
        );
    }

    #[test]
    fn un_nom_court_ne_garde_que_son_debut() {
        let formes = abreges(&format!("{} n'existe plus.", citer("notes.txt")));
        assert_eq!(formes[0], "« … » n'existe plus.");
        assert_eq!(formes[1], "« n… » n'existe plus.");
        assert_eq!(formes[8], "« notes.tx… » n'existe plus.");
        assert_eq!(formes[9], "« notes.txt » n'existe plus.");
        assert_eq!(formes.len(), 10);
    }

    #[test]
    fn un_nom_qui_contient_des_guillemets_est_retrouve_entier() {
        let nom = "Le « Petit Prince » : édition annotée de 1943.pdf";
        let formes = abreges(&format!("{} n'existe plus.", citer(nom)));
        assert_eq!(formes[0], "« …e 1943.pdf » n'existe plus.");
        assert_eq!(
            formes.last().map(String::as_str),
            Some(&*format!("« {nom} » n'existe plus."))
        );
    }

    #[test]
    fn seul_le_premier_nom_s_abrege() {
        let texte = format!(
            "{} puis {}.",
            citer("premier nom assez long"),
            citer("second nom tout aussi long")
        );
        assert_eq!(
            abreges(&texte)[0],
            "« …z long » puis « second nom tout aussi long »."
        );
    }

    #[test]
    fn la_queue_garde_l_extension_et_la_fin_du_nom() {
        for (nom, queue) in [
            ("Rapport annuel 2026.docx", "l 2026.docx"),
            ("Vacances à la plage (12).jpg", "e (12).jpg"),
            // Un dossier, ou une « extension » qui n'en est pas une : la fin seule.
            ("Projets de l'association", "iation"),
            ("Rapport. Version finale", "finale"),
            (".configuration-locale", "locale"),
            // Trop court pour être abrégé utilement : entier.
            ("notes.txt", ""),
            ("photo.jpeg", ""),
        ] {
            let (tete, q) = couper_le_nom(nom);
            assert_eq!(q, queue, "{nom}");
            assert_eq!(format!("{tete}{q}"), nom);
        }
    }

    #[test]
    fn les_debuts_du_nom_abrege() {
        assert_eq!(
            debuts("Le pré vert"),
            [
                "…",
                "L…",
                "Le…",
                "Le p…",
                "Le pr…",
                "Le pré…",
                "Le pré v…",
                "Le pré ve…",
                "Le pré ver…",
                "Le pré vert"
            ]
        );
        // Un accent combinant reste sur sa lettre.
        assert_eq!(debuts("e\u{301}t"), ["…", "e\u{301}…", "e\u{301}t"]);
        assert_eq!(debuts(""), ["…"]);
    }

    #[test]
    fn un_chemin_s_abrege_au_milieu_et_garde_son_dernier_element() {
        let formes = abreges_d_un_chemin(r"E:\Visuels\Vacances");
        assert_eq!(
            formes,
            [
                r"…\Vacances",
                r"E…\Vacances",
                r"E:…\Vacances",
                r"E:\…\Vacances",
                r"E:\V…\Vacances",
                r"E:\Vi…\Vacances",
                r"E:\Vis…\Vacances",
                r"E:\Visu…\Vacances",
                r"E:\Visue…\Vacances",
                r"E:\Visuel…\Vacances",
                r"E:\Visuels\Vacances",
            ]
        );
        assert_eq!(
            abreges_d_un_chemin(r"C:\photos"),
            [r"…\photos", r"C…\photos", r"C:\photos"]
        );
        assert_eq!(
            abreges_d_un_chemin(r"\\serveur\partage\dossier")
                .last()
                .map(String::as_str),
            Some(r"\\serveur\partage\dossier")
        );
        // Rien à garder avant le dernier élément : entier.
        assert_eq!(abreges_d_un_chemin(r"C:\"), [r"C:\"]);
        assert_eq!(abreges_d_un_chemin("notes"), ["notes"]);
        assert_eq!(abreges_d_un_chemin(r"\Images"), [r"\Images"]);
    }

    #[test]
    fn la_coupe_ne_separe_pas_un_accent_de_sa_lettre() {
        // « é » écrit e + accent combinant (forme d'un nom venu d'un Mac).
        let nom = "Compte rendu de la re\u{301}union du lundi matin.txt";
        let (tete, queue) = couper_le_nom(nom);
        assert_eq!(format!("{tete}{queue}"), nom);
        assert_eq!(queue, " matin.txt");
        let nom = "Re\u{301}sume\u{301} de l'anne\u{301}e.md";
        let (_, queue) = couper_le_nom(nom);
        assert_eq!(queue, "'anne\u{301}e.md");
    }
}
