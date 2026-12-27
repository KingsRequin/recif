//! Un processus que Récif lance et qui vit sa vie : sans fenêtre, il n'hérite de rien, et survit à Récif.

use super::*;

/// Lâché, il continue.
pub struct Autonome(pub(super) OwnedHandle);

impl Autonome {
    /// Lance `programme` (son chemin complet) avec `arguments`, depuis le dossier `ici`, que ce processus et les siens
    /// tiendront tant qu'ils vivent. Aucune poignée ne passe : un tube de Récif resterait ouvert aussi longtemps qu'eux.
    ///
    /// Il sort aussi des objets travail où Récif a pu être lancé (par un terminal, un outil) : ils l'arrêteraient avec eux.
    /// Là où Windows le refuse, il se lance quand même, et y reste.
    pub fn lancer(programme: &Path, arguments: &[OsString], ici: &Path) -> io::Result<Self> {
        match Self::creer(programme, arguments, ici, CREATE_BREAKAWAY_FROM_JOB) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                Self::creer(programme, arguments, ici, PROCESS_CREATION_FLAGS(0))
            }
            fait => fait,
        }
    }

    fn creer(
        programme: &Path,
        arguments: &[OsString],
        ici: &Path,
        sortir: PROCESS_CREATION_FLAGS,
    ) -> io::Result<Self> {
        let application = vers_wide(programme.as_os_str());
        let mut ligne = ligne_de_commande(programme.as_os_str(), arguments)?;
        let ici = vers_wide(ici.as_os_str());
        let demarrage = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut cree = PROCESS_INFORMATION::default();
        // SAFETY: chaînes terminées par 0 et vivantes pendant l'appel, `ligne` modifiable ; `cree` reçoit deux poignées
        // à nous.
        let (processus, _fil) = unsafe {
            CreateProcessW(
                PCWSTR(application.as_ptr()),
                Some(PWSTR(ligne.as_mut_ptr())),
                None,
                None,
                false,
                CREATE_NO_WINDOW | sortir,
                None,
                PCWSTR(ici.as_ptr()),
                &demarrage,
                &mut cree,
            )
            .map_err(erreur_io)?;
            (
                OwnedHandle::from_raw_handle(cree.hProcess.0),
                OwnedHandle::from_raw_handle(cree.hThread.0),
            )
        };
        Ok(Self(processus))
    }

    /// Son code de fin, attendu au plus `attente` ; aucun s'il vit encore.
    pub fn code_de_fin(&self, attente: Duration) -> Option<u32> {
        code_de_fin(&self.0, attente)
    }
}
