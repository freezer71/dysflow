# Le raccourci global de la dictée — plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal :** sous Linux et Windows, un raccourci posé par Dysflow lui-même déclenche la dictée depuis n'importe quelle app, sans que l'utilisateur ait à copier une commande dans les réglages de son bureau.

**Architecture :** un module `app/src/hotkey/` avec trois moyens derrière des traits à doublures : le portail `GlobalShortcuts` (KDE, GNOME ≥ 48, Hyprland ; le bureau ouvre sa propre fenêtre), la prise directe de la touche (`RegisterHotKey` sous Windows, `XGrabKey` sous X11) et la commande en repli. Une entité GPUI, `ShortcutService`, choisit le moyen au lancement, pose le raccourci par défaut sans rien demander, envoie `DictationRequest::Toggle` à chaque appui et prend Échap pendant la dictée seulement. La ligne « Dicter » des réglages devient un enregistreur de touches (prise directe), un bouton qui ouvre la fenêtre du bureau (portail), ou la commande à copier (repli).

**Tech Stack :** Rust, GPUI (`gpui-pre =0.3.14`), `ashpd =0.13.13` (feature `global_shortcuts` en plus), `x11rb =0.13.2` (déjà dans Cargo.lock par GPUI), `windows-sys =0.61.2` (feature `Win32_UI_Input_KeyboardAndMouse` en plus).

**Spec :** `docs/superpowers/specs/2026-11-28-dictee-linux-windows-design.md` (§ « Déclencher : le raccourci global », § « La pilule » pour Échap, § « Les réglages » pour la ligne Raccourci).

## Global Constraints

- Tout en Rust ; l'interface ne bloque jamais ; tout au clavier ; chaînes par `tr!` (fr/en) ; contrastes WCAG ; style Felt (banc `scripts/captures-felt.sh`).
- Tests sans fenêtre, sans son, sans focus, sans micro, **sans raccourci global réel** : les moyens système passent par des traits avec doublures ; les vrais chemins se vérifient à la main, par bureau (tâche 8).
- Le Mac ne change pas : le module `hotkey` ne compile que sous Linux et Windows pour ses moyens réels ; la ligne « Dicter » du Mac reste telle quelle.
- Le raccourci par défaut : `Ctrl+Alt+D` (le texte que les réglages affichent déjà hors Mac, `texts::dictation_shortcut`). Pour le portail, le déclencheur préféré s'écrit `CTRL+ALT+d` (format des raccourcis XDG).
- L'identifiant de l'app pour le portail : `org.koumalabs.Dysflow`, enregistré par `ashpd::register_host_app_with_connection` sur **une connexion D-Bus à part**, qui ne sert qu'au raccourci (l'enregistrement doit être le premier appel de la connexion ; celle des réglages du bureau en a déjà fait d'autres).
- Aucune nouvelle dépendance hors de Cargo.lock : `x11rb =0.13.2` (cible Linux), les features ci-dessus d'`ashpd` et de `windows-sys`.
- Aucun réveil périodique à vide : un fil qui attend un événement se réveille par l'événement ou par un message de fin, jamais par une boucle de sondage (`CLAUDE.md` : rien qui tourne en continu sans raison).
- Le paquet Linux garde son plancher glibc 2.39.

## Review Focus

1. Échap n'est pris que pendant une dictée (phase autre que cachée) : une fois la pilule partie, Échap revient à toutes les apps. Un Échap volé en permanence casserait tout le bureau.
2. Une combinaison déjà prise par une autre app (Windows `ERROR_HOTKEY_ALREADY_REGISTERED`, X11 `BadAccess`) : un message dans la ligne, l'ancien raccourci reste actif, rien ne plante.
3. L'enregistreur pendant qu'un raccourci est actif : la prise est suspendue le temps d'enregistrer (sinon l'appui part au système, pas au champ), puis reprise à l'annulation, à la perte du focus ou à l'échec.
4. Le portail dont la fenêtre est refusée ou fermée : pas de nouvelle fenêtre à chaque lancement ; la ligne dit « Aucun » et le bouton rouvre la fenêtre.
5. X11 avec Verr. Num ou Verr. Maj actifs : le raccourci marche quand même.

---

### Task 1: Le raccourci dans la configuration du cœur

**Files :**
- Modify : `src/config.rs` (struct `AppConfig`, son `Default`, ses tests)
- Modify : `src/reader/settings.rs` (`SettingsView`, `SettingsPatch`, l'application du patch, ses tests)
- Modify : `ffi/src/lib.rs` (`patch_from` : `None` pour les nouveaux champs)

**Interfaces :**
- Produces : `AppConfig.dictation_shortcut: String` (défaut `"Ctrl+Alt+D"`), `AppConfig.dictation_shortcut_offered: bool` (défaut `false` : le portail n'a pas encore proposé sa fenêtre) ; les mêmes noms dans `SettingsView` et, en `Option`, dans `SettingsPatch`, exactement comme `input_device`.

- [ ] **Step 1 : les essais**

```rust
#[test]
fn an_old_config_without_a_dictation_shortcut_reads_with_ctrl_alt_d() {
    // Un fichier écrit avant ce lot, sans les deux clés.
    let parsed: Config = toml::from_str(OLD_CONFIG_WITHOUT_DICTATION_SHORTCUT).unwrap();
    assert_eq!(parsed.app.dictation_shortcut, "Ctrl+Alt+D");
    assert!(!parsed.app.dictation_shortcut_offered);
}

#[test]
fn the_dictation_shortcut_patches_like_the_input_device() {
    // patch { dictation_shortcut: Some("Ctrl+Shift+Space"), dictation_shortcut_offered: Some(true) }
    // → la vue relue rend ces deux valeurs ; un patch à None ne les touche pas.
}
```

(Le second va dans `src/reader/settings.rs`, à côté de `the_microphone_and_stats_patch_like_the_output_device`, sur le même modèle.)

- [ ] **Step 2 : les voir échouer** — `cargo test -p dysflow config reader::settings` (chaque filtre à part) : erreur de compilation, champs absents.
- [ ] **Step 3 : les champs**, avec `#[serde(default)]` comme les voisins ; `ffi/src/lib.rs` `patch_from` reçoit `None, None` (le Swift ne connaît pas ces champs ; sans cela, `build-ffi.sh` ne compile plus).
- [ ] **Step 4 : les voir passer**, plus `cargo build -p dysflow-ffi` (ou le nom du crate dans `ffi/Cargo.toml`).
- [ ] **Step 5 : commit** — `feat(cœur): le raccourci de la dictée dans la configuration`

### Task 2: La combinaison de touches

**Files :**
- Create : `app/src/hotkey/mod.rs` (`pub mod combo;`, puis les modules des tâches suivantes)
- Create : `app/src/hotkey/combo.rs`
- Modify : `app/src/lib.rs` (`mod hotkey;`)

**Interfaces :**
- Produces :
  - `pub struct Hotkey { pub ctrl: bool, pub alt: bool, pub shift: bool, pub super_key: bool, pub key: Key }` (`Clone, Copy, PartialEq, Eq, Debug`).
  - `pub enum Key { Letter(char) /* 'A'..='Z' */, Digit(u8) /* 0..=9 */, F(u8) /* 1..=12 */, Space, Escape }`.
  - `Hotkey::parse(&str) -> Result<Hotkey, ComboError>` et `Display` (le même texte, ordre fixe `Ctrl+Alt+Shift+Super+<touche>`, touches `A`, `5`, `F7`, `Space`, `Esc`).
  - `Hotkey::from_keystroke(&gpui::Keystroke) -> Result<Hotkey, ComboError>` (GPUI : `modifiers.control/alt/shift/platform`, `key` en minuscules).
  - `Hotkey::escape() -> Hotkey` (Échap sans modificateur, pour l'annulation).
  - `Hotkey::portal_trigger(&self) -> String` : `CTRL+ALT+d`, `CTRL+SHIFT+space`, `LOGO+F7`.
  - `Hotkey::virtual_key(&self) -> (u32 /* MOD_* */, u32 /* VK */)` pour Windows : `MOD_CONTROL 0x2`, `MOD_ALT 0x1`, `MOD_SHIFT 0x4`, `MOD_WIN 0x8`, toujours `| MOD_NOREPEAT 0x4000` ; VK : lettre = code ASCII majuscule, chiffre = `0x30 + n`, `F(n)` = `0x6F + n`, espace `0x20`, Échap `0x1B`.
  - `Hotkey::x11(&self) -> (u16 /* masque */, u32 /* keysym */)` : `ShiftMask 0x1`, `ControlMask 0x4`, `Mod1Mask 0x8` (Alt), `Mod4Mask 0x40` (Super) ; keysym : lettre minuscule ASCII, chiffre `0x30 + n`, `F(n)` = `0xFFBD + n`, espace `0x20`, Échap `0xFF1B`.
  - `pub enum ComboError { NoModifier, Unsupported(String) }` avec `message() -> &'static str` :
    - `NoModifier` : « Ajoutez Ctrl, Alt ou Super à la touche » / « Add Ctrl, Alt or Super to the key ». Maj seule ne compte pas comme modificateur.
    - `Unsupported` : « Cette touche ne peut pas servir de raccourci » / « This key can't be used as a shortcut ».

- [ ] **Step 1 : les essais** (dans `combo.rs`, tous systèmes)

```rust
#[test]
fn the_default_parses_and_prints_back() {
    let h = Hotkey::parse("Ctrl+Alt+D").unwrap();
    assert_eq!((h.ctrl, h.alt, h.shift, h.super_key, h.key), (true, true, false, false, Key::Letter('D')));
    assert_eq!(h.to_string(), "Ctrl+Alt+D");
    assert_eq!(Hotkey::parse("alt+ctrl+d").unwrap().to_string(), "Ctrl+Alt+D");
}

#[test]
fn a_key_needs_ctrl_alt_or_super() {
    assert_eq!(Hotkey::parse("D"), Err(ComboError::NoModifier));
    assert_eq!(Hotkey::parse("Shift+D"), Err(ComboError::NoModifier));
    assert!(Hotkey::parse("Super+Space").is_ok());
}

#[test]
fn each_system_gets_its_codes() {
    let h = Hotkey::parse("Ctrl+Alt+D").unwrap();
    assert_eq!(h.portal_trigger(), "CTRL+ALT+d");
    assert_eq!(h.virtual_key(), (0x2 | 0x1 | 0x4000, 0x44));
    assert_eq!(h.x11(), (0x4 | 0x8, 0x64));
    let f = Hotkey::parse("Super+Shift+F7").unwrap();
    assert_eq!(f.portal_trigger(), "SHIFT+LOGO+F7");
    assert_eq!(f.virtual_key(), (0x8 | 0x4 | 0x4000, 0x76));
    assert_eq!(f.x11(), (0x40 | 0x1, 0xFFC4));
    assert_eq!(Hotkey::escape().virtual_key(), (0x4000, 0x1B));
    assert_eq!(Hotkey::escape().x11(), (0, 0xFF1B));
}

#[test]
fn a_gpui_keystroke_becomes_a_combo() {
    let k = gpui::Keystroke::parse("ctrl-alt-d").unwrap();
    assert_eq!(Hotkey::from_keystroke(&k).unwrap().to_string(), "Ctrl+Alt+D");
    let tab = gpui::Keystroke::parse("ctrl-tab").unwrap();
    assert!(matches!(Hotkey::from_keystroke(&tab), Err(ComboError::Unsupported(_))));
}
```

- [ ] **Step 2 : échec** — `cargo test -p dysflow-app --lib hotkey::combo`.
- [ ] **Step 3 : `combo.rs`** selon les interfaces.
- [ ] **Step 4 : succès**, puis `cargo clippy -p dysflow-app --all-targets -- -D warnings`.
- [ ] **Step 5 : commit** — `feat(app): la combinaison du raccourci et ses codes par système`

### Task 3: La prise directe sous Windows

**Files :**
- Modify : `app/src/hotkey/mod.rs` (le trait et la doublure)
- Create : `app/src/hotkey/windows.rs` (`#[cfg(windows)]`)
- Modify : `app/Cargo.toml` (`Win32_UI_Input_KeyboardAndMouse` dans les features de `windows-sys`)
- Ajouter `combo.rs` et `windows.rs` au crate de contrôle fondcheck (`regles.md`).

**Interfaces :**
- Produces (dans `mod.rs`, tous systèmes) :
  - `pub trait Grabber: Send + Sync { fn grab(&self, combo: Hotkey, pressed: async_channel::Sender<Hotkey>) -> Result<Box<dyn Grab>, GrabError>; }`
  - `pub trait Grab: Send {}` : la prise vit tant que la boîte vit ; la lâcher relâche la touche (son `Drop`).
  - `pub enum GrabError { Taken, Failed(String) }` avec `message()` : `Taken` → « Ce raccourci est déjà pris par une autre app : choisissez-en un autre » / « This shortcut is already used by another app: choose another one ».
  - `pub struct FakeGrabber` (public, pour les essais) : `new()`, `take(combo)` (les prochaines prises de `combo` rendent `Taken`), `press(combo)` (envoie sur le canal de la prise active de `combo`, sinon rien), `active() -> Vec<Hotkey>` (prises vivantes, dans l'ordre).
  - `windows::SystemGrabber` : un fil par prise. Le fil appelle `RegisterHotKey(null, id, mods, vk)` et renvoie le résultat par un canal (`ERROR_HOTKEY_ALREADY_REGISTERED` = 1409 → `Taken`), puis attend `GetMessageW` ; `WM_HOTKEY` → `pressed.send_blocking(combo)`. Le `Drop` envoie `PostThreadMessageW(thread_id, WM_QUIT)` ; le fil fait `UnregisterHotKey` avant de finir. Le `Drop` ne joint pas le fil (il ne bloque jamais l'interface).

- [ ] **Step 1 : les essais de la doublure** (`mod.rs`, tous systèmes) : `a_taken_combo_is_refused`, `a_press_reaches_only_the_live_grab` (prise lâchée → `press` n'envoie plus rien ; `active()` vide).
- [ ] **Step 2 : échec, Step 3 : code, Step 4 : succès** — `cargo test -p dysflow-app --lib hotkey`.
- [ ] **Step 5 : Windows** — le code sous `cfg(windows)` ne tourne pas ici : la traduction du code d'erreur (`fn grab_error(code: u32) -> GrabError`) est une fonction pure testée partout ; fondcheck : `cargo clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings` propre.
- [ ] **Step 6 : commit** — `feat(app): la prise directe du raccourci sous Windows`

### Task 4: La prise directe sous X11

**Files :**
- Create : `app/src/hotkey/x11.rs` (`#[cfg(target_os = "linux")]`)
- Modify : `app/Cargo.toml` (cible Linux : `x11rb = { version = "=0.13.2" }`, features au plus juste, rien d'autre)

**Interfaces :**
- Consumes : `Grabber`, `Grab`, `GrabError`, `Hotkey::x11()`.
- Produces : `x11::SystemGrabber::connect() -> Option<SystemGrabber>` (`None` sans `DISPLAY` ou sans serveur X) et son `Grabber`.
  - Une connexion `x11rb::rust_connection::RustConnection` par prise, dans son fil `dysflow-raccourci`.
  - Le keycode vient de `GetKeyboardMapping` (premier keycode dont un keysym égale celui de la combinaison).
  - `GrabKey` sur la fenêtre racine pour le masque de la combinaison et ses trois variantes avec `LockMask 0x2` et `Mod2Mask 0x10` (Verr. Maj et Verr. Num), `GrabMode::ASYNC` des deux côtés ; une erreur `Access` au `check()` → `Taken` (et les variantes déjà posées sont relâchées).
  - Le fil attend `wait_for_event` ; `KeyPress` dont le keycode et le masque (sans `LockMask | Mod2Mask`) correspondent → `pressed.send_blocking(combo)`.
  - Fin sans sondage : le fil crée une petite fenêtre non affichée ; le `Drop` (depuis l'interface) envoie à cette fenêtre un `ClientMessage` par la même connexion partagée (`Arc`), puis `flush` ; le fil se réveille, fait `UngrabKey` des quatre variantes et finit.
- Pure, testée partout : `fn lock_variants(mask: u16) -> [u16; 4]` et `fn matches(event_state: u16, mask: u16) -> bool`.

- [ ] **Step 1 : les essais purs** (`a_grab_covers_caps_and_num_lock` : `lock_variants(0xC) == [0xC, 0xE, 0x1C, 0x1E]` ; `num_lock_does_not_change_the_match` : `matches(0xC | 0x10, 0xC)`, `!matches(0xC | 0x1, 0xC)`). Les fonctions pures vivent hors `cfg` (par exemple dans `combo.rs` ou un `x11_masks.rs` sans dépendance) pour tourner sur le Mac.
- [ ] **Step 2 : échec, Step 3 : code, Step 4 : succès** sur le Mac.
- [ ] **Step 5 : linux.me** (procédure de `regles.md`) : `cargo build -p dysflow-app` et `cargo test -p dysflow-app --lib hotkey` ; aucun serveur X n'est lancé ni requis (sans `DISPLAY`, `connect()` rend `None`).
- [ ] **Step 6 : commit** — `feat(app): la prise directe du raccourci sous X11`

### Task 5: Le portail GlobalShortcuts

**Files :**
- Create : `app/src/hotkey/portal.rs`
- Modify : `app/Cargo.toml` (`global_shortcuts` dans les features d'`ashpd`)

**Interfaces :**
- Produces (tous systèmes pour le trait et la doublure, Linux pour le vrai) :
  - `pub const SHORTCUT_ID: &str = "dicter";` `pub const APP_ID: &str = "org.koumalabs.Dysflow";`
  - `pub enum PortalEvent { Ready { trigger: Option<String> }, Bound { trigger: Option<String> }, Pressed, Failed(String) }` — `trigger` est le `trigger_description` du bureau (« Ctrl+Alt+D »), `None` si rien n'est lié.
  - `pub enum PortalCommand { Choose { preferred: Hotkey } }`.
  - `pub trait ShortcutPortal: Send + Sync { fn available(&self) -> futures::future::BoxFuture<'static, bool>; fn run(&self, events: async_channel::Sender<PortalEvent>, commands: async_channel::Receiver<PortalCommand>) -> futures::future::BoxFuture<'static, ()>; }` — le service appelle `available` puis, s'il rend vrai, lance `run` sur l'exécuteur d'arrière-plan.
  - `pub struct FakePortal` (public) : `absent()` (`available` rend faux), `with_trigger(Option<&str>)`, `choose_gives(Option<&str>)` (ce que rendra la fenêtre du bureau, `None` = refusée), `press()`, `chosen() -> usize` (fenêtres ouvertes).
  - `portal::Ashpd` (Linux) — la future :
    1. `zbus::Connection::session()` neuve, `ashpd::register_host_app_with_connection(conn.clone(), AppID::try_from(APP_ID))` (un échec s'écrit sur stderr en fr/en et n'arrête rien : KDE et Hyprland s'en passent) ;
    2. `GlobalShortcuts::with_connection(conn)` ; `available` fait les étapes 1 et 2 sur sa propre connexion et rend `version() >= 1` (faux si l'interface manque : GNOME < 48, Sway…) ;
    3. `create_session`, `list_shortcuts` → `Ready { trigger }` (le raccourci `SHORTCUT_ID` s'il y est) ;
    4. ensuite, une seule boucle `select` sur `receive_activated` (id `SHORTCUT_ID` → `Pressed`), `receive_shortcuts_changed` (→ `Bound`) et `commands` (`Choose` → `bind_shortcuts(&session, &[Shortcut::new(SHORTCUT_ID, tr!("Dictate", "Dicter")).preferred_trigger(preferred.portal_trigger())], None)` ; si la version est ≥ 2 et qu'un raccourci est déjà lié, `configure_shortcuts` à la place ; la réponse → `Bound { trigger }`, une annulation → `Bound { trigger: <l'ancien> }`, une erreur → `Failed`) ;
    5. une fin de flux (le portail quitte le bus) → `Failed(« Le bureau ne garde plus le raccourci » / « The desktop no longer keeps the shortcut »)`, puis la future rend la main : aucune reprise en boucle.

- [ ] **Step 1 : les essais de la doublure** (`mod.rs` ou `portal.rs`, tous systèmes) : `an_absent_portal_is_not_available`, `a_ready_portal_says_its_trigger`, `choosing_opens_the_desktop_window_once`.
- [ ] **Step 2 : échec, Step 3 : code, Step 4 : succès** sur le Mac (la doublure) ; `cargo build -p dysflow-app` et `cargo test -p dysflow-app --lib hotkey` sur linux.me (le vrai `Ashpd` compile ; il n'est jamais lancé par un essai).
- [ ] **Step 5 : commit** — `feat(app): le raccourci par le portail du bureau`

### Task 6: Le service du raccourci

**Files :**
- Create : `app/src/hotkey/service.rs`
- Modify : `app/src/lib.rs` (créer le service dans `run` avec les vrais moyens, à côté de `start_dictation` ; les essais n'y passent jamais)
- Modify : `app/src/shell.rs` si le service doit vivre à côté de `DictationRequests`
- Test : `app/tests/shortcut.rs`

**Interfaces :**
- Consumes : `DictationRequests` (`request(Toggle | Cancel)`, `active()`, notifie à `set_active`), `Session` (`settings()` hors du fil, `post` d'un `SettingsPatch`), les traits des tâches 3 à 5.
- Produces :
  - `pub enum Means { Portal, Grab, Command }`.
  - `pub fn choose_means(os_windows: bool, portal: bool, x11: bool) -> Means` (pur) : Windows → `Grab` ; Linux : portail → `Portal`, sinon X11 (`DISPLAY` posé et `WAYLAND_DISPLAY` absent) → `Grab`, sinon `Command`.
  - `pub enum ShortcutState { Starting, Portal { trigger: Option<String> }, Grab { combo: Hotkey, error: Option<&'static str> }, Command }` (`Clone, PartialEq, Debug`).
  - `pub struct ShortcutService` (entité GPUI) : `new(requests: Entity<DictationRequests>, session, grabber: Option<Arc<dyn Grabber>>, portal: Arc<dyn ShortcutPortal>, cx)`, `state() -> &ShortcutState`, `choose(cx)` (portail : `PortalCommand::Choose`), `set_combo(Hotkey, cx)` (prise directe : prend la nouvelle, puis lâche l'ancienne seulement si la nouvelle a réussi ; enregistre `dictation_shortcut` ; `Taken` → `error` posé, l'ancienne reste), `suspend(cx)` / `resume(cx)` (l'enregistreur des réglages : lâche puis reprend la prise active).
  - Le comportement :
    - au lancement, `portal.available()` en arrière-plan, puis `choose_means` ;
    - `Grab` : prend `config.dictation_shortcut` (une valeur illisible → `Ctrl+Alt+D`) sans rien demander ;
    - `Portal` : à `Ready { trigger: None }` et `dictation_shortcut_offered == false`, envoie une fois `Choose { preferred: <config> }` et enregistre `dictation_shortcut_offered = true` (la fenêtre du bureau ne s'ouvre qu'une fois dans la vie de la config) ;
    - chaque appui (`pressed` ou `PortalEvent::Pressed`) → `requests.request(Toggle)` ;
    - Échap, prise directe seulement : pris quand `requests.active()` passe à vrai, lâché quand il repasse à faux ; son appui → `requests.request(Cancel)` ; une prise d'Échap refusée ne dit rien (la croix et `--dicter-annuler` restent) ;
    - `PortalEvent::Failed` → l'état passe à `Command` (la ligne montre la commande), une ligne sur stderr.

- [ ] **Step 1 : les essais** (`app/tests/shortcut.rs`, plateforme de test de GPUI, `FakeGrabber`, `FakePortal`, lecteur en dossier temporaire comme `tests/dictation.rs`) :
  - `choose_means_prefers_the_portal_then_x11_then_the_command` (pur) ;
  - `the_default_combo_is_grabbed_without_asking` (`FakeGrabber::active() == [Ctrl+Alt+D]`, état `Grab`) ;
  - `a_press_toggles_the_dictation` (`press` → une demande `Toggle` reçue par l'abonné de `DictationRequests`) ;
  - `escape_is_held_only_during_a_dictation` (Review Focus 1 : `set_active(true)` → Échap dans `active()`, son `press` → `Cancel` ; `set_active(false)` → Échap n'y est plus) ;
  - `a_taken_combo_keeps_the_old_one` (Review Focus 2) ;
  - `recording_suspends_then_resumes_the_grab` (Review Focus 3) ;
  - `the_portal_window_opens_once_in_the_config_life` (Review Focus 4 : premier lancement → `chosen() == 1`, `dictation_shortcut_offered` vrai ; fenêtre refusée ; second service sur la même config → `chosen()` reste 1, état `Portal { trigger: None }`) ;
  - `a_portal_press_toggles_the_dictation` ;
  - `a_failed_portal_falls_back_to_the_command`.
- [ ] **Step 2 : échec, Step 3 : code, Step 4 : succès** — `cargo test -p dysflow-app --test shortcut`, puis toute la suite et clippy.
- [ ] **Step 5 : linux.me** — `cargo test -p dysflow-app` sans et avec `--features dictation` (sherpa et `LD_LIBRARY_PATH` comme `regles.md`).
- [ ] **Step 6 : commit** — `feat(app): Dysflow pose lui-même le raccourci de la dictée`

### Task 7: La ligne « Dicter » des réglages

**Files :**
- Modify : `app/src/settings/view.rs` (`dictation_shortcut_row`, `texts`)
- Modify : `app/src/settings/mod.rs` (le service injecté, comme `set_microphone_source` : `set_shortcut_service(Entity<ShortcutService>)`, appelé seulement par `run`)
- Test : `app/tests/settings.rs`

**Interfaces :**
- Consumes : `ShortcutService::{state, choose, set_combo, suspend, resume}`, `Hotkey::from_keystroke`, `ComboError::message`, `GrabError::message`.
- Produces : la ligne, selon `state()`, avec `dictation_live()` ; sans service ou sans le moteur, la ligne d'aujourd'hui (commande à copier ou grisée) ne change pas.
  - `Grab` : un champ enregistreur (`settings-shortcut-dictation`, rôle bouton, au clavier par Tab et Entrée/Espace) qui montre la combinaison. Activé : `suspend`, il montre « Tapez le raccourci… » / « Type the shortcut… » ; la touche suivante avec modificateur → `set_combo` ; Échap seul → annule ; perte du focus → annule ; chaque fin → `resume`. Sous le champ, la ligne d'erreur (`ComboError` ou `GrabError`) en texte d'erreur du thème. Aide : « Un appui ouvre la dictée, un second copie le texte ; Échap annule. Cliquez sur le champ, puis tapez le raccourci » / « Press once to open dictation, again to copy the text; Esc cancels. Click the field, then type the shortcut ».
  - `Portal` : le champ montre le `trigger` ou « Aucun » / « None », et un bouton « Choisir le raccourci… » / « Choose the shortcut… » (`settings-shortcut-dictation-choose`) → `choose`. Aide : « Votre bureau garde le raccourci : il ouvre sa fenêtre pour le confirmer ou le changer » / « Your desktop keeps the shortcut: it opens its window to confirm or change it ».
  - `Command` et `Starting` : la ligne d'aujourd'hui (commande et « Copier la commande »).

- [ ] **Step 1 : les essais** (`app/tests/settings.rs`, `#[cfg(feature = "dictation")]` pour ceux qui demandent le moteur, comme les voisins) : `the_shortcut_field_records_a_new_combo` (clic, `ctrl-shift-space` simulé, `FakeGrabber::active()` contient la nouvelle, la config la garde) ; `a_combo_without_modifier_is_refused_in_the_row` ; `escape_cancels_the_recording` ; `the_portal_row_opens_the_desktop_window` ; `without_the_service_the_row_keeps_the_command` (tous systèmes : la ligne d'aujourd'hui).
- [ ] **Step 2 : échec, Step 3 : code, Step 4 : succès** — sur le Mac (ceux sans feature) et sur linux.me avec la feature.
- [ ] **Step 5 : captures** — `./scripts/captures-felt.sh` une fois ; la scène `reglages-dictee` du Mac ne change pas. Ajouter une scène GPUI `reglages-dictee-raccourci` (état `Grab`, `Ctrl+Alt+D`) dans `app/tests/captures.rs`, comme `dictee-copier` ; donner le dossier.
- [ ] **Step 6 : commit** — `feat(app): la ligne Dicter enregistre le raccourci ou ouvre la fenêtre du bureau`

### Task 8: Les vérifications à la main (l'utilisateur)

Rien à coder. Un paquet de test sur linux.me (`GLIBC_MAX=2.44 DYSFLOW_DESKTOP=1 OUT=dist ./scripts/package.sh`), puis, par bureau :

- **GNOME 48 et plus (Wayland)** : au premier lancement, la fenêtre du bureau propose Ctrl+Alt+D ; l'accepter ; Ctrl+Alt+D depuis une autre app ouvre la pilule, un second appui finit. Relancer l'app : aucune nouvelle fenêtre. Si GNOME refuse l'app (identifiant non reconnu sans fichier `.desktop` installé), la ligne montre la commande : le noter, c'est le risque connu de ce lot.
- **KDE (Wayland)** : les mêmes gestes ; « Choisir le raccourci… » rouvre la fenêtre du bureau.
- **GNOME/KDE** : `~/.local/share/applications/org.koumalabs.Dysflow.desktop` est créé au premier lancement (ou sous `$XDG_DATA_HOME/applications`), son `Exec` désigne le binaire lancé ; `dist/app.log` ne dit plus « App info not found ».
- **Premier lancement** : supprimer `~/.local/share/applications/org.koumalabs.Dysflow.desktop`, lancer une fois : le raccourci marche dès ce premier lancement (l'app reprend l'enregistrement le temps que le bureau voie l'entrée).
- **Hyprland** : aucune fenêtre du bureau ; la ligne « Dicter » montre la liaison (`bind = CTRL ALT, D, global, org.koumalabs.Dysflow:dicter`, ou `hl.bind(…)` si `~/.config/hypr/hyprland.lua` existe) : « Copier la ligne », l'ajouter à la config, recharger Hyprland (`hyprctl reload`), puis Ctrl+Alt+D depuis une autre app ouvre la pilule ; `hyprctl globalshortcuts` liste `org.koumalabs.Dysflow:dicter`. L'app n'a rien écrit dans la config de Hyprland.
  - Si `hyprland.lua` et `hyprland.conf` existent tous deux, vérifier lequel Hyprland charge (la ligne « Dicter » suppose `hyprland.lua` dès qu'il existe).
- **Chaque bureau à portail (GNOME 48+, KDE, Hyprland)**, après avoir accepté le raccourci une fois :
  - relancer l'app, puis Ctrl+Alt+D depuis une autre app **sans ouvrir les réglages** : la pilule s'ouvre (l'app relie le raccourci à chaque lancement ; KDE ≥ 6.7.4 n'active que les raccourcis liés dans la session en cours) ;
  - **aucune fenêtre du bureau au second lancement** (le lien silencieux d'un raccourci déjà connu). Limite connue : KDE < 6.4 peut rouvrir sa fenêtre à chaque lancement ; le noter avec la version de KDE (`plasmashell --version`) et de `xdg-desktop-portal-kde`.
  - **un raccourci retiré dans les réglages du bureau est reproposé une fois au lancement suivant** (la fenêtre du bureau s'ouvre au lien) ;
  - retirer le raccourci dans les réglages du bureau, relancer, **refuser la fenêtre**, relancer : **aucune fenêtre** ; la ligne dit « Aucun » et « Choisir le raccourci… » rouvre la fenêtre.
- **X11** (session GNOME ou KDE sur Xorg) : Ctrl+Alt+D marche sans fenêtre, aussi avec Verr. Num ; Échap annule pendant la dictée et seulement pendant ; changer de raccourci dans les réglages ; une combinaison déjà prise (par exemple celle d'une autre app) affiche le message.
  - **Alt+Tab pendant l'enregistreur**, puis le raccourci dans une autre app : l'enregistreur s'est fermé, le raccourci marche.
  - **Xfce** : Ctrl+Alt+D est déjà pris par le bureau ; noter ce que montre la ligne « Dicter » au lancement (Ruling 12 : le message n'est dit que dans les réglages).
- **Windows** : les mêmes gestes qu'X11 (dont Alt+Tab pendant l'enregistreur).
  - **AZERTY** : un raccourci Ctrl+Alt+E ou Ctrl+Alt+0 volerait € ou @ (AltGr = Ctrl+Alt sous Windows) ; avec un tel raccourci posé, taper € et @ dans une autre app et noter ce qui se passe.

---

## Notes pour l'exécution

- Base : `feat/moteurs-modeles` à `d8ad39a` ; branche `feat/raccourci-global`.
- Les règles de `regles.md` du lot précédent valent (linux.me, fondcheck, headless, commandes interdites).
