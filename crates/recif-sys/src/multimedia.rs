//! Les serveurs multimédias de « Ce PC ». Chaque appel s'exécute sur un ouvrier et garde
//! toutes les interfaces COM sur le même fil. Le contenu n'est jamais exécuté.

use std::collections::HashSet;
use std::io;
use std::ops::ControlFlow;

use recif_core::apercu::Jeton;
use recif_core::distant::{
    CheminDistant, EntreeDistante, Etat, Genre, Multimedia, NomDistant, Panne,
};
use recif_core::entree::millisecondes_unix;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::{CoTaskMemFree, IStream, STATFLAG_NONAME, STATSTG};
use windows::Win32::System::SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, BHID_Stream, FOLDERID_ComputerFolder, IEnumShellItems, IShellItem, IShellItem2,
    KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY,
};
use windows::core::{GUID, Interface, PWSTR};

use crate::com::ComSta;

// System.Devices.CategoryIds, System.ItemName, System.Size et System.DateModified (propkey.h).
const CATEGORIES: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x78c34fc8_104a_4aca_9ea4_524d52996e57),
    pid: 90,
};
const NOM: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x6b8da074_3b5c_43bc_886f_0a2cdce00b6f),
    pid: 100,
};
const TAILLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac),
    pid: 12,
};
const MODIFIE: PROPERTYKEY = PROPERTYKEY {
    fmtid: TAILLE.fmtid,
    pid: 14,
};

fn continuer(jeton: &Jeton) -> Result<(), Panne> {
    if jeton.perime() {
        Err(Panne::Arretee)
    } else {
        Ok(())
    }
}

fn ce_pc() -> windows::core::Result<IShellItem> {
    #[cfg(any(test, feature = "garde-essais"))]
    assert!(
        std::env::var_os("RECIF_ESSAI_MULTIMEDIA").is_some(),
        "un essai tente de joindre un vrai serveur multimédia"
    );
    // SAFETY: COM est prêt sur le fil appelant, l'identifiant est constant.
    unsafe { SHGetKnownFolderItem(&FOLDERID_ComputerFolder, KF_FLAG_DEFAULT, None) }
}

fn enfants(dossier: &IShellItem, jeton: Option<&Jeton>) -> Result<Vec<IShellItem>, Panne> {
    // SAFETY: COM est prêt sur le fil, chaque Next fournit au plus une interface comptée.
    let suite: IEnumShellItems =
        unsafe { dossier.BindToHandler(None, &BHID_EnumItems) }.map_err(|_| Panne::Injoignable)?;
    let mut vus = Vec::new();
    loop {
        if let Some(jeton) = jeton {
            continuer(jeton)?;
        }
        let mut case_libre = [None];
        let mut lus = 0;
        // SAFETY: la case et le compte vivent pendant Next.
        unsafe { suite.Next(&mut case_libre, Some(&mut lus)) }.map_err(|_| Panne::Coupee)?;
        let [Some(element)] = case_libre else {
            return Ok(vus);
        };
        vus.push(element);
    }
}

/// # Safety
/// Une chaîne de la coquille terminée par zéro dont l'appelant cède la propriété.
unsafe fn prendre(texte: PWSTR) -> Option<String> {
    if texte.is_null() {
        return None;
    }
    // SAFETY: contrat ci-dessus. Refuser un nom dont les unités UTF-16 seraient perdues.
    unsafe {
        let rendu = String::from_utf16(texte.as_wide()).ok();
        CoTaskMemFree(Some(texte.0.cast()));
        rendu
    }
}

fn propriete(element: &IShellItem, cle: &PROPERTYKEY) -> Option<String> {
    // SAFETY: clé vivante pendant GetString. La chaîne rendue appartient à l'appelant.
    unsafe { prendre(element.cast::<IShellItem2>().ok()?.GetString(cle).ok()?) }
}

fn libelle(element: &IShellItem) -> Result<String, Panne> {
    // SAFETY: la coquille alloue une chaîne dont prendre rend la mémoire.
    unsafe {
        element
            .GetDisplayName(SIGDN_NORMALDISPLAY)
            .ok()
            .and_then(|n| prendre(n))
    }
    .ok_or(Panne::NomImpossible)
}

fn nom(element: &IShellItem) -> Result<String, Panne> {
    // Le libellé de la coquille peut cacher l'extension d'un fichier.
    let texte = match propriete(element, &NOM).filter(|s| !s.is_empty()) {
        Some(nom) => nom,
        None => libelle(element)?,
    };
    if !Multimedia::chemin_valide(texte.as_bytes()) {
        return Err(Panne::NomImpossible);
    }
    Ok(texte)
}

fn est_serveur(element: &IShellItem) -> bool {
    // SAFETY: interface et masque valides.
    let attributs = unsafe { element.GetAttributes(SFGAO_FOLDER | SFGAO_FILESYSTEM) };
    attributs.ok() == Some(SFGAO_FOLDER)
        && propriete(element, &CATEGORIES)
            .is_some_and(|s| s.split(';').any(|c| c.trim() == "Multimedia.DMS"))
}

/// Serveurs de médias inscrits dans « Ce PC », sans ouvrir leurs dossiers.
pub fn serveurs() -> io::Result<Vec<String>> {
    let _com = ComSta::initialiser();
    let elements = enfants(&ce_pc()?, None).map_err(|p| io::Error::other(p.phrase()))?;
    Ok(elements
        .iter()
        .filter(|e| est_serveur(e))
        .filter_map(|e| libelle(e).ok())
        .collect())
}

fn est_dossier(element: &IShellItem) -> Result<bool, Panne> {
    // SAFETY: interface et masque valides.
    unsafe { element.GetAttributes(SFGAO_FOLDER) }
        .map(|v| v == SFGAO_FOLDER)
        .map_err(|_| Panne::Coupee)
}

/// Ne jamais construire d'adresse à partir des noms. Chaque segment doit désigner un objet
/// unique parmi les enfants du précédent, en partant d'un serveur reconnu par Windows.
fn atteindre(serveur: &str, chemin: &CheminDistant, jeton: &Jeton) -> Result<IShellItem, Panne> {
    continuer(jeton)?;
    #[cfg(any(test, feature = "garde-essais"))]
    assert!(std::env::var("RECIF_ESSAI_MULTIMEDIA").as_deref() == Ok(serveur));
    let mut element = ce_pc().map_err(|_| Panne::Injoignable)?;
    let mut serveurs = enfants(&element, Some(jeton))?
        .into_iter()
        .filter(|e| est_serveur(e) && libelle(e).is_ok_and(|n| n == serveur));
    element = serveurs.next().ok_or(Panne::Injoignable)?;
    if serveurs.next().is_some() {
        return Err(Panne::NomImpossible);
    }
    for segment in chemin.segments() {
        if !est_dossier(&element)? {
            return Err(Panne::PasUnDossier);
        }
        let mut trouves = enfants(&element, Some(jeton))?
            .into_iter()
            .filter(|e| nom(e).is_ok_and(|n| n.as_bytes() == segment.octets()));
        element = trouves.next().ok_or(Panne::Introuvable)?;
        if trouves.next().is_some() {
            return Err(Panne::NomImpossible);
        }
    }
    continuer(jeton)?;
    Ok(element)
}

fn flux(element: &IShellItem) -> Result<IStream, Panne> {
    // SAFETY: l'interface reste sur son fil COM. Sans contexte d'écriture, accès en lecture.
    unsafe { element.BindToHandler(None, &BHID_Stream) }.map_err(|_| Panne::NonPrisEnCharge)
}

fn etat(element: &IShellItem) -> Result<Etat, Panne> {
    let dossier = est_dossier(element)?;
    let proprietes: IShellItem2 = element.cast().map_err(|_| Panne::ReponseIllisible)?;
    // SAFETY: clés constantes, interface vivante.
    let modifie = unsafe { proprietes.GetFileTime(&MODIFIE) }
        .ok()
        .filter(|date| date.dwHighDateTime != 0 || date.dwLowDateTime != 0)
        .map(|date| {
            let valeur = u64::from(date.dwHighDateTime) << 32 | u64::from(date.dwLowDateTime);
            millisecondes_unix(valeur).div_euclid(1000)
        });
    let (genre, taille) = if dossier {
        (Genre::Dossier, 0)
    } else {
        // Certains serveurs mettent toujours System.Size à zéro, même pour des fichiers
        // dépassant 4 Gio. L'échec de Stat n'est alors pas la preuve d'un fichier vide.
        // SAFETY: clé constante. STATFLAG_NONAME ne transfère aucun pointeur.
        let taille = unsafe { proprietes.GetUInt64(&TAILLE) }
            .ok()
            .filter(|n| *n != 0)
            .or_else(|| {
                let flux = flux(element).ok()?;
                let mut fiche = STATSTG::default();
                unsafe { flux.Stat(&mut fiche, STATFLAG_NONAME) }.ok()?;
                Some(fiche.cbSize)
            });
        taille.map_or((Genre::Illisible, 0), |n| (Genre::Fichier, n))
    };
    Ok(Etat {
        genre,
        taille,
        modifie,
        ..Etat::default()
    })
}

/// Relit le seul élément demandé, sans rouvrir les flux de ses voisins.
pub fn etat_de(serveur: &str, chemin: &CheminDistant, jeton: &Jeton) -> Result<Etat, Panne> {
    let _com = ComSta::initialiser();
    let rendu = etat(&atteindre(serveur, chemin, jeton)?)?;
    continuer(jeton)?;
    Ok(rendu)
}

/// Liste les enfants du dossier virtuel. Une taille est toujours lue sur 64 bits.
pub fn lister(
    serveur: &str,
    dossier: &CheminDistant,
    jeton: &Jeton,
) -> Result<Vec<EntreeDistante>, Panne> {
    let _com = ComSta::initialiser();
    let element = atteindre(serveur, dossier, jeton)?;
    if !est_dossier(&element)? {
        return Err(Panne::PasUnDossier);
    }
    let mut noms = HashSet::new();
    enfants(&element, Some(jeton))?
        .into_iter()
        .map(|e| {
            continuer(jeton)?;
            let nom = NomDistant::new(nom(&e)?).ok_or(Panne::NomImpossible)?;
            if !noms.insert(nom.clone()) {
                return Err(Panne::NomImpossible);
            }
            let etat = etat(&e)?;
            continuer(jeton)?;
            Ok(EntreeDistante {
                nom,
                etat,
                cible: None,
            })
        })
        .collect()
}

/// Lecture seule, bornée au nombre d'octets demandé pour un aperçu.
pub fn lire(
    serveur: &str,
    chemin: &CheminDistant,
    au_plus: Option<u64>,
    jeton: &Jeton,
    bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<u64, Panne> {
    let _com = ComSta::initialiser();
    let element = atteindre(serveur, chemin, jeton)?;
    if est_dossier(&element)? {
        return Err(Panne::PasUnFichier);
    }
    let flux = flux(&element)?;
    lire_flux(&flux, au_plus, jeton, bloc)
}

fn lire_flux(
    flux: &IStream,
    au_plus: Option<u64>,
    jeton: &Jeton,
    bloc: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<u64, Panne> {
    let mut tampon = vec![0u8; 64 * 1024];
    let mut total = 0;
    let limite = au_plus.unwrap_or(u64::MAX);
    while total < limite {
        continuer(jeton)?;
        let nombre = (limite - total).min(tampon.len() as u64) as u32;
        let mut lus = 0;
        // SAFETY: le tampon reste vivant et contient au moins nombre octets. S_FALSE
        // (dernier bloc incomplet) est un succès et ses octets sont bien remis.
        unsafe { flux.Read(tampon.as_mut_ptr().cast(), nombre, Some(&mut lus)) }
            .ok()
            .map_err(|_| Panne::Coupee)?;
        continuer(jeton)?;
        if lus == 0 {
            break;
        }
        if lus > nombre {
            return Err(Panne::ReponseIllisible);
        }
        if bloc(&tampon[..lus as usize]).is_break() {
            return Err(Panne::Arretee);
        }
        total += u64::from(lus);
    }
    Ok(total)
}

#[cfg(test)]
mod tests;
