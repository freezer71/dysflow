//! Assemble les captures du banc « Felt » (`scripts/captures-felt.sh`).
//!
//! `felt-compare <dossier> [seuil]` lit `<dossier>/mac/*.png` et
//! `<dossier>/gpui/*.png` (même nom de scène des deux côtés) et écrit :
//!
//! - `cote-a-cote/<scène>.png` : le Mac à gauche, GPUI à droite, à la même
//!   échelle (les pixels tels quels), sur un fond gris neutre ;
//! - `diff/<scène>.png` : le Mac atténué en gris, et en rouge chaque pixel
//!   dont l'écart dépasse le seuil, d'autant plus vif que l'écart est grand
//!   (amplifié × 4) ; en magenta, ce qui n'existe que d'un côté (tailles
//!   différentes) ;
//! - `rapport.txt` : par scène, les tailles, la part des pixels au-delà du
//!   seuil et l'écart moyen ; les scènes qui n'existent que d'un côté.
//!
//! Les pixels transparents (coins arrondis du lecteur) sont d'abord posés
//! sur le même fond gris des deux côtés. L'écart d'un pixel est le plus grand
//! des écarts de ses trois canaux, de 0 à 255 ; le seuil par défaut est 16.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use image::{Rgb, RgbImage, RgbaImage};

/// Le fond sous les pixels transparents, et entre les deux images.
const BACKDROP: [u8; 3] = [128, 128, 128];
/// L'espace entre le Mac et GPUI, en pixels.
const GAP: u32 = 24;
const DEFAULT_THRESHOLD: u8 = 16;
const AMPLIFY: u32 = 4;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next().map(PathBuf::from) else {
        eprintln!("usage : felt-compare <dossier> [seuil 0-255]");
        return ExitCode::from(2);
    };
    let threshold = match args.next().map(|t| t.parse::<u8>()) {
        None => DEFAULT_THRESHOLD,
        Some(Ok(t)) => t,
        Some(Err(_)) => {
            eprintln!("felt-compare : le seuil est un entier de 0 à 255");
            return ExitCode::from(2);
        }
    };
    match run(&dir, threshold) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("felt-compare : {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(dir: &Path, threshold: u8) -> Result<String, String> {
    let mac = scenes(&dir.join("mac"))?;
    let gpui = scenes(&dir.join("gpui"))?;
    if mac.is_empty() && gpui.is_empty() {
        return Err(format!(
            "aucune capture sous {}/mac ni {}/gpui",
            dir.display(),
            dir.display()
        ));
    }
    for sub in ["cote-a-cote", "diff"] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| format!("{sub} : {e}"))?;
    }

    let mut report = String::new();
    let _ = writeln!(
        report,
        "Banc de captures Felt — {}\nSeuil : écart > {threshold}/255 sur un canal (fond des pixels transparents : gris {}).\n",
        dir.display(),
        BACKDROP[0]
    );
    let _ = writeln!(
        report,
        "{:<34} {:>11} {:>11} {:>9} {:>8}",
        "scène", "mac", "gpui", "écart %", "moyen"
    );
    let mut only_mac = Vec::new();
    let mut only_gpui = Vec::new();
    for name in mac.union(&gpui) {
        let left = load(
            &dir.join("mac").join(format!("{name}.png")),
            mac.contains(name),
        )?;
        let right = load(
            &dir.join("gpui").join(format!("{name}.png")),
            gpui.contains(name),
        )?;
        let out = format!("{name}.png");
        save(
            &side_by_side(left.as_ref(), right.as_ref()),
            &dir.join("cote-a-cote").join(&out),
        )?;
        let size = |i: &Option<RgbImage>| {
            i.as_ref().map_or("—".to_string(), |i| {
                format!("{}×{}", i.width(), i.height())
            })
        };
        match (&left, &right) {
            (Some(a), Some(b)) => {
                let (image, stats) = diff(a, b, threshold);
                save(&image, &dir.join("diff").join(&out))?;
                let _ = writeln!(
                    report,
                    "{name:<34} {:>11} {:>11} {:>8.2}% {:>8.1}{}",
                    size(&left),
                    size(&right),
                    stats.percent(),
                    stats.mean(),
                    if a.dimensions() != b.dimensions() {
                        "  (tailles différentes)"
                    } else {
                        ""
                    }
                );
            }
            (Some(_), None) => {
                only_mac.push(name.clone());
                let _ = writeln!(
                    report,
                    "{name:<34} {:>11} {:>11} {:>9} {:>8}",
                    size(&left),
                    "—",
                    "—",
                    "—"
                );
            }
            (None, _) => {
                only_gpui.push(name.clone());
                let _ = writeln!(
                    report,
                    "{name:<34} {:>11} {:>11} {:>9} {:>8}",
                    "—",
                    size(&right),
                    "—",
                    "—"
                );
            }
        }
    }
    if !only_mac.is_empty() {
        let _ = writeln!(
            report,
            "\nSans équivalent GPUI ({}) : {}",
            only_mac.len(),
            only_mac.join(", ")
        );
    }
    if !only_gpui.is_empty() {
        let _ = writeln!(
            report,
            "\nSans équivalent Mac ({}) : {}",
            only_gpui.len(),
            only_gpui.join(", ")
        );
    }
    std::fs::write(dir.join("rapport.txt"), &report).map_err(|e| format!("rapport.txt : {e}"))?;
    Ok(report)
}

/// Les noms de scène (le nom du fichier sans `.png`) d'un dossier.
fn scenes(dir: &Path) -> Result<BTreeSet<String>, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(BTreeSet::new());
    };
    let mut names = BTreeSet::new();
    for entry in entries {
        let path = entry
            .map_err(|e| format!("{} : {e}", dir.display()))?
            .path();
        if path.extension().is_some_and(|e| e == "png") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                names.insert(stem.to_string());
            }
        }
    }
    Ok(names)
}

/// L'image posée sur le fond gris ; `None` si elle n'existe pas de ce côté.
fn load(path: &Path, exists: bool) -> Result<Option<RgbImage>, String> {
    if !exists {
        return Ok(None);
    }
    let rgba = image::open(path)
        .map_err(|e| format!("{} : {e}", path.display()))?
        .to_rgba8();
    Ok(Some(flatten(&rgba)))
}

fn flatten(rgba: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = u32::from(p[3]);
        let mix = |c: u8, b: u8| ((u32::from(c) * a + u32::from(b) * (255 - a) + 127) / 255) as u8;
        Rgb([
            mix(p[0], BACKDROP[0]),
            mix(p[1], BACKDROP[1]),
            mix(p[2], BACKDROP[2]),
        ])
    })
}

fn save(image: &RgbImage, path: &Path) -> Result<(), String> {
    image
        .save(path)
        .map_err(|e| format!("{} : {e}", path.display()))
}

/// Le Mac à gauche, GPUI à droite, alignés en haut ; un côté absent reste gris.
fn side_by_side(left: Option<&RgbImage>, right: Option<&RgbImage>) -> RgbImage {
    let dims = |i: Option<&RgbImage>| i.map_or((0, 0), |i| i.dimensions());
    let (lw, lh) = dims(left);
    let (rw, rh) = dims(right);
    // Un côté absent garde la place de l'autre, pour que l'œil sache où il manque.
    let (lw, rw) = (
        lw.max(if left.is_none() { rw } else { 0 }),
        rw.max(if right.is_none() { lw } else { 0 }),
    );
    let mut out = RgbImage::from_pixel(lw + GAP + rw, lh.max(rh), Rgb(BACKDROP));
    if let Some(l) = left {
        image::imageops::replace(&mut out, l, 0, 0);
    }
    if let Some(r) = right {
        image::imageops::replace(&mut out, r, i64::from(lw + GAP), 0);
    }
    out
}

struct Stats {
    over: u64,
    total: u64,
    sum: u64,
}

impl Stats {
    fn percent(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            100.0 * self.over as f64 / self.total as f64
        }
    }

    fn mean(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.sum as f64 / self.total as f64
        }
    }
}

/// La carte des différences, à la taille de la plus grande des deux images.
fn diff(a: &RgbImage, b: &RgbImage, threshold: u8) -> (RgbImage, Stats) {
    let (w, h) = (a.width().max(b.width()), a.height().max(b.height()));
    let mut stats = Stats {
        over: 0,
        total: 0,
        sum: 0,
    };
    let mut out = RgbImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let pa = (x < a.width() && y < a.height()).then(|| a.get_pixel(x, y).0);
            let pb = (x < b.width() && y < b.height()).then(|| b.get_pixel(x, y).0);
            stats.total += 1;
            let pixel = match (pa, pb) {
                (Some(pa), Some(pb)) => {
                    let d = (0..3).map(|c| pa[c].abs_diff(pb[c])).max().unwrap_or(0);
                    stats.sum += u64::from(d);
                    // Le Mac en gris, au tiers : on se repère sans être gêné.
                    let grey = ((u32::from(pa[0]) * 3 + u32::from(pa[1]) * 6 + u32::from(pa[2]))
                        / 30) as u8;
                    if d > threshold {
                        stats.over += 1;
                        let red = (u32::from(d) * AMPLIFY).clamp(96, 255) as u8;
                        [red, grey / 2, grey / 2]
                    } else {
                        [grey, grey, grey]
                    }
                }
                _ => {
                    stats.over += 1;
                    stats.sum += 255;
                    [255, 0, 255]
                }
            };
            out.put_pixel(x, y, Rgb(pixel));
        }
    }
    (out, stats)
}
