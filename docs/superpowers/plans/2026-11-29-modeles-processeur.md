# Plus de modèles sur le processeur (Whisper, voix Piper) — plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal :** sous Linux et Windows (app GPUI et terminal), proposer plus que Parakeet v3 int8 pour la dictée et Kokoro int8 pour la voix : Whisper small int8 et Whisper large-v3-turbo int8 pour la dictée (Canary 180M flash int8 retiré, Task 3) ; deux voix Piper (fr siwis, en_GB alba) pour la lecture (fr gilles retirée, Task 5). Le calcul passe par sherpa-onnx, sur le processeur.

**Architecture :** de nouvelles entrées du catalogue (`src/models.rs`), de la forme de `parakeet_tdt_v3_int8`, et deux moteurs : `Runtime::WhisperSherpa` (un `Recognizer` dans `src/stt/sherpa/`, calqué sur `parakeet.rs`) et `Runtime::PiperSherpa` (un `TtsEngine` dans `src/tts/piper/`). Piper reçoit ses phonèmes de `dysflow-espeak`, le programme espeak-ng séparé que Kokoro lance déjà ; sherpa-onnx n'a plus espeak-ng depuis la 2.0.

**Tech Stack :** Rust, `sherpa-onnx =2.0.2` (déjà lié, feature `stt-sherpa`), ONNX Runtime 1.31, `dysflow-espeak` (GPL-3.0, processus séparé). Aucune nouvelle crate.

**Spec :** `docs/superpowers/specs/2026-11-21-moteurs-par-plateforme-design.md` (lot 8 : « Whisper small par sherpa-onnx sous Windows/Linux si la mesure le garde »). Recherche, dont les valeurs sont reprises telles quelles : `.superpowers/sdd/recherche-modeles-sherpa.md`. Demande : « il n'y a pas beaucoup de modèles disponibles, voix ou écoute » (Linux/Windows), choix validé.

## Global Constraints

Décisions prises, à ne pas rouvrir :

- Dictée : deux entrées (les deux Whisper), dépôt et révision épinglés, fichiers avec leur taille en octets (valeurs de la Task 1). Elles se chargent sous la même règle que `ParakeetSherpa` : `!app_mlx && cfg!(feature = "stt-sherpa")`. Accélérateur `Accelerator::OrtCpu`.
- La langue de la dictée est passée au modèle : Whisper `language`. Elle arrive par `Recognizer::transcribe(samples, language, cancel)`. Le terminal y met `"fr"` ou `"en"` (`launch::transcribe_file`) ; **l'app GPUI y met `"auto"`** (`app/src/dictation/engine.rs`) ; `warm_up` y met `""`.
- Whisper n'accepte que moins de 30 s : sherpa-onnx garde les 2 950 premières trames (29,5 s) et jette le reste. La découpe borne un énoncé à `MAX_SEGMENT` = 192 000 échantillons (12 s), marges comprises au plus `MAX_SEGMENT + 2 * MARGIN + FRAME`. Un essai fige cette borne.
- Whisper et le silence : le détecteur (Silero) ne laisse passer que la parole. On ne promet rien de plus : un essai ignoré mesure (silence seul → texte vide).
- Voix : Piper VITS par le TTS hors ligne de sherpa-onnx. **Jamais** la crate `piper-phonemize` (GPL-3.0-or-later). Les phonèmes viennent de `dysflow-espeak` (`EspeakProcess`, `src/tts/kokoro/phonemes.rs`) et passent par `GenerationConfig::phoneme_codepoints: Option<Vec<Vec<i32>>>`. **Vérifié dans le source de la crate 2.0.2** (`~/.cargo/registry/src/index.crates.io-*/sherpa-onnx-2.0.2/src/tts.rs:438`) : le champ existe, une liste par phrase. Il prend des **points de code Unicode**, pas des identifiants : sherpa-onnx les traduit lui-même avec le `tokens.txt` de la voix. Notre travail est donc de garder les points de code que `tokens.txt` connaît.
- Voix retenues (licence du jeu de données compatible avec un usage commercial) : fr_FR siwis medium (CC-BY 4.0, la voix Piper française conseillée), en_GB alba medium (CC BY 4.0). Écartées : gilles (CC0, retirée en Task 5 : sa table de symboles n'a pas le tilde des nasales, Ruling 10), tom (AGPLv3), ryan (CC BY-NC-SA 4.0, non commercial), upmc (CC-BY-SA 4.0), lessac (licence propre de Blizzard 2013), amy et jenny_dioco (licence non précisée). Une entrée par voix (`Kind::Speech`, `Runtime::PiperSherpa`), chacune avec sa `VoiceOption`.
- Surlignage mot par mot : sherpa-onnx ne rend aucun minutage. Piper garde `synthesize_timed` par défaut (durée répartie selon les lettres), et sa description le dit : « Suivi des mots approché ».
- Licences : la ligne `licenses` de chaque entrée, et `NOTICE` (les poids sont téléchargés à la demande, jamais livrés : le paquet n'a rien à joindre de plus).
- L'app Mac ne change pas (ses modèles MLX restent). Les nouvelles entrées apparaissent là où `ParakeetSherpa` apparaît. Recommandés : Parakeet v3 int8 et Kokoro int8 seulement (`recommended: false` pour les cinq nouvelles).
- Essais sans son, sans micro, sans fenêtre, sans vrai téléchargement. Les essais sur vrai modèle sont `#[ignore]`, lancés à la main sur `linux.me` avec `DYSFLOW_MODELS`. L'audio des essais ne vient jamais des voix du système macOS : on prend `parakeet_tdt_v3_int8/test_wavs/fr.wav` (publié par sherpa-onnx, déjà épinglé dans `scripts/modeles-epingles.txt`) et le texte `FRENCH_SAMPLE` de `parakeet.rs`.
- Les nouveaux essais ignorés ne vont pas dans `scripts/ort-gate.sh` ni dans `modeles-epingles.txt` (1,04 Go pour le turbo dans le cache de la CI).
- Projet : `CARGO_BUILD_JOBS=4 ORT_DISABLE_TELEMETRY=1` ; rustfmt fichier par fichier, `--config skip_children=true`, sur les lignes écrites seulement ; `cargo clippy --all-targets -- -D warnings` sur le Mac ; sur `linux.me`, les essais avec et sans features (`. scripts/sherpa-onnx.sh && sherpa_fetch`, puis `cargo test … --features stt-sherpa --config "$SHERPA_CONFIG_SEARCH" --config "$SHERPA_CONFIG_LIB"`) ; paquet : `GLIBC_MAX=2.44 DYSFLOW_DESKTOP=1 OUT=dist-t5 ./scripts/package.sh` (ne jamais toucher `dist/`, `dist-t9/`, `dist-t4/`). Chaînes par `tr!` (fr/en). Commentaires et commits en français, chaque message de commit finit par `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **L'app dicte en `"auto"`.** Passé tel quel, Whisper rend un texte vide (« Invalid language ») et Canary retombe sur l'anglais. Attendu : Whisper reconnaît la langue tout seul, Canary prend la langue de l'interface. Essais : Task 2 (`auto_lets_whisper_detect`), Task 3 (`auto_takes_the_interface_language`).
2. **Changer de modèle de dictée dans l'app.** Le `Holder` gardé (`CoreEngine.kept`) garderait l'ancien modèle. Attendu : la dictée suivante utilise le modèle choisi. Essai : Task 6 (`a_new_choice_drops_the_kept_model`).
3. **Un texte dont aucun phonème n'est connu de la voix** (émoji, chinois, une ligne de ponctuation). Attendu : pas de panique, et pas d'appel à sherpa-onnx avec une liste vide (il lirait `text` par un lexique absent) : un son vide. Essais : Task 4 (`unknown_symbols_are_dropped`, `nothing_to_say_gives_silence_without_sherpa`), branchés en Task 5.
4. ~~**Gilles est à 16 kHz, les autres à 22 050 Hz.**~~ Sans objet : gilles est retirée (Ruling 10), et les deux voix livrées sont à 22 050 Hz. `each_voice_reports_its_own_rate` garde que le son porte la fréquence d'`OfflineTts::sample_rate()`.
5. **Abandon en cours de phrase (Piper).** Attendu : `Err(Cancelled)`, jamais un son tronqué rendu comme fini. Essai : Task 5 (`a_cancel_stops_the_synthesis`, ignoré).

---

### Task 1 : le catalogue et les trois moteurs

**Files :**
- Modify : `src/models.rs` (`Runtime`, `accelerator`, `loadable`, `CATALOG`, `voices_for_family`, `honoured_options`, `sessions_for_family`, tests)
- Modify : `app/src/settings/models.rs` (`Score::of`, l'essai `elsewhere_dictation_lists_the_cpu_models_none_in_use`)

**Interfaces :**
- Produces : `Runtime::WhisperSherpa`, `Runtime::CanarySherpa`, `Runtime::PiperSherpa` (tous `Accelerator::OrtCpu`, chargeables si `!app_mlx && cfg!(feature = "stt-sherpa")`). Les identifiants : `whisper_small_int8`, `whisper_large_v3_turbo_int8`, `canary_180m_flash_int8`, `piper_fr_siwis_medium`, `piper_fr_gilles_low`, `piper_en_gb_alba_medium`.

Les entrées. Fichier principal = premier fichier listé, les autres en compagnons par `hf(repo, revision, file, bytes)`. Whisper partage la famille de son paquet MLX, comme Parakeet int8 (même dossier, noms de fichiers distincts). Canary et chaque voix Piper ont leur propre famille (= l'identifiant). Placées juste après leur parent : les Whisper après leur 4 bits, Canary après `canary_1b_v2_q8`, les voix Piper après `kokoro_82m_int8`.

| id | famille | dépôt @ révision | fichiers (octets) | total | langues |
|---|---|---|---|---|---|
| whisper_small_int8 | whisper_small_4bit | csukuangfj/sherpa-onnx-whisper-small @ 8f3c18b358db4d1f2fc1eae49d75cd20989e4309 | small-encoder.int8.onnx 112 442 483, small-decoder.int8.onnx 262 226 114, small-tokens.txt 816 730 | 375 485 327 | fr, en ; « 99 langues » |
| whisper_large_v3_turbo_int8 | whisper_large_v3_turbo_4bit | csukuangfj/sherpa-onnx-whisper-turbo @ 2ca6ff69fc878651b770880507669577ac41c2ff | turbo-encoder.int8.onnx 674 716 297, turbo-decoder.int8.onnx 361 080 764, turbo-tokens.txt 816 730 | 1 036 613 791 | fr, en ; « 99 langues » |
| piper_fr_siwis_medium | = id | csukuangfj/vits-piper-fr_FR-siwis-medium @ 6b956227093bc8f9c05e5549508c4a510e97ef26 | fr_FR-siwis-medium.onnx 63 201 421, tokens.txt 921 | 63 202 342 | fr |
| piper_en_gb_alba_medium | = id | csukuangfj/vits-piper-en_GB-alba-medium @ 7e469a54c7a4f5bd191cae788e197266e2c9c5ac | en_GB-alba-medium.onnx 63 201 430, tokens.txt 921 | 63 202 351 | en |

Les noms `fr_FR-…​.onnx` suivent la recherche (« `<voix>.onnx` ») : le relever dans l'arbre du dépôt avant d'écrire, la taille doit correspondre.

Textes : `display_name` = celui du paquet MLX voisin + « · int8 » (« Whisper small · int8 », « Whisper large-v3-turbo · int8 ») ; « Canary 180M Flash · int8 » ; « Piper · siwis », « Piper · alba ». Description : « sur le processeur » pour la dictée ; pour Piper, la langue, « calculée par le processeur » et « Suivi des mots approché. » ; `pace` : « Pas encore mesuré. » / « Not measured yet. » jusqu'à la Task 8. `precision` int8 (Whisper, Canary) ; « fp32 » pour Piper. Licences (en / fr) :
- Whisper small : « Apache-2.0 weights (OpenAI) · sherpa-onnx Apache-2.0 · ONNX Runtime MIT » / « Poids Apache-2.0 (OpenAI) · … » ;
- Whisper turbo : « MIT weights (OpenAI) · … » ;
- Canary : « CC-BY-4.0 weights (NVIDIA) · … » ;
- siwis : « Trained on SIWIS (CC-BY-4.0, Idiap) · Piper · sherpa-onnx Apache-2.0 · espeak-ng GPL-3.0 (separate program) » ; alba : « … (CC BY 4.0) ».

Voix : `voices_for_family(<id piper>)` rend une seule `VoiceOption` (id `siwis`, `alba` ; langue `fr`, `en` ; étiquette « siwis · française, femme » etc., le genre relevé sur la MODEL_CARD). `honoured_options` → `&["voice"]`. `sessions_for_family` → 1 (un `OfflineTts` sous un verrou, 4 fils au plus).

- [ ] **Step 1 : les essais du catalogue** (dans `src/models.rs`, module `tests`)

```rust
#[test]
fn linux_and_windows_see_the_cpu_dictation_models() { // remplace linux_and_windows_see_parakeet_int8_only
    // sherpa_terminal compte aussi WhisperSherpa, CanarySherpa, PiperSherpa
    assert_eq!(dictation_ids(&available_for(&LINUX, sherpa_terminal)),
        ["parakeet_tdt_v3_int8", "whisper_small_int8", "whisper_large_v3_turbo_int8", "canary_180m_flash_int8"]);
    // même liste pour available_for(&LINUX, |_| true) et loadable_for(&LINUX, sherpa_terminal)
}
#[test]
fn the_cpu_packages_are_pinned_with_their_sizes() {
    // pour chacun des six : total_bytes() du tableau, revision.len() == 40,
    // companions du même repo et de la même révision, dest == file, !recommended
}
#[test]
fn whisper_int8_shares_the_folder_of_its_mlx_sibling_without_a_clash() {
    // même famille que whisper_small_4bit / turbo_4bit ; aucun file_name ou dest en commun
}
#[test]
fn each_piper_voice_is_its_own_family_with_one_voice() {
    // voices_for_family(id).len() == 1, sessions_for_family(id) == 1,
    // description contient « Suivi des mots approché », languages == [fr] ou [en]
}
```

Mettre à jour : `the_mac_terminal_sees_parakeet_int8_until_the_mlx_port` (`mac_terminal_with_sherpa` compte les trois nouveaux runtimes ; la liste attendue a les quatre ids ci-dessus) ; `the_app_never_sees_a_sherpa_package` (aucun des quatre runtimes sherpa dans les listes de l'app ; `BEFORE_LOT_2_MAC_IDS` inchangé) ; `the_speech_models_are_kokoro_qwen3_and_magpie` (les trois voix Piper après `kokoro_82m_int8`, et le terminal voit Kokoro **et** Piper) ; `dictation_packages_are_pinned_to_their_own_repo` (le fichier principal attendu : `small-encoder.int8.onnx`, `turbo-encoder.int8.onnx`, `encoder.int8.onnx`). `kokoro_is_the_recommended_voice_wherever_it_runs` doit passer sans changement.

Dans `app/src/settings/models.rs` : `Score::of` donne aux deux Whisper int8 les scores de leurs poids (`whisper_small_4bit`, `whisper_large_v3_turbo_4bit`), comme Parakeet int8 ; Canary 180M n'a pas de score publié (`None`). L'essai `elsewhere_dictation_lists_the_cpu_models_none_in_use` attend les quatre ids de dictée, et en lecture `["system", "kokoro_82m_mlx"]` inchangé (le catalogue du lecteur de l'essai est celui du Mac).

- [ ] **Step 2 : lancer, constater l'échec** — `cargo test -p dysflow --lib models::` → FAIL (`WhisperSherpa` inconnu).
- [ ] **Step 3 : écrire les entrées, les runtimes et les bras de `accelerator` / `loadable`** (pas de joker, comme aujourd'hui).
- [ ] **Step 4 : lancer** — Mac : `cargo test -p dysflow --lib models::`, `cargo test -p dysflow-app settings::models`, clippy → PASS ; `linux.me`, avec `stt-sherpa` : `models::` → PASS.
- [ ] **Step 5 : commit** — `feat(modeles): Whisper, Canary et trois voix Piper au catalogue du processeur`

### Task 2 : Whisper par sherpa-onnx

**Files :**
- Create : `src/stt/sherpa/whisper.rs`
- Modify : `src/stt/sherpa/mod.rs` (`pub mod whisper;`, puis `pub mod canary;` en Task 3)
- Modify : `src/stt/recognizer.rs` (`pub fn dictation_code`, hors feature : ses essais tournent partout)
- Modify : `src/stt/mod.rs` (`recognizer_for`, `detector_for` : le bras `ParakeetSherpa` devient `ParakeetSherpa | WhisperSherpa | CanarySherpa`)
- Modify : `src/stt/segmenter.rs` (`WHISPER_MAX_SAMPLES` et l'essai de la borne)

**Interfaces :**
- Consumes : `Runtime::WhisperSherpa` (Task 1), `same_runtime`, `model_file`, `VAD_SAMPLE_RATE` (`sherpa/mod.rs`).
- Produces :
  - `pub fn dictation_code(language: &str) -> Option<&'static str>` dans `stt/recognizer.rs` : `"fr"`, `"fr-FR"`, `"fr_FR"`, `"French"` → `Some("fr")` ; de même `en`, `es`, `de` ; `"auto"`, `""` ou inconnu → `None`.
  - `pub struct WhisperSherpa` : `new(files: WhisperFiles, threads: u32)`, `pub const SMALL: WhisperFiles`, `pub const TURBO: WhisperFiles` ; `pub struct WhisperFiles { pub encoder: &'static str, pub decoder: &'static str, pub tokens: &'static str }` (les noms de la Task 1).
  - `pub const WHISPER_MAX_SAMPLES: usize = 472_000` dans `segmenter.rs` (2 950 trames de 10 ms, la limite de sherpa-onnx), que `whisper.rs` reprend.

Comme `ParakeetSherpa` : fils bornés à 1..=4, `disable_telemetry()` puis `(self.runtime)()?` avant tout fichier, chaque fichier nommé s'il manque, reconnaisseur paresseux dans un `Mutex<Option<_>>`, `MIN_SAMPLES` = 1 600 (pas d'appel en dessous), abandon vérifié avant et après `decode`. Config : `model_config.whisper = OfflineWhisperModelConfig { encoder, decoder, language: None, task: Some("transcribe"), tail_paddings: 300, enable_token_timestamps: false, enable_segment_timestamps: false }`, `tokens`, `num_threads`, `provider = "cpu"`. La langue passe **par flux** : `stream.set_option("language", code)` quand `dictation_code` rend `Some`, rien sinon (Whisper reconnaît alors la langue). `recognizer_for` choisit `SMALL` ou `TURBO` selon `package.id`.

- [ ] **Step 1 : les essais**

```rust
// recognizer.rs
#[test] fn auto_lets_whisper_detect() { assert_eq!(dictation_code("auto"), None); assert_eq!(dictation_code(""), None); }
#[test] fn region_and_names_give_the_bare_code() { assert_eq!(dictation_code("fr-FR"), Some("fr")); assert_eq!(dictation_code("English"), Some("en")); }
// whisper.rs : les quatre de parakeet.rs, adaptés
// a_missing_model_file_is_named (pour SMALL et TURBO), two_different_runtimes_are_refused_before_loading,
// at_most_four_threads_and_never_zero, transcribing_before_loading_is_an_error
// segmenter.rs
#[test]
fn every_utterance_fits_whisper_s_window() {
    assert!(MAX_SEGMENT + 2 * MARGIN + FRAME < WHISPER_MAX_SAMPLES);
}
```

Ignorés (`#[ignore = "demande le modèle (DYSFLOW_MODELS) …"]`), pour `whisper_small_4bit/` et `whisper_large_v3_turbo_4bit/` sous `DYSFLOW_MODELS`, audio = `parakeet_tdt_v3_int8/test_wavs/fr.wav` ramené à 16 kHz (même code que `french_sample` de `parakeet.rs`, à mettre en commun dans `sherpa/mod.rs` sous `#[cfg(test)]`) :
- `whisper_reads_the_french_sample` : `wer(FRENCH_SAMPLE, heard) <= 0.15` (`stt::wer`), texte imprimé ;
- `whisper_says_nothing_on_silence` : 5 s de zéros, puis 5 s de bruit blanc d'amplitude 0,001 (graine fixe), langue `"fr"` → `heard.is_empty()`. **C'est une mesure** : en échec, le dire dans le rapport, ne pas changer l'essai ;
- `a_short_utterance_gives_no_text_and_never_aborts` : le même enfant que `parakeet.rs`.

- [ ] **Step 2 : lancer, constater l'échec** — `cargo test -p dysflow --lib stt::` (Mac, sans feature : `dictation_code` et la borne) → FAIL.
- [ ] **Step 3 : écrire `dictation_code`, `WhisperSherpa`, les bras de `recognizer_for` / `detector_for`.**
- [ ] **Step 4 : lancer** — Mac sans feature et clippy → PASS ; `linux.me` avec `stt-sherpa` : `stt::` → PASS ; puis `DYSFLOW_MODELS=… target/…/dysflow_lib_tests stt::sherpa::whisper --ignored` → noter WER, durée et le résultat sur le silence pour la Task 8.
- [ ] **Step 5 : commit** — `feat(dictee): Whisper small et turbo par sherpa-onnx, la langue passée au modèle`

### Task 3 : Canary 180M flash par sherpa-onnx — **retirée**

**Retirée (Ruling 9).** Écrite puis retirée (le code se retrouve dans `c295d9b`). Mesuré sur linux.me : sur fr.wav, WER 0 et 0,09 s de calcul par seconde d'audio ; mais sur 5 s de bruit blanc très faible (0,001), en `"fr"` comme en `"auto"`, Canary rend une phrase inventée, « À la fois, je pense que c'est vrai, » puis « je pense que c'est vrai, » répété 13 fois (≈ 1,4 s de calcul). Cause : sherpa-onnx 2.0.2 refuse qu'un audio « qui contient du signal » finisse sur son premier jeton (`<|endoftext|>`) et prend à sa place le meilleur jeton suivant (`SelectCanaryFirstToken`, issue #3919). Ce sont des mots : aucun filtre de crochets ou de ponctuation ne les retire. Pas livré : pour un public dys, une phrase inventée dans le texte est la pire faute, et Parakeet v3 (recommandé) couvre déjà en/es/de/fr en détectant la langue ; Canary n'ajoutait que de la vitesse. Condition de retour : une sherpa-onnx qui laisse Canary finir sur son premier jeton, ou qui expose ce choix, et l'essai du silence vert.

Le texte d'origine suit, pour mémoire.


**Files :**
- Create : `src/stt/sherpa/canary.rs`
- Modify : `src/stt/mod.rs` (`recognizer_for`)

**Interfaces :**
- Consumes : `stt::recognizer::dictation_code` (Task 2), `Runtime::CanarySherpa`.
- Produces : `pub struct CanarySherpa { new(threads: u32) }`, `pub const FILES: [&str; 3] = ["encoder.int8.onnx", "decoder.int8.onnx", "tokens.txt"]`, `pub(crate) fn canary_lang(language: &str, interface: &'static str) -> Result<&'static str>`.

La langue de Canary se fixe à la création du reconnaisseur (pas d'option par flux) : le `Mutex` garde `Option<(&'static str, OfflineRecognizer)>` et `load` retient le dossier. `transcribe` recrée le reconnaisseur seulement si la langue change. `canary_lang` : `dictation_code`, et sinon (`"auto"`, `""`) la langue de l'interface (`i18n::ui_lang()` → `"fr"`/`"en"`, passée en argument pour l'essai). Une langue hors en/es/de/fr est une erreur qui la nomme, jamais un anglais silencieux. Config : `model_config.canary = OfflineCanaryModelConfig { encoder, decoder, src_lang: Some(code), tgt_lang: Some(code), use_pnc: true }`. Le reste comme Task 2 (fils, ORT, `MIN_SAMPLES`, abandon).

- [ ] **Step 1 : les essais**

```rust
#[test] fn auto_takes_the_interface_language() { assert_eq!(canary_lang("auto", "fr").unwrap(), "fr"); assert_eq!(canary_lang("", "en").unwrap(), "en"); }
#[test] fn the_dictation_language_wins_over_the_interface() { assert_eq!(canary_lang("de-DE", "fr").unwrap(), "de"); }
#[test] fn a_language_canary_lacks_is_named() { assert!(canary_lang("it", "fr").unwrap_err().to_string().contains("it")); }
// plus les quatre de parakeet.rs, adaptés
```

Ignorés, modèle sous `DYSFLOW_MODELS/canary_180m_flash_int8/` : `canary_reads_the_french_sample` (`wer <= 0.15`), `canary_says_nothing_on_silence` (comme Whisper ; Canary a sa propre garde, `kCanarySilenceFeatureAbsMax`), `a_short_utterance_gives_no_text_and_never_aborts`.

- [ ] **Step 2 : lancer, constater l'échec** (`linux.me`, `stt::sherpa::canary`) → FAIL.
- [ ] **Step 3 : écrire `CanarySherpa`, `canary_lang`, le bras de `recognizer_for`.**
- [ ] **Step 4 : lancer** — comme Task 2 ; noter WER et durée.
- [ ] **Step 5 : commit** — `feat(dictee): Canary 180M flash par sherpa-onnx (en, es, de, fr)`

### Task 4 : les phonèmes de Piper (pur, sans modèle)

**Files :**
- Create : `src/tts/piper/tokens.rs`, `src/tts/piper/mod.rs` (`pub mod tokens;` ; le moteur viendra à la Task 5)
- Modify : `src/tts/mod.rs` (`pub mod piper;`)
- Modify : `src/tts/kokoro/phonemes.rs` (`EspeakProcess::phonemize_raw`, `pub(crate) fn without_language_flags`)

**Interfaces :**
- Produces :
  - `pub struct Tokens` : `pub fn parse(text: &str) -> Result<Tokens>` (une ligne `symbole id` ; le symbole peut être une espace : couper sur la **dernière** espace ; une ligne mal formée est une erreur avec son numéro) ; `pub fn codepoints(&self, ipa: &str) -> Vec<i32>`.
  - `impl EspeakProcess { pub fn phonemize_raw(&mut self, voice: &'static str, items: &[String]) -> Result<Vec<String>> }` : le `phonemize` d'aujourd'hui sans `finish`, la voix espeak-ng donnée. `phonemize` devient `phonemize_raw(voice_of(language), items)` puis `finish` sur chaque entrée : la sortie de Kokoro ne change pas.
  - `pub(crate) fn without_language_flags(s: &str) -> String` : le motif `FLAGS` de `finish`, sorti tel quel ; `finish` l'appelle.
  - `pub fn sentences(codepoints: Vec<i32>) -> Option<Vec<Vec<i32>>>` (`tokens.rs`) : `None` si vide (rien à dire : pas d'appel à sherpa-onnx), sinon une phrase.
  - `pub const ESPEAK_VOICES: [(&str, &str); 3]` dans `piper/mod.rs` : id du paquet → voix espeak-ng.

`codepoints` : retirer les liens U+0361 (`dysflow-espeak` les met, piper-phonemize non : sans eux, le texte est celui d'espeak sans `--tie`), retirer les drapeaux de langue (`without_language_flags`, comme piper-phonemize par défaut), puis garder chaque caractère présent dans `tokens.txt`, dans l'ordre. Les identifiants, le début, la fin et les blancs entre phonèmes sont l'affaire de sherpa-onnx.

`ESPEAK_VOICES` : relever le champ `espeak.voice` du `<voix>.onnx.json` de chaque dépôt à sa révision épinglée (lecture d'un petit fichier texte, rien n'est installé). Attendus probables : `fr` pour siwis et gilles ; pour alba, ce que dit le fichier (`en-gb-x-rp` ou `en-gb`). La valeur doit exister dans l'`espeak-ng-data/lang` que `scripts/build-espeak.sh` copie (`fr_dict` et `en_dict` y sont).

- [ ] **Step 1 : les essais**

```rust
// tokens.rs
#[test] fn a_space_symbol_is_read() { /* "_ 0\n^ 1\n$ 2\n  3\na 14\n" → codepoints("a a") == [0x61, 0x20, 0x61] */ }
#[test] fn ties_and_language_flags_are_removed() { /* "t\u{361}ʃ(en)a" → [t, ʃ, a] (si connus) */ }
#[test] fn unknown_symbols_are_dropped() { /* "a😀中b" → [a, b] ; "😀" → [] */ }
#[test] fn a_malformed_line_is_named() { /* "a\n" → erreur qui contient "1" */ }
#[test] #[ignore] fn the_real_tokens_of_each_voice_parse() { /* lit DYSFLOW_MODELS/<id>/tokens.txt des trois voix */ }
#[test] fn nothing_to_say_gives_silence_without_sherpa() { assert_eq!(sentences(vec![]), None); assert_eq!(sentences(vec![97]), Some(vec![vec![97]])); }
// phonemes.rs, avec le lanceur factice (Launcher::Fake) déjà là
#[test] fn raw_phonemes_keep_ties_and_flags_and_kokoro_still_gets_them_finished() {
    // phonemize_raw("fr-fr", …) garde U+0361 ; phonemize("fr", …) == finish("fr", raw)
}
```

- [ ] **Step 2 : lancer, constater l'échec** — Mac, sans feature : `cargo test -p dysflow --lib tts::piper tts::kokoro::phonemes` → FAIL.
- [ ] **Step 3 : écrire `Tokens`, `phonemize_raw`, `without_language_flags`, `ESPEAK_VOICES`.** `tokens.rs` n'est pas sous feature (ses essais tournent partout), `#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]`.
- [ ] **Step 4 : lancer** — Mac sans feature et clippy → PASS ; tous les essais de `tts::kokoro` passent sans changement.
- [ ] **Step 5 : commit** — `feat(voix): les phonèmes de Piper par dysflow-espeak, sans piper-phonemize`

### Task 5 : le moteur Piper

**Files :**
- Modify : `src/tts/piper/mod.rs` (`PiperEngine`, `PiperSession`, sous `#[cfg(feature = "stt-sherpa")]`)
- Modify : `src/tts/mod.rs` (`build_engine_on` : une branche `PiperSherpa`)

**Interfaces :**
- Consumes : `Tokens`, `sentences`, `phonemize_raw`, `ESPEAK_VOICES` (Task 4), `same_runtime`, `model_file`, `lazy::LazyEngine::spawn`, `fallback::fallback_engine`.
- Produces : `pub struct PiperEngine` (`TtsEngine`, `max_sessions() == 1`), `pub fn load(dir: &Path, package: &ModelPackage, threads: u32, phonemizer: EspeakProcess) -> Result<PiperEngine>`.

`load` : `disable_telemetry()`, `same_runtime()?`, puis `<voix>.onnx` (le `file_name()` du paquet) et `tokens.txt` nommés s'ils manquent ; `OfflineTtsConfig { model.vits: { model, tokens, lexicon: None, data_dir: None, noise_scale: 0.667, noise_scale_w: 0.8, length_scale: 1.0 }, model.num_threads: threads.clamp(1, 4), provider: "cpu" }`. Un `OfflineTts` et un `EspeakProcess` sous un `Mutex` partagé ; chaque session les emprunte.

`synthesize_cancellable` (redéfinie : l'abandon coûte peu ici) : `cancel.check()` ; `phonemize_raw(voix, [texte])` ; `Tokens::codepoints` ; **`sentences` rend `None` → `PcmBuffer` vide à la fréquence du modèle, sans appeler sherpa-onnx** ; sinon `generate_with_config("", &GenerationConfig { phoneme_codepoints: sentences(cps), speed: 1.0, sid: 0, ..Default::default() }, Some(move |_, _| !cancel.is_cancelled()))` (le rappel reçoit un clone de `Cancel`) ; puis `cancel.check()` à nouveau : un arrêt en route rend `Err(Cancelled)`. `PcmBuffer.sample_rate = OfflineTts::sample_rate()`, un canal. `synthesize_timed` garde son défaut (`words: None`). `TtsParams.voice` et `language` ne changent rien : la voix a une seule langue.

`build_engine_on` : si un paquet du catalogue a `family == settings.family` et `runtime == PiperSherpa`, le dossier est le parent de `settings.model_path` (comme `build_text_engine`), puis `LazyEngine::spawn(display_name, 1, fallback, || PiperEngine::load(…, EspeakProcess::locate()?))`. Sans la feature : repli annoncé « Piper : binaire compilé sans `stt-sherpa` ».

- [ ] **Step 1 : les essais**

```rust
#[test] fn a_missing_voice_file_is_named() { /* dossier aux fichiers vides sauf l'un : l'erreur le nomme */ }
#[test] fn two_different_runtimes_are_refused_before_loading() { /* comme parakeet.rs */ }
#[test] fn a_piper_family_builds_a_lazy_engine_and_never_the_system_voice_silently() {
    // build_engine_on avec une Machine factice, paquet installé : moteur nommé « Piper · siwis » ;
    // sans feature : la note dit « stt-sherpa »
}
```

Ignorés, voix sous `DYSFLOW_MODELS/<id>/` : `each_voice_reports_its_own_rate` (siwis et alba 22 050 ; gilles 16 000 avant son retrait), `each_voice_speaks_a_sentence` (« Bonjour, je lis ce texte. » / « Hello, I am reading this text. » → plus de 0,5 s de son, aucun NaN ; le WAV écrit dans `DYSFLOW_TEST_WAVS` (sinon sous `paths::test_scratch`, effacé à la sortie) pour l'écoute de la Task 8 ; rien n'est joué), `the_model_language_matches_the_pinned_espeak_voice` (`OfflineTts::lang()` contre `ESPEAK_VOICES`, imprimé ; un écart se signale), `a_cancel_stops_the_synthesis` (un long paragraphe, `Cancel` qui passe à vrai après le premier rappel → `Err(Cancelled)`).

**Voix retirée (Ruling 10) : gilles.** Son `tokens.txt` (Piper 0.2.0, 130 symboles) n'a pas U+0303 : les nasales arrivent sans tilde (« bɔ̃ʒuʁ » → « bɔʒuʁ »), et sa diction est instable (la même phrase sans ponctuation dure de 2,9 à 5,6 s d'un tirage à l'autre ; Whisper entend « je vis ce taxe »). Pour un public dys, confondre les sons de paires minimales est une faute de fond. Elle reviendra avec un modèle dont la table connaît U+0303 et dont la diction tient (essais `each_pinned_espeak_voice_phonemizes_a_word` et `punctuation_gives_pauses` verts plusieurs fois de suite). Le code se retrouve dans 1110ad1.

- [ ] **Step 2 : lancer, constater l'échec** (`linux.me`, `tts::piper`) → FAIL.
- [ ] **Step 3 : écrire `PiperEngine`, `PiperSession` et la branche de `build_engine_on`.**
- [ ] **Step 4 : lancer** — Mac sans feature, clippy ; `linux.me` avec et sans feature ; puis les ignorés → PASS, noter le temps de calcul d'une phrase pour la Task 8.
- [ ] **Step 5 : commit** — `feat(voix): Piper par sherpa-onnx, phonèmes d'espeak-ng en processus séparé`

### Task 6 : l'app GPUI choisit son modèle de dictée

Sans elle, les nouvelles dictées s'affichent dans les réglages de l'app mais ne servent pas : l'app ne dicte qu'avec `MODEL_ID = "parakeet_tdt_v3_int8"` (`app/src/dictation/engine.rs:13`), et les lignes de dictée ne se choisissent pas (`Click::Nothing`, chaque installée est « utilisée »).

**Files :**
- Modify : `src/config.rs` (`AppConfig.dictation_model: String`, vide = Parakeet v3 int8)
- Modify : `app/src/dictation/engine.rs` (`CoreEngine::set_model`, `package()` lit le choix)
- Modify : `app/src/dictation/controller.rs` (le téléchargement proposé est celui du modèle choisi)
- Modify : `app/src/settings/models.rs` (`dictation_rows` : seule la choisie est « utilisée » ; `Click::Use` sur une ligne installée quand la feature `dictation` est là)

**Interfaces :**
- Produces : `pub fn chosen_dictation(config: &AppConfig) -> &'static ModelPackage` (dans `app/src/dictation/engine.rs` : le choix s'il est au catalogue et `Kind::Dictation`, sinon `parakeet_tdt_v3_int8`) ; `CoreEngine::set_model(&self, id: &str)` qui vide `kept` si l'id change.

- [ ] **Step 1 : les essais** — `an_old_config_dictates_with_parakeet` (config sans la clé → `parakeet_tdt_v3_int8`) ; `an_unknown_or_speech_choice_falls_back_to_parakeet` ; `a_new_choice_drops_the_kept_model` (`CoreEngine` avec un `kept` factice : `set_model` d'un autre id le vide, du même id le garde) ; `only_the_chosen_installed_model_is_in_use` (`dictation_rows`).
- [ ] **Step 2 : lancer** — `cargo test -p dysflow-app dictation:: settings::models` et `cargo test -p dysflow config` → FAIL.
- [ ] **Step 3 : écrire.** Le clic « Utiliser » écrit la config (même chemin que la voix) puis appelle `set_model`.
- [ ] **Step 4 : lancer** — Mac, et `linux.me` avec `--features dictation` → PASS ; captures `reglages-dictee` mises à jour (`./scripts/captures-felt.sh`, sans fenêtre visible).
- [ ] **Step 5 : commit** — `feat(app): la dictée se choisit parmi les modèles du processeur`

### Task 7 : licences et paquet

**Files :**
- Modify : `NOTICE` (la liste « Les autres, chacun depuis son dépôt, à la révision épinglée », et un paragraphe pour les voix Piper)

- [ ] **Step 1 : écrire `NOTICE`.** Dictée : Whisper small (OpenAI, Apache-2.0, exporté par sherpa-onnx : dépôt et révision), Whisper large-v3-turbo (OpenAI, MIT). Voix : siwis (SIWIS French Speech Synthesis Database, Idiap, CC-BY 4.0), alba (CC BY 4.0), chacune avec dépôt et révision ; dire honnêtement que ces licences sont celles des jeux de données, la licence des poids Piper n'étant pas déclarée par les dépôts ; phonèmes par `dysflow-espeak` (GPL-3.0, programme séparé), jamais `piper-phonemize`. Rien n'est livré avec Dysflow.
- [ ] **Step 2 : vérifier le paquet** — `scripts/package.sh` copie déjà `NOTICE` (l. 173), la bibliothèque de sherpa-onnx et `dysflow-espeak` avec ses données : aucun changement attendu. Sur `linux.me` : `GLIBC_MAX=2.44 DYSFLOW_DESKTOP=1 OUT=dist-t5 ./scripts/package.sh` → réussit ; `grep -c "sherpa-onnx-whisper-small\|vits-piper" dist-t5/NOTICE` ≥ 3 ; `python3 scripts/third-party-rust.py` ne trouve aucune crate GPL (pas de `piper-phonemize` dans `cargo tree`).
- [ ] **Step 3 : commit** — `docs(licences): Whisper, Canary et les voix Piper dans NOTICE`

### Task 8 : vérifications à la main (pour l'utilisateur, sur `linux.me`)

- [x] **Step 1 : mesures** — lancer les essais ignorés des Tasks 2 et 5 (la Task 3 est retirée) ; remplacer chaque « Pas encore mesuré » par la mesure (« N fois plus vite que la parole sur le processeur de linux.me, 4 fils »). Un modèle plus lent que la parole est signalé à l'utilisateur, pas caché ; Whisper turbo peut l'être (spec, lot 8 : « si la mesure le garde »). Un essai de silence en échec : décider avec l'utilisateur (retirer le modèle, ou garde à ajouter).
- [ ] **Step 2 : écoute** — l'utilisateur écoute les WAV de `each_voice_speaks_a_sentence` et de `punctuation_gives_pauses` (prononciation française correcte, pas de mots avalés, traits d'union d'espeak sans effet audible). Ils sont sur `linux.me`, dans `~/Workspace/dysflow/target/modeles-essai/ecoute-piper/`, écrits par les essais ignorés avec `DYSFLOW_TEST_WAVS` (`<id>.wav`, `<id>-ponctuation.wav`, `<id>-sans-ponctuation.wav`).
- [ ] **Step 3 : dictée réelle** — dans l'app du paquet `dist-t5` : choisir chaque modèle, dicter une phrase en français, puis en anglais.
- [ ] **Step 4 : licences des poids Piper** — lire la MODEL_CARD de `rhasspy/piper-voices` pour les deux voix avant toute publication (non consultée par la recherche).
- [x] **Step 5 : commit** — `docs(modeles): les vitesses mesurées des modèles du processeur`

> Steps 2 à 4 : à l'utilisateur (écoute des WAV, dictée réelle, licences des poids Piper).
