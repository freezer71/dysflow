//! L'icône de la zone de notification : l'icône d'app du dépôt, rendue à la
//! taille demandée. La plaque sombre se voit sur un panneau clair comme sur un
//! sombre : rien à suivre du thème.

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

/// Jusqu'à 32 px, le dessin au trait gras (règle de `assets/logo/README.md`).
const SMALL: &[u8] = include_bytes!("../../../assets/logo/dysflow-app-small.svg");
const LARGE: &[u8] = include_bytes!("../../../assets/logo/dysflow-app.svg");
/// Le côté du `viewBox` des deux SVG.
const VIEW_BOX: f32 = 64.0;

/// RGBA non prémultiplié, ligne par ligne depuis le haut.
pub struct IconImage {
    pub size: u32,
    pub rgba: Vec<u8>,
}

pub fn render(size: u32) -> IconImage {
    let svg = if size <= 32 { SMALL } else { LARGE };
    let tree = Tree::from_data(svg, &Options::default()).expect("le SVG de l'icône est valide");
    let mut pixmap = Pixmap::new(size, size).expect("une taille d'icône non nulle");
    resvg::render(
        &tree,
        Transform::from_scale(size as f32 / VIEW_BOX, size as f32 / VIEW_BOX),
        &mut pixmap.as_mut(),
    );
    let mut rgba = pixmap.take();
    // tiny-skia prémultiplie l'alpha ; les hôtes attendent l'inverse.
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    IconImage { size, rgba }
}

/// Octets A, R, G, B : l'`IconPixmap` de StatusNotifierItem.
pub fn argb32(img: &IconImage) -> Vec<u8> {
    img.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[3], p[0], p[1], p[2]])
        .collect()
}

/// Les tailles de l'`IconPixmap` de StatusNotifierItem : l'hôte choisit.
pub const SNI_SIZES: [u32; 6] = [16, 22, 24, 32, 48, 64];

/// L'`IconPixmap` de StatusNotifierItem (`a(iiay)`) : largeur, hauteur et
/// octets ARGB32 de chaque taille de `SNI_SIZES`.
pub fn sni_pixmaps() -> Vec<(i32, i32, Vec<u8>)> {
    SNI_SIZES
        .iter()
        .map(|&size| {
            // `render(0)` panique : la taille reste au moins 1.
            let img = render(size.max(1));
            let side = img.size as i32;
            (side, side, argb32(&img))
        })
        .collect()
}

/// Octets B, G, R, A : le `CreateIcon` de Windows.
pub fn bgra(img: &IconImage) -> Vec<u8> {
    img.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect()
}

/// Le plus grand côté demandé à Windows : au-delà, une mesure aberrante.
const WINDOWS_MAX_SIDE: i32 = 256;

/// Les deux images d'un `CreateIcon(…, side, side, 1, 32, and_mask, bgra)`.
pub struct WindowsIcon {
    pub side: i32,
    /// Le masque ET, tout à zéro : l'alpha de `bgra` fait la transparence.
    /// Une ligne de 1 bit par pixel, alignée sur 16 bits.
    pub and_mask: Vec<u8>,
    /// B, G, R, A, ligne par ligne depuis le haut.
    pub bgra: Vec<u8>,
}

/// L'icône de Windows au côté que mesure `GetSystemMetrics(SM_CXSMICON)`,
/// qui rend 0 en cas d'échec : le côté reste entre 1 et 256 (`render(0)`
/// panique).
pub fn windows_icon(metric: i32) -> WindowsIcon {
    let side = metric.clamp(1, WINDOWS_MAX_SIDE);
    let img = render(side as u32);
    let row = (side as usize).div_ceil(16) * 2;
    WindowsIcon {
        side,
        and_mask: vec![0; row * side as usize],
        bgra: bgra(&img),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_draws_its_plate_inside_transparent_corners() {
        for size in [16, 22, 32, 48] {
            let img = render(size);
            assert_eq!(img.rgba.len(), (size * size * 4) as usize);
            assert_eq!(img.rgba[3], 0, "coin transparent ({size})");
            let center = ((size / 2 * size + size / 2) * 4 + 3) as usize;
            assert_eq!(img.rgba[center], 255, "plaque opaque ({size})");
        }
        let one = IconImage {
            size: 1,
            rgba: vec![1, 2, 3, 4],
        };
        assert_eq!(argb32(&one), [4, 1, 2, 3]);
        assert_eq!(bgra(&one), [3, 2, 1, 4]);
    }

    #[test]
    fn the_sni_pixmaps_come_in_every_size_as_argb() {
        let pixmaps = sni_pixmaps();
        assert_eq!(
            pixmaps.iter().map(|(w, h, _)| (*w, *h)).collect::<Vec<_>>(),
            [(16, 16), (22, 22), (24, 24), (32, 32), (48, 48), (64, 64)]
        );
        for (side, _, bytes) in &pixmaps {
            assert_eq!(bytes.len(), (side * side * 4) as usize);
            assert_eq!(bytes[0], 0, "coin transparent, alpha en tête ({side})");
        }
        let (_, _, sixteen) = &pixmaps[0];
        assert_eq!(sixteen, &argb32(&render(16)));
    }

    #[test]
    fn the_windows_icon_has_a_side_of_at_least_one() {
        for (metric, side, mask) in [
            (0, 1, 2),
            (-4, 1, 2),
            (16, 16, 32),
            (17, 17, 68),
            (9999, 256, 8192),
        ] {
            let win = windows_icon(metric);
            assert_eq!(win.side, side, "mesure {metric}");
            assert_eq!(win.and_mask.len(), mask, "masque ({metric})");
            assert!(win.and_mask.iter().all(|&b| b == 0));
            assert_eq!(win.bgra.len(), (side * side * 4) as usize);
        }
        assert_eq!(windows_icon(16).bgra, bgra(&render(16)));
    }

    #[test]
    fn partial_alpha_is_unpremultiplied() {
        // Le bord arrondi de la plaque (#191919) est en partie transparent (la quantification d'un alpha faible fausserait la mesure : on prend un alpha au-delà de la moitié) :
        // une fois déprémultipliée, sa couleur reste celle de la plaque.
        let img = render(48);
        let edge = img
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .find(|p| p[3] > 128 && p[3] < 255 && p[0] == p[1] && p[1] == p[2])
            .expect("un pixel de bord");
        assert!(edge[0].abs_diff(0x19) <= 3, "bord {edge:?}");
    }
}
