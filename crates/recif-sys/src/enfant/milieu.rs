//! Les variables d'environnement d'un enfant.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;

/// Les nôtres, et celle-ci, à la place de toute autre du même nom ; dans la forme que prend `CreateProcessW`.
pub fn avec((nom, valeur): (&str, &str)) -> Vec<u16> {
    let autres = std::env::vars_os().filter(|(n, _)| !n.eq_ignore_ascii_case(nom));
    bloc(autres.chain([(nom.into(), valeur.into())]))
}

/// `nom=valeur`, un zéro après chacune, un autre à la fin ; rangées par nom, comme Windows les veut.
fn bloc(variables: impl Iterator<Item = (OsString, OsString)>) -> Vec<u16> {
    let mut variables: Vec<_> = variables.collect();
    variables.sort_by_key(|(nom, _)| nom.to_ascii_uppercase());
    let mut bloc = Vec::new();
    for (nom, valeur) in &variables {
        bloc.extend(nom.encode_wide());
        bloc.extend(OsStr::new("=").encode_wide());
        bloc.extend(valeur.encode_wide());
        bloc.push(0);
    }
    bloc.push(0);
    bloc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_variable_prend_la_place_de_la_notre() {
        // `Path` existe toujours, sous une casse ou une autre.
        let bloc = String::from_utf16(&avec(("pATH", "à moi"))).unwrap();
        assert!(bloc.ends_with("\0\0"));
        let siennes = bloc
            .split('\0')
            .filter(|v| v.to_ascii_uppercase().starts_with("PATH="));
        assert_eq!(siennes.collect::<Vec<_>>(), ["pATH=à moi"]);
        assert!(
            bloc.to_ascii_uppercase().contains("\0SYSTEMROOT="),
            "les autres restent"
        );
    }
}
