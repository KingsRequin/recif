use std::fs;
use std::rc::Rc;

use recif_core::pages::{Couleur, Element, IdPage, Picto};
use tempfile::TempDir;

use super::*;

const LONGTEMPS: Duration = Duration::from_secs(60);

/// Un `pages.json` dans un dossier temporaire.
struct Banc(TempDir);

impl Drop for Banc {
    fn drop(&mut self) {
        lacher();
    }
}

impl Banc {
    /// Le fichier a ce contenu au lancement.
    fn sur(contenu: &str) -> Self {
        let b = Self(tempfile::tempdir().unwrap());
        fs::write(b.fichier(), contenu).unwrap();
        b
    }

    fn fichier(&self) -> PathBuf {
        self.0.path().join("pages.json")
    }

    fn charger(&self, ecrire: bool) {
        charger(Some(self.fichier()), ecrire);
    }

    fn contenu(&self) -> String {
        fs::read_to_string(self.fichier()).unwrap()
    }

    /// Les fichiers du dossier, `pages.json` à part.
    fn autres(&self) -> Vec<String> {
        let noms = fs::read_dir(self.0.path()).unwrap();
        let noms = noms.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut noms: Vec<_> = noms.filter(|nom| nom != "pages.json").collect();
        noms.sort();
        noms
    }
}

fn ajouter(chemin: &str) {
    let ajout =
        changer(|p| p.ajouter(&IdPage::projets(), [Element::nouveau(chemin, true)])).unwrap();
    assert_eq!(ajout.unwrap().combien(), 1);
}

fn projets(pages: &Pages) -> Vec<PathBuf> {
    let page = pages.page(&IdPage::projets()).unwrap();
    page.elements.iter().map(|e| e.chemin.clone()).collect()
}

/// Un fichier où Projets a un dossier, sans la page Jeux.
fn avec_un_element() -> String {
    let element = r#"{"chemin":"D:\\un","est_dossier":true}"#;
    let page = r#""id":"projets","nom":"Projets","picto":"folder-kanban","couleur":"mixage""#;
    format!(r#"{{"version":1,"prochain":1,"pages":[{{{page},"elements":[{element}]}}]}}"#)
}

#[test]
fn les_pages_se_retrouvent_au_lancement_suivant() {
    let b = Banc(tempfile::tempdir().unwrap());
    b.charger(true);
    assert!(vider(LONGTEMPS));
    assert!(!b.fichier().exists(), "rien n'a changé");
    let id = changer(|p| p.creer("Photos", Picto::Photo, Couleur::Ciel))
        .unwrap()
        .unwrap();
    ajouter(r"D:\un");
    let avant = avec(Pages::clone).unwrap();
    // L'arrêt attend la dernière écriture.
    lacher();
    b.charger(true);
    assert_eq!(avec(Pages::clone).unwrap(), avant);
    assert_eq!(
        avec(|p| p.page(&id).unwrap().nom.clone()).unwrap(),
        "Photos"
    );
    assert!(b.autres().is_empty());
}

#[test]
fn les_pages_supprimees_ne_reviennent_pas_au_lancement_suivant() {
    let b = Banc(tempfile::tempdir().unwrap());
    b.charger(true);
    for id in avec(|p| {
        p.toutes()
            .iter()
            .map(|page| page.id.clone())
            .collect::<Vec<_>>()
    })
    .unwrap()
    {
        changer(|p| p.supprimer(&id)).unwrap().unwrap();
    }
    lacher();
    b.charger(true);
    assert!(avec(|p| p.toutes().is_empty()).unwrap());
    assert!(b.autres().is_empty());
}

#[test]
fn un_fichier_abime_est_mis_de_cote_sans_toucher_aux_copies() {
    let b = Banc::sur("{ abîmé");
    let ancienne = b.0.path().join("pages.json.bak");
    fs::write(&ancienne, "plus ancien").unwrap();
    b.charger(true);
    assert_eq!(b.contenu(), "{ abîmé", "rien n'a changé");
    ajouter(r"D:\un");
    assert!(vider(LONGTEMPS));
    assert_eq!(projets(&lire(&b.fichier()).pages), [Path::new(r"D:\un")]);
    assert_eq!(fs::read_to_string(&ancienne).unwrap(), "plus ancien");
    let copie = b.0.path().join("pages.json.2.bak");
    assert_eq!(fs::read_to_string(copie).unwrap(), "{ abîmé");
    // Encore abîmé de même, puis relancé dix fois : pas une copie de plus.
    for _ in 0..10 {
        lacher();
        fs::write(b.fichier(), "{ abîmé").unwrap();
        b.charger(true);
    }
    assert_eq!(b.autres(), ["pages.json.2.bak", "pages.json.bak"]);
}

#[test]
fn un_element_illisible_se_perd_seul_mais_reste_dans_la_copie() {
    let contenu = avec_un_element().replace("\"elements\":[{", "\"elements\":[{\"rien\":1},{");
    let b = Banc::sur(&contenu);
    b.charger(true);
    ajouter(r"D:\deux");
    assert!(vider(LONGTEMPS));
    let lus = projets(&lire(&b.fichier()).pages);
    assert_eq!(lus, [Path::new(r"D:\un"), Path::new(r"D:\deux")]);
    let copie = b.0.path().join("pages.json.bak");
    assert_eq!(fs::read_to_string(copie).unwrap(), contenu);
}

#[test]
fn un_fichier_plus_recent_se_montre_et_ne_se_reecrit_jamais() {
    let contenu = avec_un_element().replace("\"version\":1", "\"version\":4");
    let b = Banc::sur(&contenu);
    b.charger(true);
    assert_eq!(avec(projets).unwrap(), [Path::new(r"D:\un")]);
    ajouter(r"D:\deux");
    lacher();
    assert_eq!(b.contenu(), contenu);
    assert!(b.autres().is_empty());
}

#[test]
fn un_essai_lit_les_pages_et_n_ecrit_rien() {
    let b = Banc::sur(&avec_un_element());
    b.charger(false);
    assert_eq!(avec(projets).unwrap(), [Path::new(r"D:\un")]);
    ajouter(r"D:\deux");
    lacher();
    assert_eq!(b.contenu(), avec_un_element());
    // Ni copie d'un fichier abîmé : l'instance installée s'en charge.
    fs::write(b.fichier(), "{ abîmé").unwrap();
    b.charger(false);
    ajouter(r"D:\deux");
    lacher();
    assert_eq!(b.contenu(), "{ abîmé");
    assert!(b.autres().is_empty());
}

#[test]
fn sans_copie_possible_le_fichier_abime_reste() {
    let b = Banc::sur("{ abîmé");
    for numero in 1..=99 {
        let suffixe = match numero {
            1 => String::new(),
            n => format!(".{n}"),
        };
        let copie = b.0.path().join(format!("pages.json{suffixe}.bak"));
        fs::write(copie, format!("copie {numero}")).unwrap();
    }
    b.charger(true);
    ajouter(r"D:\un");
    lacher();
    assert_eq!(b.contenu(), "{ abîmé");
    assert_eq!(b.autres().len(), 99);
}

/// Que ce qui change se perdra ne se dit qu'une fois.
#[test]
fn ce_qui_ne_sera_pas_retenu_se_dit_une_fois() {
    let b = Banc::sur(&avec_un_element());
    b.charger(true);
    assert_eq!(non_retenu(), None, "tout va bien");
    lacher();
    let plus_recent = avec_un_element().replace("\"version\":1", "\"version\":4");
    fs::write(b.fichier(), &plus_recent).unwrap();
    b.charger(true);
    assert_eq!(non_retenu(), Some(NON_RETENU));
    assert_eq!(non_retenu(), None);
    lacher();
    // Un essai n'écrit jamais : ce n'est pas une panne.
    b.charger(false);
    assert_eq!(non_retenu(), None);
}

/// `fichier` ouvert par un autre programme, qui ne partage rien.
fn tenir(fichier: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = fs::OpenOptions::new();
    options.read(true).share_mode(0).open(fichier).unwrap()
}

/// Rien ne s'écrit avant une lecture réussie, et l'appelant sait que son geste n'a pas eu lieu.
#[test]
fn un_fichier_tenu_au_lancement_refuse_les_gestes_sans_etre_touche() {
    let b = Banc::sur(&avec_un_element());
    let tenu = tenir(&b.fichier());
    b.charger(true);
    let creee = changer(|p| p.creer("Photos", Picto::Photo, Couleur::Ciel));
    assert_eq!(creee, Err(PasEncoreLues));
    assert_eq!(avec(projets), Err(PasEncoreLues));
    drop(tenu);
    lacher();
    assert_eq!(b.contenu(), avec_un_element());
}

fn deplacer(paires: &[(&str, &str)]) {
    let paires: Vec<_> = paires.iter().map(|(a, n)| (a.into(), n.into())).collect();
    chemins_deplaces(&Rc::new(Deplacements::de(paires)));
}

/// L'antivirus tient le fichier quand Récif démarre avec Windows, puis le rend.
#[test]
fn un_parent_renomme_pendant_que_le_fichier_etait_tenu_est_retenu() {
    let b = Banc::sur(&avec_un_element());
    let tenu = tenir(&b.fichier());
    b.charger(true);
    deplacer(&[(r"D:\un", r"D:\z")]);
    deplacer(&[(r"D:\z", r"D:\neuf")]);
    drop(tenu);
    lacher_apres(LONGTEMPS);
    assert_eq!(projets(&lire(&b.fichier()).pages), [Path::new(r"D:\neuf")]);
    assert!(b.autres().is_empty());
}

/// Attend que l'ouvrier de l'attente ait rendu les pages, comme la boucle de l'interface les prendrait.
fn attendre_les_pages() {
    let debut = Instant::now();
    while avec(|_| ()).is_err() {
        assert!(
            debut.elapsed() < LONGTEMPS,
            "le fichier libre ne se relit pas"
        );
        std::thread::yield_now();
        accueillir();
    }
}

/// Sans attendre l'arrêt : l'ouvrier relit le fichier libéré, ce qui a bougé se refait dans l'ordre, et les
/// gestes reprennent.
#[test]
fn un_fichier_libere_se_relit_tout_seul() {
    let b = Banc::sur(&avec_un_element());
    let tenu = tenir(&b.fichier());
    b.charger(true);
    deplacer(&[(r"D:\un", r"D:\a")]);
    let vu = |ancien: &str, nouveau: &str| vec![(ancien.into(), nouveau.into())];
    chemins_vus_bouger(vu(r"D:\a", r"D:\b"), Vec::new());
    chemins_vus_bouger(vu(r"D:\b", r"D:\b.old"), vec![r"D:\b".into()]);
    drop(tenu);
    attendre_les_pages();
    assert_eq!(avec(projets).unwrap(), [Path::new(r"D:\b")]);
    assert!(vider(LONGTEMPS));
    assert_eq!(projets(&lire(&b.fichier()).pages), [Path::new(r"D:\b")]);
    ajouter(r"D:\deux");
    lacher();
    let lus = projets(&lire(&b.fichier()).pages);
    assert_eq!(lus, [Path::new(r"D:\b"), Path::new(r"D:\deux")]);
}

/// Un fichier abîmé, tenu puis libéré, est lui aussi mis de côté avant d'être réécrit.
#[test]
fn un_fichier_abime_et_tenu_est_mis_de_cote_une_fois_libre() {
    let b = Banc::sur("{ abîmé");
    let tenu = tenir(&b.fichier());
    b.charger(true);
    drop(tenu);
    attendre_les_pages();
    ajouter(r"D:\deux");
    lacher();
    assert_eq!(projets(&lire(&b.fichier()).pages), [Path::new(r"D:\deux")]);
    assert_eq!(b.autres(), ["pages.json.bak"]);
}

/// Tenu jusqu'au bout, le fichier garde ce qu'il a, et l'arrêt sait ce qui manque.
#[test]
fn un_fichier_tenu_jusqu_a_l_arret_se_dit() {
    let b = Banc::sur(&avec_un_element());
    let tenu = tenir(&b.fichier());
    b.charger(true);
    assert!(vider(Duration::ZERO), "rien n'a bougé : rien à attendre");
    deplacer(&[(r"D:\un", r"D:\z")]);
    assert!(!vider(Duration::from_millis(1)));
    lacher_apres(Duration::ZERO);
    drop(tenu);
    assert_eq!(b.contenu(), avec_un_element());
}

/// Un fichier que Windows refuse pour de bon ne fait pas grossir Récif : au-delà du plafond, la suite entière
/// se laisse, jamais un morceau du milieu.
#[test]
fn les_deplacements_gardes_ont_un_plafond() {
    let b = Banc::sur(&avec_un_element());
    let tenu = tenir(&b.fichier());
    b.charger(true);
    deplacer(&[(r"D:\un", r"D:\a")]);
    deplacer(&vec![(r"E:\x", r"E:\y"); 50_000]);
    deplacer(&[(r"D:\a", r"D:\b")]);
    drop(tenu);
    lacher_apres(LONGTEMPS);
    assert_eq!(projets(&lire(&b.fichier()).pages), [Path::new(r"D:\a")]);
}

#[test]
fn seul_un_changement_part_a_l_ecrivain() {
    let b = Banc::sur(&avec_un_element());
    b.charger(true);
    avec(projets).unwrap();
    deplacer(&[(r"E:\ailleurs", r"E:\plus loin")]);
    changer(|p| p.retirer(&IdPage::jeux(), &[r"D:\un".into()])).unwrap();
    assert_eq!(ENVOIS.get(), 0);
    ajouter(r"D:\deux");
    assert_eq!(ENVOIS.get(), 1);
}

#[test]
fn un_fichier_tenu_pendant_l_ecriture_s_ecrit_a_l_arret() {
    let b = Banc::sur(&avec_un_element());
    b.charger(true);
    let tenu = tenir(&b.fichier());
    ajouter(r"D:\deux");
    assert!(!vider(LONGTEMPS), "tenu pendant tous les essais");
    drop(tenu);
    lacher();
    let lus = projets(&lire(&b.fichier()).pages);
    assert_eq!(lus, [Path::new(r"D:\un"), Path::new(r"D:\deux")]);
}

#[test]
fn le_journal_ne_dit_aucun_chemin_des_pages() {
    let b = Banc::sur("");
    let secret = r#"{ "chemin": "relatif\\secret", "est_dossier": true }"#;
    let elements = format!("\"elements\":[{secret},{secret},{{");
    for (contenu, attendu) in [
        (
            avec_un_element().replacen("\"elements\":[{", &elements, 1),
            Some("écartées : 2 "),
        ),
        (format!("{{ {secret}"), Some("abîmé")),
        (
            format!(r#"{{ "version": 7, "pages": [{secret}] }}"#),
            Some("version 7"),
        ),
        (avec_un_element(), None),
    ] {
        fs::write(b.fichier(), &contenu).unwrap();
        let dit = a_dire(&lire(&b.fichier()).constat, &b.fichier());
        assert_eq!(dit.is_some(), attendu.is_some(), "{contenu}");
        if let (Some(dit), Some(attendu)) = (dit, attendu) {
            assert!(dit.contains(attendu) && !dit.contains("secret"), "{dit}");
        }
    }
}
