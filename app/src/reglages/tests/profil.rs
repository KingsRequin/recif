//! Les dossiers de Windows de l'utilisateur, demandés au chargement des réglages : les favoris d'origine en viennent (R3020).

use recif_core::reglages::Favori;
use recif_core::reglages::origine::DossierDeWindows;

use super::*;

fn chemins() -> Vec<String> {
    avec(|r| r.favoris.iter().map(|f| f.chemin.clone()).collect())
}

/// Musique est déplacée : Windows seul sait où, et rien d'autre que `charger` ne le lui demande.
#[test]
fn charger_demande_a_windows_ou_sont_les_dossiers() {
    if fait_a_part("reglages::tests::profil::charger_demande_a_windows_ou_sont_les_dossiers") {
        return;
    }
    let sons = tempfile::tempdir().unwrap();
    let sons = sons.path().to_str().unwrap();
    let _profil = ProfilDEssai::avec(&[(DossierDeWindows::Musique, sons)]);
    let _b = Banc::vide();
    charger(None, false);
    assert_eq!(chemins().last().unwrap(), sons);
    let profil = recif_sys::dossiers::profil().unwrap();
    assert_eq!(
        avec(|r| r.dossier_demarrage.clone()),
        profil.to_str().unwrap()
    );
}

/// Récif part avec la session, avant le disque externe où sont les Documents, et avant qu'OneDrive ait créé le Bureau.
#[test]
fn un_geste_garde_les_favoris_dont_le_disque_n_est_pas_pret() {
    if fait_a_part(
        "reglages::tests::profil::un_geste_garde_les_favoris_dont_le_disque_n_est_pas_pret",
    ) {
        return;
    }
    let documents = format!("{}Documents", disque_absent());
    let nuage = tempfile::tempdir().unwrap();
    let bureau = nuage.path().join(r"OneDrive\Bureau");
    let bureau = bureau.to_str().unwrap();
    let _profil = ProfilDEssai::avec(&[
        (DossierDeWindows::Documents, &documents),
        (DossierDeWindows::Bureau, bureau),
    ]);
    let b = Banc::vide();
    charger(Some(b.fichier()), true);
    let avant = chemins();
    assert_eq!(avant.len(), 5, "{avant:?}");
    assert_eq!([&avant[0], &avant[2]], [bureau, &documents]);
    changer(Changement::Favoris(GesteDeFavori::Ajouter(Favori {
        nom: "Atelier".into(),
        chemin: r"Q:\Atelier".into(),
        picto: "folder".into(),
    })));
    b.ecrire();
    let (relus, _) = fichier::lire(Some(b.contenu().as_bytes()));
    let ecrits: Vec<_> = relus.favoris.into_iter().map(|f| f.chemin).collect();
    assert_eq!(ecrits[..5], avant);
    assert_eq!(ecrits[5..], [r"Q:\Atelier"]);
}
