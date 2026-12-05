//! Une icône `.ico` changée en fichier de ressources Windows (`.res`), que
//! l'éditeur de liens de MSVC prend tel quel : l'icône de l'exe, ressource
//! `RT_GROUP_ICON` n° 1 (celle que GPUI charge pour ses fenêtres et que
//! l'Explorateur montre), chaque taille en `RT_ICON` n° 1, 2…
//!
//! Partagé par `build.rs` et par l'essai `tests/windows_icon.rs`, sans
//! dépendance : l'outil `rc.exe` n'existe que sous Windows.

/// `RT_ICON` et `RT_GROUP_ICON` de `WinUser.h`.
pub const RT_ICON: u16 = 3;
pub const RT_GROUP_ICON: u16 = 14;
/// Le numéro du groupe : celui que GPUI demande (`LoadImageW(.., 1, ..)`).
pub const GROUP_ID: u16 = 1;

/// Une image de l'icône : ses octets et sa ligne d'annuaire (les 12 premiers
/// octets d'une entrée `ICONDIRENTRY`, communs à `GRPICONDIRENTRY`).
struct Image<'a> {
    entry: &'a [u8],
    data: &'a [u8],
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| "icône tronquée".to_string())
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "icône tronquée".to_string())
}

fn images(ico: &[u8]) -> Result<Vec<Image<'_>>, String> {
    if u16_at(ico, 0)? != 0 || u16_at(ico, 2)? != 1 {
        return Err("pas une icône .ico".into());
    }
    let count = u16_at(ico, 4)? as usize;
    if count == 0 {
        return Err("icône vide".into());
    }
    (0..count)
        .map(|i| {
            let at = 6 + 16 * i;
            let size = u32_at(ico, at + 8)? as usize;
            let offset = u32_at(ico, at + 12)? as usize;
            let data = ico
                .get(offset..offset + size)
                .ok_or_else(|| format!("image {i} hors du fichier"))?;
            Ok(Image {
                entry: &ico[at..at + 12],
                data,
            })
        })
        .collect()
}

/// Ajoute une ressource (type et nom numériques, langue neutre), son
/// en-tête de 32 octets puis ses données, alignées sur 4.
fn push(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF]);
    res.extend_from_slice(&kind.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF]);
    res.extend_from_slice(&name.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&flags.to_le_bytes()); // MemoryFlags
    res.extend_from_slice(&0u16.to_le_bytes()); // LanguageId (neutre)
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    while !res.len().is_multiple_of(4) {
        res.push(0);
    }
}

/// Le `.res` de l'icône : l'entrée vide qui ouvre tout fichier `.res`, une
/// `RT_ICON` par image, puis le groupe n° 1 qui les nomme.
pub fn ico_to_res(ico: &[u8]) -> Result<Vec<u8>, String> {
    let images = images(ico)?;
    let mut res = Vec::new();
    push(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(images.len() as u16).to_le_bytes());
    for (i, image) in images.iter().enumerate() {
        let id = i as u16 + 1;
        // MOVEABLE | DISCARDABLE, comme les écrit rc.exe.
        push(&mut res, RT_ICON, id, 0x1010, image.data);
        group.extend_from_slice(image.entry);
        group.extend_from_slice(&id.to_le_bytes());
    }
    // MOVEABLE | PURE | DISCARDABLE.
    push(&mut res, RT_GROUP_ICON, GROUP_ID, 0x1030, &group);
    Ok(res)
}
