# La saisie de la dictée sous Wayland (Hyprland, wlroots) — plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal :** sous Wayland, le texte dicté se colle tout seul dans l'app où l'on écrit (Hyprland, Sway et tout bureau qui offre les deux protocoles), ou à défaut se copie tout seul ; le bouton « Copier » ne reste que le dernier plancher.

**Architecture :** un trait `Deliverer` (à doublure) que le contrôleur de la dictée appelle quand le presse-papiers de GPUI est hors de portée (Wayland). Sa vraie version, Linux seulement, tient sa propre connexion Wayland dans un fil `dysflow-saisie` (calloop) : le presse-papiers par `ext-data-control-v1` (sinon `zwlr-data-control-unstable-v1`), Ctrl+V par `zwp_virtual_keyboard_v1`, l'ancien contenu gardé puis remis 500 ms après le collage s'il n'a pas changé. La marche (`Flow`) gagne une phase `Delivering` et l'entrée `Delivered`, qui mène à « rien à dire » (collé), à « Texte copié : Ctrl+V pour le coller » (copié) ou à la pilule avec « Copier » (rien n'a marché).

**Tech Stack :** Rust, GPUI (`gpui-pre =0.3.14`), `wayland-client =0.31.15`, `wayland-protocols =0.32.13` (features `client`, `staging`), `wayland-protocols-wlr =0.3.12` (feature `client`), `wayland-scanner =0.31.11` (le clavier virtuel, généré depuis son XML), `calloop =0.14.5`, `calloop-wayland-source =0.4.1`, `rustix =1.1.4` (memfd du keymap, tubes), `serde_json` (la fenêtre active de Hyprland) : tous déjà dans Cargo.lock.

**Spec :** `docs/superpowers/specs/2026-11-28-dictee-linux-windows-design.md` (§ « Saisir : envoyer le collage à l'app cible », § « Le presse-papiers sans focus (Wayland) », le geste en tête de la spec, les anti-objectifs). Parité : `macos/Sources/Dictation/TextInserter.swift` (délai de remise 500 ms, texte marqué transitoire, « le clavier est chez Dysflow » → copie seule).

## Global Constraints

- Comme le Mac, la saisie passe **par le presse-papiers** : garder son contenu, y écrire le texte (marqué transitoire), envoyer le raccourci de collage, remettre l'ancien contenu s'il n'a pas changé entre-temps. Jamais de frappe caractère par caractère.
- Anti-objectifs de la spec : la pilule ne prend jamais le clavier ; le contenu du presse-papiers de l'utilisateur n'est jamais perdu sans raison dite ; aucun droit de super-utilisateur, groupe `input` ni règle udev ; chaque chemin qui échoue retombe sur le presse-papiers avec un message, et au pire sur la pilule avec « Copier ».
- Le message de copie est celui d'aujourd'hui : fr « Texte copié : Ctrl+V pour le coller », en « Text copied: press Ctrl+V to paste » (`flow::copied`).
- Délai de remise du presse-papiers : 500 ms après l'envoi de Ctrl+V (`RESTORE_DELAY`, comme `restoreDelay` du Mac).
- Windows, X11 et le Mac ne changent pas (presse-papiers par GPUI, message) : seul le cas `clipboard_reachable == false` (Wayland) prend le nouveau chemin.
- Aucune nouvelle crate dans Cargo.lock : seulement des dépendances directes déjà présentes, épinglées `=` à la version du lock, sous `[target.'cfg(target_os = "linux")'.dependencies]`, chacune avec son commentaire comme les autres. Le XML du clavier virtuel est copié dans `app/protocols/virtual-keyboard-unstable-v1.xml` avec sa licence (MIT, en tête du fichier) et cité dans `licences/` si le paquet y liste les protocoles (vérifier `scripts/package.sh`).
- Tests sans fenêtre réelle, sans son, sans focus, sans micro, sans vrai compositeur Wayland, sans vrai presse-papiers : la vraie saisie passe par le trait `Deliverer` avec doublure ; les vrais chemins se vérifient à la main (tâche 5).
- Aucun réveil périodique à vide : le fil `dysflow-saisie` dort dans calloop jusqu'à un événement Wayland ou un ordre ; la seule minuterie est celle de la remise (500 ms, une fois par collage).
- Le paquet Linux garde son plancher glibc 2.39 (libwayland-client est déjà chargé par GPUI, `dlopen`).
- Chaînes par `tr!` (fr/en) ; commentaires et commits en français.

## Review Focus

1. Le presse-papiers de l'utilisateur après un collage : ce qu'il avait copié avant (texte, image, plusieurs formats) revient, sauf s'il a copié autre chose pendant les 500 ms ; une lecture trop lente ou trop grosse ne bloque pas le collage et ne remet pas un contenu tronqué.
2. Les touches encore enfoncées du raccourci (Ctrl+Alt de Ctrl+Alt+D) : l'app cible reçoit Ctrl+V, pas Ctrl+Alt+V ; après le collage, le vrai clavier garde sa disposition (AZERTY reste AZERTY).
3. Une fenêtre de Dysflow a le clavier (le lecteur, les réglages) : pas de Ctrl+V vers elle-même ; le texte est copié, avec le message (parité Mac `ownWindow`).
4. Un bureau sans clavier virtuel (KDE, GNOME) ou sans data-control : le texte est copié si possible (message), sinon la pilule garde le texte avec « Copier » — jamais de dictée perdue sans rien dire.
5. Un terminal au premier plan sous Hyprland (kitty, foot, Alacritty…) : Ctrl+Maj+V au lieu de Ctrl+V, sinon le terminal reçoit `^V`.

---

### Task 1 : la marche et le contrôleur savent remettre le texte à un `Deliverer`

**Files :**
- Create : `app/src/dictation/deliver.rs` (le trait, `Delivery`, `FakeDeliverer`)
- Modify : `app/src/dictation/mod.rs` (`pub mod deliver`)
- Modify : `app/src/dictation/flow.rs` (phase `Delivering`, entrée `Delivered`, effet `Deliver`, `Flow::delivering`)
- Modify : `app/src/dictation/controller.rs` (`PillPlatform.deliverer`, l'effet `Deliver`, `copy_last`)
- Test : `app/src/dictation/flow.rs` (module `tests`), `app/tests/dictation.rs`

**Interfaces :**
- Produces :
  - `pub enum Delivery { Pasted, Copied, Unreachable }` (`Debug, Clone, Copy, PartialEq, Eq`).
  - `pub trait Deliverer: Send + Sync { fn paste(&self, text: String) -> BoxFuture<Delivery>; fn copy(&self, text: String) -> BoxFuture<bool>; }` — `BoxFuture` est celui de `hotkey::portal` (`futures_lite::future::Boxed`). `paste` : texte transitoire + raccourci de collage, rend après l'envoi des touches (la remise se fait ensuite, sans attendre) ; `Copied` si le texte est au presse-papiers sans collage possible ; `Unreachable` si rien n'a pu s'écrire. `copy` : une copie ordinaire qui reste, `false` si impossible.
  - `pub struct FakeDeliverer` : `new(paste: Delivery, copy: bool) -> Arc<Self>`, `pasted() -> Vec<String>`, `copied() -> Vec<String>`.
  - `Flow::delivering(self) -> Self` (à chaîner sur `Flow::new(false)`), `Phase::Delivering`, `Input::Delivered(Delivery)`, `Effect::Deliver(String)`.
  - `PillPlatform.deliverer: Option<Arc<dyn Deliverer>>` ; `for_this_system()` le laisse à `None` dans cette tâche (la tâche 4 le pose).

- [ ] **Step 1 : les essais de la marche** (dans `flow.rs`, à côté de `where_the_clipboard_is_reachable_the_text_is_copied_and_said`)

```rust
#[test]
fn a_delivering_flow_hands_the_text_to_the_deliverer_after_the_pill_closes() {
    // Flow::new(false).delivering(), écoute, « bonjour », second appui, Finished(Ok), Timer(closing)
    // → [Remember("bonjour"), Deliver("bonjour")] dans cet ordre, phase Delivering, ni Show ni WriteClipboard.
}
#[test]
fn a_pasted_delivery_ends_without_a_word() {
    // … puis Delivered(Pasted) → [Hide] (sans effet si la pilule est déjà partie), phase Hidden.
}
#[test]
fn a_copied_delivery_says_the_text_is_copied() {
    // … puis Delivered(Copied) → Show, puis Notice("Texte copié : Ctrl+V pour le coller") et sa minuterie NOTICE.
}
#[test]
fn an_unreachable_delivery_keeps_the_text_in_the_pill() {
    // … puis Delivered(Unreachable) → [Show], phase Holding("bonjour") ; Input::Copied ensuite marche comme aujourd'hui.
}
#[test]
fn toggles_and_cancels_while_delivering_change_nothing() {
    // pendant Delivering : Toggle → [], Cancel → [], phase inchangée.
}
#[test]
fn a_mic_failure_then_a_delivery_still_says_the_failure() {
    // micro perdu en écoute, texte rendu : Delivered(Copied) → Failed("<panne>. Texte copié : Ctrl+V pour le coller") ;
    // Delivered(Pasted) → Failed("<panne>") ; Delivered(Unreachable) → Holding (le texte prime, comme aujourd'hui).
}
#[test]
fn without_delivering_wayland_keeps_the_copy_button() {
    // Flow::new(false) sans .delivering() : exactement le comportement d'aujourd'hui (Holding), aucun Deliver.
}
```

- [ ] **Step 2 : les voir échouer** — `cargo test -p dysflow-app --lib dictation::flow` : erreurs de compilation (`delivering`, `Delivered` inconnus).

- [ ] **Step 3 : coder `deliver.rs` et la marche.** Dans `hand_over`, quand `!clipboard_reachable && delivering` : `phase = Delivering`, effets `[Remember(text), Deliver(text)]` ; la panne du micro attend dans `mic_failure` jusqu'à `Delivered`. `Delivered` n'a d'effet qu'en phase `Delivering`.

- [ ] **Step 4 : les essais du contrôleur** (`app/tests/dictation.rs`, avec la plateforme de test de GPUI et `FakeDeliverer`)

```rust
#[gpui::test]
async fn under_wayland_the_dictation_is_pasted_by_the_deliverer(cx: &mut TestAppContext) {
    // PillPlatform { clipboard_reachable: false, deliverer: Some(FakeDeliverer::new(Pasted, true)), … }
    // dictée « bonjour » jusqu'au bout → fake.pasted() == ["bonjour"], phase Hidden, aucune pilule, presse-papiers de GPUI vide.
}
#[gpui::test]
async fn when_a_dysflow_window_has_the_keyboard_the_text_is_only_copied(cx: &mut TestAppContext) {
    // une fenêtre de l'app active (cx.update(|cx| …activate)), même dictée
    // → fake.pasted() vide, presse-papiers de GPUI == "bonjour", Notice « Texte copié : Ctrl+V pour le coller ».
}
#[gpui::test]
async fn copy_last_dictation_under_wayland_copies_through_the_deliverer(cx: &mut TestAppContext) {
    // copy_last avec FakeDeliverer(…, copy: true) → fake.copied() == [dernier texte], pas de pilule ;
    // avec copy: false → la pilule s'ouvre en Holding (comme aujourd'hui).
}
#[gpui::test]
async fn escape_is_released_once_the_text_is_delivered(cx: &mut TestAppContext) {
    // requests.active() reste vrai pendant Delivering, puis faux après Delivered(Pasted).
}
```

- [ ] **Step 5 : coder le contrôleur.** `Effect::Deliver(text)` : si une fenêtre de l'app est active (`cx.active_window().is_some()`), écrire par GPUI et entrer `Delivered(Copied)` ; sinon `deliverer.paste(text)` sur l'exécuteur d'arrière-plan, puis `Delivered(outcome)` (dictée annulée entre-temps : marquée du numéro de dictée comme les autres messages). Sans `deliverer` : `Delivered(Unreachable)`. `Flow` reçoit `.delivering()` quand `platform.deliverer.is_some()`.

- [ ] **Step 6 : tout vert** — `cargo test -p dysflow-app`, `cargo clippy -p dysflow-app --all-targets -- -D warnings` (Mac).

- [ ] **Step 7 : commit** `feat(app): la dictée remet son texte à un moyen de saisie sous Wayland`

---

### Task 2 : les règles pures de la saisie Wayland

**Files :**
- Create : `app/src/dictation/wayland/mod.rs`, `app/src/dictation/wayland/rules.rs` (hors `cfg` : essayé sur le Mac)
- Modify : `app/src/dictation/mod.rs` (`pub mod wayland` ; seul le vrai moyen des tâches 3-4 est sous `cfg(target_os = "linux")`)

**Interfaces :**
- Produces (dans `rules.rs`) :
  - `pub const RESTORE_DELAY: Duration = Duration::from_millis(500);`
  - `pub const TEXT_MIMES: [&str; 5] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "TEXT", "STRING"];`
  - `pub const SECRET_HINT: (&str, &[u8]) = ("x-kde-passwordManagerHint", b"secret");` — offert en plus pour le texte transitoire (les historiques KDE et `cliphist` l'ignorent), jamais pour `copy`.
  - `pub const SAVE_LIMIT: usize = 64 * 1024 * 1024;` (tous formats confondus) et `pub const SAVE_DEADLINE: Duration = Duration::from_millis(300);`
  - `pub struct Saved { pub formats: Vec<(String, Vec<u8>)> }` et `pub fn what_to_restore(offered: &[String], read: Vec<(String, Result<Vec<u8>, ReadError>)>) -> Restore` avec `pub enum ReadError { TooBig, TooSlow, Failed }` et `pub enum Restore { Nothing /* il n'y avait rien */, Formats(Saved), Leave /* lecture incomplète : ne rien remettre plutôt qu'un contenu tronqué */ }`.
  - `pub fn keymap() -> &'static str` : un keymap XKB v1 minimal, trois touches (`Control_L` evdev 29, `Shift_L` evdev 42, `v`/`V` evdev 47), `include "complete"` pour les types et la compatibilité ; terminé par un NUL à l'envoi (fait par la tâche 4).
  - `pub enum Chord { CtrlV, CtrlShiftV }` et `pub fn chord_for(class: Option<&str>) -> Chord` : `CtrlShiftV` pour les classes de terminaux `kitty`, `foot`, `footclient`, `Alacritty`, `org.wezfurlong.wezterm`, `com.mitchellh.ghostty`, `org.gnome.Console`, `org.gnome.Terminal`, `gnome-terminal-server`, `org.kde.konsole`, `konsole`, `xterm-256color`, `XTerm`, `Xfce4-terminal`, `tilix`, `com.raggesilver.BlackBox` (comparaison sans casse) ; `CtrlV` sinon, et sans classe.
  - `pub struct KeyStep { pub modifiers: Option<u32>, pub key: Option<(u32, bool)> }` et `pub fn steps(chord: Chord) -> Vec<KeyStep>` : modificateurs posés (Control `0x4`, plus Shift `0x1`), `v` enfoncé, `v` relâché, modificateurs à 0.
  - `pub fn active_class(json: &str) -> Option<String>` : la clé `class` de la réponse de `j/activewindow` de Hyprland (`None` si vide, absente ou JSON invalide).

- [ ] **Step 1 : les essais** (`rules.rs`, module `tests`)

```rust
#[test] fn a_terminal_gets_ctrl_shift_v() { assert_eq!(chord_for(Some("kitty")), Chord::CtrlShiftV); assert_eq!(chord_for(Some("ALACRITTY")), Chord::CtrlShiftV); }
#[test] fn any_other_app_or_none_gets_ctrl_v() { assert_eq!(chord_for(Some("firefox")), Chord::CtrlV); assert_eq!(chord_for(None), Chord::CtrlV); }
#[test] fn ctrl_v_steps_set_ctrl_press_release_and_clear() {
    // steps(CtrlV) == [mods 0x4, key (47, true), key (47, false), mods 0]
}
#[test] fn ctrl_shift_v_steps_add_shift() { /* premier pas : mods 0x5 */ }
#[test] fn the_keymap_names_the_three_keys() { /* keymap() contient Control_L, Shift_L, « [ v, V ] », <LCTL> = 37, <LFSH> = 50, <AB04> = 55 */ }
#[test] fn an_empty_clipboard_restores_nothing() { assert_eq!(what_to_restore(&[], vec![]), Restore::Nothing); }
#[test] fn every_format_read_is_restored() { /* deux formats lus → Formats avec les deux, dans l'ordre offert */ }
#[test] fn one_format_too_slow_or_too_big_leaves_the_clipboard_alone() { /* → Restore::Leave */ }
#[test] fn the_hyprland_active_window_class_is_read() {
    assert_eq!(active_class(r#"{"class":"kitty","title":"~"}"#).as_deref(), Some("kitty"));
    assert_eq!(active_class(r#"{"class":""}"#), None);
    assert_eq!(active_class("{}"), None);
    assert_eq!(active_class("pas du json"), None);
}
```

- [ ] **Step 2 : les voir échouer**, **Step 3 : coder**, **Step 4 : tout vert** (`cargo test -p dysflow-app --lib dictation::wayland`, clippy).

- [ ] **Step 5 : commit** `feat(app): les règles pures de la saisie sous Wayland`

---

### Task 3 : le presse-papiers Wayland hors de GPUI

**Files :**
- Create : `app/src/dictation/wayland/clipboard.rs` (`#[cfg(target_os = "linux")]`)
- Modify : `app/Cargo.toml` (dépendances Linux ci-dessus, sauf `wayland-scanner`), `Cargo.lock` (arêtes seulement)

**Interfaces :**
- Consumes : `rules::{TEXT_MIMES, SECRET_HINT, SAVE_LIMIT, SAVE_DEADLINE, what_to_restore, Restore, Saved}`.
- Produces :
  - `pub struct Clipboard` — sa propre `wayland_client::Connection::connect_to_env()` (jamais celle de GPUI), une `EventQueue` menée par un fil `dysflow-saisie` sous calloop (`calloop_wayland_source::WaylandSource` et un `calloop::channel` pour les ordres) ; le premier `wl_seat` annoncé ; `ext_data_control_manager_v1` (version 1) s'il est annoncé, sinon `zwlr_data_control_manager_v1` (version ≥ 2), derrière une petite énumération interne qui expose les mêmes appels.
  - `pub fn Clipboard::connect() -> Option<Clipboard>` : `None` sans `WAYLAND_DISPLAY`, sans compositeur, ou sans aucun des deux gestionnaires (une ligne sur stderr qui dit lequel manque, une fois par lancement).
  - `pub fn save(&self) -> Restore` : lit la sélection courante (chaque format offert, par un tube `rustix::pipe` lu sur un fil à part jusqu'à `SAVE_DEADLINE` au total et `SAVE_LIMIT` octets), puis `what_to_restore`.
  - `pub fn set_text(&self, text: &str, transient: bool) -> Result<Owned, String>` : une source qui offre `TEXT_MIMES` (et `SECRET_HINT` si `transient`), sert chaque `send` en écrivant le texte dans le descripteur donné (sur le fil, sans bloquer la boucle : écriture non bloquante ou petit fil par envoi), et devient la sélection. `Owned` dit si la source est toujours la sélection (`still_ours() -> bool`, faux après son événement `cancelled`).
  - `pub fn restore(&self, restore: Restore, owned: &Owned)` : si `owned.still_ours()`, `Formats` → une nouvelle source qui sert les octets gardés (et vit jusqu'à son `cancelled`) ; `Nothing` → `set_selection(None)` ; `Leave` → rien.
  - Le fil ne se réveille que par Wayland ou un ordre ; il finit quand la `Clipboard` est lâchée (ordre de fin par le canal).

- [ ] **Step 1 : vérifier l'API réelle** des crates épinglées dans `~/.cargo/registry/src/*/wayland-protocols-0.32.13/src/` (module `ext::data_control::v1::client`) et `wayland-protocols-wlr-0.3.12` (`data_control::v1::client`), et calloop-wayland-source 0.4.1. Les noter dans le rapport.

- [ ] **Step 2 : compiler et essayer sous Linux** sur linux.me (procédure de `regles.md`) : `cargo test -p dysflow-app` sans et avec `--features dictation`. Aucun essai ne se connecte à un vrai compositeur : `Clipboard::connect()` n'est appelé par aucun essai ; un essai vérifie seulement qu'avec `WAYLAND_DISPLAY` absent de l'environnement donné à une fonction pure (`wants_wayland(env: Option<&str>) -> bool`), on ne tente rien.

- [ ] **Step 3 : commit** `feat(app): le presse-papiers Wayland par data-control, hors de GPUI`

---

### Task 4 : le clavier virtuel, le collage, et le vrai `Deliverer`

**Files :**
- Create : `app/protocols/virtual-keyboard-unstable-v1.xml` (copie exacte du protocole de wlroots/wayland-protocols « virtual-keyboard-unstable-v1 », licence MIT en tête), `app/src/dictation/wayland/keyboard.rs`, `app/src/dictation/wayland/deliverer.rs` (`cfg(target_os = "linux")`)
- Modify : `app/Cargo.toml` (`wayland-scanner =0.31.11`), `app/src/dictation/controller.rs` (`for_this_system` : `deliverer` sous Wayland)
- Test : `app/src/dictation/wayland/deliverer.rs` (logique de séquence par doublures internes)

**Interfaces :**
- Consumes : `rules::{keymap, steps, chord_for, active_class, RESTORE_DELAY}`, `clipboard::Clipboard`, `deliver::{Deliverer, Delivery}`.
- Produces :
  - `keyboard.rs` : le protocole généré par `wayland_scanner::generate_interfaces!`/`generate_client_code!` depuis le XML ; `pub struct VirtualKeyboard` créé sur la même connexion et le même siège que `Clipboard` (`zwp_virtual_keyboard_manager_v1.create_virtual_keyboard(seat)`), keymap envoyé une fois (memfd `rustix::fs::memfd_create`, format 1 = XKB v1, taille avec le NUL) ; `pub fn send(&self, steps: &[KeyStep])` (horodatage en ms monotones, `roundtrip` après le dernier pas).
  - `deliverer.rs` : `pub struct WaylandDeliverer` (connexion paresseuse au premier appel, gardée ensuite ; `None` → `Unreachable`/`false`) qui implémente `Deliverer` :
    - `paste(text)` : `save()` → `set_text(text, transient: true)` (échec → `Unreachable`) → sans clavier virtuel : remettre rien, rendre `Copied` après avoir refait `set_text(text, transient: false)` (le texte doit rester pour Ctrl+V) → avec : la classe de la fenêtre active (Hyprland seulement : `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`, écrire `j/activewindow`, lire jusqu'à la fin, délai 100 ms ; toute erreur → `None`), `send(steps(chord_for(class)))`, rendre `Pasted`, puis sur le fil, après `RESTORE_DELAY` (minuterie calloop, pas de sommeil), `restore(saved, owned)`.
    - `copy(text)` : `set_text(text, transient: false)`.
  - `for_this_system()` : `deliverer: Some(Arc::new(WaylandDeliverer::new()))` sous Linux quand `WAYLAND_DISPLAY` est posé et non vide, et seulement avec la feature `dictation` ; `None` ailleurs.

- [ ] **Step 1 : les essais de séquence** (doublures internes du presse-papiers et du clavier derrière deux petits traits privés, pour essayer `paste` sans Wayland)

```rust
#[test] fn paste_saves_writes_transient_sends_the_chord_then_restores_after_the_delay() { /* ordre : save, set(transient), send(CtrlV), restore après RESTORE_DELAY ; rend Pasted */ }
#[test] fn without_a_virtual_keyboard_the_text_stays_copied() { /* set non transient en dernier, aucune remise ; rend Copied */ }
#[test] fn a_failed_write_is_unreachable_and_sends_no_key() { /* rend Unreachable, aucun send */ }
#[test] fn a_terminal_class_sends_ctrl_shift_v() { /* classe « kitty » → steps(CtrlShiftV) */ }
#[test] fn a_copy_made_during_the_delay_is_kept() { /* still_ours() faux au moment de la remise → aucune remise */ }
```

- [ ] **Step 2 : les voir échouer**, **Step 3 : coder**, **Step 4 : tout vert** sur le Mac (la logique de séquence hors `cfg` si possible) et sur linux.me sans et avec `--features dictation`.

- [ ] **Step 5 : le paquet de test** sur linux.me (`GLIBC_MAX=2.44 DYSFLOW_DESKTOP=1 OUT=dist-t4 ./scripts/package.sh`, usage local seulement), `env -i ldd` sans « not found », `--dicter-annuler` sort 0. Ne jamais lancer l'app.

- [ ] **Step 6 : commit** `feat(app): la dictée se colle toute seule sous Hyprland et wlroots`

---

### Task 5 : vérifications à la main (utilisateur)

- Hyprland : dicter dans Firefox, un éditeur, kitty (Ctrl+Maj+V) ; le texte se colle sans clic.
- Avant la dictée, copier un texte puis une image : après la dictée, Ctrl+V colle de nouveau ce texte, puis cette image.
- Copier autre chose pendant la demi-seconde qui suit le collage : c'est ce qui reste.
- Garder Ctrl+Alt enfoncés après le second Ctrl+Alt+D : le texte se colle quand même, et la disposition AZERTY reste juste juste après.
- Les réglages de Dysflow ouverts et actifs pendant la dictée : « Texte copié : Ctrl+V pour le coller », rien ne se colle dans les réglages.
- `cliphist list` (si installé) ne garde pas le texte collé ; il garde un texte copié par « Copier la dernière dictée ».
- KDE Wayland : le texte est copié avec le message (pas de clavier virtuel) ; GNOME Wayland : la pilule garde « Copier » (lot suivant : le portail RemoteDesktop).
- `top` sur `dysflow-app` au repos après une dictée : pas de réveils (0 % de processeur).
- wl-clip-persist lancé : l'ancien contenu revient quand même.
- Bitwarden (ou un autre gestionnaire de mots de passe) : copier un mot de passe dans la demi-seconde qui suit un collage ; il doit rester celui-là.
- Copier depuis LibreOffice Calc et depuis une app XWayland (JetBrains), puis dicter : l'ancien contenu revient.
- Deux dispositions (us,fr, la seconde active) et Verr. Num allumé : rien ne change après le collage.
- Un espace de travail vide sous Hyprland : Texte copié, rien ne se perd.
