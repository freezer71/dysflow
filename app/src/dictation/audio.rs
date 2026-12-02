//! Le son du micro, prêt pour le moteur et pour les barres de la pilule :
//! ramené à 16 kHz mono (`Downsampler`), puis résumé en 8 bandes de
//! fréquence (`Spectrum`). Rien ici n'ouvre le micro : le son entre par
//! des tableaux de flottants.

use std::f32::consts::PI;

/// La fréquence d'échantillonnage que le moteur attend.
pub const RATE: u32 = 16_000;

/// Les coefficients du filtre passe-bas (sinus fenêtré de Blackman).
const TAPS: usize = 63;
/// La coupure du filtre, en Hz : sous le Nyquist de 16 kHz (8 kHz).
const CUTOFF_HZ: f32 = 7_000.0;

/// Ramène le son du micro (n'importe quelle fréquence, n'importe quel nombre
/// de canaux, intercalés) à 16 kHz mono. L'état passe d'un `push` à l'autre :
/// découper le son en morceaux de toute taille donne le même signal.
pub struct Downsampler {
    channels: usize,
    /// Les échantillons d'un cadre commencé, quand un morceau coupe un cadre.
    partial: Vec<f32>,
    /// `None` à 16 kHz : la moyenne des canaux suffit.
    resampler: Option<Resampler>,
}

/// Le filtre passe-bas, puis la lecture à pas fractionnaire.
struct Resampler {
    coefficients: [f32; TAPS],
    /// Les `TAPS - 1` derniers échantillons mono entrés (la queue du filtre).
    tail: Vec<f32>,
    /// Le signal filtré, pas encore lu entièrement.
    filtered: Vec<f32>,
    /// La position de lecture dans `filtered`, en échantillons.
    phase: f64,
    /// Échantillons d'entrée par échantillon de sortie.
    step: f64,
    /// Les échantillons filtrés qui précèdent encore le centre du filtre sur
    /// le premier échantillon d'entrée : il n'y a là que l'oscillation du
    /// filtre sur du silence supposé, on les remplace par du silence.
    warmup: usize,
}

impl Resampler {
    fn new(input_rate: u32) -> Self {
        Self {
            coefficients: low_pass(CUTOFF_HZ / input_rate as f32),
            tail: vec![0.0; TAPS - 1],
            filtered: Vec::new(),
            phase: 0.0,
            step: input_rate as f64 / RATE as f64,
            warmup: (TAPS - 1) / 2,
        }
    }

    fn push(&mut self, mono: &[f32], out: &mut Vec<f32>) {
        if mono.is_empty() {
            return;
        }
        let mut extended = std::mem::take(&mut self.tail);
        extended.extend_from_slice(mono);
        for window in extended.windows(TAPS) {
            let sample: f32 = window
                .iter()
                .zip(&self.coefficients)
                .map(|(x, c)| x * c)
                .sum();
            if self.warmup > 0 {
                self.warmup -= 1;
                self.filtered.push(0.0);
            } else {
                self.filtered.push(sample);
            }
        }
        self.tail = extended.split_off(extended.len() - (TAPS - 1));

        // L'interpolation linéaire entre deux échantillons filtrés voisins.
        loop {
            let index = self.phase as usize;
            if index + 1 >= self.filtered.len() {
                break;
            }
            let fraction = (self.phase - index as f64) as f32;
            let (a, b) = (self.filtered[index], self.filtered[index + 1]);
            out.push(a + (b - a) * fraction);
            self.phase += self.step;
        }
        let consumed = (self.phase as usize).min(self.filtered.len());
        self.filtered.drain(..consumed);
        self.phase -= consumed as f64;
    }
}

/// Les coefficients d'un passe-bas RIF : sinus cardinal fenêtré (Blackman),
/// `cutoff` en fraction de la fréquence d'échantillonnage, gain 1 en continu.
fn low_pass(cutoff: f32) -> [f32; TAPS] {
    let middle = (TAPS - 1) as f32 / 2.0;
    let mut h = [0.0f32; TAPS];
    for (n, value) in h.iter_mut().enumerate() {
        let x = n as f32 - middle;
        let sinc = if x == 0.0 {
            2.0 * cutoff
        } else {
            (2.0 * PI * cutoff * x).sin() / (PI * x)
        };
        let t = n as f32 / (TAPS - 1) as f32;
        let blackman = 0.42 - 0.5 * (2.0 * PI * t).cos() + 0.08 * (4.0 * PI * t).cos();
        *value = sinc * blackman;
    }
    let sum: f32 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= sum);
    h
}

impl Downsampler {
    pub fn new(input_rate: u32, channels: u16) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            partial: Vec::new(),
            resampler: (input_rate != RATE).then(|| Resampler::new(input_rate)),
        }
    }

    /// Le son intercalé du micro, rendu à 16 kHz mono.
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32> {
        let mut frames = std::mem::take(&mut self.partial);
        frames.extend_from_slice(interleaved);
        let whole = frames.len() / self.channels * self.channels;
        self.partial = frames.split_off(whole);
        let mono: Vec<f32> = frames
            .chunks_exact(self.channels)
            .map(|frame| frame.iter().sum::<f32>() / self.channels as f32)
            .collect();
        match &mut self.resampler {
            None => mono,
            Some(resampler) => {
                let mut out = Vec::new();
                resampler.push(&mono, &mut out);
                out
            }
        }
    }
}

/// Le nombre de bandes dessinées par la pilule.
pub const BANDS: usize = 8;

/// La taille d'une tranche, en échantillons à 16 kHz.
const SIZE: usize = 512;
/// Le pas entre deux tranches : 40 tranches par seconde.
const HOP: usize = (RATE / 40) as usize;
/// L'étendue affichée sous la crête, en dB.
const RANGE: f32 = 42.0;
/// En dessous, c'est le silence de la pièce : la crête n'y descend pas.
const QUIETEST_PEAK: f32 = -62.0;
/// La crête qui redescend, en dB par tranche.
const PEAK_FALL: f32 = 0.25;

/// Le spectre de la voix, tranche par tranche : l'énergie de `BANDS` bandes
/// de 90 Hz à 7 kHz en échelle logarithmique, entre 0 et 1. Le gain suit la
/// voix : la crête récente fixe le haut de l'échelle (elle monte d'un coup et
/// redescend doucement), si bien qu'un micro discret dessine autant qu'un fort.
pub struct Spectrum {
    pending: Vec<f32>,
    window: Vec<f32>,
    /// Les cosinus et sinus de la FFT, pour `k` de 0 à `SIZE / 2`.
    twiddles: Vec<(f32, f32)>,
    edges: [usize; BANDS + 1],
    real: Vec<f32>,
    imaginary: Vec<f32>,
    peak: f32,
}

impl Spectrum {
    pub fn new() -> Self {
        let window = (0..SIZE)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / SIZE as f32).cos())
            .collect();
        let twiddles = (0..SIZE / 2)
            .map(|k| {
                let angle = -2.0 * PI * k as f32 / SIZE as f32;
                (angle.cos(), angle.sin())
            })
            .collect();
        Self {
            pending: Vec::new(),
            window,
            twiddles,
            edges: band_edges(),
            real: vec![0.0; SIZE],
            imaginary: vec![0.0; SIZE],
            peak: -60.0,
        }
    }

    /// Ajoute des échantillons à 16 kHz mono ; rend les bandes de la dernière
    /// tranche qu'ils ont complétée, ou `None` s'ils n'en ont complété aucune.
    pub fn push(&mut self, mono16k: &[f32]) -> Option<[f32; BANDS]> {
        self.pending.extend_from_slice(mono16k);
        let mut last = None;
        while self.pending.len() >= SIZE {
            last = Some(self.column());
            self.pending.drain(..HOP);
        }
        // Le retard ne s'accumule jamais : au plus une tranche en attente.
        if self.pending.len() > SIZE * 2 {
            self.pending.drain(..self.pending.len() - SIZE);
        }
        last
    }

    /// Les bandes de la tranche qui commence en tête de `pending`.
    fn column(&mut self) -> [f32; BANDS] {
        for n in 0..SIZE {
            self.real[n] = self.pending[n] * self.window[n];
            self.imaginary[n] = 0.0;
        }
        fft(&mut self.real, &mut self.imaginary, &self.twiddles);

        // L'énergie moyenne de chaque bande, en dB. Même échelle que le
        // Swift (vDSP rend une FFT réelle doublée, d'où le facteur 4).
        let scale = 4.0 / (SIZE * SIZE) as f32;
        let mut decibels = [0.0f32; BANDS];
        for (b, db) in decibels.iter_mut().enumerate() {
            let (lo, hi) = (self.edges[b], self.edges[b].max(self.edges[b + 1] - 1) + 1);
            let sum: f32 = (lo..hi)
                .map(|k| self.real[k] * self.real[k] + self.imaginary[k] * self.imaginary[k])
                .sum();
            let mean = sum / (hi - lo) as f32 * scale;
            *db = 10.0 * mean.max(1e-12).log10();
        }
        let loudest = decibels.iter().copied().fold(-120.0, f32::max);
        self.peak = QUIETEST_PEAK.max(if loudest > self.peak {
            loudest
        } else {
            self.peak - PEAK_FALL
        });
        decibels.map(|db| normalized(db, self.peak))
    }
}

impl Default for Spectrum {
    fn default() -> Self {
        Self::new()
    }
}

/// Les limites des bandes, en indices de raies de la FFT : de 90 Hz à 7 kHz
/// (au plus 95 % du Nyquist), en progression géométrique.
fn band_edges() -> [usize; BANDS + 1] {
    let bin_width = RATE as f64 / SIZE as f64;
    let (low, high) = (90.0f64, 7_000.0f64);
    let top = high.min(RATE as f64 / 2.0 * 0.95);
    let mut edges = [0; BANDS + 1];
    for (i, edge) in edges.iter_mut().enumerate() {
        let f = low * (top / low).powf(i as f64 / BANDS as f64);
        *edge = ((f / bin_width).round() as usize).clamp(1, SIZE / 2 - 1);
    }
    edges
}

/// 0 à 1, sous la crête ; la courbe adoucit le bas pour que le souffle reste
/// discret et que la voix ressorte.
fn normalized(decibels: f32, peak: f32) -> f32 {
    let x = ((decibels - (peak - RANGE)) / RANGE).clamp(0.0, 1.0);
    x * x
}

/// FFT radix-2 itérative sur place (`SIZE` points, temps vers fréquence).
fn fft(real: &mut [f32], imaginary: &mut [f32], twiddles: &[(f32, f32)]) {
    let n = real.len();
    // Le tri par inversion de bits.
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            real.swap(i, j);
            imaginary.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let stride = n / len;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (cos, sin) = twiddles[k * stride];
                let (a, b) = (start + k, start + k + len / 2);
                let tr = real[b] * cos - imaginary[b] * sin;
                let ti = real[b] * sin + imaginary[b] * cos;
                real[b] = real[a] - tr;
                imaginary[b] = imaginary[a] - ti;
                real[a] += tr;
                imaginary[a] += ti;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un sinus d'amplitude 0,5, canaux intercalés (le même sur chacun).
    fn sine(rate: u32, hz: f32, seconds: f32, channels: u16) -> Vec<f32> {
        let frames = (rate as f32 * seconds).round() as usize;
        let mut out = Vec::with_capacity(frames * channels as usize);
        for n in 0..frames {
            let v = 0.5 * (2.0 * std::f32::consts::PI * hz * n as f32 / rate as f32).sin();
            out.extend(std::iter::repeat_n(v, channels as usize));
        }
        out
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Les passages par zéro (changements de signe).
    fn crossings(x: &[f32]) -> usize {
        x.windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count()
    }

    #[test]
    fn stereo_48k_becomes_16k_mono_at_the_same_pitch() {
        let out = Downsampler::new(48_000, 2).push(&sine(48_000, 1_000.0, 1.0, 2));
        assert!((out.len() as i64 - 16_000).abs() <= 2);
        assert!((crossings(&out) as i64 - 2_000).abs() <= 4);
    }

    #[test]
    fn a_44100_input_keeps_its_duration() {
        let out = Downsampler::new(44_100, 1).push(&sine(44_100, 440.0, 2.0, 1));
        assert!((out.len() as i64 - 32_000).abs() <= 2);
    }

    #[test]
    fn what_16k_cannot_hold_is_filtered_out() {
        let out = Downsampler::new(48_000, 1).push(&sine(48_000, 12_000.0, 1.0, 1));
        assert!(20.0 * (rms(&out[200..]) / rms(&sine(16_000, 1.0, 1.0, 1))).log10() < -30.0);
    }

    #[test]
    fn chunks_of_any_size_give_the_same_signal() {
        let input = sine(48_000, 700.0, 0.5, 2);
        let whole = Downsampler::new(48_000, 2).push(&input);
        let mut d = Downsampler::new(48_000, 2);
        let pieces: Vec<f32> = input.chunks(14).flat_map(|c| d.push(c)).collect();
        assert_eq!(whole.len(), pieces.len());
        assert!(whole.iter().zip(&pieces).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn a_16k_mono_input_passes_through() {
        let input = sine(16_000, 300.0, 0.1, 1);
        assert_eq!(Downsampler::new(16_000, 1).push(&input), input);
    }

    #[test]
    fn a_low_voice_fills_the_low_bands_and_silence_none() {
        let mut s = Spectrum::new();
        let low = s.push(&sine(16_000, 150.0, 0.5, 1)).unwrap();
        assert!(low[0] > 0.8 && low[BANDS - 1] < 0.2);
        let mut quiet = Spectrum::new();
        assert!(
            quiet
                .push(&vec![0.0; 8_000])
                .unwrap()
                .iter()
                .all(|v| *v < 0.05)
        );
    }
}
