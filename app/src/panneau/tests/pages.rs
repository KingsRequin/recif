//! Les pages suivent ce que la surveillance du dossier montré voit bouger, fait par n'importe quel programme.

use recif_core::noms_suivis::Deplacements;
use recif_core::pages::{Element, IdPage};
use recif_core::reglages::{Favori, Reglages};
use recif_core::vues::{Affichage, GenreVue, Vue};

use super::*;
use crate::actions::chantier::avec_chantier;
use crate::exterieur::{self, Exterieur, Fictif};
use crate::{pages, reglages};

fn projets() -> Vec<PathBuf> {
    let elements = pages::avec(|p| p.page(&IdPage::projets()).unwrap().elements.clone()).unwrap();
    elements.into_iter().map(|e| e.chemin).collect()
}

#[test]
fn les_pages_suivent_le_dossier_montre_et_ce_qu_il_contient() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a"], &[]);
    remplir(&tmp.path().join("a"), &["sous"], &["note.txt"]);
    let racine = texte(tmp.path());
    let a = racine.join("a");
    pages::changer(|p| {
        let elements = [
            Element::nouveau(a.join(r"sous\projet"), true),
            Element::nouveau(a.join("note.txt"), false),
        ];
        let ajout = p.ajouter(&IdPage::projets(), elements).unwrap();
        assert_eq!(ajout.combien(), 2);
    })
    .unwrap();
    let (mut p, rx) = panneau();
    p.aller(&a);
    attendre(&mut p, &rx);

    salve(
        &mut p,
        vec![renomme("sous", "neuf"), renomme("note.txt", "note.txt~")],
    );
    assert_eq!(projets(), [a.join(r"neuf\projet"), a.join("note.txt")]);

    // Le dossier montré lui-même.
    let b = racine.join("b");
    p.dossier_deplace(b.clone());
    assert_eq!(projets(), [b.join(r"neuf\projet"), b.join("note.txt")]);
}

/// De même des favoris ; ni un dossier supprimé, ni celui qu'un neuf remplace, ne les change.
#[test]
fn les_favoris_suivent_le_dossier_montre_et_ce_qu_il_contient() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a"], &[]);
    remplir(&tmp.path().join("a"), &["sous", "site", "parti"], &[]);
    let racine = texte(tmp.path());
    let a = racine.join("a");
    let favori = |nom: &str| Favori {
        nom: nom.into(),
        chemin: a.join(nom).to_str().unwrap().into(),
        picto: "folder".into(),
    };
    reglages::poser(Reglages {
        favoris: ["sous", "site", "parti"].map(favori).to_vec(),
        ..Reglages::default()
    });
    let montres = || -> Vec<PathBuf> {
        reglages::avec(|r| r.favoris.iter().map(|f| PathBuf::from(&f.chemin)).collect())
    };
    let (mut p, rx) = panneau();
    p.aller(&a);
    attendre(&mut p, &rx);
    salve(
        &mut p,
        vec![
            renomme("sous", "neuf"),
            renomme("site", "site-vieux"),
            renomme("site-neuf", "site"),
            Changement::Supprime("parti".into()),
        ],
    );
    assert_eq!(montres(), ["neuf", "site", "parti"].map(|n| a.join(n)));
    let b = racine.join("b");
    p.dossier_deplace(b.clone());
    assert_eq!(montres(), ["neuf", "site", "parti"].map(|n| b.join(n)));
}

fn renomme(ancien: &str, nouveau: &str) -> Changement {
    Changement::Renomme {
        ancien: ancien.into(),
        nouveau: nouveau.into(),
    }
}

fn salve(p: &mut Panneau, changements: Vec<Changement>) {
    p.recevoir(Lecture::Changements {
        generation: p.suivi.generation(),
        changements,
        lus: HashMap::new(),
    });
}

/// `site` et `site-new`, à mettre à la place de `site` ; la page Projets a le second, qui se montre en liste
/// compacte.
struct Remplacement {
    racine: PathBuf,
    site: PathBuf,
    neuf: PathBuf,
    vieux: PathBuf,
    en_details: Vue,
    en_compacte: Vue,
}

impl Remplacement {
    fn dans(racine: PathBuf) -> Self {
        let [site, neuf, vieux] = ["site", "site-new", "site-old"].map(|nom| racine.join(nom));
        pages::changer(|p| p.ajouter(&IdPage::projets(), [Element::nouveau(&neuf, true)])).unwrap();
        let en_details = vues::avec_retenues(|v| v.ouvrir(&site));
        let en_compacte = Affichage {
            vue: Vue {
                genre: GenreVue::Compacte,
                ..en_details.vue
            },
            ..en_details
        };
        vues::retenir(&neuf, &en_compacte);
        Self {
            racine,
            site,
            neuf,
            vieux,
            en_details: en_details.vue,
            en_compacte: en_compacte.vue,
        }
    }

    /// La surveillance de `p` rapporte les deux renommages, chacun dans sa salve.
    fn vu_par(p: &mut Panneau) {
        salve(p, vec![renomme("site", "site-old")]);
        salve(p, vec![renomme("site-new", "site")]);
    }

    fn verifier(&self) {
        assert_eq!(projets(), [self.site.as_path()]);
        let vue = |dossier: &Path| vues::avec_retenues(|v| v.ouvrir(dossier)).vue;
        assert_eq!(vue(&self.site), self.en_compacte);
        assert_eq!(vue(&self.vieux), self.en_details);
    }
}

/// Un onglet ouvert sous une autre casse prend celle du disque après l'armement de sa surveillance.
#[test]
fn un_panneau_ouvert_sous_une_autre_casse_reconnait_l_echo() {
    let tmp = tempfile::tempdir().unwrap();
    let r = Remplacement::dans(texte(tmp.path()));
    let autrement = PathBuf::from(r.racine.to_str().unwrap().to_uppercase());
    assert_ne!(autrement, r.racine);
    let mut panneaux = [panneau(), panneau()];
    for ((p, rx), chemin) in panneaux.iter_mut().zip([&r.racine, &autrement]) {
        p.aller(chemin);
        attendre(p, rx);
        assert_eq!(p.emplacement(), r.racine);
    }
    for (p, _) in &mut panneaux {
        Remplacement::vu_par(p);
    }
    r.verifier();
}

/// Récif fait les deux renommages avant que la surveillance ne rapporte le premier.
#[test]
fn ce_que_recif_a_renomme_ne_se_refait_pas_quand_la_surveillance_le_voit() {
    let tmp = tempfile::tempdir().unwrap();
    let r = Remplacement::dans(texte(tmp.path()));
    let (mut p, rx) = panneau();
    p.aller(&r.racine);
    attendre(&mut p, &rx);
    for (ancien, nouveau) in [(&r.site, &r.vieux), (&r.neuf, &r.site)] {
        crate::liaison::actions::appliquer(vec![Suite::Deplace {
            ancien: ancien.clone(),
            nouveau: nouveau.clone(),
        }]);
    }
    r.verifier();
    Remplacement::vu_par(&mut p);
    r.verifier();
    // Déplacé ailleurs, il ne reviendra pas comme un renommage : rien n'en est attendu.
    let ailleurs = r.racine.join("ailleurs").join("site");
    crate::liaison::actions::appliquer(vec![Suite::Deplace {
        ancien: r.site.clone(),
        nouveau: ailleurs.clone(),
    }]);
    assert_eq!(projets(), [ailleurs]);
    assert_eq!(p.suivi.attendus(), 0);
}

/// Récif échange deux noms : la surveillance n'en voit que les passages par des noms provisoires, avant ou après
/// que le chantier ne le dise. Chacun suit le sien, une fois.
#[test]
fn un_echange_ne_se_defait_pas_quand_la_surveillance_le_voit() {
    for avant in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let r = Remplacement::dans(texte(tmp.path()));
        let (mut p, rx) = panneau();
        p.aller(&r.racine);
        attendre(&mut p, &rx);
        let vu = |p: &mut Panneau| {
            let passages = [("site", "~r1-0"), ("site-new", "~r1-1")];
            salve(p, passages.map(|(a, n)| renomme(a, n)).into());
            let passages = [("~r1-0", "site-new"), ("~r1-1", "site")];
            salve(p, passages.map(|(a, n)| renomme(a, n)).into());
        };
        if avant {
            vu(&mut p);
        }
        let paire = |(ancien, nouveau): (&PathBuf, &PathBuf)| Suite::Deplace {
            ancien: ancien.clone(),
            nouveau: nouveau.clone(),
        };
        let echange = [(&r.site, &r.neuf), (&r.neuf, &r.site)].map(paire);
        crate::liaison::actions::appliquer(echange.into());
        if !avant {
            vu(&mut p);
        }
        assert_eq!(projets(), [r.site.as_path()], "{avant}");
        let vue = |dossier: &Path| vues::avec_retenues(|v| v.ouvrir(dossier)).vue;
        assert_eq!(vue(&r.site), r.en_compacte, "{avant}");
        assert_eq!(vue(&r.neuf), r.en_details, "{avant}");
        assert_eq!(p.suivi.attendus(), 0, "rien n'en reviendra");
        pages::lacher();
        vues::avec_retenues(|v| *v = Default::default());
    }
}

/// Un élément est resté sous son nom provisoire : la surveillance n'en rapportera aucun renommage à attendre.
#[test]
fn un_nom_provisoire_reste_n_attend_aucun_echo() {
    let tmp = tempfile::tempdir().unwrap();
    let r = Remplacement::dans(texte(tmp.path()));
    let (mut p, rx) = panneau();
    p.aller(&r.racine);
    attendre(&mut p, &rx);
    let reste = r.racine.join("~r1-0");
    for paires in [
        [(&r.neuf, &r.site), (&r.site, &reste)],
        [(&r.site, &r.neuf), (&reste, &r.site)],
    ] {
        let suite = |(ancien, nouveau): (&PathBuf, &PathBuf)| Suite::Deplace {
            ancien: ancien.clone(),
            nouveau: nouveau.clone(),
        };
        crate::liaison::actions::appliquer(paires.map(suite).into());
    }
    // Du second, seul « site » allé droit à son nom se rapportera.
    assert_eq!(p.suivi.attendus(), 1);
}

/// L'onglet d'un dossier du lot ne suit pas ses passages : la fin de l'opération dit où il est.
#[test]
fn un_onglet_ne_suit_pas_les_passages_d_un_lot() {
    let tmp = tempfile::tempdir().unwrap();
    remplir(tmp.path(), &["a", "b"], &[]);
    let racine = texte(tmp.path());
    let [a, b] = ["a", "b"].map(|nom| racine.join(nom));
    let (mut p, rx) = panneau();
    p.aller(&a);
    attendre(&mut p, &rx);
    let fictif = Rc::new(Fictif::default());
    fictif.retenir.set(true);
    exterieur::poser(Exterieur::Fictif(Rc::clone(&fictif)));
    let paires = vec![(a.clone(), b.clone()), (b.clone(), a.clone())];
    let _ = avec_chantier(|c| c.renommer_en_lot(1, paires.clone())).unwrap();
    for passage in ["~r1-0", "b"] {
        assert!(!p.dossier_deplace(racine.join(passage)));
        assert_eq!(p.emplacement(), a);
    }
    assert!(p.chemins_deplaces(&Deplacements::de(paires)));
    assert_eq!(p.emplacement(), b);
}

/// Un dossier écarté, puis un autre mis à sa place, vus par deux panneaux : chacun a sa surveillance, qui
/// rapporte tout.
#[test]
fn deux_panneaux_sur_un_dossier_ne_font_suivre_qu_une_fois() {
    let tmp = tempfile::tempdir().unwrap();
    let r = Remplacement::dans(texte(tmp.path()));
    let racine = &r.racine;
    let mut panneaux = [panneau(), panneau()];
    for (p, rx) in &mut panneaux {
        p.aller(racine);
        attendre(p, rx);
    }
    for (p, _) in &mut panneaux {
        Remplacement::vu_par(p);
    }
    r.verifier();

    // Chacun son tour en premier, et le même renommage une seconde fois : il compte encore.
    let [(un, _), (deux, _)] = &mut panneaux;
    for (ancien, nouveau) in [("site", "b"), ("b", "site"), ("site", "b")] {
        salve(deux, vec![renomme(ancien, nouveau)]);
        salve(un, vec![renomme(ancien, nouveau)]);
        assert_eq!(projets(), [racine.join(nouveau)]);
    }
    // Un panneau parti ailleurs n'est plus attendu.
    un.suspendre();
    salve(deux, vec![renomme("b", "site")]);
    salve(deux, vec![renomme("site", "b")]);
    assert_eq!(projets(), [racine.join("b")]);
}

/// Un programme écarte son dossier et en crée un neuf sous le même nom : l'élément y reste. Créé puis parti,
/// le neuf ne prend la place de personne.
#[test]
fn un_dossier_recree_dans_la_meme_salve_garde_son_element() {
    let tmp = tempfile::tempdir().unwrap();
    let racine = texte(tmp.path());
    let app = racine.join("app");
    pages::changer(|p| p.ajouter(&IdPage::projets(), [Element::nouveau(&app, true)])).unwrap();
    let (mut p, rx) = panneau();
    p.aller(&racine);
    attendre(&mut p, &rx);
    let cree = || Changement::Ajoute("app".into());
    salve(&mut p, vec![renomme("app", "app.old"), cree()]);
    assert_eq!(projets(), [app]);
    let supprime = Changement::Supprime("app".into());
    salve(&mut p, vec![renomme("app", "vieux"), cree(), supprime]);
    assert_eq!(projets(), [racine.join("vieux")]);
}
