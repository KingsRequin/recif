use std::fs;

use serde_json::{Value, json};

use super::fichier::analyser;
use super::*;
use crate::pages::Constat;
use crate::stockage::ecrire_json;

const MAINTENANT: i64 = 1_798_000_000_000;
const VOLUME: Option<u64> = Some(7);

fn vu(nom: &str, numero: u128, creation: u64) -> Vu {
    Vu {
        nom: nom.into(),
        numero: Some(numero),
        creation,
    }
}

/// Le même, sur un disque aux numéros peu sûrs.
fn vu_sans_numero(nom: &str, creation: u64) -> Vu {
    Vu {
        nom: nom.into(),
        numero: None,
        creation,
    }
}

fn cible(dossier: &str, vu: &Vu) -> Cible {
    Cible {
        chemin: Path::new(dossier).join(&vu.nom),
        identite: vu.numero.map(|numero| (7, numero)),
        creation: vu.creation,
    }
}

fn posees(dossier: &str, ce_qui: &[(Vu, Couleur)]) -> Etiquettes {
    let mut etiquettes = Etiquettes::default();
    for (vu, couleur) in ce_qui {
        etiquettes.poser(&[cible(dossier, vu)], Some(*couleur), MAINTENANT);
    }
    etiquettes
}

/// Les noms étiquetés de ce dossier, et leur couleur, par ordre de nom.
fn lues(etiquettes: &mut Etiquettes, dossier: &str, vus: &[Vu]) -> Vec<(String, Couleur)> {
    lues_sachant(etiquettes, dossier, vus, &[])
}

/// De même, quand le disque sait dire le sort de ces numéros.
fn lues_sachant(
    etiquettes: &mut Etiquettes,
    dossier: &str,
    vus: &[Vu],
    sorts: &[(u128, Sort)],
) -> Vec<(String, Couleur)> {
    let sorts = sorts.iter().map(|&(n, sort)| ((7, n), sort)).collect();
    let volume = VOLUME.filter(|_| vus.iter().all(|vu| vu.numero.is_some()));
    let lu = etiquettes.rapprocher(volume, Path::new(dossier), vus, &sorts, MAINTENANT);
    let mut lues: Vec<_> = (lu.couleurs.into_iter())
        .map(|(nom, couleur)| (nom.into_string().unwrap(), couleur))
        .collect();
    lues.sort_by(|a, b| a.0.cmp(&b.0));
    lues
}

fn connus(etiquettes: &Etiquettes, chemins: &[&Path]) -> Vec<Connu> {
    let chemins = chemins.iter().map(PathBuf::from).collect();
    etiquettes.chemins_connus().unwrap().parmi(chemins)
}

fn suivre(etiquettes: &mut Etiquettes, paires: &[(&str, &str)]) -> bool {
    let paires: Vec<_> = paires.iter().map(|(a, b)| (a.into(), b.into())).collect();
    etiquettes.suivre(&Deplacements::de(paires), MAINTENANT)
}

fn est(nom: &str, couleur: Couleur) -> (String, Couleur) {
    (nom.to_owned(), couleur)
}

use Couleur::{Bleu, Rouge, Vert};
use Sort::{Mort, Vivant};

#[test]
fn huit_couleurs_chacune_son_nom_et_son_numero() {
    let noms: HashSet<_> = Couleur::TOUS.iter().map(|c| c.libelle()).collect();
    assert_eq!(noms.len(), 8);
    let numeros: Vec<_> = Couleur::TOUS.iter().map(|c| c.numero()).collect();
    assert_eq!(numeros, [1, 2, 3, 4, 5, 6, 7, 8]);
    for &couleur in Couleur::TOUS {
        assert_eq!(Couleur::du_numero(couleur.numero()), Some(couleur));
    }
    assert_eq!([0, 9, -1].map(Couleur::du_numero), [None; 3]);
}

#[test]
fn un_renommage_fait_ailleurs_se_suit_et_rafraichit_le_chemin() {
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let vus = [vu("autre", 2, 11), vu("y", 1, 10)];
    let lu = e.rapprocher(VOLUME, Path::new(r"D:\a"), &vus, &Sorts::new(), MAINTENANT);
    assert!(lu.change);
    assert_eq!(lu.couleurs, HashMap::from([("y".into(), Rouge)]));
    assert_eq!(e.toutes()[0].chemin, Path::new(r"D:\a\y"));
    // Dans un autre dossier du même volume, de même.
    assert_eq!(lues(&mut e, r"D:\b", &[vu("z", 1, 10)]), [est("z", Rouge)]);
    // Rien de neuf : rien à écrire.
    let lu = e.rapprocher(
        VOLUME,
        Path::new(r"D:\b"),
        &[vu("z", 1, 10)],
        &Sorts::new(),
        MAINTENANT,
    );
    assert!(!lu.change && lu.couleurs.len() == 1);
    // Le même numéro d'un autre volume est un autre fichier.
    let ailleurs = e.rapprocher(
        Some(8),
        Path::new(r"E:\"),
        &[vu("z", 1, 10)],
        &Sorts::new(),
        MAINTENANT,
    );
    assert_eq!(ailleurs, Rapprochement::default());
}

#[test]
fn un_fichier_remplace_a_l_enregistrement_garde_la_sienne() {
    // Quelle que soit sa date.
    for date in [10, 99] {
        let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
        let nouveau = [vu("X", 2, date)];
        assert_eq!(
            lues_sachant(&mut e, r"D:\A", &nouveau, &[(1, Mort)]),
            [est("X", Rouge)]
        );
        assert_eq!(e.toutes()[0].identite, Some((7, 2)));
        // L'ancien est encore là, sous un autre nom : c'est lui qui la garde.
        let vus = [vu("x", 3, 10), vu("x.bak", 2, 10)];
        assert_eq!(lues(&mut e, r"D:\a", &vus), [est("x.bak", Rouge)]);
    }
}

/// L'ancien est à la corbeille, ou dans un autre dossier : même effacé plus tard, il ne donne pas sa couleur à celui
/// qui a pris son nom, et sa date.
#[test]
fn un_nouveau_venu_ne_prend_pas_la_couleur_d_un_vivant() {
    let nouveau = [vu("x", 2, 10)];
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    assert_eq!(lues_sachant(&mut e, r"D:\a", &nouveau, &[(1, Vivant)]), []);
    assert_eq!(lues_sachant(&mut e, r"D:\a", &nouveau, &[(1, Mort)]), []);
    assert!(
        e.a_chercher(Path::new(r"D:\a"))
            .unwrap()
            .douteux(VOLUME, &nouveau)
            .is_empty()
    );
    assert_eq!(lues(&mut e, r"D:\b", &[vu("x", 1, 10)]), [est("x", Rouge)]);

    // Lu dans une page, de même.
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let cibles = [cible(r"D:\a", &nouveau[0])];
    for (sort, change) in [(Vivant, true), (Mort, false)] {
        let sorts = Sorts::from([((7, 1), sort)]);
        let lu = e.rapprocher_des_elements(&cibles, &sorts, MAINTENANT);
        assert_eq!(lu, (vec![None], change));
    }
}

/// Un programme tient encore l'ancien : rien ne se transfère ni ne se retient, et la lecture suivante redemande.
#[test]
fn un_sort_inconnu_se_redemande() {
    let nouveau = [vu("x", 2, 10)];
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let avant = e.clone();
    let douteux = |e: &Etiquettes| {
        let a_chercher = e.a_chercher(Path::new(r"D:\a")).unwrap();
        a_chercher.douteux(VOLUME, &nouveau)
    };
    assert_eq!(douteux(&e), HashSet::from([(7, 1)]));
    assert_eq!(lues(&mut e, r"D:\a", &nouveau), []);
    assert_eq!(e, avant);
    assert_eq!(douteux(&e), HashSet::from([(7, 1)]));
    let lues = lues_sachant(&mut e, r"D:\a", &nouveau, &[(1, Mort)]);
    assert_eq!(lues, [est("x", Rouge)]);
}

/// Étiqueté lui-même, le nouveau venu n'attend plus rien de l'ancien.
#[test]
fn un_nouveau_venu_etiquete_ne_laisse_aucun_doute() {
    let nouveau = [vu("x", 2, 10)];
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    e.poser(&[cible(r"D:\a", &nouveau[0])], Some(Vert), MAINTENANT);
    let a_chercher = e.a_chercher(Path::new(r"D:\a")).unwrap();
    assert!(a_chercher.douteux(VOLUME, &nouveau).is_empty());
    assert_eq!(lues(&mut e, r"D:\a", &nouveau), [est("x", Vert)]);
    assert_eq!(lues(&mut e, r"D:\b", &[vu("y", 1, 10)]), [est("y", Rouge)]);
}

#[test]
fn il_n_y_a_de_doute_que_si_un_autre_a_le_nom_d_un_absent() {
    let e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let a_chercher = e.a_chercher(Path::new(r"D:\a")).unwrap();
    for vus in [
        vec![],
        vec![vu("x", 1, 10)],
        vec![vu("y", 2, 10)],
        vec![vu("x", 2, 10), vu("x.bak", 1, 10)],
    ] {
        assert!(a_chercher.douteux(VOLUME, &vus).is_empty(), "{vus:?}");
    }
    let remplace = [vu("autre", 3, 9), vu("X", 2, 10)];
    assert_eq!(
        a_chercher.douteux(VOLUME, &remplace),
        HashSet::from([(7, 1)])
    );
    assert!(
        a_chercher.douteux(Some(8), &remplace).is_empty(),
        "un autre disque"
    );
    assert!(
        a_chercher
            .douteux(None, &[vu_sans_numero("x", 99)])
            .is_empty()
    );

    let lu = |vu: Vu| {
        let chemin = Path::new(r"D:\a").join(&vu.nom);
        let connu = connus(&e, &[chemin.as_path()]).remove(0);
        [(connu, cible(r"D:\a", &vu))]
    };
    assert!(douteux_parmi(&lu(vu("x", 1, 10))).is_empty());
    assert_eq!(douteux_parmi(&lu(vu("x", 2, 10))), HashSet::from([(7, 1)]));
    assert!(douteux_parmi(&lu(vu_sans_numero("x", 10))).is_empty());
}

/// Un disque aux numéros peu sûrs les redonne : ils ne se retiennent pas, et la date départage deux fichiers de même nom.
#[test]
fn un_numero_reemploye_ne_prend_pas_l_etiquette() {
    let mut e = posees(r"E:\a", &[(vu_sans_numero("x", 10), Rouge)]);
    assert_eq!(e.toutes()[0].identite, None);
    let autre = vu_sans_numero("x", 99);
    assert_eq!(lues(&mut e, r"E:\a", &[vu_sans_numero("y", 10)]), []);
    assert_eq!(lues(&mut e, r"E:\a", std::slice::from_ref(&autre)), []);
    // Elle n'est pas effacée, et ne suit pas l'autre.
    suivre(&mut e, &[(r"E:\a\x", r"E:\a\z")]);
    assert_eq!(lues(&mut e, r"E:\a", &[vu_sans_numero("z", 99)]), []);
    assert_eq!(e.toutes().len(), 1);
    // L'autre peut avoir la sienne.
    e.poser(&[cible(r"E:\a", &autre)], Some(Vert), MAINTENANT);
    assert_eq!(lues(&mut e, r"E:\a", &[autre]), [est("x", Vert)]);
}

/// Là où le numéro est sûr, la date ne compte pas : Windows la donne au nom, et un programme peut la changer.
#[test]
fn un_numero_sur_se_passe_de_la_date() {
    let mut e = posees(r"D:\a", &[(vu("a", 1, 10), Rouge), (vu("b", 2, 20), Bleu)]);
    let echanges = [vu("a", 2, 10), vu("b", 1, 20)];
    let attendu = [est("a", Bleu), est("b", Rouge)];
    assert_eq!(lues(&mut e, r"D:\a", &echanges), attendu);
    let redate = [vu("a", 2, 77)];
    assert_eq!(lues(&mut e, r"D:\a", &redate), [est("a", Bleu)]);
}

/// Deux noms échangés échangent aussi leurs dates de création : Windows les donne au nom, pas au fichier.
#[test]
fn une_permutation_garde_chaque_couleur_a_son_fichier() {
    let depart = [(vu("a", 1, 10), Rouge), (vu("b", 2, 20), Bleu)];
    let echange = [(r"D:\d\a", r"D:\d\b"), (r"D:\d\b", r"D:\d\a")];
    let apres = [vu("a", 2, 10), vu("b", 1, 20)];
    let attendu = [est("a", Bleu), est("b", Rouge)];
    let mut e = posees(r"D:\d", &depart);
    assert!(suivre(&mut e, &echange));
    assert_eq!(lues(&mut e, r"D:\d", &apres), attendu);

    // Un seul des deux a une couleur.
    let mut e = posees(r"D:\d", &depart[..1]);
    suivre(&mut e, &echange);
    assert_eq!(lues(&mut e, r"D:\d", &apres), [est("b", Rouge)]);

    // Le dossier se lit entre les deux étages, puis juste avant que Récif le dise.
    let provisoires = [vu("~1", 1, 10), vu("~2", 2, 20)];
    for au_milieu in [
        vec![&provisoires[..]],
        vec![&apres[..]],
        vec![&provisoires[..], &apres[..]],
    ] {
        let mut e = posees(r"D:\d", &depart);
        for vus in &au_milieu {
            lues(&mut e, r"D:\d", vus);
        }
        suivre(&mut e, &echange);
        assert_eq!(lues(&mut e, r"D:\d", &apres), attendu, "{au_milieu:?}");
    }

    // Le provisoire se dit aussi, une opération après l'autre.
    let mut e = posees(r"D:\d", &depart);
    suivre(&mut e, &[(r"D:\d\a", r"D:\d\~1"), (r"D:\d\b", r"D:\d\~2")]);
    suivre(&mut e, &[(r"D:\d\~1", r"D:\d\b"), (r"D:\d\~2", r"D:\d\a")]);
    assert_eq!(lues(&mut e, r"D:\d", &apres), attendu);
}

#[test]
fn une_chaine_ne_se_suit_pas_deux_fois_meme_sans_numero() {
    let vus = |noms: [&str; 3]| [0, 1, 2].map(|i| vu_sans_numero(noms[i], 10 + i as u64));
    let [a, b, c] = vus(["a", "b", "c"]);
    let mut e = posees(r"E:\", &[(a, Rouge), (b, Bleu), (c, Vert)]);
    suivre(
        &mut e,
        &[(r"E:\a", r"E:\b"), (r"E:\b", r"E:\c"), (r"E:\c", r"E:\a")],
    );
    // Les dates sont restées aux noms.
    let apres = [("a", 10), ("b", 11), ("c", 12)].map(|(nom, date)| vu_sans_numero(nom, date));
    let attendu = [est("a", Vert), est("b", Rouge), est("c", Bleu)];
    assert_eq!(lues(&mut e, r"E:\", &apres), attendu);
}

#[test]
fn un_deplacement_vers_un_autre_disque_porte_l_etiquette() {
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    suivre(&mut e, &[(r"D:\a", r"E:\a")]);
    let ailleurs = [vu("x", 40, 77)];
    let lu = e.rapprocher(
        Some(8),
        Path::new(r"E:\a"),
        &ailleurs,
        &Sorts::new(),
        MAINTENANT,
    );
    assert_eq!(lu.couleurs, HashMap::from([("x".into(), Rouge)]));
    assert_eq!(e.toutes()[0].identite, Some((8, 40)));
    // Revu, il se reconnaît de nouveau à sa date.
    let lu = e.rapprocher(
        Some(8),
        Path::new(r"E:\a"),
        &[vu("x", 41, 78)],
        &Sorts::new(),
        MAINTENANT,
    );
    assert!(lu.couleurs.is_empty());
}

/// Un disque aux numéros peu sûrs : l'étiquette n'emporte pas celui de l'ancien volume.
#[test]
fn un_numero_ne_suit_pas_sur_un_disque_qui_n_en_a_pas() {
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    suivre(&mut e, &[(r"D:\a\x", r"F:\x")]);
    assert_eq!(
        lues(&mut e, r"F:\", &[vu_sans_numero("x", 77)]),
        [est("x", Rouge)]
    );
    assert_eq!(e.toutes()[0].identite, None);
}

/// La liste se relit avant que Récif le dise : `x` et `X` sont le même nom.
#[test]
fn un_changement_de_casse_ne_perd_pas_l_etiquette() {
    for lue_avant in [false, true] {
        let mut e = posees(r"E:\", &[(vu_sans_numero("x", 10), Rouge)]);
        let apres = [vu_sans_numero("X", 10)];
        if lue_avant {
            lues(&mut e, r"E:\", &apres);
        }
        suivre(&mut e, &[(r"E:\x", r"E:\X")]);
        assert_eq!(
            lues(&mut e, r"E:\", &apres),
            [est("X", Rouge)],
            "{lue_avant}"
        );
        assert_eq!(e.toutes()[0].chemin, Path::new(r"E:\X"));
    }
}

/// Un partage peut laisser sa date au fichier : relu avant que Récif le dise, chaque nom montre un autre fichier.
#[test]
fn un_echange_relu_trop_tot_ne_perd_rien_meme_sans_numero() {
    let depart = [vu_sans_numero("a", 10), vu_sans_numero("b", 20)];
    let [a, b] = depart.clone();
    let mut e = posees(r"E:\", &[(a, Rouge), (b, Bleu)]);
    let apres = [vu_sans_numero("a", 20), vu_sans_numero("b", 10)];
    assert_eq!(lues(&mut e, r"E:\", &apres), []);
    suivre(&mut e, &[(r"E:\a", r"E:\b"), (r"E:\b", r"E:\a")]);
    assert_eq!(
        lues(&mut e, r"E:\", &apres),
        [est("a", Bleu), est("b", Rouge)]
    );
}

/// Un autre partage, ou une autre clé, a la même lettre un moment, et un fichier du même nom.
#[test]
fn un_autre_disque_sous_la_meme_lettre_n_efface_rien() {
    let ici = [vu_sans_numero("x", 10)];
    let mut e = posees(r"E:\", &[(ici[0].clone(), Rouge)]);
    assert_eq!(lues(&mut e, r"E:\", &[vu_sans_numero("x", 99)]), []);
    assert_eq!(lues(&mut e, r"E:\", &ici), [est("x", Rouge)]);
    // L'autre peut avoir la sienne ; ôtée puis rendue, chacune reste à son fichier.
    let la_bas = [vu_sans_numero("x", 99)];
    let cibles = [cible(r"E:\", &la_bas[0])];
    e.poser(&cibles, Some(Vert), MAINTENANT);
    let otee = e.poser(&cibles, None, MAINTENANT);
    assert_eq!(lues(&mut e, r"E:\", &la_bas), []);
    assert!(e.rendre(&otee, MAINTENANT));
    assert_eq!(lues(&mut e, r"E:\", &la_bas), [est("x", Vert)]);
    assert_eq!(lues(&mut e, r"E:\", &ici), [est("x", Rouge)]);
}

/// Le dossier d'arrivée se relit avant que Récif le dise : ce n'est pas un autre qui a pris le nom.
#[test]
fn un_fichier_deja_vu_a_son_arrivee_n_est_pas_remplace() {
    let operations: [&[(&str, &str)]; 2] = [
        &[(r"D:\a\x", r"D:\a\y")],
        &[(r"D:\a\x", r"D:\a\z"), (r"D:\a\z", r"D:\a\y")],
    ];
    for paires in operations {
        let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
        lues(&mut e, r"D:\a", &[vu("~1", 1, 10)]);
        lues(&mut e, r"D:\a", &[vu("y", 1, 10)]);
        for paire in paires {
            suivre(&mut e, &[*paire]);
        }
        assert!(e.toutes()[0].place != Place::Prise);
        let remplace = [vu("y", 2, 30)];
        let lues = lues_sachant(&mut e, r"D:\a", &remplace, &[(1, Mort)]);
        assert_eq!(lues, [est("y", Rouge)]);
    }
    // Celui qui prend sa place ensuite en est un autre.
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    lues(&mut e, r"D:\a", &[vu("y", 1, 10)]);
    suivre(&mut e, &[(r"D:\a\x", r"D:\a\y")]);
    suivre(&mut e, &[(r"D:\a\q", r"D:\a\y")]);
    assert_eq!(
        lues_sachant(&mut e, r"D:\a", &[vu("y", 2, 30)], &[(1, Mort)]),
        []
    );
}

/// `x` renommé `y` ailleurs, relu, remis en `x` par Récif, puis effacé : un autre que Récif nomme `x` n'est pas lui.
#[test]
fn un_ancien_chemin_ne_fait_pas_passer_un_autre_pour_lui() {
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    lues(&mut e, r"D:\a", &[vu("y", 1, 10)]);
    suivre(&mut e, &[(r"D:\a\y", r"D:\a\x")]);
    suivre(&mut e, &[(r"D:\a\q", r"D:\a\x")]);
    assert_eq!(e.toutes()[0].place, Place::Prise);
    assert_eq!(
        lues_sachant(&mut e, r"D:\a", &[vu("x", 2, 30)], &[(1, Mort)]),
        []
    );
}

/// Renommé ailleurs il y a longtemps, il ne sort pas du déplacement que Récif fait aujourd'hui.
#[test]
fn un_souvenir_ancien_ne_compte_plus() {
    let attente = i64::try_from(SOUVENIR_MS).unwrap();
    for (apres, place) in [(attente - 1, Place::Vue), (attente, Place::Prise)] {
        let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
        lues(&mut e, r"D:\a", &[vu("y", 1, 10)]);
        let paires = vec![(r"D:\a\x".into(), r"D:\a\y".into())];
        e.suivre(&Deplacements::de(paires), MAINTENANT + apres);
        assert_eq!(e.toutes()[0].place, place);
    }
}

/// Ôter la couleur d'un nouveau venu vaut réponse : celle de l'ancien ne lui viendra pas plus tard.
#[test]
fn oter_d_un_nouveau_venu_clot_le_doute() {
    let nouveau = [vu("x", 2, 10)];
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let otee = e.poser(&[cible(r"D:\a", &nouveau[0])], None, MAINTENANT);
    assert_eq!(otee.combien(), 0);
    assert_eq!(lues_sachant(&mut e, r"D:\a", &nouveau, &[(1, Mort)]), []);
    assert_eq!(lues(&mut e, r"D:\b", &[vu("x", 1, 10)]), [est("x", Rouge)]);
}

/// Celui qui a la couleur est parti à la corbeille ; Récif donne son nom à un autre, et Windows sa date.
#[test]
fn celui_qui_prend_le_nom_d_un_disparu_ne_prend_pas_sa_couleur() {
    for avec_numero in [true, false] {
        let element = |nom, numero, creation| Vu {
            numero: avec_numero.then_some(numero),
            ..vu(nom, numero, creation)
        };
        let mut e = posees(r"D:\a", &[(element("x", 1, 10), Rouge)]);
        suivre(&mut e, &[(r"D:\a\autre", r"D:\a\x")]);
        assert_eq!(lues(&mut e, r"D:\a", &[element("x", 2, 10)]), []);
    }
    // Restauré, son numéro la retrouve.
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    assert_eq!(lues(&mut e, r"D:\a", &[]), []);
    assert_eq!(lues(&mut e, r"D:\a", &[vu("x", 1, 10)]), [est("x", Rouge)]);
}

#[test]
fn une_etiquette_disparue_se_garde_un_an() {
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let dossier = Path::new(r"D:\a");
    assert!(
        !e.rapprocher(VOLUME, dossier, &[], &Sorts::new(), MAINTENANT + GARDE_MS)
            .change
    );
    assert_eq!(e.toutes().len(), 1);
    // Un autre dossier ne dit rien de celui-ci ; et vue, elle repart pour un an.
    let plus_tard = MAINTENANT + GARDE_MS + 1;
    e.rapprocher(VOLUME, Path::new(r"D:\b"), &[], &Sorts::new(), plus_tard);
    assert_eq!(e.toutes().len(), 1);
    let mut revue = e.clone();
    revue.rapprocher(VOLUME, dossier, &[vu("x", 1, 10)], &Sorts::new(), plus_tard);
    assert_eq!(revue.toutes()[0].vue_le, plus_tard);
    revue.rapprocher(VOLUME, dossier, &[], &Sorts::new(), plus_tard + 1);
    assert_eq!(revue.toutes().len(), 1);
    assert!(
        e.rapprocher(VOLUME, dossier, &[], &Sorts::new(), plus_tard)
            .change
    );
    assert!(e.est_vide());
}

/// Une date insensée, écrite à la main dans le fichier.
#[test]
fn une_date_insensee_ne_casse_rien() {
    for vue_le in [i64::MIN, i64::MAX] {
        let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
        e.toutes[0].vue_le = vue_le;
        assert_eq!(lues(&mut e, r"D:\a", &[vu("x", 1, 10)]), [est("x", Rouge)]);
        assert_eq!(e.toutes()[0].vue_le, MAINTENANT);
        e.toutes[0].vue_le = vue_le;
        assert_eq!(lues(&mut e, r"D:\a", &[]), []);
    }
}

#[test]
fn rendre_un_geste_remet_les_couleurs_d_avant() {
    let [x, y] = [vu("x", 1, 10), vu("y", 2, 20)];
    let cibles = [cible(r"D:\a", &x), cible(r"D:\a", &y)];
    let vus = [x.clone(), y];
    let mut e = posees(r"D:\a", &[(x, Rouge)]);
    let depart = e.clone();
    let bleus = e.poser(&cibles, Some(Bleu), MAINTENANT);
    assert_eq!(bleus.libelle().nom, "étiquette de 2 éléments");
    assert_eq!(
        lues(&mut e, r"D:\a", &vus),
        [est("x", Bleu), est("y", Bleu)]
    );
    let otes = e.poser(&cibles, None, MAINTENANT);
    assert!(e.est_vide());
    // Dans l'ordre de Ctrl+Z.
    assert!(e.rendre(&otes, MAINTENANT));
    assert_eq!(
        lues(&mut e, r"D:\a", &vus),
        [est("x", Bleu), est("y", Bleu)]
    );
    assert!(e.rendre(&bleus, MAINTENANT));
    assert_eq!(e, depart);
    assert!(!e.rendre(&bleus, MAINTENANT), "déjà rendu");

    // Celle qui a changé depuis reste.
    let bleus = e.poser(&cibles, Some(Bleu), MAINTENANT);
    e.poser(&cibles[..1], Some(Vert), MAINTENANT);
    assert!(e.rendre(&bleus, MAINTENANT));
    assert_eq!(lues(&mut e, r"D:\a", &vus), [est("x", Vert)]);
}

/// Le bouton d'un avis vise un geste : un autre, qui change la même chose, n'est pas lui.
#[test]
fn deux_gestes_pareils_ne_se_confondent_pas() {
    let cibles = [cible(r"D:\a", &vu("x", 1, 10))];
    let mut e = Etiquettes::default();
    let premier = e.poser(&cibles, Some(Rouge), MAINTENANT);
    assert_eq!(premier, premier.clone());
    e.rendre(&premier, MAINTENANT);
    let second = e.poser(&cibles, Some(Rouge), MAINTENANT);
    assert_ne!(premier, second);
    assert_eq!(second.combien(), 1);
    // La même couleur encore : rien n'a changé.
    assert_eq!(e.poser(&cibles, Some(Rouge), MAINTENANT).combien(), 0);
}

/// Un fichier à deux noms n'a qu'une étiquette, qui se voit sur les deux.
#[test]
fn deux_liens_physiques_ont_la_meme_etiquette() {
    let vus = [vu("x", 1, 10), vu("y", 1, 10)];
    let cibles = [cible(r"D:\a", &vus[0]), cible(r"D:\a", &vus[1])];
    let mut e = Etiquettes::default();
    assert_eq!(e.poser(&cibles, Some(Rouge), MAINTENANT).combien(), 1);
    assert_eq!(
        lues(&mut e, r"D:\a", &vus),
        [est("x", Rouge), est("y", Rouge)]
    );
    let lu = e.rapprocher(VOLUME, Path::new(r"D:\a"), &vus, &Sorts::new(), MAINTENANT);
    assert!(!lu.change, "elle ne va pas d'un nom à l'autre");
}

#[test]
fn des_elements_lus_un_a_un_se_rattachent_comme_ceux_d_un_dossier() {
    let depart = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let remplacant = [
        cible(r"D:\a", &vu("x", 2, 10)),
        cible(r"D:\a", &vu("z", 3, 1)),
    ];
    let mut e = depart.clone();
    let lu = e.rapprocher_des_elements(&remplacant, &Sorts::new(), MAINTENANT);
    assert_eq!(lu, (vec![None, None], false));
    assert_eq!(e, depart, "le sien est peut-être à côté");
    let mort = Sorts::from([((7, 1), Mort)]);
    let lu = e.rapprocher_des_elements(&remplacant, &mort, MAINTENANT);
    assert_eq!(lu, (vec![Some(Rouge), None], true));
    assert_eq!(e.toutes()[0].identite, Some((7, 2)));
    // Renommé ailleurs, son numéro suffit.
    let renomme = [cible(r"D:\a", &vu("y", 2, 10))];
    let lu = e.rapprocher_des_elements(&renomme, &Sorts::new(), MAINTENANT);
    assert_eq!(lu, (vec![Some(Rouge)], true));
    assert_eq!(e.toutes()[0].chemin, Path::new(r"D:\a\y"));
}

/// Un disque qui dort ne se réveille pas : la dernière couleur connue se montre.
#[test]
fn une_couleur_connue_se_dit_sans_rien_lire() {
    let mut e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge), (vu("y", 2, 20), Bleu)]);
    suivre(&mut e, &[(r"D:\a\q", r"D:\a\y")]);
    let chemins = [r"d:\A\X", r"D:\a\y", r"D:\a\z"].map(PathBuf::from);
    assert_eq!(e.couleurs_connues(&chemins), [Some(Rouge), None, None]);
    // Un autre fichier s'est vu à ce chemin : la dernière nouvelle est qu'il n'a pas de couleur.
    let mut e = posees(r"E:\", &[(vu_sans_numero("x", 10), Rouge)]);
    lues(&mut e, r"E:\", &[vu_sans_numero("x", 99)]);
    assert_eq!(e.couleurs_connues(&[r"E:\x".into()]), [None]);
    // Récif vient de l'y mettre.
    let mut e = posees(r"E:\", &[(vu_sans_numero("x", 10), Rouge)]);
    suivre(&mut e, &[(r"E:\x", r"E:\y")]);
    assert_eq!(e.couleurs_connues(&[r"E:\y".into()]), [Some(Rouge)]);
}

#[test]
fn seuls_les_candidats_d_un_grand_dossier_se_gardent() {
    let e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge), (vu("y", 2, 20), Bleu)]);
    let a_chercher = e.a_chercher(Path::new(r"D:\a")).unwrap();
    let vus = vec![vu("X", 9, 1), vu("z", 2, 1), vu("autre", 3, 10)];
    assert_eq!(a_chercher.candidats(VOLUME, vus.clone()), vus[..2]);
    let ailleurs = e.a_chercher(Path::new(r"D:\b")).unwrap();
    assert_eq!(ailleurs.candidats(VOLUME, vus.clone()), vus[1..2]);
    assert_eq!(ailleurs.candidats(None, vus), []);
}

#[test]
fn sans_etiquette_ici_il_n_y_a_rien_a_lire() {
    let dossier = Path::new(r"D:\a");
    assert_eq!(Etiquettes::default().a_chercher(dossier), None);
    let e = posees(r"D:\a", &[(vu("x", 1, 10), Rouge)]);
    let ici = e.a_chercher(Path::new(r"d:\A\")).unwrap();
    assert!(ici.concerne(None) && ici.connus[0].nom == "x");
    let ailleurs = e.a_chercher(Path::new(r"D:\b")).unwrap();
    assert!(ailleurs.concerne(VOLUME), "il a pu y être déplacé");
    assert!(!ailleurs.concerne(Some(8)) && !ailleurs.concerne(None));
    let chemins = [r"D:\A\X", r"D:\a\y"].map(Path::new);
    let connus = connus(&e, &chemins);
    assert!(connus.len() == 1 && connus[0].nom == r"D:\A\X");
}

fn plusieurs() -> Etiquettes {
    let mut e = posees(
        r"D:\été",
        &[
            (vu("x", u128::MAX, u64::MAX), Rouge),
            (vu_sans_numero("y", 0), Bleu),
            (vu("z", 3, 30), Vert),
            (vu_sans_numero("w", 40), Rouge),
        ],
    );
    lues(&mut e, r"D:\été", &[vu_sans_numero("w", 41)]);
    suivre(
        &mut e,
        &[(r"D:\été\y", r"D:\été\é"), (r"D:\q", r"D:\été\z")],
    );
    e
}

#[test]
fn les_etiquettes_se_relisent_a_l_identique() {
    let e = plusieurs();
    for place in [Place::Vue, Place::Donnee, Place::Autre, Place::Prise] {
        assert!(e.toutes().iter().any(|e| e.place == place), "{place:?}");
    }
    let (relues, constat) = analyser(&serde_json::to_vec(&e).unwrap());
    assert!(matches!(constat, Constat::Bon), "{constat:?}");
    assert_eq!(relues, e);
}

#[test]
fn un_fichier_coupe_a_chaque_octet_se_dit_abime() {
    let tmp = tempfile::tempdir().unwrap();
    let chemin = tmp.path().join("etiquettes.json");
    ecrire_json(&chemin, &plusieurs()).unwrap();
    let entier = fs::read(&chemin).unwrap();
    for fin in 0..entier.len() {
        let (lues, constat) = analyser(&entier[..fin]);
        assert!(lues.est_vide(), "à {fin}");
        assert!(matches!(constat, Constat::Abime), "à {fin}");
    }
    assert_eq!(lire(&chemin).etiquettes, plusieurs());
    let absent = lire(&tmp.path().join("rien.json"));
    assert!(absent.etiquettes.est_vide() && matches!(absent.constat, Constat::Bon));
}

#[test]
fn une_etiquette_illisible_ne_perd_qu_elle() {
    let bonne = json!({"couleur": "vert", "chemin": r"D:\x", "creation": 5, "vue_le": 6});
    let avec = |champ: &str, valeur: Value| {
        let mut e = bonne.clone();
        e[champ] = valeur;
        e
    };
    let mauvaises = [
        json!(3),
        avec("couleur", json!("fluo")),
        avec("chemin", json!(r"relatif\x")),
        avec("numero", json!("7")),
        avec("numero", json!("7:zz")),
        avec("creation", json!(-1)),
        avec("place", json!("perdue")),
    ];
    for mauvaise in mauvaises {
        let texte = json!({"version": 1, "etiquettes": [mauvaise, bonne]}).to_string();
        let (lues, constat) = analyser(texte.as_bytes());
        assert_eq!(lues.toutes().len(), 1, "{texte}");
        assert!(matches!(constat, Constat::Pertes(1)), "{texte} {constat:?}");
    }
    let plus_recent = json!({"version": 2, "etiquettes": [bonne]}).to_string();
    let (lues, constat) = analyser(plus_recent.as_bytes());
    assert_eq!(lues.toutes().len(), 1);
    assert!(matches!(constat, Constat::PlusRecent(2)));
}

#[test]
#[ignore = "mesure, à lancer seule en release"]
fn mesure_cent_mille_noms() {
    let mille: Vec<_> = (0..1000)
        .map(|i| (vu(&format!("fichier numéro {i}.txt"), i + 1, 10), Rouge))
        .collect();
    let mut e = posees(r"D:\a", &[]);
    let cibles: Vec<_> = mille.iter().map(|(v, _)| cible(r"D:\a", v)).collect();
    e.poser(&cibles, Some(Rouge), MAINTENANT);
    let vus: Vec<_> = (0..100_000)
        .map(|i| vu(&format!("fichier numéro {i}.txt"), i + 1, 10))
        .collect();
    let chemins: Vec<_> = vus
        .iter()
        .map(|v| Path::new(r"D:\a").join(&v.nom))
        .collect();
    let ms = |debut: std::time::Instant| debut.elapsed().as_secs_f64() * 1000.0;
    for _ in 0..5 {
        // Fil de l'interface, ouvrier, fil de l'interface.
        let debut = std::time::Instant::now();
        let a = e.a_chercher(Path::new(r"D:\a")).unwrap();
        let chercher = ms(debut);
        let vus = vus.clone();
        let debut = std::time::Instant::now();
        let candidats = a.candidats(VOLUME, vus);
        let trier = ms(debut);
        let debut = std::time::Instant::now();
        let (dossier, sorts) = (Path::new(r"D:\a"), Sorts::new());
        let lu = e.rapprocher(VOLUME, dossier, &candidats, &sorts, MAINTENANT);
        let rapprocher = ms(debut);
        assert_eq!((a.connus.len(), lu.couleurs.len()), (1000, 1000));
        let debut = std::time::Instant::now();
        let a_chercher = e.chemins_connus().unwrap();
        let copie: Vec<PathBuf> = chemins.iter().map(|c| c.as_path().into()).collect();
        let parmi = ms(debut);
        let debut = std::time::Instant::now();
        assert_eq!(a_chercher.parmi(copie).len(), 1000);
        let trier_parmi = ms(debut);
        println!(
            "chercher {chercher:.1}, [trier {trier:.1}], rapprocher {rapprocher:.1} ; chercher_parmi {parmi:.1}, \
             [trier {trier_parmi:.1}] ms"
        );
    }
}
