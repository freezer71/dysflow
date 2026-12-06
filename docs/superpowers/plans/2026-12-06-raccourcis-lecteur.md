# Raccourcis du lecteur (Windows et Linux) — plan de mise en œuvre

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** « Lire la sélection » (Ctrl+Alt+Espace) et « Afficher / masquer le lecteur » (Ctrl+Alt+S) dans l'app de bureau GPUI, sous Windows et Linux, modifiables comme le raccourci de la dictée.

**Architecture:** Une chaîne de sources de capture (`app/src/capture/`), sans plateforme dans son cœur, avec une source par système (UI Automation et Ctrl+C sous Windows, sélection primaire sous Linux), décide de ce qui s'ouvre ; le `Shell` l'exécute (texte ouvert dans le lecteur, ou presse-papiers, ou message). Le service des raccourcis (`hotkey::service`) passe d'une combinaison à trois « actions » (`Action::Dictate`, `ReadSelection`, `ToggleReader`), par la prise directe, le portail (une session, trois identifiants) ou la commande (`--lire`, `--lecteur`).

**Tech Stack:** Rust, GPUI (gpui-pre 0.3.14), windows-sys 0.61.2, `windows` (même version que dans Cargo.lock, pour UI Automation / COM), ashpd (portail), Wayland data-control (module `dictation::wayland` existant).

**Spec:** `docs/superpowers/specs/2026-12-06-raccourcis-lecteur-design.md`

## Global Constraints

- Défauts : `Ctrl+Alt+Space` (lire la sélection), `Ctrl+Alt+S` (afficher / masquer), `Ctrl+Alt+D` (dictée, inchangé).
- Config : `[app] read_shortcut`, `[app] reader_shortcut` ; une config d'avant les lit avec les défauts.
- Commandes : `dysflow-app --lire`, `dysflow-app --lecteur` ; `instance::protocol::VERSION` passe de 1 à 2.
- Identifiants du portail : `dicter` (existant), `lire`, `lecteur`.
- Messages (fr / en), exacts :
  - « Champ sécurisé : rien n'est lu » / « Secure field: nothing is read »
  - « Dysflow est devant : sélectionnez du texte dans une autre app » / « Dysflow is in front: select text in another app »
  - « Sélectionnez ou copiez du texte » / « Select or copy some text »
  - « Déjà pris par « {ligne} » dans Dysflow » / « Already used by “{line}” in Dysflow »
- Le presse-papiers après un Ctrl+C simulé : exactement celui d'avant ; la remise porte les marqueurs transitoires de `dictation::windows_paste`.
- Jamais le texte capturé dans le journal : seulement la source, l'issue et la longueur.
- Essais sans tête : aucun vrai raccourci, presse-papiers, D-Bus, portail, UI Automation ou fenêtre réelle dans `cargo test` ; des doublures derrière des traits. Le vrai Windows : `scripts/bout-en-bout-windows.ps1` sur la CI.
- Code Windows vérifié depuis le Mac par un crate de contrôle `cargo clippy --offline --target x86_64-pc-windows-msvc -- -D warnings` (le crate complet échoue sur ring, c'est connu) ; rustfmt fichier par fichier avec `--config skip_children=true` ; `CARGO_BUILD_JOBS=4`.
- Commits en français, terminés par `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. Deux appuis rapides sur Ctrl+Alt+Espace : la seconde capture est ignorée tant que la première court (jamais deux Ctrl+C ni deux ouvertures) — essai de la tâche 3.
2. Un Ctrl+C dont la copie arrive après le délai de 250 ms : le presse-papiers de l'utilisateur n'est pas écrasé par la remise d'un état périmé — essai pur de la tâche 5 (`restore_after_copy`).
3. La combinaison d'une ligne choisie égale à celle d'une autre ligne de Dysflow : refusée avec le message qui nomme l'autre ligne, l'ancienne combinaison reste tenue — essai de la tâche 7.
4. Ctrl+Alt+S alors que le lecteur n'a jamais été ouvert (app lancée en fond) : il s'ouvre — essai de la tâche 3.
5. Une instance v1 qui tourne reçoit `--lire` d'un binaire v2 : le message « autre version » existant, code de sortie non nul — essai de la tâche 4.

---

### Task 1: Les actions et leurs réglages

**Files:**
- Modify: `src/config.rs` (champs `read_shortcut`, `reader_shortcut` d'`AppConfig`, défauts, essai de lecture d'une ancienne config)
- Modify: `src/reader/settings.rs` (`SettingsView` et `SettingsPatch` : les deux champs)
- Create: `app/src/hotkey/action.rs`
- Modify: `app/src/hotkey/mod.rs` (`pub mod action; pub use action::Action;`)

**Interfaces:**
- Produces:
  - `pub enum Action { Dictate, ReadSelection, ToggleReader }` (`Clone, Copy, PartialEq, Eq, Hash, Debug`), `Action::ALL: [Action; 3]` dans cet ordre.
  - `Action::portal_id(self) -> &'static str` : `"dicter"`, `"lire"`, `"lecteur"`.
  - `Action::command(self) -> &'static str` : `"--dicter"`, `"--lire"`, `"--lecteur"`.
  - `Action::default_combo(self) -> Hotkey` : `Ctrl+Alt+D`, `Ctrl+Alt+Space`, `Ctrl+Alt+S`.
  - `Action::title(self) -> &'static str` : « Dicter » / « Lire la sélection » / « Afficher / masquer le lecteur » (et en anglais : « Dictate », « Read the selection », « Show / hide the reader »).
  - `Action::setting(self, view: &SettingsView) -> &str` et `Action::patch(self, combo: &Hotkey) -> SettingsPatch` (le bon champ : `dictation_shortcut`, `read_shortcut`, `reader_shortcut`).
  - `AppConfig.read_shortcut: String`, `AppConfig.reader_shortcut: String` ; `SettingsView`/`SettingsPatch` : mêmes noms.

- [ ] **Step 1: Essais qui échouent**

Dans `src/config.rs` :
```rust
#[test]
fn an_old_config_reads_the_reader_shortcuts_with_their_defaults() {
    let parsed: Config = toml::from_str("[app]\ndictation_shortcut = \"Ctrl+Alt+D\"\n").unwrap();
    assert_eq!(parsed.app.read_shortcut, "Ctrl+Alt+Space");
    assert_eq!(parsed.app.reader_shortcut, "Ctrl+Alt+S");
}
```
Dans `app/src/hotkey/action.rs` :
```rust
#[test]
fn each_action_has_its_id_command_and_default() {
    assert_eq!(Action::ALL.map(Action::portal_id), ["dicter", "lire", "lecteur"]);
    assert_eq!(Action::ALL.map(Action::command), ["--dicter", "--lire", "--lecteur"]);
    assert_eq!(Action::ReadSelection.default_combo().to_string(), "Ctrl+Alt+Space");
    assert_eq!(Action::ToggleReader.default_combo().to_string(), "Ctrl+Alt+S");
}

#[test]
fn each_action_reads_and_writes_its_own_setting() {
    let mut view = SettingsView::of(&Config::default());
    view.read_shortcut = "Ctrl+Alt+L".into();
    assert_eq!(Action::ReadSelection.setting(&view), "Ctrl+Alt+L");
    let combo = Hotkey::parse("Ctrl+Alt+R").unwrap();
    assert_eq!(Action::ToggleReader.patch(&combo).reader_shortcut.as_deref(), Some("Ctrl+Alt+R"));
    assert_eq!(Action::ToggleReader.patch(&combo).read_shortcut, None);
}
```
(Prendre la forme d'essai déjà utilisée par `an_old_config_without_a_dictation_shortcut_reads_with_ctrl_alt_d` pour la lecture de config, si elle diffère.)

- [ ] **Step 2:** `cargo test -p dysflow config::tests::an_old_config_reads` et `cargo test -p dysflow-app --lib hotkey::action` → échec (champs et module absents).
- [ ] **Step 3:** Ajouter les champs (avec `#[serde(default = …)]` comme `dictation_shortcut`), la copie dans `SettingsView::of` et `SettingsPatch::apply`, puis `action.rs`.
- [ ] **Step 4:** Les deux commandes passent ; `cargo test -p dysflow --lib` et `cargo test -p dysflow-app` entiers passent.
- [ ] **Step 5:** Commit « feat(app): les actions des trois raccourcis et leurs réglages ».

### Task 2: La chaîne de capture et la décision de lecture

**Files:**
- Create: `app/src/capture/mod.rs`
- Modify: `app/src/lib.rs` (`pub mod capture;`)

**Interfaces:**
- Produces:
  - `pub enum CaptureOutcome { Text(String), NoSelection, Unsupported, Veto(Veto) }` (`Clone, PartialEq, Debug`).
  - `pub enum Veto { Secure, OwnApp }`.
  - `pub trait TextSource: Send + Sync { fn name(&self) -> &'static str; fn outcome(&self) -> CaptureOutcome; }` — **bloquant**, appelé hors du fil de l'interface.
  - `pub struct CaptureChain { sources: Vec<Arc<dyn TextSource>> }`, `CaptureChain::new(sources)`, `fn capture(&self) -> CaptureOutcome` : la première réponse autre que `Unsupported` l'emporte ; chaque source écrit une ligne au journal : `dysflow: lire : {name} : {issue}` où l'issue est `texte, {n} caractères`, `rien de sélectionné`, `ne sait pas`, `veto : champ sécurisé`, `veto : Dysflow devant`.
  - `pub enum ReadStep { Open(String), Clipboard, Say(&'static str) }` et `pub fn read_step(outcome: CaptureOutcome) -> ReadStep` : `Text` → `Open`, `NoSelection`/`Unsupported` → `Clipboard`, `Veto(Secure)` → `Say(secure_text())`, `Veto(OwnApp)` → `Say(own_app_text())`.
  - `pub fn secure_text()`, `own_app_text()`, `nothing_text()` → les messages exacts des Global Constraints.

- [ ] **Step 1: Essais qui échouent** (une doublure `Fixed(&'static str, CaptureOutcome)` qui compte ses appels) :
```rust
#[test]
fn the_first_source_that_answers_wins() {
    let a = Fixed::new("a", CaptureOutcome::Unsupported);
    let b = Fixed::new("b", CaptureOutcome::Text("Bonjour".into()));
    let c = Fixed::new("c", CaptureOutcome::Text("jamais".into()));
    let chain = CaptureChain::new(vec![a.clone(), b.clone(), c.clone()]);
    assert_eq!(chain.capture(), CaptureOutcome::Text("Bonjour".into()));
    assert_eq!((a.calls(), b.calls(), c.calls()), (1, 1, 0));
}

#[test]
fn no_selection_and_vetoes_stop_the_chain() {
    for stop in [CaptureOutcome::NoSelection, CaptureOutcome::Veto(Veto::Secure), CaptureOutcome::Veto(Veto::OwnApp)] {
        let next = Fixed::new("copie", CaptureOutcome::Text("x".into()));
        let chain = CaptureChain::new(vec![Fixed::new("uia", stop.clone()), next.clone()]);
        assert_eq!(chain.capture(), stop);
        assert_eq!(next.calls(), 0, "pas de Ctrl+C après une réponse");
    }
}

#[test]
fn each_outcome_becomes_a_step() {
    with_ui_lang(UiLang::Fr, || {
        assert_eq!(read_step(CaptureOutcome::Text("t".into())), ReadStep::Open("t".into()));
        assert_eq!(read_step(CaptureOutcome::NoSelection), ReadStep::Clipboard);
        assert_eq!(read_step(CaptureOutcome::Unsupported), ReadStep::Clipboard);
        assert_eq!(read_step(CaptureOutcome::Veto(Veto::Secure)), ReadStep::Say("Champ sécurisé : rien n'est lu"));
        assert_eq!(read_step(CaptureOutcome::Veto(Veto::OwnApp)), ReadStep::Say("Dysflow est devant : sélectionnez du texte dans une autre app"));
    });
}

#[test]
fn an_empty_chain_reads_the_clipboard() {
    assert_eq!(CaptureChain::new(vec![]).capture(), CaptureOutcome::Unsupported);
}
```
- [ ] **Step 2:** `cargo test -p dysflow-app --lib capture` → échec.
- [ ] **Step 3:** Écrire `capture/mod.rs`.
- [ ] **Step 4:** Passe.
- [ ] **Step 5:** Commit « feat(capture): la chaîne de capture de « Lire la sélection » ».

### Task 3: Le Shell lit la sélection et masque le lecteur

**Files:**
- Modify: `src/reader/command.rs` et son application dans `src/reader/` (`Command::Play` : démarre la voix si elle est arrêtée, ne fait rien sinon ; ouvrir un texte ne lance pas la voix aujourd'hui)
- Modify: `app/src/shell.rs`
- Modify: `app/src/window.rs` (`MainWindow::say` devient `pub`, et `MainWindow::read_clipboard_then(cx)` : `paste` qui, sur un presse-papiers vide, dit `nothing_text()`)
- Test: `app/tests/read_selection.rs` (nouveau)

**Interfaces:**
- Consumes: `CaptureChain`, `ReadStep`, `read_step` (tâche 2).
- Produces:
  - `Shell::set_capture(&mut self, chain: Arc<CaptureChain>)` (le système la donne dans `lib.rs` ; les essais une doublure). Sans chaîne : `CaptureOutcome::Unsupported`.
  - `Shell::read_selection(&mut self, cx) -> Answer` : si une capture court déjà, rien (`Answer::Ok`) ; sinon la chaîne sur l'exécuteur d'arrière-plan, puis selon `ReadStep` : `Open(text)` → `session.send(Request::OpenText { markdown: text, source: "selection".into() })`, `session.send(Request::Command(Command::Play))` puis `show_reader(None)` (le presse-papiers ouvert par ce chemin envoie aussi `Play`) ; `Clipboard` → `show_reader(None)` puis `main.read_clipboard_then(cx)` ; `Say(m)` → `show_reader(None)` puis `main.say(m)`.
  - `Shell::toggle_reader(&mut self, cx) -> Answer` : lecteur ouvert **et** sa fenêtre active (`window.is_window_active()`) → `session.send(Request::Command(Command::Pause))` puis `window.minimize_window()` ; sinon `show_reader(None)`.
  - `pub fn capture_busy(&self) -> bool` (pour l'essai).

- [ ] **Step 1: Essais qui échouent** dans `app/tests/read_selection.rs` (même montage que `tests/background.rs` : `shell(cx, TrayStatus::Shown)`, session silencieuse ; une doublure `Fixed` de source, et une `Gate` dont `outcome` attend un `async_channel` pour simuler une capture lente) :
  - `a_selection_opens_in_the_reader_and_shows_it` : chaîne → `Text("Bonjour à tous.")` ; après `read_selection` et `run_until_parked`, le lecteur est ouvert et `session.snapshot()` montre le document de source `selection`.
  - `a_second_press_while_capturing_is_ignored` : avec `Gate`, deux `read_selection` ; la source n'est appelée qu'une fois ; `capture_busy()` vrai puis faux après l'ouverture de la porte.
  - `a_secure_field_says_so_and_opens_nothing` : `Veto(Secure)` → le message du lecteur vaut « Champ sécurisé : rien n'est lu », aucun document ouvert.
  - `toggle_opens_a_reader_never_opened` (Review Focus 4) : app en fond, `toggle_reader` → lecteur ouvert.
  - `toggle_hides_an_active_reader_and_pauses` : lecteur ouvert et actif → après `toggle_reader`, une commande `Pause` reçue par la session (doublure de session existante qui enregistre ses requêtes, sinon `snapshot().playing == false`) et la fenêtre réduite (sur la plateforme de test, vérifier par l'état que GPUI expose ; s'il n'en expose aucun, l'essai vérifie la pause et qu'aucune fenêtre n'est fermée).
  - Dans `src/reader/`, `play_starts_a_stopped_voice_and_leaves_a_playing_one` : après `open_text`, `Command::Play` → en lecture ; un second `Play` → toujours en lecture (pas de bascule).
  - `a_selection_opens_in_the_reader_and_shows_it` vérifie aussi que la session a reçu `Play` après `OpenText`.
- [ ] **Step 2:** `cargo test -p dysflow-app --test read_selection` → échec.
- [ ] **Step 3:** Écrire les méthodes.
- [ ] **Step 4:** Passe ; `cargo test -p dysflow-app` entier passe.
- [ ] **Step 5:** Commit « feat(app): lire la sélection et masquer le lecteur depuis le Shell ».

### Task 4: Les ordres et les commandes `--lire`, `--lecteur`

**Files:**
- Modify: `app/src/instance/protocol.rs` (`Order::ReadSelection`, `Order::ToggleReader`, leur encodage ; `VERSION = 2`)
- Modify: `app/src/launch.rs` (`Mode::ReadSelection`, `Mode::ToggleReader`, l'analyse de `--lire`, `--lecteur`, `order()`)
- Modify: `app/src/shell.rs` (`order` : les deux ordres appellent la tâche 3)
- Modify: `app/src/lib.rs` (le `match launch.mode` : les deux modes lancent l'ordre comme `Mode::Dictate`)

**Interfaces:**
- Consumes: `Shell::read_selection`, `Shell::toggle_reader` (tâche 3).
- Produces: `Order::ReadSelection`, `Order::ToggleReader`, `Mode::ReadSelection`, `Mode::ToggleReader`.

- [ ] **Step 1: Essais qui échouent** (à côté de ceux de `--dicter` dans `launch.rs` et `protocol.rs`) :
```rust
assert_eq!(parse(args(&["--lire"])).unwrap().mode, Mode::ReadSelection);
assert_eq!(parse(args(&["--lecteur"])).unwrap().mode, Mode::ToggleReader);
assert_eq!(parse(args(&["--lire"])).unwrap().order(), Some(Order::ReadSelection));
assert!(parse(args(&["--lire", "a.pdf"])).is_err());
```
Le codage aller-retour des deux ordres dans `protocol.rs`, et (Review Focus 5) une réponse `Answer::Version(1)` à `Order::ReadSelection` qui donne, par `launch::outcome`, un code non nul et le message existant.
- [ ] **Step 2:** Échec. **Step 3:** Écrire. **Step 4:** Passe (`cargo test -p dysflow-app`).
- [ ] **Step 5:** Commit « feat(app): les commandes --lire et --lecteur ».

### Task 5: Les sources de Windows

**Files:**
- Create: `app/src/capture/windows_uia.rs` (`#[cfg(windows)]` pour le système, parties pures partout)
- Create: `app/src/capture/windows_copy.rs` (idem)
- Modify: `app/src/dictation/windows_paste.rs` (rendre `pub(crate)` ce que la copie réutilise : `Board`, `Open`, `wait_for_release`, `send_keys`, `what_to_restore`, `formats_to_save`)
- Modify: `app/Cargo.toml` (dépendance `windows` sous `cfg(windows)`, à la version de Cargo.lock, features `Win32_UI_Accessibility`, `Win32_System_Com`, `Win32_Foundation`, `Win32_System_Variant`, `Win32_System_Ole` au besoin)
- Modify: `app/src/lib.rs` (sous Windows : `CaptureChain::new(vec![Uia, CtrlC])` donnée au Shell)

**Interfaces:**
- Consumes: `TextSource`, `CaptureOutcome`, `Veto` (tâche 2).
- Produces:
  - `pub fn uia_outcome(focus: Option<Focused>) -> CaptureOutcome` (pur) avec `pub struct Focused { pub own_process: bool, pub password: bool, pub selection: Option<String> }` (`selection: None` = pas de `TextPattern`).
  - `pub struct Uia;` qui implémente `TextSource` (`name` = `"UIA"`) : un fil COM (MTA) par appel, `IUIAutomation::GetFocusedElement`, `UIA_IsPasswordPropertyId`, `CurrentProcessId` comparé à `GetCurrentProcessId`, `TextPattern::GetSelection` → textes joints par `\n`.
  - `pub enum Seen { Unchanged, Copied(Option<String>) }` et `pub fn copy_outcome(seen: Seen) -> CaptureOutcome` (pur) : `Unchanged` → `Unsupported` ; `Copied(Some(t))` non blanc → `Text(t)` ; `Copied(None|blanc)` → `NoSelection`.
  - `pub fn restore_after_copy(sequence_at_copy: u32, sequence_now: u32) -> bool` (pur, Review Focus 2) : on ne remet que si personne d'autre n'a écrit depuis la copie lue.
  - `pub struct CtrlC;` qui implémente `TextSource` (`name` = `"Ctrl+C"`) : premier plan à Dysflow → `Veto(OwnApp)` ; sauvegarde (formats de `windows_paste`), attente du relâchement d'Alt/Maj/Win, Ctrl+C par `SendInput`, attente du changement de `GetClipboardSequenceNumber` (250 ms, sondage 10 ms), lecture de `CF_UNICODETEXT`, puis remise avec les marqueurs transitoires si `restore_after_copy`.

- [ ] **Step 1: Essais purs qui échouent** :
```rust
#[test]
fn uia_answers_like_the_mac_accessibility() {
    let f = |own, password, selection: Option<&str>| Some(Focused { own_process: own, password, selection: selection.map(str::to_owned) });
    assert_eq!(uia_outcome(None), CaptureOutcome::Unsupported);
    assert_eq!(uia_outcome(f(true, false, Some("x"))), CaptureOutcome::Veto(Veto::OwnApp));
    assert_eq!(uia_outcome(f(false, true, Some("x"))), CaptureOutcome::Veto(Veto::Secure));
    assert_eq!(uia_outcome(f(false, false, None)), CaptureOutcome::Unsupported);
    assert_eq!(uia_outcome(f(false, false, Some("  "))), CaptureOutcome::NoSelection);
    assert_eq!(uia_outcome(f(false, false, Some("Bonjour"))), CaptureOutcome::Text("Bonjour".into()));
}

#[test]
fn a_copy_that_never_came_is_not_an_answer() {
    assert_eq!(copy_outcome(Seen::Unchanged), CaptureOutcome::Unsupported);
    assert_eq!(copy_outcome(Seen::Copied(None)), CaptureOutcome::NoSelection);
    assert_eq!(copy_outcome(Seen::Copied(Some("Salut".into()))), CaptureOutcome::Text("Salut".into()));
}

#[test]
fn the_clipboard_comes_back_only_if_nobody_wrote_after_the_copy() {
    assert!(restore_after_copy(41, 41));
    assert!(!restore_after_copy(41, 42));
}
```
- [ ] **Step 2:** Échec. **Step 3:** Écrire les parties pures, puis le système (`#[cfg(windows)]`).
- [ ] **Step 4:** Essais purs passent sur le Mac ; crate de contrôle Windows (`#[path]` vers les deux fichiers et ce qu'ils utilisent de `windows_paste`) : clippy `-D warnings` propre. Cargo.lock : seule l'arête `windows` → `dysflow-app` ajoutée (`git diff Cargo.lock`).
- [ ] **Step 5:** Commit « feat(windows): lire la sélection par UI Automation, Ctrl+C en repli ».

### Task 6: Les sources de Linux

**Files:**
- Create: `app/src/capture/linux.rs`
- Modify: `app/src/dictation/wayland/clipboard.rs` (lecture de la sélection primaire et du presse-papiers par data-control, sans focus)
- Modify: `app/src/shell.rs` (le cas « après le focus »)
- Modify: `app/src/lib.rs` (la chaîne de Linux)

**Interfaces:**
- Consumes: `TextSource`, `CaptureOutcome`, `Shell::read_selection` (tâches 2, 3).
- Produces:
  - `pub fn primary_outcome(text: Option<String>) -> CaptureOutcome` (pur) : texte non blanc → `Text`, sinon `Unsupported`.
  - `pub struct DataControlPrimary` (`name` = `"primaire (data-control)"`) : `TextSource` par la connexion de `dictation::wayland`.
  - `pub enum LinuxCapture { Direct(CaptureChain), AfterFocus }` et `pub fn linux_capture(x11: bool, data_control: bool) -> LinuxCapture` : X11 → `Direct` (la primaire lue par GPUI `cx.read_from_primary()` côté Shell, voir ci-dessous) ; Wayland avec data-control → `Direct(vec![DataControlPrimary])` ; sinon `AfterFocus`.
  - `Shell::set_after_focus(&mut self, on: bool)` : `read_selection` affiche d'abord le lecteur, puis, sur la fenêtre active, lit `cx.read_from_primary()` (texte → `Open`), sinon `read_clipboard_then`.
  - Sous X11, `read_selection` lit d'abord `cx.read_from_primary()` sur le fil de l'interface (GPUI, sans focus) avant la chaîne ; le résultat passe par `primary_outcome`.

- [ ] **Step 1: Essais qui échouent** :
```rust
#[test]
fn the_primary_selection_reads_or_falls_through() {
    assert_eq!(primary_outcome(Some("Bonjour".into())), CaptureOutcome::Text("Bonjour".into()));
    assert_eq!(primary_outcome(Some(" \n".into())), CaptureOutcome::Unsupported);
    assert_eq!(primary_outcome(None), CaptureOutcome::Unsupported);
}

#[test]
fn each_linux_session_gets_its_way_of_reading() {
    assert!(matches!(linux_capture(true, false), LinuxCapture::Direct(_)));
    assert!(matches!(linux_capture(false, true), LinuxCapture::Direct(_)));
    assert!(matches!(linux_capture(false, false), LinuxCapture::AfterFocus));
}
```
et dans `app/tests/read_selection.rs`, `after_focus_reads_the_primary_once_the_reader_is_shown` : `set_after_focus(true)`, la plateforme de test de GPUI avec un texte primaire posé (`cx.write_to_primary`) ; après `read_selection`, le document ouvert a la source `selection`.
- [ ] **Step 2:** Échec. **Step 3:** Écrire. **Step 4:** Passe ; la CI Linux (clippy `--features dictation`) le confirmera.
- [ ] **Step 5:** Commit « feat(linux): lire la sélection primaire ».

### Task 7: Trois raccourcis par la prise directe (Windows, X11)

**Files:**
- Modify: `app/src/hotkey/service.rs`
- Test: `app/tests/shortcut.rs` (les essais existants du service, avec `FakeGrabber`)

**Interfaces:**
- Consumes: `Action` (tâche 1), `Shell::read_selection`, `Shell::toggle_reader` (tâche 3).
- Produces:
  - Le service tient une `Slot { combo: Hotkey, state: ShortcutState, held: Option<Box<dyn Grab>>, wanted_back: bool }` par `Action` ; `state(&self, action: Action) -> &ShortcutState`, `set_combo(&mut self, action, combo, cx)`, `suspend(&mut self, cx)` et `resume(&mut self, cx)` agissent sur les trois prises (spec, choix 4).
  - `impl EventEmitter<Action> for ShortcutService` : un appui sur la combinaison d'une action émet l'action ; `Action::Dictate` garde aussi son chemin vers `DictationRequests` (Échap inchangé). Le `Shell` s'abonne et appelle `read_selection` / `toggle_reader`.
  - `pub enum ShortcutError` gagne `Duplicate(Action)` ; son `message()` donne « Déjà pris par « {Action::title} » dans Dysflow ».
  - Les combinaisons lues au lancement viennent de `Action::setting`, écrites par `Action::patch`.

- [ ] **Step 1: Essais qui échouent** (adapter les essais existants à `state(Action::Dictate)`, sans changer ce qu'ils vérifient) :
  - `the_three_defaults_are_taken_at_launch` : `FakeGrabber` voit `Ctrl+Alt+D`, `Ctrl+Alt+Space`, `Ctrl+Alt+S` pris.
  - `a_press_on_the_read_combo_emits_read_selection` : appui simulé de `Ctrl+Alt+Space` → l'événement `Action::ReadSelection` reçu par un abonné, aucune requête de dictée.
  - `a_combo_used_by_another_line_is_refused` (Review Focus 3) : `set_combo(ToggleReader, Ctrl+Alt+D)` → `state(ToggleReader)` vaut `Grab { combo: Ctrl+Alt+S, error: Some(Duplicate(Dictate)) }`, `Ctrl+Alt+S` reste tenue, rien n'est écrit dans les réglages.
  - `the_recorder_releases_all_three` : `suspend` → les trois lâchées ; `resume` → les trois reprises.
- [ ] **Step 2:** Échec. **Step 3:** Écrire. **Step 4:** `cargo test -p dysflow-app` entier passe.
- [ ] **Step 5:** Commit « feat(hotkey): trois raccourcis par la prise directe ».

### Task 8: Trois raccourcis par le portail et sous Hyprland

**Files:**
- Modify: `app/src/hotkey/portal.rs` (`BindShortcuts` avec les trois identifiants ; `trigger_of(id, …)` ; `PortalEvent::Ready`/`Bound` portent `triggers: Vec<(Action, Option<String>)>` ; `Activated(Action)`)
- Modify: `app/src/hotkey/hyprland.rs` (`hyprland_line(action, combo, lua)` : `{APP_ID}:{action.portal_id()}`)
- Modify: `app/src/hotkey/service.rs` (états `Portal` par action ; trois lignes Hyprland)
- Test: les essais existants du portail et de Hyprland, avec `FakePortal`

**Interfaces:**
- Consumes: `Action` (tâche 1), le service de la tâche 7.
- Produces: `ShortcutService::hyprland_line(&self, action: Action) -> Option<String>`.

- [ ] **Step 1: Essais qui échouent** :
  - `the_portal_binds_the_three_shortcuts_in_one_session` : `FakePortal` reçoit un seul `BindShortcuts` avec `["dicter", "lire", "lecteur"]`.
  - `an_activation_of_lire_emits_read_selection`.
  - `hyprland_gets_one_line_per_action` : `hyprland_line(Action::ReadSelection, &Ctrl+Alt+Space, false)` vaut `"bind = CTRL ALT, SPACE, global, org.koumalabs.Dysflow:lire"` (la forme exacte de la ligne existante de la dictée, identifiant changé).
  - `trigger_of` : l'identifiant demandé seulement.
- [ ] **Step 2:** Échec. **Step 3:** Écrire. **Step 4:** Passe.
- [ ] **Step 5:** Commit « feat(hotkey): les trois raccourcis par le portail et sous Hyprland ».

### Task 9: Les lignes des réglages

**Files:**
- Modify: `app/src/settings/view.rs` (`shortcut_row` grisé remplacé : chaque action a la ligne de la dictée — enregistreur, portail, ligne Hyprland, commande — paramétrée par `Action`)
- Test: `app/tests/settings.rs`

**Interfaces:**
- Consumes: `ShortcutService::state(action)`, `set_combo(action, …)`, `hyprland_line(action)` (tâches 7, 8), `Action::title`.
- Produces: `fn action_shortcut_row(&self, action: Action, p, first, window, cx) -> gpui::Div` (l'ancienne `dictation_shortcut_row` en devient le cas `Action::Dictate`).

- [ ] **Step 1: Essais qui échouent** :
  - `the_read_row_records_a_new_combo` : clic sur `settings-shortcut-read`, `Ctrl+Alt+L` tapé → `set_combo(ReadSelection, Ctrl+Alt+L)` ; la ligne montre « Ctrl+Alt+L ».
  - `a_duplicate_combo_is_said_on_its_row` : l'erreur `Duplicate(Dictate)` montre « Déjà pris par « Dicter » dans Dysflow ».
  - Plus aucune ligne de raccourci ne montre « pas encore disponible » (sous Windows / X11 / portail).
- [ ] **Step 2:** Échec. **Step 3:** Écrire. **Step 4:** Passe.
- [ ] **Step 5:** Commit « feat(settings): les raccourcis du lecteur se modifient ».

### Task 10: Le bout en bout Windows

**Files:**
- Modify: `scripts/bout-en-bout-windows.ps1` (encodage UTF-8 avec BOM conservé)

- [ ] **Step 1:** Ajouter, après la dictée 2 (le lecteur rouvert d'abord par Ctrl+Alt+S) :
  - **Ctrl+Alt+S** : le lecteur s'affiche ; un second Ctrl+Alt+S le réduit (`IsIconic`) ; un troisième le ramène.
  - **Lire la sélection** : le Bloc-notes reçoit « Bonjour, ceci est un essai de lecture. », Ctrl+A ; presse-papiers = sentinelle ; Ctrl+Alt+Espace ; vérifier dans `dysflow-app.log` la ligne `lire : UIA : texte` (ou `Ctrl+C : texte`) et un document ouvert (le titre du lecteur, lu par l'accessibilité, contient « Bonjour ») ; le presse-papiers vaut toujours la sentinelle.
  - **Sans sélection** : clic à la fin du texte du Bloc-notes, presse-papiers = « Texte du presse-papiers. », Ctrl+Alt+Espace → le lecteur montre ce texte.
- [ ] **Step 2:** Pousser ; le workflow « Bout en bout Windows » passe ; regarder les captures jointes.
- [ ] **Step 3:** Commit « ci(windows): le bout en bout lit la sélection et masque le lecteur ».
