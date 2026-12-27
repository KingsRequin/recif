//! Ce que visent les gestes sur les fichiers parmi des résultats, et où ils peuvent en déposer.

use recif_core::depot::EffetsDepot;

use super::*;

const COPIE: EffetsDepot = EffetsDepot::COPIE;
const DEPLACEMENT: EffetsDepot = EffetsDepot::DEPLACEMENT;

fn chercher(b: &mut Banc, texte: &str, portee: Portee) -> RechercheRetenue {
    b.p.chercher(Recherche {
        texte: texte.into(),
        portee,
        ..Recherche::default()
    });
    b.demande()
}

/// Des résultats de ces noms ; ceux qui finissent par `\` sont des dossiers.
fn rendre(b: &mut Banc, a: &RechercheRetenue, endroit: Endroit, noms: &[&str]) {
    let entree = |nom: &&str| Entree {
        nom: nom.trim_end_matches('\\').into(),
        est_dossier: nom.ends_with('\\'),
        ..Entree::default()
    };
    a.rendre(
        endroit,
        noms.len() as u32,
        noms.iter().map(entree).collect(),
        true,
    );
    b.recevoir();
}

fn cibles(p: &Panneau) -> Vec<OsString> {
    p.cibles().into_iter().map(|e| e.nom).collect()
}

#[test]
fn ce_que_contient_un_dossier_choisi_part_avec_lui() {
    let mut b = banc(&["sous.txt"]);
    let a = chercher(&mut b, "sous", Portee::Ici);
    let trouves = [
        r"SOUS\sous 1.txt",
        r"sous\plus\sous 2.txt",
        r"sous-main\sous 3.txt",
        r"autre\sous\",
    ];
    rendre(&mut b, &a, SousDossiers, &trouves);
    b.p.choisir(Selection::tout);
    assert_eq!(b.p.contenu().selection.bilan().0, 6);
    let mut attendues = ["sous", "sous.txt", r"autre\sous", r"sous-main\sous 3.txt"];
    let mut obtenues = cibles(&b.p);
    obtenues.sort();
    attendues.sort_unstable();
    assert_eq!(obtenues, attendues);
    // Le glisser prend les mêmes, et le choix ne change pas.
    let glisses = b.p.preparer_glisser(0);
    assert_eq!(
        glisses,
        cibles(&b.p)
            .iter()
            .map(|n| b.dossier().join(n))
            .collect::<Vec<_>>()
    );
    assert_eq!(choisis(&b.p).len(), 6);
    // Sans leur dossier, ils partent.
    b.choisir(r"SOUS\sous 1.txt");
    assert_eq!(cibles(&b.p), [r"SOUS\sous 1.txt"]);
}

#[test]
fn partout_aussi() {
    let mut b = banc(&[]);
    let a = chercher(&mut b, "x", Portee::Partout);
    let trouves = [r"C:\x\", r"C:\x\x\", r"C:\x\x\x.txt", r"D:\x\x.txt"];
    rendre(&mut b, &a, Courant, &trouves);
    b.p.choisir(Selection::tout);
    let mut obtenues = cibles(&b.p);
    obtenues.sort();
    assert_eq!(obtenues, [r"C:\x", r"D:\x\x.txt"]);
}

#[test]
fn ou_va_un_depot() {
    let mut b = banc(&["x.txt"]);
    let a = chercher(&mut b, "x", Portee::Ici);
    rendre(&mut b, &a, SousDossiers, &[r"sous\x\", r"sous\x.txt"]);
    let ici = Some((b.dossier(), false));
    assert_eq!(noms(&b.p), ["x.txt", r"sous\x", r"sous\x.txt"]);
    assert_eq!(b.p.arrivee(None), ici);
    assert_eq!(b.p.arrivee(Some(0)), ici);
    assert_eq!(
        b.p.arrivee(Some(1)),
        Some((b.dossier().join(r"sous\x"), true))
    );
    assert_eq!(b.p.arrivee(Some(2)), ici);
    assert_eq!(b.p.arrivee(Some(3)), None);
    assert!(b.p.peut_recevoir());

    let a = chercher(&mut b, "x", Portee::Partout);
    rendre(&mut b, &a, Courant, &[r"C:\x\", r"C:\x.txt"]);
    let rang = |nom: &str| noms(&b.p).iter().position(|n| n == nom);
    assert_eq!(b.p.arrivee(None), None, "aucun dossier n'est montré");
    assert_eq!(b.p.arrivee(rang(r"C:\x.txt")), None);
    assert_eq!(b.p.arrivee(rang(r"C:\x")), Some((r"C:\x".into(), true)));
    assert!(!b.p.peut_recevoir());
    b.p.fermer_recherche();
    assert!(b.p.peut_recevoir());
}

#[test]
fn de_partout_vers_un_dossier() {
    let mut b = banc(&["x.txt"]);
    let dossier = b.dossier();
    let (mut face, rx) = panneau();
    face.aller(&dossier);
    attendre(&mut face, &rx);
    assert!(!b.p.peut_envoyer_a(&face), "le même dossier");
    let a = chercher(&mut b, "x", Portee::Partout);
    let deja = dossier.join("x.txt");
    rendre(&mut b, &a, Courant, &[deja.to_str().unwrap(), r"C:\x.txt"]);
    // Ses résultats viennent d'ailleurs, même devant le dossier qu'il cache.
    assert!(b.p.peut_envoyer_a(&face));
    assert!(!face.peut_envoyer_a(&b.p));
    let vers = |noms: &[&str], effet| {
        let noms: Vec<OsString> = noms.iter().map(OsString::from).collect();
        b.p.refus_vers(&noms, &face, effet)
    };
    assert_eq!(vers(&[r"C:\x.txt"], DEPLACEMENT), None);
    assert!(
        vers(&[deja.to_str().unwrap()], DEPLACEMENT).is_some(),
        "déjà là"
    );
    assert_eq!(vers(&[deja.to_str().unwrap()], COPIE), None);
    let contient = dossier.parent().unwrap().to_str().unwrap();
    assert!(vers(&[contient], COPIE).is_some(), "dans lui-même");
}
