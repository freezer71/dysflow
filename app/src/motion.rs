//! Ce qui glisse dans la vue de lecture : la bande et la pastille d'un mot à
//! l'autre, et le remplissage de la part dite, comme les calques du lecteur
//! Mac (`ReadingUnderlay.swift`).
//!
//! Rien ne tourne tout seul : la vue demande l'heure qu'il est, et une image
//! de plus seulement tant qu'un calque bouge (`Track::moving`).

use std::time::{Duration, Instant};

/// La pastille glisse en 0,16 s, la bande en 0,24 s
/// (`ReadingUnderlay.swift:19-20`).
pub const PILL_GLIDE: Duration = Duration::from_millis(160);
pub const BAND_GLIDE: Duration = Duration::from_millis(240);
/// Le défilement qui suit la lecture (`ReadingTextView.swift:617`).
pub const SCROLL_GLIDE: Duration = Duration::from_millis(200);

/// La marge entre le point de la voix et le bout du remplissage
/// (`ReadingTextView.pillPadding.width`).
const WIPE_LEAD: f32 = 5.0;

/// La courbe des glissements du Mac : cubic-bezier(0.2, 0.8, 0.2, 1)
/// (`ReadingUnderlay.swift:89`). `t` est borné à 0…1.
pub fn felt_ease(t: f32) -> f32 {
    cubic_bezier((0.2, 0.8, 0.2, 1.0), t)
}

/// Une courbe `cubic-bezier(x1, y1, x2, y2)` de Core Animation
/// (`CAMediaTimingFunction(controlPoints:)`), de (0, 0) à (1, 1). `t` est
/// borné à 0…1.
pub fn cubic_bezier((x1, y1, x2, y2): (f32, f32, f32, f32), t: f32) -> f32 {
    if t.is_nan() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    // Une coordonnée de la courbe de Bézier de (0, 0) à (1, 1).
    let bezier = |s: f32, p1: f32, p2: f32| {
        let r = 1.0 - s;
        3.0 * r * r * s * p1 + 3.0 * r * s * s * p2 + s * s * s
    };
    // x(s) croît sur 0…1 : on cherche par bisection le `s` où x(s) = t.
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if bezier(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier((lo + hi) / 2.0, y1, y2)
}

/// Un rectangle, en pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// De `a` (à 0) à `b` (à 1).
    pub fn lerp(a: Rect, b: Rect, t: f32) -> Rect {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Rect {
            x: mix(a.x, b.x),
            y: mix(a.y, b.y),
            w: mix(a.w, b.w),
            h: mix(a.h, b.h),
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn mid_y(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// Loin (une autre page, un saut) : plus de trois hauteurs entre les deux
/// milieux. On pose alors sans traverser l'écran (`ReadingTextView.swift:308-311`).
pub fn is_far(from: Rect, to: Rect) -> bool {
    (from.mid_y() - to.mid_y()).abs() > 3.0 * from.h.max(to.h)
}

/// Un calque qui glisse vers sa cible, ou s'y pose.
#[derive(Debug, Clone, Default)]
pub struct Track {
    to: Option<Rect>,
    /// Le départ de la glissade en cours, s'il y en a une.
    glide: Option<Glide>,
}

#[derive(Debug, Clone, Copy)]
struct Glide {
    from: Rect,
    start: Instant,
    duration: Duration,
}

impl Track {
    /// Une nouvelle cible. Une cible égale ne fait rien ; `None` cache le
    /// calque. On glisse depuis la position courante si `animate`, si le
    /// calque était visible et si la cible n'est pas loin ; sinon on pose.
    pub fn set(&mut self, to: Option<Rect>, animate: bool, now: Instant, duration: Duration) {
        if to == self.to {
            return;
        }
        let from = self.at(now);
        self.to = to;
        self.glide = match (from, to) {
            (Some(from), Some(to)) if animate && !duration.is_zero() && !is_far(from, to) => {
                Some(Glide {
                    from,
                    start: now,
                    duration,
                })
            }
            _ => None,
        };
    }

    /// Pose le calque sur sa cible, sans finir la glissade.
    pub fn rest(&mut self) {
        self.glide = None;
    }

    /// Où est le calque à `now` ; `None`, caché.
    pub fn at(&self, now: Instant) -> Option<Rect> {
        let to = self.to?;
        let Some(glide) = self.glide else {
            return Some(to);
        };
        let t =
            now.saturating_duration_since(glide.start).as_secs_f32() / glide.duration.as_secs_f32();
        if t >= 1.0 {
            return Some(to);
        }
        Some(Rect::lerp(glide.from, to, felt_ease(t)))
    }

    /// Vrai tant que le calque n'est pas arrivé.
    pub fn moving(&self, now: Instant) -> bool {
        self.to.is_some()
            && self
                .glide
                .is_some_and(|g| now.saturating_duration_since(g.start) < g.duration)
    }

    pub fn target(&self) -> Option<Rect> {
        self.to
    }
}

/// Le remplissage de la part dite, sur la pastille `pill` : du bord gauche de
/// la pastille jusqu'au point de la voix dans le mot (de `word_x` sur
/// `word_w`), plus 5 (`ReadingTextView.swift:315,395`,
/// `ReadingUnderlay.swift:64-74`). Les coins (haut gauche, haut droit, bas
/// droit, bas gauche) imitent le rognage par la pastille arrondie de rayon
/// `radius`. Rien de rempli : `None`.
pub fn wipe_rect(
    pill: Rect,
    word_x: f32,
    word_w: f32,
    progress: f32,
    radius: f32,
) -> Option<(Rect, [f32; 4])> {
    let progress = if progress.is_nan() {
        0.0
    } else {
        progress.clamp(0.0, 1.0)
    };
    let point = word_x + word_w * progress + WIPE_LEAD;
    let w = (point - pill.x).max(0.0).min(pill.w);
    // `progress` borné, `w` n'est jamais NaN.
    if w <= 0.0 {
        return None;
    }
    let wipe = Rect { w, ..pill };
    let right = (radius - (pill.right() - wipe.right())).clamp(0.0, radius);
    Some((wipe, [radius, right, right, radius]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn felt_ease_is_the_mac_curve() {
        assert_eq!(felt_ease(0.0), 0.0);
        assert!((felt_ease(1.0) - 1.0).abs() < 1e-6);
        for (t, y) in [(0.1, 0.3967), (0.25, 0.7673), (0.5, 0.9461), (0.75, 0.9911)] {
            assert!((felt_ease(t) - y).abs() < 1e-3, "{t}");
        }
        let ys: Vec<f32> = (0..=100).map(|i| felt_ease(i as f32 / 100.0)).collect();
        assert!(ys.windows(2).all(|w| w[1] >= w[0]));
        // Hors de 0…1, borné.
        assert_eq!(felt_ease(-1.0), 0.0);
        assert_eq!(felt_ease(f32::NAN), 0.0);
        assert_eq!(felt_ease(2.0), 1.0);
    }

    const A: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 40.0,
        h: 30.0,
    };
    const B: Rect = Rect {
        x: 100.0,
        y: 0.0,
        w: 40.0,
        h: 30.0,
    };

    #[test]
    fn track_glides_then_rests() {
        let t0 = Instant::now();
        let mut track = Track::default();
        track.set(Some(A), true, t0, PILL_GLIDE);
        track.set(Some(B), true, t0, PILL_GLIDE);
        assert_eq!(track.target(), Some(B));
        assert_eq!(track.at(t0), Some(A));
        let half = t0 + Duration::from_millis(80);
        assert!(track.moving(half));
        let x = track.at(half).unwrap().x;
        assert!((x - 100.0 * felt_ease(0.5)).abs() < 0.5, "{x}");
        let end = t0 + PILL_GLIDE;
        assert_eq!(track.at(end), Some(B));
        assert!(!track.moving(end));
        // Une cible égale ne relance rien.
        track.set(Some(B), true, end, PILL_GLIDE);
        assert!(!track.moving(end));
        // `None` cache le calque.
        track.set(None, true, end, PILL_GLIDE);
        assert_eq!(track.at(end), None);
        assert!(!track.moving(end));
    }

    #[test]
    fn far_or_first_or_still_never_glides() {
        let t0 = Instant::now();
        // Premier set : posé.
        let mut track = Track::default();
        track.set(Some(B), true, t0, PILL_GLIDE);
        assert!(!track.moving(t0));
        assert_eq!(track.at(t0), Some(B));
        // Loin : Δy de 200 pour h = 30, posé.
        let far = Rect { y: 200.0, ..B };
        assert!(is_far(B, far));
        track.set(Some(far), true, t0, PILL_GLIDE);
        assert!(!track.moving(t0));
        assert_eq!(track.at(t0), Some(far));
        // `animate` faux : posé.
        track.set(Some(A), false, t0, PILL_GLIDE);
        assert!(!track.moving(t0));
        assert_eq!(track.at(t0), Some(A));
        // Après un `None`, le calque réapparaît posé.
        track.set(None, true, t0, PILL_GLIDE);
        track.set(Some(B), true, t0, PILL_GLIDE);
        assert!(!track.moving(t0));
        // `rest` pose une glissade en cours.
        track.set(Some(A), true, t0, PILL_GLIDE);
        assert!(track.moving(t0));
        track.rest();
        assert!(!track.moving(t0));
        assert_eq!(track.at(t0), Some(A));
    }

    #[test]
    fn wipe_follows_the_voice_and_rounds_at_the_end() {
        let pill = Rect {
            x: 95.0,
            y: 0.0,
            w: 50.0,
            h: 36.0,
        }; // mot de 100 à 140
        let (r, c) = wipe_rect(pill, 100.0, 40.0, 0.5, 9.0).unwrap();
        assert_eq!(r.w, 30.0); // 100 + 20 + 5 − 95
        assert_eq!(c, [9.0, 0.0, 0.0, 9.0]);
        let (r, c) = wipe_rect(pill, 100.0, 40.0, 1.0, 9.0).unwrap();
        assert_eq!(r.w, 50.0);
        assert_eq!(c, [9.0, 9.0, 9.0, 9.0]);
        assert!(wipe_rect(pill, 100.0, 40.0, f32::NAN, 9.0).is_some()); // NaN vaut 0 : la marge de 5
                                                                        // Le point de la voix avant la pastille : rien de rempli.
        assert!(wipe_rect(pill, 80.0, 40.0, 0.0, 9.0).is_none());
    }
}
