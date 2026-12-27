//! Ce qu'Android garde dans le stockage partagé, et les noms qu'il n'y prend pas.

use recif_core::distant::{CheminDistant, NomDistant, Panne};

/// Les dossiers d'`Android` que le téléphone tient à part, sur le même numéro de disque que le reste. `rename` peut y refuser :
/// - d'y entrer, d'en sortir ou d'y passer d'une appli à l'autre (fuse-bpf, numéros de projet) ;
/// - d'y donner un autre nom à un fichier neuf, **dans le même dossier** : le dossier d'une appli n'accepte que son numéro de projet,
///   et MediaProvider donne à chaque fichier créé celui de son type. Toujours dans `media` ; dans `data` et `obb`, sur une carte mémoire
///   ou sans fuse-bpf.
const GARDES: [&[u8]; 3] = [b"data", b"obb", b"media"];

/// Ce qu'un nom n'y contient pas, avec les signes de commande : une carte mémoire se lit aussi sous Windows.
const INTERDITS: &[u8] = b"\"*/:<>?\\|\x7f";

/// Vrai pour `Android`, ces dossiers, et tout ce qu'ils portent ; `vrai` est un vrai chemin. La casse ne compte pas : elle ne se
/// distingue pas dans le stockage partagé. `/sdcard` y mène toujours par un lien, sauf chez un faux téléphone.
pub fn est_garde(vrai: &CheminDistant) -> bool {
    let noms: Vec<NomDistant> = vrai.segments().collect();
    let noms: Vec<&[u8]> = noms.iter().map(NomDistant::octets).collect();
    let reste = match &noms[..] {
        [b"storage", b"emulated", _, reste @ ..]
        | [b"storage", _, reste @ ..]
        | [b"sdcard", reste @ ..] => reste,
        _ => return false,
    };
    let garde = |nom: &[u8]| GARDES.iter().any(|garde| nom.eq_ignore_ascii_case(garde));
    match reste {
        [android, suite @ ..] if android.eq_ignore_ascii_case(b"Android") => {
            suite.first().is_none_or(|dossier| garde(dossier))
        }
        _ => false,
    }
}

/// Rien ne change de nom ni de dossier là où `rename` peut refuser ; les deux chemins sont les vrais.
pub fn permettre(de: &CheminDistant, vers: &CheminDistant) -> Result<(), Panne> {
    match est_garde(de) || est_garde(vers) {
        false => Ok(()),
        true if de.parent() != vers.parent() => Err(Panne::AutreVolume),
        true => Err(Panne::NonPrisEnCharge),
    }
}

/// Vrai si `chemin`, tel qu'il est demandé, donnerait dans le stockage partagé un nom qu'il refuse : le téléphone dirait seulement
/// « accès refusé ».
pub fn refuse_ce_nom(chemin: &CheminDistant) -> bool {
    let partage = chemin.segments().next();
    partage.is_some_and(|nom| matches!(nom.octets(), b"sdcard" | b"storage"))
        && chemin.nom().is_some_and(|nom| {
            let mut octets = nom.octets().iter();
            octets.any(|octet| *octet < b' ' || INTERDITS.contains(octet))
        })
}

/// Vrai pour ce que `/storage` porte directement : une carte mémoire entière, par exemple.
pub fn est_un_stockage(vrai: &CheminDistant) -> bool {
    vrai.parent()
        .is_some_and(|dossier| dossier.octets() == b"/storage")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuls_ces_dossiers_sont_gardes() {
        for (chemin, garde) in [
            ("/", false),
            ("/data/Android/data/a", false),
            ("/storage/emulated/0", false),
            ("/storage/emulated/0/Download/Android/data/a/x", false),
            ("/storage/emulated/0/Android2/data/a/x", false),
            ("/storage/emulated/0/Android/autre/x", false),
            ("/storage/emulated/0/Android", true),
            ("/sdcard/Android/obb", true),
            ("/storage/emulated/0/Android/data", true),
            ("/storage/emulated/0/android/DATA/a", true),
            ("/storage/emulated/10/Android/obb/a/x", true),
            ("/storage/emulated/0/Android/media/a/b/c", true),
            ("/storage/1234-5678/ANDROID/Obb/a", true),
            ("/storage/1234-5678/Android/data/a/x", true),
        ] {
            let vrai = CheminDistant::new(chemin).unwrap();
            assert_eq!(est_garde(&vrai), garde, "{chemin}");
        }
    }
}
