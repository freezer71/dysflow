# La dictée dans l'app GPUI, lot 2 : moteur, micro et pilule — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Sous Linux et Windows, `dysflow-app --dicter` (ou « Dicter » dans le
menu de l'icône) ouvre la pilule, le micro écoute, Parakeet v3 int8 écrit le
texte dans la pilule ; le second appui finit, et le texte part au
presse-papiers (X11, Windows) ou reste dans la pilule avec « Copier »
(Wayland). Rien n'est encore collé dans l'app cible, et Échap n'annule pas
encore (la croix et `--dicter-annuler` le font) : ce sont les couches de
saisie et de raccourci, au lot suivant.

**Architecture:** Un module `app/src/dictation/` en couches testables : le
rééchantillonnage et le spectre (purs), le micro (trait + `cpal`), le moteur
(trait + `dysflow::stt` avec un `Holder` gardé d'une dictée à l'autre), la
machine d'états de la dictée (pure, reprise de `DictationController.swift`),
la vue de la pilule (GPUI, § 17 de la spec Mac) et le contrôleur GPUI qui les
relie à `DictationRequests` (lot précédent). La feature `dictation` de l'app
fait entrer `stt-sherpa` ; le paquet la construit avec les `--config` de
sherpa-onnx.

**Tech Stack:** Rust, GPUI `gpui-pre =0.3.14`, gpui-component 0.11,
`cpal =0.15.3` (déjà dans le graphe par rodio), `sherpa-onnx` (feature
`stt-sherpa` du cœur), `windows-sys =0.61.2`, `raw-window-handle =0.6.2`.

**Spec:** `docs/superpowers/specs/2026-11-28-dictee-linux-windows-design.md`
(et, pour la pilule, `docs/superpowers/specs/2026-11-27-felt-mac-fenetre.md`
§ 17).

## Global Constraints

- Branche `feat/dictee-moteur`, partie de `feat/moteurs-modeles` (`343d4af`).
- Tout en Rust ; l'interface ne bloque jamais ; tout au clavier ; chaînes par `tr!` ; contrastes WCAG ; style Felt.
- Tests sans fenêtre visible, sans son, sans focus, **sans micro** (audio fixé en entrée, ou doublures), sans raccourci global réel, sans téléchargement. Les couches système se testent derrière des traits avec doublures.
- Aucun test ne lance `dysflow-app` ; aucun agent ne le lance (`cargo run` interdit).
- `ORT_DISABLE_TELEMETRY=1` partout où ORT se charge.
- Une seule copie d'ONNX Runtime ≥ 1.31 pour `ort` et `sherpa-onnx` dans le même binaire.
- Le paquet Linux garde son plancher glibc 2.39 (`scripts/glibc-max.py`, `GLIBC_MAX`) ; ne jamais le relever.
- La voix ne quitte jamais la machine.
- Le contenu du presse-papiers de l'utilisateur n'est écrit qu'après une dictée finie et non vide, jamais pendant.
- La pilule ne prend jamais le clavier (`focus: false`) ; le texte n'est jamais collé dans la pilule.
- Le Mac ne change pas : sa dictée Swift reste ; la feature `dictation` n'est jamais construite sur Mac par le paquet.
- Clippy sans avertissement (`-D warnings`) sous Linux et Windows : le code `cfg(windows)` se vérifie par le crate de contrôle `fondcheck` (scratchpad, fichiers inclus par `#[path]`), comme au lot précédent.
- `CARGO_BUILD_JOBS=4`, une seule compilation lourde à la fois. rustfmt seulement par fichier, avec `--config skip_children=true`.
- Commits en français, terminés par `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Textes exacts (fr / en), repris du Mac, « ⌘V » devenu « Ctrl+V » :
  - « Parlez, le texte s'écrit ici. » / « Speak, and the text appears here. »
  - « Installation de la langue… 42 % » / « Installing the language… 42% »
  - « Texte copié : Ctrl+V pour le coller » / « Text copied: press Ctrl+V to paste »
  - « Dysflow n'a pas accès au micro : autorisez-le pour dicter » / « Dysflow can't access the microphone: allow it to dictate »
  - « Aucun micro branché » / « No microphone connected »
  - « La dictée n'a pas pu démarrer : <raison> » / « Dictation couldn't start: <reason> »
  - « Copier » / « Copy » ; « Annuler la dictée » / « Cancel dictation » (nom accessible de la croix)

## Review Focus

1. **Le micro rend 44,1 ou 48 kHz, en stéréo** (le cas courant, jamais 16 kHz mono) : le texte doit rester juste ; une découpe en morceaux de toutes tailles doit donner le même signal (T3).
2. **Un second appui arrive pendant le chargement du modèle ou le téléchargement** : la dictée s'annule proprement, sans texte collé ni micro resté ouvert (T6, T8).
3. **Une dictée finie vide** (rien dit, ou que du silence) : le presse-papiers n'est pas touché, la pilule part sans message (T6).
4. **Un ordre de dictée arrive pendant que GPUI démarre encore** (lancement à la connexion, `--dicter` sans instance) : il s'exécute, et la seconde instance ne dit pas « occupé » (T1).
5. **Le micro choisi est débranché** : la dictée retombe sur le micro du système plutôt que d'échouer ; sans aucun micro, « Aucun micro branché » (T4).

---

### Task 1: L'ordre accepté n'est plus « occupé » (Ruling 35)

Aujourd'hui (`app/src/lib.rs`, fermeture passée à `primary.serve`), un ordre
déposé dans le canal mais pas encore traité après `ANSWER_WAIT` (2 s) rend
« Dysflow est occupé », alors qu'il s'exécutera. Il doit rendre `Answer::Ok` :
l'ordre est accepté et sera exécuté. Seul un canal fermé (l'app quitte)
refuse.

**Files:**
- Modify: `app/src/shell.rs` (nouvelle fonction `relay`)
- Modify: `app/src/lib.rs:296-305` (la fermeture appelle `relay`)
- Test: `app/tests/background.rs`

**Interfaces:**
- Produces: `pub fn relay(order: Order, inputs: &async_channel::Sender<ShellInput>, wait: Duration) -> Answer` dans `app/src/shell.rs`.

- [ ] **Step 1: Write the failing tests** (`app/tests/background.rs`)

```rust
#[test]
fn an_order_nobody_has_handled_yet_is_accepted() {
    let (inputs, _received) = async_channel::unbounded();
    let started = Instant::now();
    assert_eq!(relay(Order::Show, &inputs, Duration::from_millis(50)), Answer::Ok);
    assert!(started.elapsed() >= Duration::from_millis(50));
}

#[test]
fn an_order_handled_in_time_returns_its_answer() {
    let (inputs, received) = async_channel::unbounded::<ShellInput>();
    std::thread::spawn(move || {
        if let Ok(ShellInput::Order(_, reply)) = received.recv_blocking() {
            let _ = reply.send(Answer::Unavailable);
        }
    });
    assert_eq!(relay(Order::Dictate, &inputs, Duration::from_secs(2)), Answer::Unavailable);
}

#[test]
fn an_order_to_a_quitting_app_is_refused() {
    let (inputs, received) = async_channel::unbounded::<ShellInput>();
    drop(received);
    assert_eq!(
        relay(Order::Show, &inputs, Duration::from_millis(50)),
        Answer::Error("Dysflow est en train de quitter : relancez dans un instant".into())
    );
}
```

(La langue des tests est le français, comme dans les autres tests du fichier ;
en anglais : « Dysflow is quitting: launch it again in a moment ».)

- [ ] **Step 2: Run them, expect FAIL** — `cargo test -p dysflow-app --test background relay` → `relay` introuvable.
- [ ] **Step 3: Implement `relay`** ; la fermeture de `lib.rs` devient `move |order| shell::relay(order, &inputs, ANSWER_WAIT)`. Supprimer le texte « Dysflow est occupé ». Mettre à jour le commentaire de `run` (« attend `ANSWER_WAIT` au plus ; au-delà, l'ordre est accepté et s'exécutera »).
- [ ] **Step 4: Run** `cargo test -p dysflow-app` → PASS.
- [ ] **Step 5: Commit** `fix(app): un ordre accepté pendant le démarrage n'est plus « occupé » (Ruling 35)`.

---

### Task 2: La feature `dictation` et le paquet

**Files:**
- Modify: `app/Cargo.toml` (feature `dictation = ["dysflow/stt-sherpa"]`)
- Modify: `scripts/package.sh:100-112` (l'app reçoit `dictation` et les `--config` de sherpa quand `stt-sherpa` est dans `FEATURES`)
- Modify: `app/src/settings/models.rs:387-389` (`dictation_frozen`)
- Modify: `src/models.rs:769-771` (commentaire seulement, voir Step 3)
- Modify: `.github/workflows/*` qui construisent `dysflow-app` sous Linux et Windows : y ajouter la même construction (lire les fichiers ; ne rien pousser)
- Test: `app/src/settings/models.rs` (tests du module)

**Interfaces:**
- Produces: `cfg(feature = "dictation")` dans l'app ; `pub fn dictation_frozen(system: System) -> bool` vaut `system == System::Other && !cfg!(feature = "dictation")`.

- [ ] **Step 1: Test** dans les tests de `models.rs` de l'app :

```rust
#[test]
fn the_dictation_table_is_frozen_only_without_the_dictation_engine() {
    assert_eq!(dictation_frozen(System::Other), !cfg!(feature = "dictation"));
}
```

- [ ] **Step 2: Run** `cargo test -p dysflow-app the_dictation_table` → FAIL (vaut `true`).
- [ ] **Step 3: Implement.** `package.sh` : `case ",$FEATURES," in *,stt-sherpa,*) APP_FEATURES="${APP_FEATURES:+$APP_FEATURES,}dictation" ;; esac`, et la construction de l'app reçoit `"$@"` (les `--config` de sherpa) dans ce cas seulement ; mettre à jour le commentaire « Sans "$@"… l'app ne lie pas la dictée ». Le livrable reste avec **une** copie de `onnxruntime` (celle de sherpa, déjà jointe). `Runtime::loadable` ne change pas : l'app GPUI passe `app_mlx = false` (`src/reader/mod.rs:134`), donc `!app_mlx && cfg!(feature = "stt-sherpa")` charge déjà Parakeet sous Linux et Windows ; corriger seulement le commentaire (« L'app Swift n'embarque pas ONNX Runtime ; l'app GPUI le fait avec la feature `dictation` »).
- [ ] **Step 4: Verify.** Sur le Mac : `cargo test -p dysflow-app` → PASS. Sur `linux.me` (`~/Workspace/dysflow`, branche amenée comme au lot précédent) : `. scripts/sherpa-onnx.sh && sherpa_fetch`, puis `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --features dictation --config "$SHERPA_CONFIG_SEARCH" --config "$SHERPA_CONFIG_LIB"` → PASS, et `ldd target/debug/deps/dysflow_app-*` ne montre qu'une `libonnxruntime`. Le plancher glibc n'est pas vérifiable sur `linux.me` (glibc 2.44) : la CI Ubuntu 24.04 le vérifiera ; le dire dans le rapport.
- [ ] **Step 5: Commit** `build(app): la feature dictation fait entrer sherpa-onnx dans l'app de bureau`.

---

### Task 3: Le son du micro : 16 kHz mono, et le spectre des barres

**Files:**
- Create: `app/src/dictation/mod.rs` (l'actuel `app/src/dictation.rs` y devient `requests.rs`, réexporté : `pub use requests::{DictationRequest, DictationRequests};`)
- Create: `app/src/dictation/audio.rs`
- Test: tests du module `audio.rs`

**Interfaces:**
- Produces:
  - `pub const RATE: u32 = 16_000;`
  - `pub struct Downsampler` : `pub fn new(input_rate: u32, channels: u16) -> Self`, `pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32>` (16 kHz mono).
  - `pub struct Spectrum` : `pub fn new() -> Self`, `pub fn push(&mut self, mono16k: &[f32]) -> Option<[f32; BANDS]>` (la dernière tranche complétée, valeurs 0…1), `pub const BANDS: usize = 8;`.

Le rééchantillonnage : moyenne des canaux, puis, si `input_rate != 16 000`, un
filtre passe-bas RIF à sinus fenêtré (Blackman, 63 coefficients, coupure
7 000 Hz) et une lecture à pas fractionnaire `input_rate / 16 000` par
interpolation linéaire ; l'état (queue du filtre, phase) passe d'un `push` à
l'autre. À 16 kHz : la moyenne des canaux seulement.

Le spectre : port de `macos/Sources/Dictation/SpectrumAnalyzer`
(`Spectrum.swift`) sur le signal à 16 kHz : tranches de 512 échantillons
(fenêtre de Hann), 40 tranches/s (pas de 400), bandes logarithmiques de 90 Hz
à 7 kHz (`bandEdges`), crête qui monte d'un coup et redescend doucement,
étendue 42 dB, crête plancher −62 dB (mêmes constantes que le Swift). Une FFT
radix-2 itérative écrite dans le module (aucune nouvelle dépendance).

- [ ] **Step 1: Tests**

```rust
fn sine(rate: u32, hz: f32, seconds: f32, channels: u16) -> Vec<f32> { /* intercalé, amplitude 0,5 */ }
fn rms(x: &[f32]) -> f32 { /* … */ }
fn crossings(x: &[f32]) -> usize { /* passages par zéro */ }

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
    assert!(quiet.push(&vec![0.0; 8_000]).unwrap().iter().all(|v| *v < 0.05));
}
```

- [ ] **Step 2: Run** `cargo test -p dysflow-app dictation::audio` → FAIL.
- [ ] **Step 3: Implement** (le déplacement `dictation.rs` → `dictation/requests.rs` dans un commit à part, sans changement de code, pour garder l'historique).
- [ ] **Step 4: Run** `cargo test -p dysflow-app` → PASS.
- [ ] **Step 5: Commit** `feat(app): le son du micro ramené à 16 kHz mono, et son spectre`.

---

### Task 4: Le micro

**Files:**
- Modify: `app/Cargo.toml` (`cpal = "=0.15.3"` en dépendance Linux et Windows seulement : `[target.'cfg(any(target_os = "linux", windows))'.dependencies]`)
- Create: `app/src/dictation/mic.rs`
- Test: tests du module

**Interfaces:**
- Produces:
  - `pub trait Microphone: Send + Sync { fn open(&self, device: &str, sink: Box<dyn FnMut(&[f32]) + Send>) -> Result<Box<dyn Capture>, MicError>; fn devices(&self) -> Vec<String>; }` — `sink` reçoit du **16 kHz mono** (le `Downsampler` est dans l'implémentation) ; `device` vide : celui du système.
  - `pub trait Capture: Send {}` — l'écoute s'arrête quand la `Box` est lâchée.
  - `pub enum MicError { Denied, NoDevice, Failed(String) }` avec `pub fn message(&self) -> String` (les trois textes des Global Constraints).
  - `pub fn choose_device(wanted: &str, available: &[String]) -> Option<String>` : `wanted` s'il est branché, sinon `None` (le système).
  - `pub struct SystemMicrophone;` (`cpal`, Linux et Windows) ; ailleurs, `SystemMicrophone::open` rend `MicError::NoDevice`.

Sous Windows, un refus dans « Confidentialité › Micro » arrive de WASAPI comme
une erreur `E_ACCESSDENIED` (`0x80070005`) dans le texte de l'erreur `cpal` :
`MicError::Denied`. Un `open` qui échoue sur le micro choisi réessaie une fois
celui du système avant de rendre l'erreur.

- [ ] **Step 1: Tests**

```rust
#[test]
fn a_chosen_microphone_is_used_while_it_is_plugged_in() {
    let list = vec!["USB".to_string(), "Intégré".to_string()];
    assert_eq!(choose_device("USB", &list), Some("USB".into()));
    assert_eq!(choose_device("Casque", &list), None);
    assert_eq!(choose_device("", &list), None);
}

#[test]
fn each_microphone_failure_says_what_to_do() {
    // en français (langue des tests)
    assert_eq!(MicError::Denied.message(), "Dysflow n'a pas accès au micro : autorisez-le pour dicter");
    assert_eq!(MicError::NoDevice.message(), "Aucun micro branché");
    assert_eq!(MicError::Failed("x".into()).message(), "La dictée n'a pas pu démarrer : x");
}

#[test]
fn an_access_denied_from_windows_is_a_refusal() {
    assert!(matches!(error_of("… (0x80070005) …"), MicError::Denied));
    assert!(matches!(error_of("device busy"), MicError::Failed(_)));
}
```

(`error_of(text: &str) -> MicError`, privée au module, classe le texte d'une
erreur `cpal`.)

- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement.** `SystemMicrophone::open` : `cpal::default_host()`, l'appareil par nom (`choose_device`), sa configuration par défaut, un flux `f32` (convertir `i16`/`u16` si l'appareil n'offre qu'eux), `Downsampler::new(rate, channels)` dans le rappel, `stream.play()`. Le `cpal::Stream` n'est pas `Send` sous tous les hôtes : le garder sur un fil dédié (`dysflow-micro`) qui le lâche quand la `Capture` est lâchée (un canal de fin). Jamais appelé par un test.
- [ ] **Step 4: Run** `cargo test -p dysflow-app` (Mac) → PASS ; `cargo check -p dysflow-app` sur `linux.me` → PASS ; clippy croisé Windows (`fondcheck`) → propre.
- [ ] **Step 5: Commit** `feat(app): le micro de la dictée, par cpal`.

---

### Task 5: Le moteur de dictée de l'app

**Files:**
- Modify: `src/stt/mod.rs` (`detector_for` devient `pub`)
- Create: `app/src/dictation/engine.rs`
- Test: tests du module

**Interfaces:**
- Consumes: `dysflow::stt::{recognizer_for, detector_for, dictation::{Dictation, Engine, Event}, holder::{Holder, idle_delay}}`, `dysflow::models::{CATALOG, is_installed, install_path}`.
- Produces:
  - `pub const MODEL_ID: &str = "parakeet_tdt_v3_int8";`
  - `pub trait DictationEngine: Send + Sync { fn state(&self) -> ModelState; fn start(&self, sink: Box<dyn Fn(Event) + Send>) -> Result<Box<dyn Running>, String>; fn set_keep_minutes(&self, minutes: i64); }`
  - `pub enum ModelState { Unsupported, Missing, Installed }` — `Unsupported` sans la feature `dictation`.
  - `pub trait Running: Send + Sync { fn push(&self, samples: &[f32]); fn finish(&self) -> Result<String, String>; fn cancel(&self); }` — `finish` **bloque** : jamais sur le fil de l'interface.
  - `pub struct CoreEngine` (`CoreEngine::new(keep_minutes: i64)`) : avec la feature, le reconnaisseur de `recognizer_for(package, threads)` gardé dans un `Holder::new(_, idle_delay(keep_minutes))` créé au premier `start` et réutilisé ensuite, `Engine::Segmented(holder, detector_for(package)?)`, le dossier du paquet installé, la langue `"auto"` (Parakeet v3 la reconnaît seul) ; `threads` = `available_parallelism().min(8)`, comme `ffi/src/dictation.rs:415`. Sans la feature : `state() == Unsupported`, `start` rend `Err`.
  - `pub struct FakeEngine` (doublure publique, pour les tests de T6 à T8) : `FakeEngine::new(state)`, puis `script(events: Vec<Event>, final_text: &str)` ; `start` rejoue les événements sur un fil ; `finish` rend `final_text` ; compte les `cancel`.

- [ ] **Step 1: Tests**

```rust
#[test]
fn without_the_engine_feature_dictation_is_unsupported() {
    if !cfg!(feature = "dictation") {
        let engine = CoreEngine::new(10);
        assert_eq!(engine.state(), ModelState::Unsupported);
        assert!(engine.start(Box::new(|_| {})).is_err());
    }
}

#[test]
fn a_missing_model_is_missing_not_an_error() {
    // racine de test vide (`dysflow::paths::test_root`, feature test-paths)
    if cfg!(feature = "dictation") {
        assert_eq!(CoreEngine::new(10).state(), ModelState::Missing);
    }
}

#[test]
fn the_fake_engine_replays_its_script_then_finishes() {
    let fake = FakeEngine::new(ModelState::Installed);
    fake.script(vec![Event::Ready, Event::Partial { committed: "Bon".into(), pending: "jour".into() }], "Bonjour");
    let (tx, rx) = std::sync::mpsc::channel();
    let running = fake.start(Box::new(move |e| { let _ = tx.send(e); })).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), Event::Ready);
    assert_eq!(running.finish().unwrap(), "Bonjour");
}
```

- [ ] **Step 2: Run** → FAIL.
- [ ] **Step 3: Implement.** `CoreEngine::start` adapte `Dictation` à `Running` (`push` → `Dictation::push`, `finish` → `Dictation::finish`, `cancel` → `Dictation::cancel`). `ORT_DISABLE_TELEMETRY` est déjà posé au début de `run` (`app/src/lib.rs`) : le rappeler dans la doc de `CoreEngine`.
- [ ] **Step 4: Run** sur le Mac `cargo test -p dysflow-app` et `cargo test -p dysflow stt::` → PASS ; sur `linux.me`, avec la feature (même commande qu'en T2) → PASS.
- [ ] **Step 5: Commit** `feat(app): le moteur de dictée de l'app, Parakeet gardé d'une dictée à l'autre`.

---

### Task 6: La marche de la dictée (machine d'états, sans GPUI)

Port de `macos/Sources/Dictation/DictationController.swift`, sans fenêtre ni
fil : des entrées, un état, des effets à exécuter.

**Files:**
- Create: `app/src/dictation/flow.rs`
- Test: tests du module

**Interfaces:**
- Produces:
  - `pub enum Phase { Hidden, Preparing { download: Option<f32> }, Listening, Finishing, Holding(String), Notice(String), Failed(String) }` — `Holding` : le texte reste dans la pilule avec « Copier » (le plancher Wayland).
  - `pub struct Transcript { pub committed: String, pub pending: String }` avec `pub fn text(&self) -> String` (les deux joints, espaces rognées).
  - `pub enum Input { Toggle, Cancel, ModelMissing, Download(f32), DownloadFailed(String), Engine(Event), MicFailed(String), Finished(Result<String, String>), Copied, Timer(u64) }`
  - `pub enum Effect { Show, Hide, PauseReading, Download, StartEngine, StopMic, Finish, CancelEngine, WriteClipboard(String), After(Duration, u64), Remember(String) }`
  - `pub struct Flow` : `pub fn new(clipboard_reachable: bool) -> Self`, `pub fn input(&mut self, i: Input) -> Vec<Effect>`, `pub fn phase(&self) -> &Phase`, `pub fn transcript(&self) -> &Transcript`, `pub fn load_time(&self) -> Option<Duration>`, `pub fn latency(&self) -> Option<Duration>`, `pub fn memory(&self) -> Option<u64>`.
  - `pub const NOTICE: Duration = Duration::from_millis(1800); pub const FAILURE: Duration = Duration::from_secs(4); pub const CLOSING: Duration = Duration::from_millis(400);`

Règles (celles du Swift, plus le plancher) :
- `Toggle` depuis `Hidden`, `Notice`, `Failed` : `[Show, PauseReading, StartEngine]` et `Preparing { download: None }` ; le contrôleur répond `ModelMissing` si le modèle manque, et le flux passe à `[Download]`, `Preparing { download: Some(0.0) }`. `Download(f)` met à jour la fraction ; la fin du téléchargement est un nouveau `Toggle` interne : le contrôleur renvoie `StartEngine` lui-même (voir T8) — **décision** : `Input::Download(1.0)` émet `[StartEngine]`.
- `Toggle` pendant `Preparing` : annule (`[StopMic, CancelEngine, Hide]`). Pendant `Listening` : `[StopMic, Finish, After(CLOSING, n)]`, `Finishing`. Pendant `Finishing` : rien. Pendant `Holding` : comme depuis `Hidden` (une nouvelle dictée ; le texte tenu est déjà dans `Remember`).
- `Engine(Ready)` en `Preparing` : `Listening`. `Partial`/`Committed` mettent le texte ; `Loaded(d)`, `Memory(b)`, `Committed { delay }` remplissent les stats. `Engine(Failed(m))` avant `Ready` : `Failed(« La dictée n'a pas pu démarrer : m »)` + `[StopMic, CancelEngine, After(FAILURE, n)]` ; après `Ready`, ignoré (la dictée continue, comme le cœur).
- `Finished(Ok(text))` en `Finishing`, une fois `Timer(n)` de `CLOSING` arrivé aussi (les deux, dans n'importe quel ordre) : texte vide → `[Hide]` ; sinon `Remember(text)` puis, si `clipboard_reachable`, `[WriteClipboard(text)]`, `Notice(« Texte copié : Ctrl+V pour le coller »)`, `After(NOTICE, n)` ; sinon `Holding(text)` (pas de minuterie : la pilule attend « Copier » ou la croix). `Finished(Err(m))` : `Failed(m)`.
- `Copied` en `Holding(text)` : `[WriteClipboard(text)]`, `Notice(…)`, `After(NOTICE, n)`.
- `Cancel` dans toute phase sauf `Hidden` : `Remember(texte s'il y en a)`, `[StopMic, CancelEngine, Hide]`.
- `MicFailed(m)` : `Failed(m)`, `[CancelEngine, After(FAILURE, n)]`.
- `Timer(n)` en `Notice` ou `Failed` de la dictée courante : `[Hide]`, `Hidden`.
- `Timer(n)` d'une dictée dépassée (`n` ≠ numéro courant) : ignoré. Chaque `Toggle` qui démarre incrémente le numéro.

- [ ] **Step 1: Tests** — un test par règle, nommés d'après le comportement. Au minimum :

```rust
#[test] fn a_second_press_while_loading_cancels_without_writing_anything()
#[test] fn an_empty_dictation_leaves_the_clipboard_alone()
#[test] fn where_the_clipboard_is_reachable_the_text_is_copied_and_said()
#[test] fn on_wayland_the_text_waits_in_the_pill_until_copy()
#[test] fn the_text_is_handed_over_only_after_the_pill_has_closed()   // Finished avant Timer, puis l'inverse
#[test] fn a_load_failure_is_shown_then_the_pill_leaves()
#[test] fn a_failure_after_ready_does_not_stop_the_dictation()
#[test] fn a_timer_from_an_earlier_dictation_is_ignored()
#[test] fn a_missing_model_downloads_then_starts_listening()
#[test] fn cancel_remembers_what_was_said()
```

Exemple :

```rust
#[test]
fn an_empty_dictation_leaves_the_clipboard_alone() {
    let mut f = Flow::new(true);
    f.input(Input::Toggle);
    f.input(Input::Engine(Event::Ready));
    let stop = f.input(Input::Toggle);
    let n = timer_of(&stop);
    f.input(Input::Finished(Ok("  ".into())));
    let end = f.input(Input::Timer(n));
    assert_eq!(end, vec![Effect::Hide]);
    assert_eq!(f.phase(), &Phase::Hidden);
}
```

- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** `cargo test -p dysflow-app dictation::flow` → PASS.
- [ ] **Step 5: Commit** `feat(app): la marche de la dictée, reprise du Mac`.

---

### Task 7: La vue de la pilule

**Files:**
- Create: `app/src/dictation/pill.rs`
- Modify: `app/tests/captures.rs` (scènes `dictee-ecoute`, `dictee-installation`, `dictee-copier`, dans les trois variantes)
- Modify: `macos/Tests/FeltCapturesTests.swift` et `scripts/captures-felt.sh` (les mêmes scènes côté Mac, pour comparer ; `dictee-copier` n'existe pas sur Mac : côté GPUI seulement, le rapport le dit)
- Test: `app/tests/window.rs` (ou un nouveau `app/tests/pill.rs`)

**Interfaces:**
- Consumes: `Flow`, `Phase`, `Transcript` (T6), `BANDS` (T3).
- Produces: `pub struct PillView` (vue GPUI) ; `pub fn new(cx: &mut Context<Self>) -> Self` ; `pub fn set(&mut self, phase: Phase, transcript: Transcript, stats: PillStats, cx)` ; `pub fn set_levels(&mut self, levels: [f32; BANDS], cx)` ; événements émis `PillEvent::{Copy, Close}` ; `pub struct PillStats { pub model: Option<String>, pub load_time: Option<Duration>, pub loading: bool, pub latency: Option<Duration>, pub memory: Option<u64>, pub show_stats: bool }` ; `pub const WINDOW: Size = 328 × 104`, `CARD = 300 × 76`, `MARGIN = 14`, `BOTTOM = 24`.

Tout le dessin est celui du § 17 (cadre, arbre, barres, texte, animations,
croquis), avec ces écarts décidés ici :
- Au centre de la rangée de 16, à la place du bouton « Autoriser » du Mac : le bouton « Copier » (primaire, petit) en phase `Holding`.
- À droite de la rangée : une croix (Lucide `x`, 10, couleur chrome) toujours là, nom accessible « Annuler la dictée » ; les stats « 120 ms · 506 Mo » à sa gauche quand `show_stats`.
- Icône de gauche : Lucide `text-cursor` (pas d'icône d'app cible : ce lot ne connaît pas la cible).
- Nom du modèle : « Parakeet » (`ModelPackage.display_name` jusqu'au premier « · », rogné).
- « Réduire les animations » : l'option déjà lue par l'app (`crate::motion`).
- Les barres s'animent au plus à 60 i/s (`window.request_animation_frame`) en `Listening` seulement ; montée 28/s, retombée 9/s, ordre `[6,4,2,0,1,3,5,7]`.

- [ ] **Step 1: Tests** (plateforme de test GPUI, sans fenêtre visible) :

```rust
#[gpui::test] fn the_empty_pill_invites_to_speak(cx)      // texte « Parlez, le texte s'écrit ici. »
#[gpui::test] fn the_install_shows_its_percentage(cx)     // Preparing{Some(0.42)} → « Installation de la langue… 42 % »
#[gpui::test] fn committed_text_is_ink_and_pending_is_chrome(cx)
#[gpui::test] fn holding_shows_copy_and_clicking_it_emits_copy(cx)
#[gpui::test] fn the_cross_emits_close_and_is_named_for_screen_readers(cx)
#[gpui::test] fn bars_do_not_animate_outside_listening(cx)
```

- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** `cargo test -p dysflow-app` → PASS ; puis `./scripts/captures-felt.sh` (sans fenêtre visible ; côté Mac par `scripts/test-macos.sh`) et joindre au rapport le chemin du dossier et les écarts de `rapport.txt` pour les scènes de la dictée.
- [ ] **Step 5: Commit** `feat(app): la pilule de dictée, à l'image du Mac`.

---

### Task 8: Le contrôleur : la dictée de bout en bout

**Files:**
- Create: `app/src/dictation/controller.rs`
- Create: `app/src/dictation/window.rs` (ouvrir et placer la fenêtre de la pilule)
- Modify: `app/src/shell.rs` (créer le contrôleur dans `AppShell::new` ; « Copier la dernière dictée » passe par lui)
- Modify: `app/src/lib.rs` (le vrai micro et le vrai moteur ici seulement, comme `output_devices`)
- Modify: `app/Cargo.toml` (`raw-window-handle = "=0.6.2"` aussi sous Windows)
- Test: `app/tests/dictation.rs` (nouveau)

**Interfaces:**
- Consumes: `DictationRequests` et `DictationRequest` (lot précédent), `Microphone` (T4), `DictationEngine`/`FakeEngine` (T5), `Flow` (T6), `PillView` (T7), `Session` (pause : `session.send(Request::Command(Command::Pause))` ; téléchargement : `reader.install_voice(MODEL_ID)` par `session.post`, progrès par `session.snapshot().download`).
- Produces:
  - `pub struct DictationController` (entité GPUI) : `pub fn new(requests: Entity<DictationRequests>, session: Arc<Session>, engine: Arc<dyn DictationEngine>, mic: Arc<dyn Microphone>, platform: PillPlatform, cx) -> Self` ; `pub fn phase(&self) -> &Phase` (pour les tests) ; `pub fn copy_last(&mut self, cx)`.
  - `pub struct PillPlatform { pub clipboard_reachable: bool, pub open: Box<dyn Fn(&mut App) -> Result<WindowHandle<PillView>, String>> }` ; `pub fn for_this_system() -> PillPlatform` ; les tests passent une ouverture de doublure (plateforme de test de GPUI).
  - `pub fn clipboard_reachable(os: &str, wayland_display: Option<&str>) -> bool` : `true` sous Windows ; sous Linux, `true` seulement sans `WAYLAND_DISPLAY` (non vide) ; `false` ailleurs.

Le contrôleur :
- s'abonne aux `DictationRequest` (`Toggle`, `Cancel`) et pose sur `DictationRequests` : `available` = `engine.state() != Unsupported` (au démarrage), `active` = `phase != Hidden`, `last_dictation` à chaque `Effect::Remember` ;
- exécute les `Effect` : `Show`/`Hide` ouvrent ou ferment la fenêtre de la pilule (ouverte à chaque `Show`, fermée à `Hide`) ; `StartEngine` lance `engine.start` puis `mic.open(config.app.input_device, …)` (le son va au `Running` et au `Spectrum`, dont les tranches arrivent à la vue par un canal, au plus 60 par seconde) ; `Finish` appelle `Running::finish` sur un fil (`cx.background_spawn`), le résultat revient en `Input::Finished` ; `After(d, n)` : `cx.spawn` + minuterie de l'exécuteur (`cx.background_executor().timer(d)`) puis `Input::Timer(n)` ; `WriteClipboard` : `cx.write_to_clipboard` ; `Download` : `install_voice`, puis sonde `snapshot().download` toutes les 200 ms → `Input::Download(f)`, `Input::DownloadFailed(m)` ;
- sur Wayland, « Copier la dernière dictée » (menu de l'icône) ne peut pas écrire le presse-papiers sans clic dans une fenêtre de l'app : il ouvre la pilule en `Holding(dernier texte)` ; ailleurs, il écrit directement (comportement actuel de `AppShell`).

La fenêtre (`window.rs`), `WindowOptions { focus: false, show: true, is_movable: false, is_resizable: false, is_minimizable: false, titlebar: None, window_background: Transparent, … }`, `WINDOW` de T7 :
- Linux Wayland : `WindowKind::LayerShell` (couche `Overlay`, ancre bas, marge basse `BOTTOM - MARGIN`, `KeyboardInteractivity::None`, espace `dysflow-dictee`) ; si GPUI rend `LayerShellNotSupportedError` (GNOME), `WindowKind::PopUp` ;
- Linux X11 et Windows : `WindowKind::PopUp`, centrée en bas de l'écran principal (`cx.primary_display().visible_bounds()`), la carte à `BOTTOM` du bas ; sous Windows, juste après l'ouverture, ajouter `WS_EX_NOACTIVATE` au style étendu (`GetWindowLongPtrW`/`SetWindowLongPtrW` sur le `HWND` de `raw-window-handle`) — GPUI ne pose que `WS_EX_TOOLWINDOW | WS_EX_TOPMOST` ;
- **décision** : l'écran du pointeur n'est pas exposé par GPUI ; l'écran principal partout (la couche Wayland, elle, va où le compositeur la met).

- [ ] **Step 1: Tests** (`app/tests/dictation.rs`, plateforme de test, `FakeEngine`, un faux micro qui pousse un tampon fixe de zéros ; aucune vraie fenêtre, aucun son) :

```rust
#[gpui::test] fn a_dictate_order_opens_the_pill_and_listens(cx)
#[gpui::test] fn the_second_press_copies_the_text_where_the_clipboard_is_reachable(cx)
#[gpui::test] fn on_wayland_the_text_waits_and_copy_writes_it(cx)
#[gpui::test] fn a_missing_model_downloads_through_the_reader(cx)          // install_voice demandé une fois
#[gpui::test] fn cancel_closes_the_microphone_and_the_engine(cx)
#[gpui::test] fn dictation_marks_the_app_active_until_the_pill_leaves(cx)
#[gpui::test] fn reading_pauses_when_dictation_starts(cx)
#[test] fn the_clipboard_is_reachable_on_windows_and_x11_only()
```

`clipboard_reachable` : `("windows", None) → true`, `("linux", None) → true`, `("linux", Some("")) → true`, `("linux", Some("wayland-0")) → false`, `("macos", None) → false`.

- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** `cargo test -p dysflow-app` (Mac) → PASS ; sur `linux.me` avec et sans la feature → PASS ; clippy croisé Linux et Windows → propre.
- [ ] **Step 5: Commit** `feat(app): la dictée de bout en bout, jusqu'au presse-papiers`.

---

### Task 9: La section Dictée des réglages

**Files:**
- Modify: `src/config.rs` (`AppConfig` : `input_device: String`, défaut vide ; `dictation_stats: bool`, défaut `false`)
- Modify: `src/reader/settings.rs` (`SettingsView` et `SettingsPatch` : les deux champs, comme `output_device`)
- Modify: `app/src/settings/view.rs:812-886` (`dictation_section`), `app/src/settings/models.rs`
- Modify: `app/src/autostart/registry.rs` (lecture d'une chaîne HKCU, si elle n'existe pas déjà)
- Test: `app/tests/settings.rs`, tests de `src/reader/settings.rs`

**Interfaces:**
- Consumes: `Microphone::devices` (T4), `CoreEngine`/`ModelState` (T5), `DictationController` (T8 : les stats suivent `dictation_stats`).
- Produces: `pub fn mic_consent() -> Consent` (Windows : `HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone`, valeur `Value` : `Allow` → `Allowed`, `Deny` → `Denied`, autre → `Unknown` ; ailleurs `Unknown`) ; `pub enum Consent { Allowed, Denied, Unknown }`.

Avec la feature `dictation` (sinon, la section reste celle d'aujourd'hui) :
- table des modèles : Parakeet se télécharge et se supprime ; installé, il est « utilisé » (le seul modèle de dictée ici) ;
- Raccourci : la ligne montre la commande `dysflow-app --dicter` avec un bouton « Copier la commande » et le détail « Associez cette commande à un raccourci dans les réglages de votre bureau » (les vrais raccourcis viennent au lot suivant) ;
- Langue : une information, « Détectée automatiquement » (« Detected automatically »), sans menu ;
- Micro : un menu « Micro du système » puis les noms de `devices()` (lus à l'ouverture de la section, hors du fil de l'interface), qui écrit `input_device` ;
- Délai et mémoire : l'interrupteur actif, qui écrit `dictation_stats` ;
- une ligne « Saisie » : « Par le presse-papiers » (« Through the clipboard ») ;
- Autorisations › Micro : sous Windows, l'état de `mic_consent()` et un bouton « Ouvrir les réglages du micro » (`ms-settings:privacy-microphone` par `cx.open_url`) ; sous Linux, « Rien à autoriser ».

- [ ] **Step 1: Tests** :

```rust
#[test] fn an_old_config_without_input_device_reads_with_the_system_microphone()   // src/config.rs
#[test] fn the_microphone_and_stats_patch_like_the_output_device()                 // src/reader/settings.rs
#[gpui::test] fn the_language_row_says_detected_automatically(cx)                  // feature dictation
#[gpui::test] fn choosing_a_microphone_writes_it(cx)
#[gpui::test] fn the_shortcut_row_copies_the_command(cx)
#[gpui::test] fn without_the_engine_the_section_stays_unavailable(cx)              // sans la feature
```

- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** `cargo test -p dysflow-app`, `cargo test -p dysflow reader::settings config` (Mac) et, sur `linux.me`, avec la feature → PASS ; captures `reglages-dictee` mises à jour (`./scripts/captures-felt.sh`).
- [ ] **Step 5: Commit** `feat(app): la section Dictée des réglages devient active`.

---

### Task 10: Vérifications à la main (l'utilisateur)

Rien à coder. La liste, pour l'utilisateur, par bureau (GNOME, KDE, Hyprland
ou Sway, X11, Windows) :
- `dysflow-app --dicter` : la pilule apparaît en bas, l'app où l'on écrivait garde le clavier (on peut continuer à taper dedans) ;
- on parle : le texte s'écrit, les barres suivent la voix ;
- second `--dicter` : X11 et Windows, « Texte copié : Ctrl+V pour le coller », Ctrl+V colle le texte ; Wayland, « Copier » puis Ctrl+V ;
- `--dicter-annuler` et la croix annulent ; rien n'est copié ;
- premier appui sans modèle : « Installation de la langue… », puis l'écoute ;
- micro choisi débranché : la dictée prend celui du système ;
- Windows, micro refusé dans « Confidentialité » : le message, et le bouton des réglages ;
- le paquet Linux construit en CI (Ubuntu 24.04) : `scripts/glibc-max.py` passe à 2.39, une seule `libonnxruntime` dans le livrable.
