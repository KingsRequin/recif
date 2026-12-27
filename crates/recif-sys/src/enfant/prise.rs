//! Fermer une connexion que d'autres fils tiennent encore.

use std::net::{Shutdown, TcpStream};
use std::os::windows::io::AsRawSocket;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::IO::CancelIoEx;

/// Ferme cette connexion dans les deux sens, et fait échouer ce que ses autres poignées y lisent ou y écrivent en ce moment :
/// `shutdown` seul laisse une lecture attendre que l'autre bout ferme à son tour.
pub fn rompre(prise: &TcpStream) {
    // Déjà fermée par l'autre bout, il ne reste rien à faire.
    let _ = prise.shutdown(Shutdown::Both);
    // SAFETY: `prise` garde la poignée ouverte pendant l'appel, qui ne lit ni n'écrit aucune mémoire à nous.
    let _ = unsafe { CancelIoEx(HANDLE(prise.as_raw_socket() as _), None) };
}
