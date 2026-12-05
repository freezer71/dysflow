//! L'icône de l'exe Windows : `build/res.rs` change `assets/logo/dysflow.ico`
//! en ressources (essayé partout), et sous Windows l'exe la porte vraiment
//! (la ressource n° 1, que GPUI donne à ses fenêtres et à la barre des
//! tâches ; sans elle, Windows montrait l'icône par défaut).

#[path = "../build/res.rs"]
mod res;

const ICO: &[u8] = include_bytes!("../../assets/logo/dysflow.ico");

/// Une ressource lue dans le `.res` : type, nom, données.
fn entries(res: &[u8]) -> Vec<(u16, u16, Vec<u8>)> {
    let u32_at = |at: usize| u32::from_le_bytes(res[at..at + 4].try_into().unwrap());
    let u16_at = |at: usize| u16::from_le_bytes(res[at..at + 2].try_into().unwrap());
    let mut out = Vec::new();
    let mut at = 0;
    while at < res.len() {
        assert!(at.is_multiple_of(4), "chaque ressource commence alignée sur 4");
        let size = u32_at(at) as usize;
        assert_eq!(u32_at(at + 4), 32, "un en-tête de 32 octets");
        assert_eq!(u16_at(at + 8), 0xFFFF, "type numérique");
        assert_eq!(u16_at(at + 12), 0xFFFF, "nom numérique");
        out.push((
            u16_at(at + 10),
            u16_at(at + 14),
            res[at + 32..at + 32 + size].to_vec(),
        ));
        at = (at + 32 + size).div_ceil(4) * 4;
    }
    out
}

#[test]
fn the_icon_becomes_one_group_naming_every_size() {
    let res = res::ico_to_res(ICO).expect("l'icône du dépôt se convertit");
    let entries = entries(&res);
    let count = u16::from_le_bytes([ICO[4], ICO[5]]) as usize;
    assert_eq!(count, 8, "16 à 256 pixels");
    // L'entrée vide qui ouvre un .res, une RT_ICON par taille, le groupe.
    assert_eq!(entries.len(), count + 2);
    assert_eq!((entries[0].0, entries[0].1, entries[0].2.len()), (0, 0, 0));
    let (kind, name, group) = entries.last().unwrap();
    assert_eq!((*kind, *name), (res::RT_GROUP_ICON, res::GROUP_ID));
    assert_eq!(&group[..6], &[0, 0, 1, 0, count as u8, 0]);
    for i in 0..count {
        // Chaque image est celle du .ico, sous son numéro, et le groupe la
        // décrit comme le .ico (largeur, hauteur…, taille) avec ce numéro.
        let entry = &ICO[6 + 16 * i..6 + 16 * i + 16];
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let (kind, name, data) = &entries[i + 1];
        assert_eq!((*kind, *name), (res::RT_ICON, i as u16 + 1));
        assert_eq!(data[..], ICO[offset..offset + size]);
        let line = &group[6 + 14 * i..6 + 14 * i + 14];
        assert_eq!(&line[..12], &entry[..12]);
        assert_eq!(&line[12..], &(i as u16 + 1).to_le_bytes());
    }
}

#[test]
fn a_broken_icon_is_refused() {
    assert!(res::ico_to_res(b"").is_err());
    assert!(
        res::ico_to_res(&[0, 0, 1, 0, 0, 0]).is_err(),
        "aucune image"
    );
    let mut cut = ICO[..22].to_vec();
    cut[4] = 1;
    assert!(res::ico_to_res(&cut).is_err(), "image hors du fichier");
}

/// L'exe de cet essai est lié avec l'icône, comme `dysflow-app.exe`
/// (`build.rs`) : la ressource n° 1 se charge, comme GPUI la charge.
#[cfg(windows)]
#[test]
fn the_exe_carries_the_icon_gpui_loads() {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        LoadImageW, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED,
    };
    // SAFETY : le module de ce processus ; le numéro 1 passé en nom
    // (`MAKEINTRESOURCE`), une icône partagée qu'on ne libère pas.
    let icon = unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            1 as _,
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
    };
    assert!(!icon.is_null(), "{}", std::io::Error::last_os_error());
}
