//! Le vrai registre de l'utilisateur (`HKEY_CURRENT_USER`), sous Windows.
//! Seule l'app réelle s'en sert : les essais passent par `MemoryKeys`.

use std::ffi::c_void;
use std::io;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS,
    REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};

use super::run_key::UserKeys;

/// `HKEY_CURRENT_USER`.
pub struct Hkcu;

/// Une chaîne pour Windows : UTF-16, zéro final compris.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Les octets de la valeur `key\name`, restreinte aux types `flags`. Deux
/// appels : la taille, puis les octets ; si la valeur grandit entre les deux
/// (`ERROR_MORE_DATA`), on recommence avec la nouvelle taille.
fn read(key: &str, name: &str, flags: REG_ROUTINE_FLAGS) -> io::Result<Option<Vec<u8>>> {
    let (key, name) = (wide(key), wide(name));
    let get = |data: *mut c_void, size: &mut u32| {
        // SAFETY : `key` et `name` finissent par un zéro et vivent jusqu'au
        // retour ; `data` est nul ou pointe sur au moins `*size` octets.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                flags,
                ptr::null_mut(),
                data,
                size,
            )
        }
    };
    let mut size = 0u32;
    let mut status = get(ptr::null_mut(), &mut size);
    loop {
        match status {
            ERROR_SUCCESS => {}
            ERROR_FILE_NOT_FOUND => return Ok(None),
            code => return Err(io::Error::from_raw_os_error(code as i32)),
        }
        let mut data = vec![0u8; size as usize];
        status = get(data.as_mut_ptr().cast(), &mut size);
        match status {
            ERROR_SUCCESS => {
                data.truncate(size as usize);
                return Ok(Some(data));
            }
            // `size` porte la nouvelle taille : on relit.
            ERROR_MORE_DATA => status = ERROR_SUCCESS,
            _ => {}
        }
    }
}

/// Les octets d'un `REG_SZ` (UTF-16 petit-boutiste, zéro final) en texte.
/// Un UTF-16 invalide est une erreur, jamais un texte approché.
fn utf16_text(bytes: &[u8]) -> io::Result<String> {
    let (pairs, _) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    if let Some(end) = units.iter().position(|&u| u == 0) {
        units.truncate(end);
    }
    String::from_utf16(&units).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

impl UserKeys for Hkcu {
    fn string(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        read(key, name, RRF_RT_REG_SZ)?
            .map(|bytes| utf16_text(&bytes))
            .transpose()
    }

    fn binary(&self, key: &str, name: &str) -> io::Result<Option<Vec<u8>>> {
        read(key, name, RRF_RT_REG_BINARY)
    }

    fn set_string(&self, key: &str, name: &str, value: &str) -> io::Result<()> {
        let (key, name, value) = (wide(key), wide(name), wide(value));
        let bytes = u32::try_from(value.len() * size_of::<u16>()).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                dysflow::tr!("value too long", "valeur trop longue"),
            )
        })?;
        // SAFETY : les trois chaînes finissent par un zéro et vivent jusqu'au
        // retour ; `bytes` est la taille de `value` en octets, zéro compris.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                bytes,
            )
        };
        match status {
            ERROR_SUCCESS => Ok(()),
            code => Err(io::Error::from_raw_os_error(code as i32)),
        }
    }

    fn remove(&self, key: &str, name: &str) -> io::Result<()> {
        let (key, name) = (wide(key), wide(name));
        // SAFETY : les deux chaînes finissent par un zéro et vivent jusqu'au
        // retour.
        let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        match status {
            // Valeur ou clé absente : rien à retirer.
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            code => Err(io::Error::from_raw_os_error(code as i32)),
        }
    }
}
