# L'app en fond : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal :** sous Linux et Windows, `dysflow-app` vit en fond. Fermer le
lecteur ne quitte plus l'app. Une icône dans la zone de notification porte
le menu (Afficher le lecteur, Dicter, Copier la dernière dictée, Réglages…,
Quitter Dysflow). Une seule instance tourne : `dysflow-app [fichier]`,
`--dicter` et `--dicter-annuler` passent leur ordre à celle qui tourne.
« Ouvrir Dysflow à la connexion » marche. La dictée elle-même viendra au
lot suivant : ici, l'ordre « dicter » arrive à un point d'entrée
(`DictationRequests`), et les deux lignes de dictée du menu restent grisées.

**Architecture :** chaque décision est une fonction ou un type pur, testé
sur ce Mac sans `cfg` :
- le protocole de l'instance unique ;
- la lecture des arguments ;
- la présence (« faut-il quitter ? ») ;
- le menu, l'icône, la structure `dbusmenu` ;
- le fichier `.desktop` et la logique de la clé `Run`, sur un registre en
  mémoire.

Les couches système sont minces, sous `cfg`, et vérifiées par la CI :
- le transport Unix, testé aussi sur ce Mac ;
- le tube nommé ;
- StatusNotifierItem par `zbus` ;
- `Shell_NotifyIconW` ;
- le registre `HKCU`.

Côté GPUI, une entité `AppShell` reçoit tout ce qui arrive (ordres de
l'instance, clics de l'icône, état de l'hôte de l'icône). Elle ouvre ou
rouvre le lecteur et décide de la sortie. Les essais la pilotent avec une
icône factice.

**Tech Stack :** Rust 2021, `gpui-pre =0.3.14` (importé `gpui`), plateforme de
test de GPUI. Ajouts, tous déjà dans `Cargo.lock`, aucun nouveau crate dans le
graphe :
- `async-channel =2.5.0` (Apache-2.0 OR MIT, dépendance directe de
  `gpui-pre`) : le canal des fils vers GPUI ;
- `resvg =0.46.0` sans features par défaut (Apache-2.0 OR MIT, dépendance de
  `gpui-pre` sur toutes les cibles) : l'icône dessinée depuis le SVG du logo ;
- `zbus =5.19.0` sous Linux, sans features par défaut, avec `async-io` (MIT,
  déjà tiré par `ashpd`) : StatusNotifierItem et `com.canonical.dbusmenu` ;
- les features `Win32_UI_Shell`, `Win32_Graphics_Gdi`, `Win32_System_Pipes`,
  `Win32_System_IO`, `Win32_Security`, `Win32_Storage_FileSystem`,
  `Win32_System_Registry` et `Win32_System_LibraryLoader` de
  `windows-sys =0.61.2`.

Rien ne s'ajoute à `NOTICE` ni à `THIRD-PARTY-RUST.txt` : ces crates y sont
déjà, marqués `[bureau]`. Le logo vient du dépôt.

**Spec :** `docs/superpowers/specs/2026-11-28-dictee-linux-windows-design.md`,
section « L'app en fond », et « Déclencher » pour la commande et l'instance
unique. Contraintes toujours valables :
`docs/superpowers/specs/2026-11-24-interface-gpui-design.md`. Le menu reprend
`macos/Sources/MenuContent.swift`, avec ses textes français de
`macos/Resources/Localizable.xcstrings`.

## Global Constraints

- **Dépôt et branche :** `/Users/tharsan/Workspace/koumalabs/dysflow`, branche `feat/moteurs-modeles`. Pas de push, de PR ni de merge sans l'accord de l'utilisateur.
- **Où l'on travaille :** `app/` et `Cargo.lock` seulement. Aucun changement dans `src/` (le cœur), dans `macos/` ni dans `scripts/`.
- **Versions exactes :** chaque dépendance ajoutée prend la version déjà dans `Cargo.lock`, écrite `=x.y.z`. Après l'ajout, `git diff Cargo.lock` ne montre que la liste des dépendances de `dysflow-app`, sans nouvelle version. `python3 -I scripts/third-party-rust.py --check` reste vert sans régénérer. S'il échoue, s'arrêter et le dire : une feature aurait tiré un nouveau crate.
- **Le Mac ne change pas :** l'app GPUI n'y est pas livrée. Fermer la dernière fenêtre quitte. Il n'y a ni icône, ni instance unique, ni lancement à la connexion (la ligne reste grisée, `not_yet_available()`).
- **Chaînes :** toutes par `tr!` (anglais puis français). Les textes du menu sont exactement ceux du Mac : « Show Reader » / « Afficher le lecteur », « Dictate » / « Dicter », « Copy Last Dictation » / « Copier la dernière dictée », « Settings… » / « Réglages… », « Quit Dysflow » / « Quitter Dysflow ».
- **Tout au clavier :** ce qui se fait à la souris se fait aussi au clavier. Ctrl+Q (⌘Q) quitte depuis le lecteur. Le menu de l'icône s'ouvre au clavier sous Windows (Maj+F10, touche Menu) et sous les hôtes StatusNotifierItem qui le permettent.
- **L'interface ne bloque jamais :** aucun accès au disque, au registre, à D-Bus ni à une socket sur le fil de GPUI. Ces accès passent par l'exécuteur d'arrière-plan (`cx.background_spawn`) ou par leur propre fil (`dysflow-instance`, `dysflow-tray`).
- **`ORT_DISABLE_TELEMETRY=1`** se pose avant tout fil, comme aujourd'hui (`run`). La seconde instance sort avant de lire la configuration ou de lancer le lecteur.
- **Plancher glibc 2.39 du paquet Linux :** aucune bibliothèque C ajoutée (zbus et resvg sont en Rust pur). La CI le vérifie (`scripts/glibc-max.py`).
- **Tests headless :** `#[gpui::test]`, `TestAppContext`, lecteur muet (`silent_reader`). Jamais de fenêtre visible, de son, de focus pris ni de micro. Un test ne touche jamais une vraie icône, le vrai D-Bus de session, le vrai `~/.config`, le vrai `$XDG_RUNTIME_DIR` ni le vrai registre. Tout passe par un dossier temporaire donné en paramètre, ou par une doublure (`TrayHandle`, `UserKeys`, `LoginItem`).
- **Code Windows et Linux sous `cfg` :** il ne compile pas sur ce Mac. La CI le vérifie (`cargo test` et `cargo clippy --workspace --all-targets -- -D warnings`, sous Linux et Windows). On peut essayer `CARGO_BUILD_JOBS=4 cargo check -p dysflow-app --target x86_64-unknown-linux-gnu` et `--target x86_64-pc-windows-msvc`. Si un script de build d'une dépendance échoue sur ces cibles, le noter tel quel dans le rapport de la tâche. Tout ce qui peut s'écrire sans `cfg` s'écrit sans, comme `System` dans `app/src/settings/mod.rs`.
- **Commandes :** toujours `CARGO_BUILD_JOBS=4`, et un seul build lourd à la fois.
  - `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib <module>`
  - `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --test <fichier>`
  - `CARGO_BUILD_JOBS=4 cargo clippy -p dysflow-app --all-targets -- -D warnings`
  - pas de `cargo fmt` global : `rustfmt --edition 2021 --config skip_children=true <fichiers touchés>`.
- **Aucun agent ne lance `dysflow-app`** (ni `cargo run`). La tâche 14 dit ce que l'utilisateur vérifie à la main.
- **Commits :** en français, de la forme `feat(app): …`, chacun terminé exactement par la ligne `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Pas de reset, de rebase, de stash ni de `git clean`.
- **Hors de ce lot :** le moteur de dictée, la pilule, le micro, le raccourci global, la saisie dans l'app cible, et le fichier `.desktop` ou l'icône du paquet. Ce sont les lots suivants.

## Review Focus

1. **Une socket laissée par une app plantée (kill -9, coupure) :** le
   lancement suivant devient l'instance principale aussitôt, sans message ni
   attente. Test en tâche 3 : `a_socket_left_by_a_dead_instance_does_not_block`.
2. **Deux lancements au même instant** (double-clic répété, connexion et
   clic) : une seule instance principale, l'autre passe son ordre. Test en
   tâche 3 : `simultaneous_claims_make_one_primary`.
3. **À la connexion, l'hôte de l'icône n'est pas encore là** (plasmashell ou
   l'Explorateur démarrent après les programmes de démarrage) :
   `--en-fond` attend l'hôte jusqu'à `HOST_GRACE` (15 s), sans quitter.
   Tests en tâche 6 (`starting_waits_for_the_host_then_quits`) et en tâche 11
   (`background_start_waits_for_the_host`).
4. **Une seconde instance lancée ailleurs, avec un chemin relatif, des
   espaces, des accents, un `%` ou un octet non UTF-8 :** la première ouvre
   exactement ce fichier. Tests en tâche 1 (`paths_round_trip_byte_for_byte`)
   et en tâche 2 (`a_relative_path_is_sent_absolute`).
5. **Une entrée de démarrage qui ne lance pas cette copie de Dysflow :**
   entrée désactivée par le bureau (`Hidden=true`,
   `X-GNOME-Autostart-enabled=false`, « Désactivé » dans le Gestionnaire des
   tâches de Windows) ou qui lance une autre copie. L'interrupteur la lit
   éteinte, et l'allumer la répare. Tests en tâche 8
   (`a_disabled_or_foreign_entry_reads_off`) et en tâche 9
   (`disabled_in_task_manager_reads_off_and_on_repairs`).

## Points à trancher par l'utilisateur

Le plan les fige comme suit. Chacun se change sans toucher au reste.

1. **GNOME sans extension et « Ouvrir à la connexion ».** L'interrupteur est grisé, avec sa raison (tâche 12). Autre choix : le lancement à la connexion ouvrirait le lecteur.
2. **L'ordre du menu.** Celui de la spec : Afficher le lecteur, Dicter, Copier la dernière dictée, puis Réglages… et Quitter Dysflow. Le Mac met la dictée en tête et a aussi « Ouvrir un fichier… », que la spec ne reprend pas.
3. **« Réglages… » depuis l'icône ouvre aussi le lecteur.** Les réglages appartiennent à sa fenêtre et se ferment avec elle.
4. **Ctrl+Q (⌘Q) quitte depuis le lecteur.** C'est un raccourci nouveau : Ctrl+W ne quitte plus, et il faut pouvoir quitter au clavier.
5. **`--dicter` dans ce lot :** une seconde instance sort avec le code 1 et le message « pas encore disponible ». `--dicter-annuler` sans instance sort avec 0 sans rien lancer.
6. **L'attente de l'hôte de l'icône :** 15 s (`HOST_GRACE`). Les options gardent les noms français de la spec (`--en-fond` s'y ajoute).
7. **Aucun message à la fermeture du lecteur** pour dire que Dysflow reste en fond, comme sur le Mac.
8. **Le focus sous Wayland.** Une seconde instance ne transmet pas de jeton `xdg-activation` : GPUI 0.3.14 ne permet pas de l'utiliser. GNOME peut alors afficher « Dysflow est prêt » au lieu de passer le lecteur devant. C'est vérifié en tâche 14, et ce n'est pas corrigé dans ce lot.

## Ce que l'utilisateur regarde, par tâche

| Tâche | Ce qu'il peut voir |
|---|---|
| 1 à 6, 8, 9 | Rien à l'écran : des tests. |
| 7, 10 | Rien sans la tâche 13 ; la tâche 14 dit quoi vérifier. |
| 11 | Ctrl+Q dans l'aide du lecteur (`?`). |
| 12 | Section Démarrage des réglages : la ligne n'est plus grisée sous Linux et Windows. |
| 13, 14 | Tout, à la main, par bureau (tâche 14). |

---

### Task 1 : Le protocole de l'instance unique

**Files :**
- Create : `app/src/instance/mod.rs` (seulement `pub mod protocol;` et la doc du module, à ce stade)
- Create : `app/src/instance/protocol.rs`
- Modify : `app/src/lib.rs` (`pub mod instance;`)
- Test : `app/src/instance/protocol.rs` (module `tests`)

**Interfaces :**
- Produces :
  - `pub const VERSION: u32 = 1;`
  - `pub const MAX_LINE: usize = 64 * 1024;`
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum Order { Show, Open(PathBuf), Dictate, CancelDictation }`
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum Answer { Ok, Unavailable, Error(String), Version(u32) }`
  - `pub fn encode_order(order: &Order) -> Result<String, String>` : une ligne sans `\n`. `Err` si le chemin ne se représente pas (sous Windows, UTF-16 invalide).
  - `pub fn decode_order(line: &str) -> Result<Order, Answer>` : `Err(Answer::Version(VERSION))` pour une autre version, `Err(Answer::Error(_))` sinon.
  - `pub fn encode_answer(answer: &Answer) -> String` et `pub fn decode_answer(line: &str) -> Answer`. Une ligne illisible donne `Answer::Error(_)`.
  - `pub fn respond(line: &str, sink: impl FnOnce(Order) -> Answer) -> String` : décode, appelle `sink` seulement si l'ordre est valide, rend la réponse encodée.
- Le format (décision du constructeur, figée ici) :
  - une ligne UTF-8 par message, `\n` ajouté par le transport, `\r\n` final retiré à la lecture ;
  - les ordres : `dysflow-app 1 afficher`, `dysflow-app 1 ouvrir <chemin>`, `dysflow-app 1 dicter`, `dysflow-app 1 dicter-annuler` ;
  - le chemin est absolu, en octets, encodé en pourcent : chaque octet hors de `[A-Za-z0-9/._~-]` devient `%XX` en majuscules ;
  - les réponses : `ok`, `indisponible`, `erreur <texte>` (retours à la ligne remplacés par des espaces), `version <n>`.

- [ ] **Step 1 : Écrire les tests qui échouent**

```rust
#[test]
fn orders_have_their_exact_wire_form() {
    assert_eq!(encode_order(&Order::Show).unwrap(), "dysflow-app 1 afficher");
    assert_eq!(encode_order(&Order::Dictate).unwrap(), "dysflow-app 1 dicter");
    assert_eq!(encode_order(&Order::CancelDictation).unwrap(), "dysflow-app 1 dicter-annuler");
    let open = Order::Open(PathBuf::from("/home/a b/100%/é.pdf"));
    assert_eq!(encode_order(&open).unwrap(), "dysflow-app 1 ouvrir /home/a%20b/100%25/%C3%A9.pdf");
    for order in [Order::Show, Order::Dictate, Order::CancelDictation, open] {
        assert_eq!(decode_order(&encode_order(&order).unwrap()), Ok(order));
    }
}

#[cfg(unix)]
#[test]
fn paths_round_trip_byte_for_byte() {
    use std::os::unix::ffi::OsStrExt;
    let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/x\xff\n y%.txt"));
    let order = Order::Open(odd);
    assert_eq!(decode_order(&encode_order(&order).unwrap()), Ok(order));
}

#[test]
fn bad_lines_are_refused_without_reaching_the_sink() {
    assert_eq!(decode_order("dysflow-app 2 afficher"), Err(Answer::Version(1)));
    for line in ["bonjour", "dysflow-app 1 danser", "dysflow-app 1 ouvrir",
                 "dysflow-app 1 ouvrir %ZZ", "dysflow-app 1 ouvrir notes.pdf"] {
        assert!(matches!(decode_order(line), Err(Answer::Error(_))), "{line}");
    }
    let long = format!("dysflow-app 1 ouvrir /{}", "a".repeat(MAX_LINE));
    assert!(matches!(decode_order(&long), Err(Answer::Error(_))));
    let reply = respond("dysflow-app 2 afficher", |_| panic!("pas d'ordre"));
    assert_eq!(reply, "version 1");
}

#[test]
fn answers_have_their_exact_wire_form() {
    assert_eq!(encode_answer(&Answer::Ok), "ok");
    assert_eq!(encode_answer(&Answer::Unavailable), "indisponible");
    assert_eq!(encode_answer(&Answer::Error("a\nb".into())), "erreur a b");
    assert_eq!(encode_answer(&Answer::Version(1)), "version 1");
    for a in [Answer::Ok, Answer::Unavailable, Answer::Error("x y".into()), Answer::Version(3)] {
        assert_eq!(decode_answer(&encode_answer(&a)), a);
    }
    assert!(matches!(decode_answer("n'importe quoi"), Answer::Error(_)));
    assert_eq!(respond("dysflow-app 1 dicter", |o| {
        assert_eq!(o, Order::Dictate);
        Answer::Unavailable
    }), "indisponible");
}
```

- [ ] **Step 2 : Vérifier qu'ils échouent**

Run : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib instance::protocol`
Expected : FAIL à la compilation (`encode_order` introuvable).

- [ ] **Step 3 : Écrire `protocol.rs`**

Le passage chemin ↔ octets se fait dans deux petites fonctions privées :
- `path_bytes(&Path) -> Option<Vec<u8>>` : `OsStrExt::as_bytes` sous `cfg(unix)`, `to_str()` ailleurs ;
- `path_from_bytes(Vec<u8>) -> Option<PathBuf>` : `OsString::from_vec` sous `cfg(unix)`, `String::from_utf8` ailleurs.

Un chemin décodé qui n'est pas absolu (`Path::is_absolute`) est refusé. Les
textes d'erreur passent par `tr!`.

- [ ] **Step 4 : Vérifier qu'ils passent**

Run : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib instance::protocol`
Expected : PASS (4 tests).

- [ ] **Step 5 : Commit**

```bash
rustfmt --edition 2021 --config skip_children=true app/src/instance/mod.rs app/src/instance/protocol.rs app/src/lib.rs
git add app/src/instance app/src/lib.rs
git commit -m "feat(app): le protocole de l'instance unique

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

---

### Task 2 : Les arguments de la ligne de commande

**Files :**
- Create : `app/src/launch.rs`
- Modify : `app/src/lib.rs` (`pub mod launch;`)
- Test : `app/src/launch.rs` (module `tests`)

**Interfaces :**
- Consumes : `instance::protocol::Order` (tâche 1).
- Produces :
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Mode { Window, Background, Dictate, CancelDictation }`
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub struct Launch { pub mode: Mode, pub path: Option<PathBuf> }`
  - `pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Launch, String>` : les arguments sans le nom du programme. Les options sont `--en-fond`, `--dicter` et `--dicter-annuler`, une seule au plus. `--` termine les options. Une option inconnue, deux options, ou un fichier avec une option donnent `Err` (texte `tr!` qui cite l'argument fautif). Sans option, le premier argument est le fichier, et les suivants sont ignorés comme aujourd'hui.
  - `impl Launch { pub fn order(&self) -> Option<Order>; pub fn opens_window(&self) -> bool }` :
    - `Window` sans fichier donne `Show` ;
    - `Window` avec un fichier donne `Open(std::path::absolute(fichier))`, résolu dans le dossier courant de cette instance ;
    - `Dictate` donne `Dictate`, `CancelDictation` donne `CancelDictation` ;
    - `Background` ne donne rien : une seconde instance lancée à la connexion sort sans rien demander.

- [ ] **Step 1 : Écrire les tests qui échouent**

```rust
fn args(list: &[&str]) -> Vec<OsString> { list.iter().map(OsString::from).collect() }

#[test]
fn modes_and_file_are_read() {
    assert_eq!(parse(args(&[])).unwrap(), Launch { mode: Mode::Window, path: None });
    assert_eq!(parse(args(&["notes.pdf", "autre.pdf"])).unwrap().path, Some("notes.pdf".into()));
    assert_eq!(parse(args(&["--en-fond"])).unwrap().mode, Mode::Background);
    assert_eq!(parse(args(&["--dicter"])).unwrap().mode, Mode::Dictate);
    assert_eq!(parse(args(&["--dicter-annuler"])).unwrap().mode, Mode::CancelDictation);
    assert_eq!(parse(args(&["--", "--dicter"])).unwrap().path, Some("--dicter".into()));
}

#[test]
fn bad_arguments_are_refused() {
    assert!(parse(args(&["--bonjour"])).unwrap_err().contains("--bonjour"));
    assert!(parse(args(&["--dicter", "--en-fond"])).is_err());
    assert!(parse(args(&["--dicter", "a.pdf"])).is_err());
}

#[test]
fn a_relative_path_is_sent_absolute() {
    let launch = parse(args(&["dossier/notes.pdf"])).unwrap();
    let expected = std::env::current_dir().unwrap().join("dossier/notes.pdf");
    assert_eq!(launch.order(), Some(Order::Open(expected)));
    assert_eq!(parse(args(&[])).unwrap().order(), Some(Order::Show));
    assert_eq!(parse(args(&["--en-fond"])).unwrap().order(), None);
    assert_eq!(parse(args(&["--dicter"])).unwrap().order(), Some(Order::Dictate));
    assert!(parse(args(&[])).unwrap().opens_window());
    assert!(!parse(args(&["--dicter"])).unwrap().opens_window());
}
```

- [ ] **Step 2 : Vérifier qu'ils échouent**

Run : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib launch`
Expected : FAIL à la compilation (`parse` introuvable).

- [ ] **Step 3 : Écrire `launch.rs`** (`main.rs` ne change qu'en tâche 13)

- [ ] **Step 4 : Vérifier qu'ils passent**

Run : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib launch`
Expected : PASS (3 tests).

- [ ] **Step 5 : Commit** (`git add app/src/launch.rs app/src/lib.rs` ; message `feat(app): les options --en-fond, --dicter et --dicter-annuler`, avec la ligne Co-Authored-By)

---

### Task 3 : L'instance unique, le point de rendez-vous et le transport Unix

**Files :**
- Modify : `app/src/instance/mod.rs` (`Endpoint`, `Claim`, `Primary`, `Secondary`, `claim`, `user_dir`, `pipe_name`)
- Create : `app/src/instance/unix.rs` (`#[cfg(unix)]`)
- Test : `app/src/instance/mod.rs` (module `tests`, fonctions pures), `app/tests/instance.rs` (nouveau, sur chaque système)

**Interfaces :**
- Consumes : `Order`, `Answer`, `encode_order`, `respond`, `decode_answer`, `MAX_LINE` (tâche 1).
- Produces (dans `instance`) :
  - `pub const SEND_TIMEOUT: Duration = Duration::from_secs(3);` : l'attente de la seconde instance.
  - `pub const ANSWER_WAIT: Duration = Duration::from_secs(2);` : l'attente de GPUI par le fil d'écoute (tâche 13).
  - `pub struct Endpoint { dir: PathBuf }` avec :
    - `pub fn in_dir(dir: PathBuf) -> Endpoint` ;
    - `pub fn for_user() -> Option<Endpoint>`, qui appelle `user_dir(|k| std::env::var_os(k), dysflow::paths::cache_dir())` ;
    - `pub fn lock_path(&self) -> PathBuf` (`<dir>/app.lock`), `pub fn socket_path(&self) -> PathBuf` (`<dir>/app.sock`), `pub fn pipe_name(&self) -> String`.
  - `pub fn user_dir(env: impl Fn(&str) -> Option<OsString>, cache: Option<PathBuf>) -> Option<PathBuf>` : `$XDG_RUNTIME_DIR/dysflow` si la variable est un chemin absolu, sinon `cache`, qui est déjà le dossier de Dysflow (`~/.cache/dysflow` sous Linux, `%LOCALAPPDATA%\dysflow` sous Windows).
  - `pub fn pipe_name(dir: &Path) -> String` : `\\.\pipe\dysflow-app-<16 chiffres hexa>`, le FNV-1a 64 bits de `dir.to_string_lossy()` en minuscules. Il est propre à chaque utilisateur (le dossier contient son nom) et à chaque dossier de test.
  - `pub enum Claim { Primary(Primary), Secondary(Secondary) }`
  - `pub fn claim(endpoint: &Endpoint) -> io::Result<Claim>`
  - `impl Primary { pub fn serve(self, sink: impl Fn(Order) -> Answer + Send + 'static) -> io::Result<()> }` : lance le fil `dysflow-instance`, qui garde le verrou jusqu'à la fin du processus.
  - `impl Secondary { pub fn send(&self, order: &Order, timeout: Duration) -> io::Result<Answer> }`
- L'élection, la même sur chaque système (décision du constructeur, figée ici) :
  1. créer le dossier (`DirBuilderExt::mode(0o700)` sous Unix) ;
  2. ouvrir `app.lock` (créé s'il manque) et `File::try_lock()` ;
  3. `Ok` : aucune instance vivante, celle-ci est la principale. Sous Unix, elle retire une `app.sock` restante, puis `UnixListener::bind` tout de suite, dans `claim` ;
  4. `TryLockError::WouldBlock` : une instance vit, celle-ci est seconde ;
  5. le noyau libère le verrou à la mort du processus. Une socket orpheline ne bloque donc jamais.
- Sous Unix, `claim` rend `ErrorKind::InvalidInput` si `socket_path` dépasse 100 octets (`sun_path` : 104 sur macOS, 108 sous Linux). L'app tourne alors sans instance unique (tâche 13).
- Le transport Unix (`unix.rs`) :
  - le serveur traite les connexions une à une, avec `set_read_timeout` et `set_write_timeout` de 2 s, et lit une ligne d'au plus `MAX_LINE + 1` octets (`Read::take`) ;
  - le client réessaie `connect` toutes les 50 ms jusqu'à `timeout` (la principale peut être entre le verrou et `bind`), puis écrit sa ligne et lit la réponse dans le même délai.

- [ ] **Step 1 : Écrire les tests purs qui échouent** (dans `instance/mod.rs`)

```rust
#[test]
fn user_dir_prefers_an_absolute_runtime_dir() {
    let env = |v: Option<&str>| move |k: &str| (k == "XDG_RUNTIME_DIR").then(|| v.map(OsString::from)).flatten();
    let cache = Some(PathBuf::from("/home/u/.cache/dysflow"));
    assert_eq!(user_dir(env(Some("/run/user/1000")), cache.clone()), Some("/run/user/1000/dysflow".into()));
    assert_eq!(user_dir(env(Some("relatif")), cache.clone()), cache);
    assert_eq!(user_dir(env(None), cache.clone()), cache);
    assert_eq!(user_dir(env(None), None), None);
}

#[test]
fn pipe_names_are_stable_and_distinct() {
    let a = pipe_name(Path::new(r"C:\Users\Ana\AppData\Local\dysflow"));
    assert!(a.starts_with(r"\\.\pipe\dysflow-app-") && a.len() == r"\\.\pipe\dysflow-app-".len() + 16);
    assert_eq!(a, pipe_name(Path::new(r"c:\users\ana\appdata\local\dysflow")));
    assert_ne!(a, pipe_name(Path::new(r"C:\Users\Bea\AppData\Local\dysflow")));
}
```

- [ ] **Step 2 : Écrire les tests de bout en bout qui échouent** (`app/tests/instance.rs`)

Chaque test a son dossier `std::env::temp_dir().join(format!("dysflow-app-instance-{}-{nom}", std::process::id()))`, créé vide et retiré au `Drop` (comme `Scratch` dans `app/tests/window.rs`).

```rust
#[test]
fn the_first_claim_serves_and_the_second_sends() {
    let ep = Endpoint::in_dir(scratch("serve"));
    let Claim::Primary(primary) = claim(&ep).unwrap() else { panic!("première : principale") };
    let (tx, rx) = std::sync::mpsc::channel();
    primary.serve(move |order| { tx.send(order).unwrap(); Answer::Ok }).unwrap();
    let Claim::Secondary(second) = claim(&ep).unwrap() else { panic!("seconde : secondaire") };
    assert_eq!(second.send(&Order::Show, SEND_TIMEOUT).unwrap(), Answer::Ok);
    assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), Order::Show);
    let file = std::env::temp_dir().join("un dossier/é 100%.pdf");
    assert_eq!(second.send(&Order::Open(file.clone()), SEND_TIMEOUT).unwrap(), Answer::Ok);
    assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), Order::Open(file));
}

#[test]
fn the_answer_of_the_primary_comes_back() { /* sink → Answer::Unavailable ; send(Dictate) == Unavailable */ }

#[test]
fn a_dropped_primary_frees_the_place() {
    let ep = Endpoint::in_dir(scratch("drop"));
    let first = claim(&ep).unwrap();
    assert!(matches!(first, Claim::Primary(_)));
    drop(first);
    assert!(matches!(claim(&ep).unwrap(), Claim::Primary(_)));
}

#[cfg(unix)]
#[test]
fn a_socket_left_by_a_dead_instance_does_not_block() {
    let ep = Endpoint::in_dir(scratch("orphan"));
    std::fs::create_dir_all(ep.socket_path().parent().unwrap()).unwrap();
    drop(std::os::unix::net::UnixListener::bind(ep.socket_path()).unwrap());
    assert!(ep.socket_path().exists(), "la socket orpheline est là");
    let Claim::Primary(primary) = claim(&ep).unwrap() else { panic!("l'orpheline ne bloque pas") };
    primary.serve(|_| Answer::Ok).unwrap();
    let Claim::Secondary(second) = claim(&ep).unwrap() else { panic!() };
    assert_eq!(second.send(&Order::Show, SEND_TIMEOUT).unwrap(), Answer::Ok);
}

#[test]
fn simultaneous_claims_make_one_primary() {
    // 8 fils, une `Barrier`, chacun garde son `Claim` jusqu'au compte.
    // assert_eq!(primaries, 1);
}

#[test]
fn a_primary_that_never_answers_times_out() {
    let ep = Endpoint::in_dir(scratch("mute"));
    let _primary = claim(&ep).unwrap(); // jamais `serve`
    let Claim::Secondary(second) = claim(&ep).unwrap() else { panic!() };
    let start = Instant::now();
    assert!(second.send(&Order::Show, Duration::from_millis(300)).is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[cfg(unix)]
#[test]
fn the_endpoint_dir_is_private_and_long_paths_are_refused() {
    // mode & 0o777 == 0o700 après `claim` ;
    // un dossier de 120 caractères : claim(..).unwrap_err().kind() == ErrorKind::InvalidInput.
}
```

- [ ] **Step 3 : Vérifier qu'ils échouent**

Run : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --test instance` puis `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib instance`
Expected : FAIL à la compilation (`Endpoint` introuvable).

- [ ] **Step 4 : Écrire `instance/mod.rs` et `instance/unix.rs`**

Le choix du transport : `#[cfg(unix)] mod unix;` et `#[cfg(windows)] mod windows;`
(tâche 4). `Primary` et `Secondary` enveloppent le type du transport.
Ailleurs, `claim` rend `ErrorKind::Unsupported`.

- [ ] **Step 5 : Vérifier qu'ils passent**

Run : les deux commandes du Step 3.
Expected : PASS (2 tests purs, 7 de bout en bout).

- [ ] **Step 6 : Commit** (`app/src/instance`, `app/tests/instance.rs` ; message `feat(app): une seule instance, par un verrou et une socket Unix`)

---

### Task 4 : Le tube nommé de Windows

**Files :**
- Create : `app/src/instance/windows.rs` (`#[cfg(windows)]`)
- Modify : `app/Cargo.toml` (features de `windows-sys` : `Win32_System_Pipes`, `Win32_System_IO`, `Win32_Security`, `Win32_Storage_FileSystem`)
- Test : `app/tests/instance.rs` (les tests de la tâche 3, sans `cfg(unix)`, tournent sous Windows dans la CI)

**Interfaces :**
- Consumes : l'élection par verrou de la tâche 3 (inchangée), `Endpoint::pipe_name`.
- Produces : le même contrat que `unix.rs`, pour `Primary` et `Secondary`.
- Le serveur, dans le fil `dysflow-instance` :
  - `CreateNamedPipeW(nom, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, null)` ;
  - puis `ConnectNamedPipe` (`ERROR_PIPE_CONNECTED` compte comme réussi) ;
  - l'instance connectée passe à un fil court qui la lit par `std::fs::File::from_raw_handle` (ligne, `respond`, réponse) ; le serveur crée aussitôt l'instance suivante. Un client muet ne bloque que son propre fil.
  - La DACL par défaut d'un tube ne donne l'écriture qu'au créateur, aux administrateurs et au système.
- Le client :
  - il appelle d'abord `AllowSetForegroundWindow(ASFW_ANY)`, pour que la première puisse passer devant ;
  - puis `std::fs::OpenOptions::new().read(true).write(true).open(nom)`. Sur `ERROR_PIPE_BUSY` (231), `WaitNamedPipeW(nom, 50)` ; sur `ERROR_FILE_NOT_FOUND` (la principale entre le verrou et son premier tube), 50 ms ; on réessaie jusqu'à `timeout`, puis on écrit et lit comme sous Unix.
  - La lecture se borne au délai par un fil d'attente : `ReadFile` synchrone n'a pas de délai sur un tube.

- [ ] **Step 1 : Vérifier les tests portables** : ceux de la tâche 3 couvrent déjà Windows, sans nouveau test. Seuls `a_socket_left_by_a_dead_instance_does_not_block` et `the_endpoint_dir_is_private_and_long_paths_are_refused` sont sous `cfg(unix)`.
- [ ] **Step 2 : Écrire `instance/windows.rs`** et ajouter les features.
- [ ] **Step 3 : Vérifier ce Mac** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --test instance` reste PASS. `git diff Cargo.lock` ne montre rien de neuf (les features ne changent pas le verrou). Essai facultatif : `CARGO_BUILD_JOBS=4 cargo check -p dysflow-app --target x86_64-pc-windows-msvc`, à noter s'il échoue dans un script de build.
- [ ] **Step 4 : Commit** (`app/src/instance/windows.rs`, `app/Cargo.toml` ; message `feat(app): l'instance unique par un tube nommé sous Windows`). La CI Windows dira si les 5 tests portables passent.

---

### Task 5 : Le menu et l'icône de la zone de notification (modèle)

**Files :**
- Create : `app/src/tray/mod.rs`, `app/src/tray/icon.rs`, `app/src/tray/dbusmenu.rs`
- Modify : `app/src/lib.rs` (`pub mod tray;`), `app/Cargo.toml` (`resvg = { version = "=0.46.0", default-features = false }`, toutes cibles)
- Test : modules `tests` de ces trois fichiers

**Interfaces :**
- Produces (`tray`) :
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum TrayAction { ShowReader, Dictate, CopyLastDictation, Settings, Quit }`
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum TrayItem { Action { action: TrayAction, label: &'static str, enabled: bool }, Separator }`
  - `pub fn menu(can_dictate: bool, has_last_dictation: bool) -> Vec<TrayItem>`. Dans l'ordre de la spec : Afficher le lecteur, Dicter (`can_dictate`), Copier la dernière dictée (`has_last_dictation`), séparateur, Réglages…, Quitter Dysflow.
  - `pub fn item_id(index: usize) -> i32` (`index + 1`) et `pub fn action_for(items: &[TrayItem], id: i32) -> Option<TrayAction>` (`None` pour un séparateur, une ligne grisée ou un id inconnu). Les deux hôtes s'en servent.
  - `pub fn windows_label(text: &str) -> String` : `&` devient `&&`.
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum TrayStatus { Starting, Shown, Gone, Unsupported }`
  - `#[derive(Debug, Clone, PartialEq, Eq)] pub enum TrayEvent { Action(TrayAction), Status(TrayStatus) }`
  - `pub type TrayEvents = Arc<dyn Fn(TrayEvent) + Send + Sync>;`
  - `pub trait TrayHandle { fn set_menu(&self, items: Vec<TrayItem>); fn remove(&self); }`
  - `pub fn start(items: Vec<TrayItem>, events: TrayEvents) -> (Option<Box<dyn TrayHandle>>, TrayStatus)` : à ce stade, `(None, TrayStatus::Unsupported)` partout. Les tâches 7 et 10 y branchent Linux et Windows, qui rendent `Starting`.
- Produces (`tray::icon`) :
  - `pub struct IconImage { pub size: u32, pub rgba: Vec<u8> }` : RGBA non prémultiplié, ligne par ligne depuis le haut.
  - `pub fn render(size: u32) -> IconImage` : l'icône d'app du dépôt, `include_bytes!` de `assets/logo/dysflow-app-small.svg` jusqu'à 32 px, `assets/logo/dysflow-app.svg` au-delà (règle de `assets/logo/README.md`). Le rendu passe par `resvg::usvg::Tree::from_data`, `resvg::tiny_skia::Pixmap::new`, `Transform::from_scale(size / 64)` et `resvg::render`, puis l'alpha est déprémultiplié. La plaque sombre se voit sur un panneau clair comme sur un sombre : rien à suivre du thème.
  - `pub fn argb32(img: &IconImage) -> Vec<u8>` (octets A, R, G, B : `IconPixmap` de StatusNotifierItem) et `pub fn bgra(img: &IconImage) -> Vec<u8>` (`CreateIcon` de Windows).
- Produces (`tray::dbusmenu`, sans zbus : la tâche 7 le convertit) :
  - `#[derive(Debug, Clone, PartialEq)] pub enum Prop { Str(String), Bool(bool) }`
  - `#[derive(Debug, Clone, PartialEq)] pub struct Node { pub id: i32, pub props: Vec<(&'static str, Prop)>, pub children: Vec<Node> }`
  - `pub fn layout(items: &[TrayItem]) -> Node` : la racine (id 0, `children-display` = `submenu`), puis un nœud par ligne. Une action a `label` et `enabled` ; un séparateur a `type` = `separator`.
  - `pub fn label(text: &str) -> String` : `_` devient `__`, sinon dbusmenu en ferait un raccourci.

- [ ] **Step 1 : Écrire les tests qui échouent**

```rust
// tray/mod.rs
fn labels(items: &[TrayItem]) -> Vec<(&str, bool)> {
    items.iter().map(|i| match i {
        TrayItem::Action { label, enabled, .. } => (*label, *enabled),
        TrayItem::Separator => ("—", false),
    }).collect()
}

#[test]
fn the_menu_has_the_mac_texts_and_greys_dictation() {
    let fr = with_ui_lang(UiLang::Fr, || labels(&menu(false, false)));
    assert_eq!(fr, [("Afficher le lecteur", true), ("Dicter", false),
        ("Copier la dernière dictée", false), ("—", false), ("Réglages…", true), ("Quitter Dysflow", true)]);
    let en = with_ui_lang(UiLang::En, || labels(&menu(true, true)));
    assert_eq!(en, [("Show Reader", true), ("Dictate", true), ("Copy Last Dictation", true),
        ("—", false), ("Settings…", true), ("Quit Dysflow", true)]);
}

#[test]
fn ids_lead_to_enabled_actions_only() {
    let items = menu(false, false);
    assert_eq!(action_for(&items, item_id(0)), Some(TrayAction::ShowReader));
    assert_eq!(action_for(&items, item_id(1)), None, "Dicter est grisé");
    assert_eq!(action_for(&items, item_id(3)), None, "séparateur");
    assert_eq!(action_for(&items, item_id(5)), Some(TrayAction::Quit));
    assert_eq!(action_for(&items, 99), None);
    assert_eq!(windows_label("Copier & coller"), "Copier && coller");
}

// tray/icon.rs
#[test]
fn the_icon_draws_its_plate_inside_transparent_corners() {
    for size in [16, 22, 32, 48] {
        let img = render(size);
        assert_eq!(img.rgba.len(), (size * size * 4) as usize);
        assert_eq!(img.rgba[3], 0, "coin transparent ({size})");
        let center = ((size / 2 * size + size / 2) * 4 + 3) as usize;
        assert_eq!(img.rgba[center], 255, "plaque opaque ({size})");
    }
    let one = IconImage { size: 1, rgba: vec![1, 2, 3, 4] };
    assert_eq!(argb32(&one), [4, 1, 2, 3]);
    assert_eq!(bgra(&one), [3, 2, 1, 4]);
}

// tray/dbusmenu.rs
#[test]
fn the_layout_follows_the_menu() {
    let root = with_ui_lang(UiLang::Fr, || layout(&menu(false, false)));
    assert_eq!(root.id, 0);
    assert!(root.props.contains(&("children-display", Prop::Str("submenu".into()))));
    assert_eq!(root.children.iter().map(|n| n.id).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
    assert!(root.children[1].props.contains(&("enabled", Prop::Bool(false))));
    assert!(root.children[3].props.contains(&("type", Prop::Str("separator".into()))));
    assert!(root.children[0].props.contains(&("label", Prop::Str("Afficher le lecteur".into()))));
    assert_eq!(label("a_b"), "a__b");
}
```

- [ ] **Step 2 : Vérifier qu'ils échouent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib tray`. Expected : FAIL à la compilation.
- [ ] **Step 3 : Écrire les trois fichiers et ajouter `resvg`.** `git diff Cargo.lock` : seule la liste de `dysflow-app` gagne `resvg`.
- [ ] **Step 4 : Vérifier qu'ils passent** : même commande, PASS (4 tests). Puis `python3 -I scripts/third-party-rust.py --check` : PASS.
- [ ] **Step 5 : Commit** (`app/src/tray`, `app/src/lib.rs`, `app/Cargo.toml`, `Cargo.lock` ; message `feat(app): le menu et l'icône de la zone de notification`)

---

### Task 6 : La présence : rester ou quitter

**Files :**
- Create : `app/src/presence.rs`
- Modify : `app/src/lib.rs` (`pub mod presence;`)
- Test : `app/src/presence.rs` (module `tests`)

**Interfaces :**
- Consumes : `tray::TrayStatus` (tâche 5).
- Produces :
  - `pub const HOST_GRACE: Duration = Duration::from_secs(15);`
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Verdict { Stay, Quit, WaitUntil(Instant) }`
  - `pub struct Presence`, avec :
    - `pub fn new(tray: TrayStatus, now: Instant) -> Self` ;
    - `pub fn set_tray(&mut self, tray: TrayStatus, now: Instant)` ;
    - `pub fn set_reader_open(&mut self, open: bool)` et `pub fn set_dictating(&mut self, on: bool)` ;
    - `pub fn resident(&self) -> bool`, vrai seulement en `Shown` ;
    - `pub fn verdict(&self, now: Instant) -> Verdict`.
- La règle (l'app ne reste jamais sans fenêtre, sans icône et sans dictée) :
  - un lecteur ouvert, ou une dictée en cours, donne `Stay` ;
  - sinon `Shown` donne `Stay`, et `Unsupported` (le Mac) donne `Quit` ;
  - `Starting` et `Gone` donnent `WaitUntil(depuis + HOST_GRACE)`, puis `Quit` une fois l'échéance passée.
  - « depuis » se pose en entrant en `Starting`, ou en `Gone` depuis `Shown`. Le passage de `Starting` à `Gone` (pas d'hôte au lancement) garde l'échéance du lancement.

- [ ] **Step 1 : Écrire les tests qui échouent**

```rust
#[test]
fn a_shown_icon_or_an_open_reader_keeps_the_app() {
    let t0 = Instant::now();
    let mut p = Presence::new(TrayStatus::Shown, t0);
    assert_eq!(p.verdict(t0), Verdict::Stay);
    assert!(p.resident());
    p.set_tray(TrayStatus::Unsupported, t0);
    assert_eq!(p.verdict(t0), Verdict::Quit, "le Mac : fermer quitte");
    p.set_reader_open(true);
    assert_eq!(p.verdict(t0), Verdict::Stay);
    p.set_reader_open(false);
    p.set_dictating(true);
    assert_eq!(p.verdict(t0), Verdict::Stay, "une dictée garde l'app");
    assert!(!p.resident());
}

#[test]
fn starting_waits_for_the_host_then_quits() {
    let t0 = Instant::now();
    let mut p = Presence::new(TrayStatus::Starting, t0);
    assert_eq!(p.verdict(t0 + Duration::from_secs(5)), Verdict::WaitUntil(t0 + HOST_GRACE));
    p.set_tray(TrayStatus::Gone, t0 + Duration::from_secs(3));
    assert_eq!(p.verdict(t0 + Duration::from_secs(5)), Verdict::WaitUntil(t0 + HOST_GRACE));
    assert_eq!(p.verdict(t0 + HOST_GRACE), Verdict::Quit);
}

#[test]
fn a_lost_host_gets_its_grace_from_the_loss() {
    let t0 = Instant::now();
    let mut p = Presence::new(TrayStatus::Shown, t0);
    let t1 = t0 + Duration::from_secs(600);
    p.set_tray(TrayStatus::Gone, t1);
    assert_eq!(p.verdict(t1), Verdict::WaitUntil(t1 + HOST_GRACE));
    p.set_tray(TrayStatus::Shown, t1 + Duration::from_secs(4));
    assert_eq!(p.verdict(t1 + HOST_GRACE), Verdict::Stay);
}
```

- [ ] **Step 2 : Vérifier qu'ils échouent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib presence`. Expected : FAIL à la compilation.
- [ ] **Step 3 : Écrire `presence.rs`.**
- [ ] **Step 4 : Vérifier qu'ils passent** : PASS (3 tests).
- [ ] **Step 5 : Commit** (message `feat(app): la présence décide quand l'app quitte`)

---

### Task 7 : StatusNotifierItem sous Linux

**Files :**
- Create : `app/src/tray/sni.rs` (`#[cfg(target_os = "linux")]`)
- Modify : `app/src/tray/mod.rs` (`start` sous Linux), `app/Cargo.toml` (`zbus = { version = "=5.19.0", default-features = false, features = ["async-io"] }` dans `[target.'cfg(target_os = "linux")'.dependencies]`, avec un commentaire comme les autres : « Déjà dans Cargo.lock par ashpd »), `Cargo.lock`
- Test : aucun test automatique (il faudrait un D-Bus de session) ; la logique est dans `tray::dbusmenu` et `tray` (tâche 5), testée. Vérification à la main en tâche 14.

**Interfaces :**
- Consumes : `menu`, `action_for`, `item_id`, `TrayEvents`, `TrayEvent`, `TrayStatus`, `TrayHandle` (tâche 5) ; `dbusmenu::layout`, `dbusmenu::label` ; `icon::render`, `icon::argb32`.
- Produces : `pub(super) fn start(items: Vec<TrayItem>, events: TrayEvents) -> (Option<Box<dyn TrayHandle>>, TrayStatus)`, qui rend `Starting` et un `TrayHandle`. Ce dernier envoie ses commandes (`SetMenu`, `Remove`) au fil `dysflow-tray` par un `async_channel`.
- Le fil `dysflow-tray` lance `futures_lite::future::block_on(run(...))`. Les appels de méthode D-Bus passent par l'exécuteur interne de zbus. Rien ne tourne sur le fil de GPUI.
- Les noms et les appels (vérifiés dans `zbus-5.19.0`) :
  - la connexion : `zbus::connection::Builder::session()?.name(format!("org.kde.StatusNotifierItem-{}-1", std::process::id()))?.serve_at("/StatusNotifierItem", Item)?.serve_at("/MenuBar", Menu)?.build().await` ;
  - `#[zbus::interface(name = "org.kde.StatusNotifierItem")]`, avec les propriétés `Category` = `"ApplicationStatus"`, `Id` = `"dysflow-app"`, `Title` = `"Dysflow"`, `Status` = `"Active"`, `WindowId` = 0, `IconName` = `""`, `IconPixmap` = `Vec<(i32, i32, Vec<u8>)>` (`render` en 16, 22, 24, 32, 48 et 64, en `argb32`), `ToolTip` = `("", vec![], "Dysflow", "")`, `ItemIsMenu` = `false`, `Menu` = `ObjectPath "/MenuBar"` ;
  - ses méthodes : `Activate(x, y)` envoie `TrayEvent::Action(ShowReader)` ; `SecondaryActivate` et `Scroll` ne font rien ; `ContextMenu` ne fait rien (l'hôte montre `Menu`) ;
  - `#[zbus::interface(name = "com.canonical.dbusmenu")]` :
    - propriétés `Version` = 3, `TextDirection` = `"ltr"`, `Status` = `"normal"`, `IconThemePath` = `Vec<String>` vide ;
    - méthode `GetLayout(parent_id: i32, recursion_depth: i32, property_names: Vec<String>) -> (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>))`, depuis `dbusmenu::layout` ; chaque enfant est un `OwnedValue` qui enveloppe la même structure `(i a{sv} av)` ;
    - méthodes `GetGroupProperties`, `GetProperty`, `Event`, `EventGroup`, `AboutToShow` (rend `false`) et `AboutToShowGroup` ;
    - `Event(id, "clicked", …)` envoie `TrayEvent::Action` si `action_for` en rend une ;
    - signal `LayoutUpdated(revision: u32, parent: i32)`, émis à chaque `set_menu` avec une révision qui augmente.
- L'hôte (décision du constructeur) :
  - le nom `org.kde.StatusNotifierWatcher`, au chemin `/StatusNotifierWatcher`. On l'appelle par `RegisterStatusNotifierItem(nom_de_bus)`, puis on lit la propriété `IsStatusNotifierHostRegistered`. Vrai : `Status(Shown)`. Faux, ou pas de veilleur : `Status(Gone)` ;
  - on suit `zbus::fdo::DBusProxy::receive_name_owner_changed_with_args(&[(0, "org.kde.StatusNotifierWatcher")])`. Un nouveau propriétaire déclenche un nouvel enregistrement, puis la même lecture. La perte du propriétaire donne `Status(Gone)` ;
  - le signal `StatusNotifierHostRegistered` du veilleur donne `Status(Shown)` ;
  - pas de bus de session du tout : `Status(Gone)` une fois, une ligne sur la sortie d'erreur, aucune panique.
- `Remove` ferme la connexion : l'objet disparaît du bus, l'hôte retire l'icône.

- [ ] **Step 1 : Écrire `tray/sni.rs`, brancher `start` et ajouter `zbus`.** `git diff Cargo.lock` : seule la liste de `dysflow-app` gagne `zbus`.
- [ ] **Step 2 : Vérifier sur ce Mac** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib tray` PASS, et `python3 -I scripts/third-party-rust.py --check` PASS. Essai facultatif : `CARGO_BUILD_JOBS=4 cargo check -p dysflow-app --target x86_64-unknown-linux-gnu`, à noter s'il échoue dans un script de build.
- [ ] **Step 3 : Commit** (`app/src/tray`, `app/Cargo.toml`, `Cargo.lock` ; message `feat(app): l'icône StatusNotifierItem sous Linux, par D-Bus`). La CI Linux compile et passe Clippy.

---

### Task 8 : Le lancement à la connexion sous Linux (XDG)

**Files :**
- Create : `app/src/autostart/mod.rs`, `app/src/autostart/xdg.rs` (sans `cfg` : du texte et des fichiers, testés sur ce Mac)
- Modify : `app/src/lib.rs` (`pub mod autostart;`)
- Test : `app/src/autostart/xdg.rs` (module `tests`, fonctions pures), `app/tests/autostart.rs` (nouveau, dossiers temporaires)

**Interfaces :**
- Produces (`autostart`) :
  - `pub trait LoginItem: Send + Sync { fn is_on(&self) -> Result<bool, String>; fn set(&self, on: bool) -> Result<(), String>; }`
  - `#[derive(Clone)] pub enum LoginSupport { Unavailable, NoTray, Ready(Arc<dyn LoginItem>) }`, avec un `Debug` écrit à la main qui ne montre que la variante.
  - `pub fn login_support(item: Option<&Arc<dyn LoginItem>>, resident: bool) -> LoginSupport` : sans `item`, `Unavailable` ; avec, `Ready` si `resident`, `NoTray` sinon.
  - `pub fn for_this_system() -> Option<Arc<dyn LoginItem>>` : sous Linux, `XdgAutostart::for_user` ; ailleurs, `None` (la tâche 9 ajoute Windows). L'app réelle seule l'appelle (tâche 13), jamais un essai.
- Produces (`autostart::xdg`) :
  - `pub const FILE_NAME: &str = "dysflow-app.desktop";`
  - `pub fn autostart_dir(env: impl Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf>` : `$XDG_CONFIG_HOME/autostart` si la variable est absolue (la spec XDG ignore un chemin relatif), sinon `<home>/.config/autostart`.
  - `pub fn exec_value(exe: &Path) -> Result<String, String>` : le programme entre guillemets, suivi de ` --en-fond`.
    - Les règles de la spécification Desktop Entry : dans les guillemets, `"`, `` ` ``, `$` et `\` prennent une barre oblique inverse ; puis l'échappement des chaînes double chaque `\` ; puis `%` devient `%%`.
    - `Err` pour un chemin non UTF-8 ou qui contient un retour à la ligne.
  - `pub fn desktop_entry(exe: &Path) -> Result<String, String>` : le texte exact du fichier, ci-dessous.
  - `pub fn entry_is_on(contents: &str, exe: &Path) -> bool` : dans le groupe `[Desktop Entry]`, `Exec` vaut exactement `exec_value(exe)`, sans `Hidden=true` ni `X-GNOME-Autostart-enabled=false`.
  - `pub struct XdgAutostart { dir: PathBuf, exe: PathBuf }` avec :
    - `pub fn new(dir: PathBuf, exe: PathBuf) -> Self` ;
    - `pub fn for_user() -> Option<Self>`, depuis `autostart_dir(|k| std::env::var_os(k), std::env::home_dir())` et `std::env::current_exe()` ;
    - `impl LoginItem`. `set(true)` crée le dossier et écrit par `dysflow::paths::write_atomic`. `set(false)` retire le fichier (`NotFound` est un succès). `is_on` lit le fichier : absent, il rend `Ok(false)`.
- Le fichier écrit (texte figé) :

```ini
[Desktop Entry]
Type=Application
Name=Dysflow
Comment=Dysflow in the background, ready to read
Comment[fr]=Dysflow en fond, prêt à lire
Exec=<exec_value>
Terminal=false
X-GNOME-Autostart-enabled=true
```

- [ ] **Step 1 : Écrire les tests purs qui échouent**

```rust
#[test]
fn exec_quotes_by_the_desktop_entry_rules() {
    assert_eq!(exec_value(Path::new("/opt/dysflow/dysflow-app")).unwrap(),
               r#""/opt/dysflow/dysflow-app" --en-fond"#);
    assert_eq!(exec_value(Path::new(r#"/home/a b/$x/"q"/100%/c\d/dysflow-app"#)).unwrap(),
               r#""/home/a b/\\$x/\\"q\\"/100%%/c\\\\d/dysflow-app" --en-fond"#);
    assert!(exec_value(Path::new("/a\nb")).is_err());
}

#[test]
fn autostart_dir_follows_xdg() {
    let env = |v: Option<&'static str>| move |k: &str| (k == "XDG_CONFIG_HOME").then(|| v.map(OsString::from)).flatten();
    let home = Some(PathBuf::from("/home/u"));
    assert_eq!(autostart_dir(env(Some("/x/cfg")), home.clone()), Some("/x/cfg/autostart".into()));
    assert_eq!(autostart_dir(env(Some("cfg")), home.clone()), Some("/home/u/.config/autostart".into()));
    assert_eq!(autostart_dir(env(None), None), None);
}

#[test]
fn a_disabled_or_foreign_entry_reads_off() {
    let exe = Path::new("/opt/dysflow/dysflow-app");
    let ours = desktop_entry(exe).unwrap();
    assert!(entry_is_on(&ours, exe));
    assert!(!entry_is_on(&format!("{ours}Hidden=true\n"), exe));
    assert!(!entry_is_on(&ours.replace("Autostart-enabled=true", "Autostart-enabled=false"), exe));
    assert!(!entry_is_on(&ours, Path::new("/autre/copie/dysflow-app")));
}
```

- [ ] **Step 2 : Écrire les tests de bout en bout qui échouent** (`app/tests/autostart.rs`, un dossier temporaire par test, retiré au `Drop`)

```rust
#[test]
fn turning_on_writes_the_entry_and_off_removes_it() {
    let dir = scratch("xdg-on-off");
    let exe = PathBuf::from("/opt/dysflow/dysflow-app");
    let item = XdgAutostart::new(dir.join("autostart"), exe.clone());
    assert_eq!(item.is_on(), Ok(false), "rien d'écrit");
    item.set(true).unwrap();
    let written = std::fs::read_to_string(dir.join("autostart").join(FILE_NAME)).unwrap();
    assert_eq!(written, desktop_entry(&exe).unwrap());
    assert_eq!(item.is_on(), Ok(true));
    item.set(false).unwrap();
    assert_eq!(item.is_on(), Ok(false));
    item.set(false).unwrap(); // deux fois : pas d'erreur
}

#[test]
fn turning_on_repairs_a_foreign_entry() {
    // un fichier écrit pour /autre/copie/dysflow-app : is_on == Ok(false) ;
    // set(true) : is_on == Ok(true), Exec = exec_value(exe).
}
```

- [ ] **Step 3 : Vérifier qu'ils échouent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib autostart` et `--test autostart`. Expected : FAIL à la compilation.
- [ ] **Step 4 : Écrire `autostart/mod.rs` et `autostart/xdg.rs`.**
- [ ] **Step 5 : Vérifier qu'ils passent** : PASS (3 tests purs, 2 de bout en bout).
- [ ] **Step 6 : Commit** (message `feat(app): ouvrir Dysflow à la connexion sous Linux (autostart XDG)`)

---

### Task 9 : Le lancement à la connexion sous Windows (clé `Run`)

**Files :**
- Create : `app/src/autostart/run_key.rs` (sans `cfg`, sur des `UserKeys`), `app/src/autostart/registry.rs` (`#[cfg(windows)]`, le vrai `HKCU`)
- Modify : `app/src/autostart/mod.rs` (`for_this_system` sous Windows), `app/Cargo.toml` (feature `Win32_System_Registry`)
- Test : `app/tests/autostart.rs` (registre en mémoire)

**Interfaces :**
- Consumes : `LoginItem` (tâche 8).
- Produces (`autostart::run_key`) :
  - `pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";`
  - `pub const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";`
  - `pub const VALUE: &str = "Dysflow";`
  - `pub trait UserKeys: Send + Sync` : `fn string(&self, key: &str, name: &str) -> io::Result<Option<String>>`, `fn binary(...) -> io::Result<Option<Vec<u8>>>`, `fn dword(...) -> io::Result<Option<u32>>`, `fn set_string(&self, key: &str, name: &str, value: &str) -> io::Result<()>` et `fn remove(&self, key: &str, name: &str) -> io::Result<()>`. Une valeur absente rend `Ok(None)`, et `remove` d'une absente rend `Ok(())`.
  - `#[doc(hidden)] pub struct MemoryKeys` (un `Mutex<HashMap<(String, String), Stored>>`) avec `pub fn new() -> Self` et `pub fn put_binary(&self, key: &str, name: &str, bytes: &[u8])`, pour les essais.
  - `pub fn run_command(exe: &Path) -> String` : `"<exe>" --en-fond`.
  - `pub fn approved_disabled(bytes: &[u8]) -> bool` : le premier octet est impair (`03`, `07` : désactivé dans le Gestionnaire des tâches ; `02`, `06` : activé).
  - `pub struct RunKey<K: UserKeys> { keys: K, exe: PathBuf }` avec `pub fn new(keys: K, exe: PathBuf) -> Self`, et `impl LoginItem` :
    - `is_on` : la valeur `RUN\Dysflow` égale `run_command(exe)` sans tenir compte de la casse ASCII, et `APPROVED\Dysflow` n'est pas désactivée ;
    - `set(true)` écrit la valeur `RUN` et retire celle de `APPROVED` (Windows la refait « activée ») ;
    - `set(false)` retire les deux.
- Produces (`autostart::registry`, Windows) : `pub struct Hkcu;` et `impl UserKeys for Hkcu`.
  - La lecture passe par `RegGetValueW(HKEY_CURRENT_USER, clé, nom, RRF_RT_REG_SZ | RRF_RT_REG_BINARY | RRF_RT_REG_DWORD selon l'appel, …)`, en deux appels (la taille, puis les octets) ; `ERROR_FILE_NOT_FOUND` rend `Ok(None)`.
  - L'écriture passe par `RegSetKeyValueW(HKEY_CURRENT_USER, clé, nom, REG_SZ, …)` : UTF-16, zéro final compris, et la clé est créée si elle manque.
  - La suppression passe par `RegDeleteKeyValueW`.
  - La tâche 10 lit aussi `dword` par `Hkcu`. Signatures vérifiées dans `windows-sys-0.61.2`.

- [ ] **Step 1 : Écrire les tests qui échouent** (`app/tests/autostart.rs`)

```rust
const EXE: &str = r"C:\Program Files\Dysflow\dysflow-app.exe";

#[test]
fn the_run_value_is_written_and_removed() {
    let item = RunKey::new(MemoryKeys::new(), PathBuf::from(EXE));
    assert_eq!(item.is_on(), Ok(false));
    item.set(true).unwrap();
    assert_eq!(run_command(Path::new(EXE)), format!("\"{EXE}\" --en-fond"));
    assert_eq!(item.is_on(), Ok(true));
    item.set(false).unwrap();
    assert_eq!(item.is_on(), Ok(false));
}

#[test]
fn disabled_in_task_manager_reads_off_and_on_repairs() {
    let keys = MemoryKeys::new();
    keys.set_string(RUN, VALUE, &run_command(Path::new(EXE))).unwrap();
    keys.put_binary(APPROVED, VALUE, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let item = RunKey::new(keys, PathBuf::from(EXE));
    assert_eq!(item.is_on(), Ok(false), "désactivé par Windows");
    item.set(true).unwrap();
    assert_eq!(item.is_on(), Ok(true));
    assert!(approved_disabled(&[7]) && !approved_disabled(&[2]) && !approved_disabled(&[6]));
}

#[test]
fn another_copy_reads_off() {
    // RUN\Dysflow = run_command(r"D:\vieux\dysflow-app.exe") : is_on == Ok(false) ;
    // la même valeur en majuscules que EXE : is_on == Ok(true).
}
```

- [ ] **Step 2 : Vérifier qu'ils échouent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --test autostart`. Expected : FAIL à la compilation.
- [ ] **Step 3 : Écrire `run_key.rs`, `registry.rs` et la branche Windows de `for_this_system`** (`RunKey::new(Hkcu, std::env::current_exe()?)`).
- [ ] **Step 4 : Vérifier qu'ils passent** : PASS (5 tests dans `autostart.rs`). Essai facultatif : `cargo check --target x86_64-pc-windows-msvc`, comme en tâche 4.
- [ ] **Step 5 : Commit** (message `feat(app): ouvrir Dysflow à la connexion sous Windows (clé Run)`)

---

### Task 10 : L'icône de notification de Windows

**Files :**
- Create : `app/src/tray/windows.rs` (`#[cfg(windows)]`)
- Modify : `app/src/tray/mod.rs` (`start` sous Windows), `app/Cargo.toml` (features `Win32_UI_Shell`, `Win32_Graphics_Gdi`, `Win32_System_LibraryLoader`)
- Test : aucun test automatique (il faudrait l'Explorateur) ; la logique est testée en tâche 5. Vérification à la main en tâche 14.

**Interfaces :**
- Consumes : `menu`, `action_for`, `item_id`, `windows_label`, `TrayEvents`, `TrayStatus`, `TrayHandle` (tâche 5) ; `icon::render`, `icon::bgra`.
- Produces : `pub(super) fn start(items, events) -> (Option<Box<dyn TrayHandle>>, TrayStatus)`, qui rend `Starting`.
- Le fil `dysflow-tray`, avec sa propre boucle `GetMessageW`, indépendante de celle de GPUI :
  - **La fenêtre.** Une fenêtre de haut niveau cachée, jamais montrée (`RegisterClassW`, `CreateWindowExW` avec `WS_OVERLAPPED`, `hInstance` de `GetModuleHandleW(null)`). Pas une fenêtre `HWND_MESSAGE` : celle-ci ne reçoit ni `TaskbarCreated` ni `WM_SETTINGCHANGE`.
  - **L'icône.** `Shell_NotifyIconW(NIM_ADD)` avec `NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP`, l'info-bulle « Dysflow » et un message de rappel `WM_APP + 1`. Puis `NIM_SETVERSION` avec `NOTIFYICON_VERSION_4`. Réussi : `Status(Shown)`. Échoué (l'Explorateur pas encore là) : `Status(Gone)`.
    - Le dessin vient de `CreateIcon(hinstance, n, n, 1, 32, masque_and, bgra)`, où `n = GetSystemMetrics(SM_CXSMICON)` et `masque_and` est une ligne de zéros. Il est refait à chaque `WM_DPICHANGED` ou `WM_SETTINGCHANGE`.
  - **`RegisterWindowMessageW("TaskbarCreated")`.** L'Explorateur a redémarré : `NIM_ADD` de nouveau, puis `Status(Shown)`.
  - **Le rappel, en version 4** (l'événement est le mot bas de `lParam`) :
    - `NIN_SELECT` (clic gauche), ou `NIN_SELECT | NINF_KEY` (Entrée ou Espace sur l'icône), donne `Action(ShowReader)` ;
    - `WM_CONTEXTMENU` (clic droit, Maj+F10, touche Menu) ouvre le menu.
  - **Le menu.** `SetForegroundWindow(hwnd)`, puis `CreatePopupMenu` et `AppendMenuW` : `MF_STRING`, plus `MF_GRAYED` pour une ligne grisée, avec `item_id` et `windows_label` ; `MF_SEPARATOR` pour un séparateur.
    - Puis `TrackPopupMenu(TPM_RETURNCMD | TPM_RIGHTBUTTON)` à la position du curseur (`GetCursorPos`), `PostMessageW(hwnd, WM_NULL)` (conseil de Microsoft pour que le menu se ferme) et `DestroyMenu`.
    - L'id rendu passe par `action_for`.
  - **Les commandes de `TrayHandle`.** `set_menu` range les lignes dans un `Mutex` partagé, que le menu lit à son ouverture. `remove` poste `WM_CLOSE`, qui fait `NIM_DELETE`, `DestroyWindow` et `PostQuitMessage`. Sans `NIM_DELETE`, une icône fantôme resterait jusqu'au survol.

- [ ] **Step 1 : Écrire `tray/windows.rs`, brancher `start` et ajouter les features.**
- [ ] **Step 2 : Vérifier sur ce Mac** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib tray` PASS ; `git diff Cargo.lock` vide. Essai facultatif : `cargo check --target x86_64-pc-windows-msvc`.
- [ ] **Step 3 : Commit** (message `feat(app): l'icône de la zone de notification sous Windows`). La CI Windows compile, passe Clippy et `scripts/windows-imports.py` (shell32, user32 et advapi32 sont dans la liste blanche).

---

### Task 11 : `AppShell` : le lecteur qui se ferme sans quitter, les ordres, les demandes de dictée

**Files :**
- Create : `app/src/dictation.rs`, `app/src/shell.rs`
- Modify : `app/src/lib.rs` (`pub mod dictation; pub mod shell;`, ouverture du lecteur déplacée dans `shell::open_reader`, `async-channel = "=2.5.0"` dans `app/Cargo.toml` ; `run` ne change qu'en tâche 13)
- Modify : `app/src/keymap.rs` (`Action::Quit`, ⌘Q / Ctrl+Q), `app/src/window.rs` (`Action::Quit => cx.quit()`), `app/src/help.rs` (la ligne « Quitter Dysflow »)
- Test : `app/tests/background.rs` (nouveau), `app/src/keymap.rs` (`command_keys_follow_the_platform` gagne `("q", Action::Quit)`)

**Interfaces :**
- Consumes :
  - `Order` et `Answer` (tâche 1) ;
  - `TrayAction`, `TrayItem`, `TrayStatus`, `TrayEvent`, `TrayHandle` et `menu` (tâche 5) ;
  - `Presence`, `Verdict` et `HOST_GRACE` (tâche 6) ;
  - `LoginItem` (tâche 8) ;
  - `MainWindow::build`, `MainWindow::open`, `MainWindow::open_settings` et `MainWindow::settings` (existants).
- Produces (`dictation`) : le point d'entrée que le lot suivant branchera.
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum DictationRequest { Toggle, Cancel }`
  - `pub struct DictationRequests`, avec `impl EventEmitter<DictationRequest>`, et :
    - `pub fn new() -> Self` : rien de disponible, rien en cours, pas de dernière dictée ;
    - `pub fn request(&mut self, r: DictationRequest, cx: &mut Context<Self>) -> bool` : émet toujours `r`, et rend `available()` ;
    - `pub fn available(&self) -> bool` et `pub fn set_available(&mut self, on: bool, cx)` ;
    - `pub fn active(&self) -> bool` et `pub fn set_active(&mut self, on: bool, cx)` ;
    - `pub fn last_dictation(&self) -> Option<&str>` et `pub fn set_last_dictation(&mut self, text: Option<String>, cx)`.
    - Chaque `set_…` fait `cx.notify()`.
- Produces (`shell`) :
  - `pub fn open_reader(session: Arc<Session>, path: Option<PathBuf>, cx: &mut App) -> Result<(AnyWindowHandle, Entity<MainWindow>), String>` : le corps actuel de `run`, déplacé tel quel (`frame::window_options`, `Root`, fond transparent sur le Mac).
  - `pub enum ShellInput { Order(Order, std::sync::mpsc::SyncSender<Answer>), Tray(TrayEvent) }`
  - `pub struct AppShell`, avec :
    - `pub fn new(session: Arc<Session>, tray: Option<Box<dyn TrayHandle>>, status: TrayStatus, login: Option<Arc<dyn LoginItem>>, cx: &mut Context<Self>) -> Self` ;
    - `pub fn set_on_reader_opened(&mut self, hook: impl Fn(&Entity<MainWindow>, &mut App) + 'static)` : la tâche 13 y met `first_launch` et les sorties audio, jamais les essais ;
    - `pub fn input(&mut self, input: ShellInput, cx)` ;
    - `pub fn order(&mut self, order: Order, cx) -> Answer` ;
    - `pub fn tray_action(&mut self, action: TrayAction, cx)` et `pub fn tray_status(&mut self, status: TrayStatus, cx)` ;
    - `pub fn show_reader(&mut self, path: Option<PathBuf>, cx) -> Result<Entity<MainWindow>, String>` ;
    - `pub fn evaluate(&mut self, cx)` ;
    - `pub fn reader(&self) -> Option<&Entity<MainWindow>>`, `pub fn dictation(&self) -> &Entity<DictationRequests>`, `pub fn resident(&self) -> bool` et `pub fn quit_requested(&self) -> bool`.
- Ce que fait `AppShell` :
  - **À sa création,** il s'abonne à `cx.on_window_closed`. Si le lecteur n'est plus dans `cx.windows()`, il l'oublie, `Presence::set_reader_open(false)`, puis `evaluate`. Il s'abonne aussi à `cx.on_app_quit`, qui fait `remove()` de l'icône, et observe `DictationRequests`, ce qui refait le menu et l'évaluation.
  - **`evaluate`** passe `cx.background_executor().now()` à `Presence::verdict` :
    - `Quit` : il retire l'icône, pose `quit_requested`, puis `cx.quit()` ;
    - `WaitUntil(t)` : il garde une tâche qui attend `background_executor().timer(t - now)`, puis réévalue ;
    - `Stay` : il abandonne cette tâche.
  - **`show_reader`.** Si le lecteur vit, il fait `activate_window()` et `cx.activate(true)`. Sinon il appelle `open_reader`, le crochet, `set_reader_open(true)` et `cx.activate(true)`. Avec un fichier, il appelle ensuite `MainWindow::open(path)`.
  - **Les ordres :**
    - `Show` appelle `show_reader(None)`, et `Open(p)` appelle `show_reader(Some(p))`. Ils rendent `Ok`, ou `Error(message)` ;
    - `Dictate` fait `request(Toggle)`, puis rend `Ok` si disponible, `Unavailable` sinon ;
    - `CancelDictation` fait `request(Cancel)` et rend `Ok`.
    - Chaque ordre est suivi de `evaluate`.
  - **Les actions de l'icône :**
    - `ShowReader` montre le lecteur ;
    - `Dictate` fait `request(Toggle)` ;
    - `CopyLastDictation` écrit la dernière dictée par `cx.write_to_clipboard` ;
    - `Settings` montre le lecteur, puis appelle `open_settings` dans sa fenêtre : les réglages appartiennent au lecteur ;
    - `Quit` retire l'icône, pose `quit_requested`, puis `cx.quit()`.
  - **Le menu de l'icône** est `menu(dictation.available(), dictation.last_dictation().is_some())`, renvoyé par `set_menu` à chaque changement.
- `keymap` : `"q" => Some(Action::Quit)` dans `command_action`. `help::rows` : `row(cmd("q"), tr!("Quit Dysflow", "Quitter Dysflow"), vec![c("q")])`, après « Fermer ».

- [ ] **Step 1 : Écrire les tests qui échouent** (`app/tests/background.rs`)

Les aides :
- `session()` et `wait_for` comme dans `app/tests/window.rs` ;
- `RecordingTray { menus: Rc<RefCell<Vec<Vec<TrayItem>>>>, removed: Rc<Cell<bool>> }`, qui implémente `TrayHandle` ;
- `shell(cx, status) -> (Entity<AppShell>, RecordingTray)` : `cx.update(gpui_component::init)`, puis `cx.new(|cx| AppShell::new(session, Some(Box::new(tray)), status, None, cx))` ;
- `close_reader(cx, &shell)` : `remove_window()` sur le lecteur, puis `run_until_parked`.

```rust
#[gpui::test]
fn closing_the_reader_keeps_a_resident_app(cx: &mut TestAppContext) {
    let (shell, _tray) = shell(cx, TrayStatus::Shown);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    assert_eq!(cx.windows().len(), 1);
    close_reader(cx, &shell);
    assert!(cx.windows().is_empty());
    assert!(!shell.read_with(cx, |s, _| s.quit_requested()), "l'app reste en fond");
}

#[gpui::test]
fn closing_the_reader_quits_without_an_icon(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Unsupported);
    shell.update(cx, |s, cx| s.show_reader(None, cx)).unwrap();
    close_reader(cx, &shell);
    assert!(shell.read_with(cx, |s, _| s.quit_requested()), "le Mac, GNOME sans extension");
}

#[gpui::test]
fn background_start_waits_for_the_host(cx: &mut TestAppContext) {
    let (shell, _) = shell(cx, TrayStatus::Starting);
    shell.update(cx, |s, cx| s.evaluate(cx));
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    assert!(!shell.read_with(cx, |s, _| s.quit_requested()), "l'hôte a 15 s pour venir");
    shell.update(cx, |s, cx| s.tray_status(TrayStatus::Shown, cx));
    cx.executor().advance_clock(HOST_GRACE);
    cx.run_until_parked();
    assert!(!shell.read_with(cx, |s, _| s.quit_requested()));
}

#[gpui::test]
fn a_host_that_never_comes_ends_the_app(cx: &mut TestAppContext) {
    // Starting puis tray_status(Gone) ; advance_clock(HOST_GRACE) : quit_requested.
}

#[gpui::test]
fn show_reopens_one_reader_with_its_document(cx: &mut TestAppContext) {
    // Le texte s'ouvre par la session, puis le lecteur se ferme.
    // order(Show) deux fois : Answer::Ok, une seule fenêtre ;
    // le lecteur rouvert montre le document : reader().read(cx).reading().read(cx).snapshot().has_document.
}

#[gpui::test]
fn open_opens_the_file_in_the_reader(cx: &mut TestAppContext) {
    // Un fichier .md dans un dossier temporaire : order(Open(chemin)) == Answer::Ok ;
    // wait_for(session, |s| s.has_document) ; une fenêtre.
}

#[gpui::test]
fn settings_from_the_icon_open_the_reader_and_its_settings(cx: &mut TestAppContext) {
    // tray_action(Settings) sans lecteur : 2 fenêtres, reader().settings_window().is_some().
}

#[gpui::test]
fn quit_from_the_icon_removes_it(cx: &mut TestAppContext) {
    // tray_action(Quit) : quit_requested et tray.removed.get().
}

#[gpui::test]
fn dictation_orders_reach_dictation_requests(cx: &mut TestAppContext) {
    let (shell, tray) = shell(cx, TrayStatus::Shown);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let dictation = shell.read_with(cx, |s, _| s.dictation().clone());
    let log = seen.clone();
    let _sub = cx.update(|cx| cx.subscribe(&dictation, move |_, e: &DictationRequest, _| log.borrow_mut().push(*e)));
    assert_eq!(shell.update(cx, |s, cx| s.order(Order::Dictate, cx)), Answer::Unavailable);
    assert_eq!(shell.update(cx, |s, cx| s.order(Order::CancelDictation, cx)), Answer::Ok);
    cx.run_until_parked();
    assert_eq!(*seen.borrow(), [DictationRequest::Toggle, DictationRequest::Cancel]);
    assert!(cx.windows().is_empty(), "aucune fenêtre ne s'ouvre pour dicter");
    dictation.update(cx, |d, cx| d.set_available(true, cx));
    cx.run_until_parked();
    assert_eq!(shell.update(cx, |s, cx| s.order(Order::Dictate, cx)), Answer::Ok);
    let last = tray.menus.borrow().last().cloned().unwrap();
    assert!(matches!(last[1], TrayItem::Action { action: TrayAction::Dictate, enabled: true, .. }));
}

#[gpui::test]
fn a_dictation_in_progress_keeps_the_app(cx: &mut TestAppContext) {
    // Unsupported ; set_active(true) ; lecteur ouvert puis fermé : pas de sortie ;
    // set_active(false) : quit_requested.
}
```

- [ ] **Step 2 : Vérifier qu'ils échouent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --test background`, puis `--lib keymap`. Expected : FAIL à la compilation.
- [ ] **Step 3 : Écrire `dictation.rs` et `shell.rs`, déplacer l'ouverture du lecteur dans `open_reader`, ajouter `Action::Quit`, et ajouter `async-channel`** (`git diff Cargo.lock` : seule la liste de `dysflow-app`).
- [ ] **Step 4 : Vérifier qu'ils passent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app`. Tout est vert, dont `app/tests/window.rs` : la ligne d'aide ⌘Q mène à `Action::Quit`.
- [ ] **Step 5 : Commit** (message `feat(app): le lecteur se ferme sans quitter, AppShell reçoit les ordres et la dictée`)

---

### Task 12 : « Ouvrir Dysflow à la connexion » dans les réglages

**Files :**
- Modify : `app/src/settings/mod.rs` :
  - les champs `login_support: LoginSupport`, `login: Option<bool>`, `login_error: Option<String>` et `_login: Task<()>` ;
  - les méthodes ci-dessous, appelées depuis `load` ;
  - la doc du module (l'ouverture à la connexion n'est plus « pas encore disponible » hors du Mac).
- Modify : `app/src/settings/view.rs` (`startup_section`, `texts::login_detail`)
- Modify : `app/src/shell.rs` (donner `LoginSupport` à la page du lecteur à son ouverture et à chaque `tray_status`)
- Test : `app/tests/settings.rs` (nouveaux tests), `app/tests/background.rs` (un test)

**Interfaces :**
- Consumes : `LoginItem`, `LoginSupport` et `login_support` (tâche 8) ; `AppShell` (tâche 11).
- Produces :
  - `pub fn set_login_support(&mut self, support: LoginSupport, cx: &mut Context<Self>)` : il relit l'état si c'est `Ready`.
  - `pub fn login_support(&self) -> &LoginSupport` et `pub fn login_state(&self) -> Option<bool>` : `None` tant que la lecture n'est pas revenue.
  - `pub fn set_login(&mut self, on: bool, cx: &mut Context<Self>)` : `item.set(on)` puis `item.is_on()`, ensemble sur `cx.background_spawn`. Le résultat revient par `update`. Un `Err` va dans `login_error`, et l'interrupteur montre l'état relu, jamais celui qu'on voulait.
- La ligne, selon `login_support` :
  - `Ready` : l'interrupteur `settings-login` est actif et montre `login_state()` (éteint tant qu'il est inconnu). Le détail vient de `texts::login_detail(System::Other)` : « In the notification area, ready to read » / « Dans la zone de notification, prêt à lire ». Une erreur s'affiche sous la ligne (`debug_selector` `settings-login-error`) : `tr!(en = "Could not change opening at login: {}", fr = "Impossible de changer l'ouverture à la connexion : {}", e)` ;
  - `NoTray` : l'interrupteur est grisé dans `controls::unavailable("settings-login-why", …, raison)`, la raison étant « Your desktop shows no notification icons: Dysflow cannot stay in the background » / « Votre bureau n'affiche pas d'icônes de notification : Dysflow ne peut pas rester en fond » ;
  - `Unavailable` (le Mac, et la valeur par défaut) : la ligne d'aujourd'hui, inchangée.
- `AppShell` applique `autostart::login_support(self.login.as_ref(), presence.resident())` à `main.read(cx).settings()` après `open_reader`, et à chaque `tray_status`.

- [ ] **Step 1 : Écrire les tests qui échouent** (`app/tests/settings.rs`, avec les aides existantes `window`, `open_settings`, `settle` et `click_on`, et une doublure)

```rust
struct FakeLogin { on: Mutex<bool>, fail: Option<&'static str>, calls: Mutex<Vec<bool>> }
impl LoginItem for FakeLogin { /* is_on rend *on ; set note l'appel, rend Err(fail) ou change on */ }

#[gpui::test]
fn login_switch_reads_and_changes_the_system_state(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let fake = Arc::new(FakeLogin::new(true, None));
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, cx| { p.set_system(System::Other); p.set_login_support(LoginSupport::Ready(fake.clone()), cx) });
    let (page, mut sw) = open_settings(&main, cx);
    page.update(cx, |p, cx| p.select(Section::Demarrage, cx));
    settle(&mut sw);
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), Some(true), "l'état réel");
    assert!(sw.debug_bounds("settings-login-why").is_none(), "pas grisé");
    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert_eq!(*fake.calls.lock().unwrap(), [false]);
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), Some(false));
}

#[gpui::test]
fn a_login_failure_is_said_and_the_switch_keeps_the_real_state(cx: &mut TestAppContext) {
    // FakeLogin::new(false, Some("disque plein")) ; clic : login_state == Some(false),
    // sw.debug_bounds("settings-login-error").is_some().
}

#[gpui::test]
fn login_without_an_icon_is_greyed_with_its_reason(cx: &mut TestAppContext) {
    // LoginSupport::NoTray : "settings-login-why" présent ; clic : aucun appel au faux.
}

#[gpui::test]
fn login_on_the_mac_stays_unavailable(cx: &mut TestAppContext) {
    // sans set_login_support (Unavailable) : "settings-login-why" présent, comme avant.
}
```

Et dans `app/tests/background.rs` :

```rust
#[gpui::test]
fn the_reader_settings_follow_the_icon_for_login(cx: &mut TestAppContext) {
    // AppShell::new(…, TrayStatus::Gone, Some(fake), cx) ; show_reader ;
    // la page : matches!(login_support(), LoginSupport::NoTray) ;
    // tray_status(Shown) : matches!(…, LoginSupport::Ready(_)).
}
```

- [ ] **Step 2 : Vérifier qu'ils échouent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --test settings login`, puis `--test background`. Expected : FAIL à la compilation.
- [ ] **Step 3 : Écrire le code des réglages et le passage par `AppShell`.**
- [ ] **Step 4 : Vérifier qu'ils passent** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app`, tout vert ; Clippy sans avertissement.
- [ ] **Step 5 : Commit** (message `feat(app): ouvrir Dysflow à la connexion, dans la section Démarrage`)

---

### Task 13 : Le démarrage : l'instance, l'icône, le fond

**Files :**
- Modify : `app/src/main.rs` (lire `launch::parse`, l'erreur sur la sortie d'erreur et par `startup::system_alert`, code 2)
- Modify : `app/src/lib.rs` (`pub fn run(launch: Launch)`, sa doc)
- Modify : `app/src/launch.rs` (`outcome`)
- Test : `app/src/launch.rs` (module `tests`)

**Interfaces :**
- Consumes : tout ce qui précède. `instance::{Endpoint, claim, Claim, SEND_TIMEOUT, ANSWER_WAIT}`, `tray::start`, `AppShell`, `ShellInput`, `autostart::for_this_system`.
- Produces :
  - `pub fn run(launch: Launch)` ;
  - `pub fn outcome(result: io::Result<Answer>) -> (i32, Option<String>)` (dans `launch`) : ce que fait une seconde instance de la réponse.
    - `Ok(Answer::Ok)` donne `(0, None)` ;
    - `Unavailable` donne `(1, « La dictée n'est pas encore disponible dans cette version de Dysflow »)` ;
    - `Version(n)` donne `(1, « Une autre version de Dysflow tourne déjà : quittez-la, puis relancez »)` ;
    - `Error(e)` donne `(1, e)` ;
    - `Err(_)` donne `(1, « Dysflow ne répond pas »)`.
    - Textes `tr!` anglais et français.
- `run`, dans cet ordre :
  1. `set_var("ORT_DISABLE_TELEMETRY", "1")`, comme aujourd'hui, avant tout fil.
  2. Sous Linux et Windows (`cfg!(any(target_os = "linux", windows))`), `Endpoint::for_user()`, puis `claim`.
     - `Secondary` : si `launch.order()` donne un ordre, `send(order, SEND_TIMEOUT)`, puis `outcome`. Le message part sur la sortie d'erreur et par `system_alert`, puis `std::process::exit(code)`. Sans ordre (`--en-fond`), sortie 0.
     - `Primary` avec `Mode::CancelDictation` : sortie 0 sans démarrer, car il n'y a rien à annuler.
     - `Err` : une ligne sur la sortie d'erreur, puis l'app tourne sans instance unique.
     - Sur le Mac, pas de `claim`.
  3. Comme aujourd'hui : la configuration, la langue, la session, le crochet de panique, `application().run`.
  4. Dans le rappel :
     - le contrôle « headless » de Linux, `init`, `desktop::install_platform` et `remember_position_on_quit` ;
     - puis `async_channel::unbounded::<ShellInput>()` ;
     - puis `tray::start(menu(false, false), events)`, où `events` fait `tx.try_send(ShellInput::Tray(e))` ;
     - puis `AppShell::new(session, handle, status, autostart::for_this_system(), cx)`, avec `set_on_reader_opened` qui reprend ce que `run` fait aujourd'hui après l'ouverture : `first_launch`, `watch_voice_setup` et `set_output_source` ;
     - puis `primary.serve(sink)`. Le `sink` pose `ShellInput::Order(order, réponse)` dans le canal et attend la réponse `ANSWER_WAIT` au plus (sinon `Answer::Error(tr!("Dysflow is busy", "Dysflow est occupé"))`) ;
     - puis `cx.spawn`, qui lit le canal et appelle `shell.update(|s, cx| s.input(i, cx))` ;
     - l'abonnement `on_window_closed` d'aujourd'hui disparaît : `AppShell` décide.
  5. Selon `launch.mode` :
     - `Window` : `show_reader(path)`. Un `Err` passe par `exit_without_window`, comme aujourd'hui ;
     - `Background` : `evaluate` seulement, sans fenêtre ni `cx.activate` ;
     - `Dictate` : `order(Order::Dictate)`. `Unavailable` écrit le message d'`outcome` sur la sortie d'erreur ; puis `evaluate`.

- [ ] **Step 1 : Écrire les tests qui échouent**

```rust
#[test]
fn a_secondary_says_what_went_wrong() {
    with_ui_lang(UiLang::Fr, || {
        assert_eq!(outcome(Ok(Answer::Ok)), (0, None));
        let (code, msg) = outcome(Ok(Answer::Unavailable));
        assert_eq!(code, 1);
        assert!(msg.unwrap().contains("pas encore disponible"));
        assert!(outcome(Ok(Answer::Version(2))).1.unwrap().contains("autre version"));
        assert_eq!(outcome(Ok(Answer::Error("x".into()))), (1, Some("x".into())));
        let timeout = std::io::Error::from(std::io::ErrorKind::TimedOut);
        assert!(outcome(Err(timeout)).1.unwrap().contains("ne répond pas"));
    });
}
```

- [ ] **Step 2 : Vérifier qu'il échoue** : `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app --lib launch`. Expected : FAIL à la compilation.
- [ ] **Step 3 : Écrire `outcome`, `run` et `main.rs`.**
- [ ] **Step 4 : Tout vérifier** :
  - `CARGO_BUILD_JOBS=4 cargo test -p dysflow-app` : PASS ;
  - `CARGO_BUILD_JOBS=4 cargo clippy -p dysflow-app --all-targets -- -D warnings` : PASS ;
  - `python3 -I scripts/third-party-rust.py --check` : PASS ;
  - `git diff main -- Cargo.lock` : seule la liste de `dysflow-app` change ;
  - essais facultatifs `cargo check --target` pour Linux et Windows (noter un échec de script de build).
- [ ] **Step 5 : Commit** (message `feat(app): dysflow-app vit en fond sous Linux et Windows, une seule instance`)

---

### Task 14 : Vérification à la main (pas de code)

L'utilisateur lance le paquet (`DYSFLOW_DESKTOP=1 scripts/package.sh`, ou
l'archive de la CI) sur chaque système. Aucun agent ne le fait. Pour chaque
point : ce qu'il fait, ce qu'il doit voir.

- [ ] **KDE Plasma (Wayland)**
  - L'icône apparaît (plaque sombre, marque claire). Clic gauche : le lecteur vient. Clic droit : le menu, avec les cinq lignes, « Dicter » et « Copier la dernière dictée » grisées.
  - Ctrl+W ferme le lecteur, et `pgrep -a dysflow-app` montre que l'app tourne encore.
  - « Afficher le lecteur » le rouvre avec son document.
  - « Réglages… » ouvre le lecteur et ses réglages.
  - « Quitter Dysflow » ferme tout, et l'icône s'en va.
  - Redémarrer plasmashell (`plasmashell --replace &`) : l'icône revient en moins de 15 s, et l'app ne quitte pas.
- [ ] **GNOME avec l'extension AppIndicator**
  - Mêmes gestes qu'avec KDE.
  - Au clavier : « Afficher le lecteur » depuis une seconde instance (`dysflow-app` dans un terminal). Noter si GNOME donne le focus ou affiche seulement « Dysflow est prêt » (jeton d’activation Wayland : point à trancher 8).
- [ ] **GNOME sans extension**
  - Pas d'icône. Ctrl+W ferme le lecteur, et l'app quitte (au plus 15 s après le lancement).
  - Dans les réglages, Démarrage : l'interrupteur est grisé, avec la raison au survol.
- [ ] **Hyprland ou Sway avec la barre waybar (module `tray`)**
  - L'icône et le menu, comme avec KDE.
  - Sans module `tray` : le comportement de GNOME sans extension.
- [ ] **X11 (Xfce)** : l'icône et le menu, dans la zone de notification de Xfce.
- [ ] **Instance unique (Linux)**
  - Avec l'app qui tourne :
    - `dysflow-app` ramène le lecteur ;
    - `cd /tmp && dysflow-app 'un dossier/é.md'` ouvre ce fichier dans l'instance qui tourne ;
    - `dysflow-app --dicter` sort avec le code 1 et dit « La dictée n'est pas encore disponible… » ;
    - `dysflow-app --dicter-annuler` sort avec le code 0 ;
    - `dysflow-app --en-fond` sort sans rien ouvrir.
  - Les fichiers sont `$XDG_RUNTIME_DIR/dysflow/app.lock` et `app.sock` (droits `drwx------` sur le dossier). Sans `XDG_RUNTIME_DIR`, ils vont dans `~/.cache/dysflow/`.
  - `kill -9` de l'app, puis relance : elle démarre aussitôt, la socket orpheline ne gêne pas.
- [ ] **Lancement à la connexion (Linux)**
  - L'interrupteur allumé écrit `~/.config/autostart/dysflow-app.desktop` (ou `$XDG_CONFIG_HOME/autostart/`) avec `Exec="…/dysflow-app" --en-fond`. Éteint, il retire ce fichier.
  - Après une reconnexion, l'icône est là et aucune fenêtre ne s'ouvre.
  - Le désactiver dans « Applications au démarrage » de GNOME ou KDE : rouvrir les réglages montre l'interrupteur éteint.
- [ ] **Windows 10 et 11**
  - L'icône dans la zone de notification, qui peut être dans le débordement « ^ ». Clic gauche : le lecteur. Clic droit, Maj+F10 ou la touche Menu : le menu, au clavier (flèches, Entrée).
  - Win+B, puis Entrée sur l'icône : le lecteur vient.
  - Fermer le lecteur : l'app reste (Gestionnaire des tâches).
  - Redémarrer l'Explorateur : l'icône revient.
  - « Quitter Dysflow » : aucune icône fantôme ne reste.
  - L'icône est nette à 100 %, 150 % et 200 %.
- [ ] **Instance unique (Windows)**
  - Les mêmes commandes que sous Linux, depuis `cmd`. Le lecteur passe au premier plan, sans seulement clignoter dans la barre des tâches.
  - Le verrou est dans `%LOCALAPPDATA%\dysflow\app.lock`, et le tube est `\\.\pipe\dysflow-app-<hash>` (`[System.IO.Directory]::GetFiles("\\.\pipe\")` dans PowerShell).
- [ ] **Lancement à la connexion (Windows)**
  - L'interrupteur écrit la valeur `Dysflow` de `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, égale à `"C:\…\dysflow-app.exe" --en-fond` (`regedit`).
  - Le désactiver dans le Gestionnaire des tâches (onglet Démarrage) : l'interrupteur se lit éteint, car `…\Explorer\StartupApproved\Run` est passé à `03`. Le rallumer le répare.
  - Après une reconnexion, l'icône est là et aucune fenêtre ne s'ouvre.
- [ ] **Mac (développement)** : rien ne change. Fermer le lecteur quitte l'app, il n'y a pas d'icône, et Démarrage reste grisé.
