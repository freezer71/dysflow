# Réglages de l'app Mac (style « Felt ») — description exacte, cahier des charges GPUI

Date : 27 nov. 2026. Source unique : le code Swift de `macos/Sources` (branche
`feat/moteurs-modeles`, commit `f98d6d8`). Les anciennes specs de `docs/` ne
sont pas utilisées. Tout ce qui suit est lu dans le code ; ce qui ne peut pas
l'être est rangé à la fin, dans « Points ambigus ».

Fichiers lus : `DysflowApp.swift`, `Settings/*.swift` (ReglagesView,
SettingsNavigation, SettingsOpener, SettingsSections, ModelsSection,
ModelTable, ModelScores, ModelLibrary, ModelLibrarySheet, VoiceLibrary,
VoiceLibrarySheet, ShortcutRecorder, MicTrialBlock, PopUpPicker, ErrorText,
SettingControls, RefreshLoop), `Style/Kit.swift`, `Style/Theme.swift`,
`Style/ReadingFont.swift`, `App/Permissions.swift`, `App/VoiceStatus.swift`,
`App/AudioOutput.swift`, `App/Shortcuts.swift`, `Dictation/DictationEngine.swift`
(DictationLanguage, DictationModel), `Dictation/MicrophoneChoice.swift`,
`Dictation/ModifierTap.swift`, `Dictation/MicTrial.swift`,
`Dictation/MicTrialController.swift`, `Dictation/DictationView.swift` (BarMotion),
`Resources/Localizable.xcstrings`.

Conventions :
- Dimensions en points (pt) macOS, 1 pt = 1 px logique GPUI.
- « clair / sombre » = valeurs du token sous Aqua / Dark Aqua.
- Les clés de traduction sont les clés anglaises de `Localizable.xcstrings`
  (langue source `en`) ; le texte français est la valeur `fr` de la clé.
- `Space.inset` = 20 ; `Space.row` = 56.

---

## 0. Jetons de style (Felt)

### 0.1 Couleurs de l'interface (`Palette`, `Style/Kit.swift`)

| Token | Rôle | Clair | Sombre |
|---|---|---|---|
| `Palette.page` | fond de la fenêtre, du volet de droite, des feuilles | `#F2F2F2` | `#0E0E0E` |
| `Palette.sidebar` | fond de la barre latérale ET des cartes (groupes, listes des feuilles) | `#FFFFFF` | `#1C1C1C` |
| `Palette.ink` | texte courant, titres | `#141414` | `#EDEDED` |
| `Palette.muted` | descriptions, légendes, icônes au repos, valeurs | `#666666` | `#A0A0A0` |
| `Palette.faint` | icônes seulement (barres du micro au repos) | `#8F8F8F` | `#7A7A7A` |
| `Palette.divider` | filets de 1 pt, séparateur vertical barre latérale / volet | `#EDEDED` | `#2A2A2A` |
| `Palette.hover` | fond au survol (lignes, boutons secondaires et plats) | `#E9E9E9` | `#2C2C2C` |
| `Palette.selected` | fond sélectionné / appuyé | `#E0E0E0` | `#343434` |
| `Palette.callout` | fond d'un encadré | `#FFFFFF` | `#1C1C1C` |
| `Palette.control` | fond plein d'un champ, bouton secondaire, enregistreur, pastille d'éditeur, boîtes de l'essai du micro | `#F2F2F2` | `#2A2A2A` |
| `Palette.accent` | vert citron : interrupteurs, curseurs, progression, pastille de la section choisie, rond « utilisé », jauges | `#A6E35A` | `#C6F36B` |
| `Palette.primary` | fond du bouton principal | `#141414` | `#F2F2F2` |
| `Palette.primaryPressed` | bouton principal appuyé | `#3A3A3A` | `#C8C8C8` |
| `Palette.onPrimary` | texte du bouton principal | `#FFFFFF` | `#141414` |
| `ErrorStyle.color` | texte d'erreur (rouge lisible) | `#A8140C` | `#FFA8A3` |
| `onLime` (SettingsSidebarRow) | glyphe sur la pastille citron | `#141414` | `#141414` |
| Bandeau « config illisible » | fond | `#FBF3DB` | `#3A3220` |

Étiquettes (`Tag`) :

| Teinte | Fond clair | Texte clair | Fond sombre | Texte sombre | Usage ici |
|---|---|---|---|---|---|
| `.green` | `#C6F36B` | `#141414` | `#C6F36B` | `#141414` | « Autorisé », « Recommandée » |
| `.blue` | `#E6E0FA` | `#3A2C7A` | `#2E2650` | `#DCD3FF` | « Premium », « Améliorée » |
| `.gray` | `#EAE4DA` | `#2E2A25` | `#3A3632` | `#E9E4DC` | non utilisée dans les réglages |

Couleurs dérivées utilisées :
- Anneau de focus de la barre latérale : `Palette.ink` à 40 % (clair `rgba(20,20,20,0.4)`, sombre `rgba(237,237,237,0.4)`).
- Piste des jauges : `Palette.muted` à 25 % (clair `rgba(102,102,102,0.25)`, sombre `rgba(160,160,160,0.25)`).
- Bordure de l'étiquette « EN » : `Palette.muted` à 50 %.

**Contraste élevé (« Augmenter le contraste » de macOS)** : `Palette` n'a
**aucune variante contrastée**. Ses couleurs sont des `NSColor` adaptatives
qui choisissent entre `.aqua` et `.darkAqua` seulement ; en contraste élevé,
macOS rend donc exactement les valeurs claires ou sombres ci-dessus. Seuls les
contrôles AppKit natifs (menus `NSPopUpButton`, interrupteurs, curseurs,
compteur, barres de progression, listes, alertes) changent d'eux-mêmes (bords
plus marqués, dessinés par le système). Le thème `Theme.contrast` (noir, blanc,
jaune `#FFE600`) ne concerne **que** le panneau de lecture, pas les réglages.
Pour GPUI : en contraste élevé, garder les mêmes jetons ; on peut ajouter des
bords aux contrôles « natifs » imités, mais ce n'est pas dans le code Felt.

### 0.2 Typographie (`Typo`)

Famille : la police système (SF Pro ; GPUI : `.SystemUIFont` ou SF Pro Text /
Display). Aucune police de lecture n'est utilisée dans les réglages (même le
menu « Police » liste les noms en police système).

| Token | Taille | Graisse | Usage |
|---|---|---|---|
| `Typo.pageTitle` | 26 | heavy (800) | titre du volet (« Voix »…) |
| `Typo.sectionTitle` | 14 | semibold (600) | titre de groupe (masqué ici), titre « Essai du micro » |
| `Typo.rowTitle` | 13 | medium (500) | titre de ligne, nom de modèle / voix |
| `Typo.body` | 13 | regular (400) | texte courant (police par défaut de toute la fenêtre) |
| `Typo.detail` | 12 | regular | description de ligne, détails, états |
| `Typo.caption` | 12 | medium | en-têtes de colonnes, étiquettes, libellés de filtres |
| Titre de feuille | 22 | heavy | « Bibliothèque des voix / des modèles » |
| Bouton (Notion) | 13 | medium (primaire : semibold) | tous les boutons Felt |
| Barre latérale | 14 | regular (choisie : semibold) | mot de la section |
| Phrase de l'essai | 24 | medium, interligne +8 | essai du micro |
| Texte libre / reconnu | 17 | regular, interligne +5 | essai du micro |
| Valeur de mesure | 20 | semibold, chiffres à chasse fixe | carte de résultats |
| Étiquette « EN » | 9 | semibold | jauge de justesse |
| Ligne d'état de la voix | 12 | regular | bas du volet |

Chiffres à chasse fixe (`monospacedDigit`) : `ValueText`, tailles de modèles,
pourcentages des jauges, valeurs de résultats, historique des essais.

### 0.3 Composants partagés (`Style/Kit.swift`)

**SettingsPage** (le volet d'une section)
- `ScrollView` verticale, fond `Palette.page`, fond de défilement masqué.
- Contenu : VStack alignée à gauche, espacement 0 : titre (`pageTitle`,
  `ink`, trait d'en-tête), sous-titre optionnel (jamais utilisé dans les
  réglages), puis les groupes.
- Paddings : gauche 36, droite 36, haut 40, bas 32. Largeur : tout le volet.

**SettingsGroup** (une carte)
- Titre masqué dans toutes les sections (`settingsGroupTitleHidden = true`) :
  à sa place, un vide de **20 pt** de haut.
  (Si le titre était montré : `sectionTitle`, `ink`, padding gauche 2, haut 28,
  bas 10 — jamais le cas ici.)
- Carte : contenu en VStack espacement 0, décalé de −1 pt vers le haut (le
  filet du haut de la première ligne passe sous le bord), coupé et rempli par
  un rectangle arrondi **rayon 16**, `Palette.sidebar`. **Sans bordure, sans
  ombre.**

**SettingRow** (une ligne de carte)
- HStack centrée verticalement, **espacement 20** entre TOUS ses enfants
  (texte, ressort, et chaque vue du contrôle : un contrôle fait de deux vues,
  ex. curseur + valeur, a 20 pt entre elles).
- À gauche : VStack espacement 4 — titre (`rowTitle`, `ink`), description
  optionnelle (`detail`, `muted`, retour à la ligne libre). Largeur min 160,
  priorité de mise en page 1 (le texte garde sa place avant le contrôle).
- Ressort (`Spacer`) min 12. Écart minimal texte → contrôle : 20 + 12 + 20 = 52.
- Paddings : haut 14, bas 14, gauche 20, droite 20. Hauteur min 56.
- Filet du haut : 1 pt `divider`, de x = 20 à largeur − 20 (ne touche pas les
  bords de la carte). Le filet de la première ligne d'une carte est masqué par
  le décalage −1.

**Rule** : rectangle plein 1 pt de haut, `Palette.divider`.

**Callout** (encadré)
- HStack alignée en haut, espacement 10 : icône (14 pt, teinte `muted` par
  défaut, cadre 18 de large) ; VStack espacement 10 : texte (`body`, `ink`,
  retour à la ligne), puis actions ; ressort.
- Padding 16 sur les 4 côtés, fond rayon 16 `Palette.callout`, puis marge
  haute 14 (au-dessus de l'encadré). Sans bordure ni ombre.

**Tag** : texte `caption` (12 medium), padding horizontal 8, hauteur 20,
capsule pleine (rayon 10), couleurs du tableau 0.1.

**NotionButtonStyle** (tous les boutons Felt)
- Texte 13 pt medium (primaire : semibold), une ligne, jamais tronqué
  (largeur à la taille du texte).
- Padding horizontal 16, vertical 6, hauteur min 32, rectangle arrondi **rayon 10**.
- `secondary` (par défaut) : fond `control` ; survol `hover` ; appui `selected` ; texte `ink`.
- `primary` : fond `primary` ; survol : opacité 0,88 ; appui `primaryPressed`
  (opacité 1) ; texte `onPrimary`.
- `plain` : fond transparent ; survol `hover` ; appui `selected` ; texte `ink`.
- `danger` : comme `secondary`, texte `ErrorStyle.color` (non utilisé ici).
- Désactivé : opacité 0,45 de tout le bouton, aucun survol, curseur flèche.
- Curseur : main (`pointingHand`) au survol quand actif.
- Focus clavier : aucun anneau défini par le style (voir Points ambigus).
- Pas d'animation (changements instantanés).

**NotionFieldStyle** (champ de saisie) : texte 13 regular, padding horizontal
10, hauteur 30, fond `control` rayon 10, sans bordure, sans filet.

**notionSwitch()** : interrupteur natif macOS (`.switch`), taille `small`,
libellé masqué (VoiceOver le garde), teinte `accent` (fond citron quand
allumé), main au survol.

**notionSlider(width: 180)** : curseur natif, taille `small`, libellé masqué,
teinte `accent` (partie remplie citron), largeur fixe 180, main au survol.

**ValueText** : texte 13 regular, chiffres fixes, `muted`, largeur min 48
(sauf indication), aligné à droite, caché à VoiceOver.

**PopUpPicker** : `NSPopUpButton` natif (menu local, pas « pull down »), police
système 13, titre tronqué en fin s'il manque de place, main au survol (flèche
s'il est désactivé). Apparence et focus : ceux d'AppKit (bouton à bord
arrondi système, double chevron à droite, anneau de focus système bleu
accent).

**PointingHandCursor** : main au survol sur tout ce qui se clique, rien sur un
contrôle désactivé.

**ErrorText** : texte (police héritée, 13 regular) en `ErrorStyle.color` ; rien
sans erreur.

**IconButton** (`ModelsSection.swift`) : icône 13 pt medium, cadre 26 × 26 ;
repos : icône `muted`, fond transparent ; survol : icône `ink`, fond
`selected`, rayon **4** ; main au survol ; bulle d'aide = son nom.

**MakerBadge** : carré 28 × 28, rayon 5, fond `control` ; logo de l'éditeur en
gabarit 16 × 16 teinté `ink`, ou initiale 13 semibold `ink`.

---

## 1. La fenêtre

### 1.1 Cadre

- Scène `Settings` de SwiftUI. Taille à l'ouverture **880 × 640** ;
  minimum **860 × 520** (`windowResizability(.contentMinSize)`) ;
  redimensionnable, sans maximum.
- Barre de titre **invisible** : `fullSizeContentView`, barre transparente,
  titre masqué (le titre « Réglages » existe pour Mission Control, clé
  `Settings` → « Réglages »), aucun séparateur de barre de titre, barre
  d'outils sans fond.
- Boutons de fenêtre : **seul le bouton de fermeture (rouge)** est visible ;
  réduire et agrandir sont retirés (`isHidden`). Position : celle d'AppKit en
  haut à gauche, posée sur la barre latérale.
- Coins : ceux de la fenêtre macOS standard (pas de rayon fixé par le code).
- Le contenu ignore la zone sûre : la barre latérale monte jusqu'en haut de
  la fenêtre.
- Fond global : `Palette.page`.
- Ouverture : l'app passe au premier plan puis la fenêtre est mise devant et
  prend le clavier (deux essais à 150 ms d'écart). La section ouverte est la
  dernière choisie (préférence `reglagesSection`) ou celle demandée.
- Fermeture : un changement en attente est écrit, l'aperçu de voix est relâché.

### 1.2 Disposition

```
VStack 0
├─ ConfigUnreadableBanner (si config.toml illisible ; pleine largeur)
└─ HStack 0
   ├─ Barre latérale  190 pt, fond Palette.sidebar, hauteur pleine
   ├─ Séparateur      1 pt, Palette.divider
   └─ VStack 0, fond Palette.page
      ├─ Volet de la section (SettingsPage, défile seul)
      ├─ ErrorText « erreur-reglages » (si erreur d'enregistrement)
      │    padding h 36, haut 8, aligné à gauche
      └─ VoiceStatusLine (si la voix n'est pas prête)
           padding h 36, v 10, aligné à gauche
```

Croquis à 880 × 640 :

```
x=0                190 191                                              880
┌──────────────────┬┬──────────────────────────────────────────────────────┐ y=0
│ ●  (fermer)      ││                                                      │
│                  ││                                                      │
│                  ││   Voix                      ← 26 heavy, y=40, x=227   │
│┌────────────────┐││                                                      │
││[■] Voix        │││   ┌──────────────────────────────────────────────┐   │ y≈91
│└────────────────┘││   │  (carte blanche, rayon 16, 617 pt de large)  │   │
│ [ ] Affichage    ││   │                                              │   │
│ [ ] Dictée       ││   │                                              │   │
│ [ ] Raccourcis   ││   │                                              │   │
│ [ ] Autorisations││   │                                              │   │
│ [ ] Démarrage    ││   └──────────────────────────────────────────────┘   │
│                  ││                                                      │
│                  ││   (ligne d'état de la voix, 12 pt muted, si besoin)  │
└──────────────────┴┴──────────────────────────────────────────────────────┘ y=640
  ← 190 →          1   ←36→ ←────────── 617 (880−191−72) ─────────→ ←36→
```

Largeur des cartes : 617 pt à 880 de large, 597 pt au minimum (860).

### 1.3 Barre latérale (`SettingsSidebar`, `SettingsSidebarRow`)

- Largeur 190, fond `Palette.sidebar`, alignée en haut.
- Marge haute **44** (place des boutons de fenêtre) ; **12** si le bandeau
  « config illisible » est montré (il occupe déjà le haut).
- VStack espacement **2**, padding horizontal **10**, bas **10**.
- Chaque ligne (largeur 170) :
  - HStack espacement 10 : icône, mot, ressort.
  - Icône : SF Symbol 13 pt medium, dans un carré 26 × 26, fond rayon **7** :
    choisie → `Palette.accent` (citron), glyphe `#141414` ; sinon fond
    transparent, glyphe `Palette.muted`.
  - Mot : 14 pt, **semibold** si choisie, regular sinon, `Palette.ink`,
    jamais tronqué (retour à la ligne possible).
  - Padding horizontal 8, vertical 4, hauteur min **36**.
  - Fond rayon **8** : choisie → `selected` (`#E0E0E0` / `#343434`) ; survol →
    `hover` (`#E9E9E9` / `#2C2C2C`) ; sinon transparent.
  - Anneau de focus : si la ligne est choisie ET la liste a le clavier,
    contour intérieur 1,5 pt, `ink` à 40 %, rayon 8. Aucun anneau système
    (`focusEffectDisabled`).
  - Main au survol. Pas d'animation.
- Clavier : la liste prend le focus à l'ouverture ; ↑ / ↓ passent à la
  section voisine, sans boucler ; un clic choisit et rend le focus à la liste.
  Les lignes ne sont pas focalisables une à une.
- VoiceOver : groupe « Sections des réglages » (clé `Settings sections`),
  ligne choisie marquée sélectionnée.

Sections, dans l'ordre :

| # | id | Texte (clé → fr) | SF Symbol | Lucide | Condition |
|---|---|---|---|---|---|
| 1 | `voix` | `Voice` → « Voix » | `speaker.wave.2` | `volume-2` | toujours |
| 2 | `affichage` | `Display` → « Affichage » | `textformat.size` | `a-large-small` | toujours |
| 3 | `dictee` | `Dictation` → « Dictée » | `mic` | `mic` | macOS 26 seulement (`Dictation.isSupported`) |
| 4 | `raccourcis` | `Shortcuts` → « Raccourcis » | `command` | `command` | toujours |
| 5 | `autorisations` | `Permissions` → « Autorisations » | `hand.raised` | `hand` | toujours |
| 6 | `demarrage` | `Startup` → « Démarrage » | `power` | `power` | toujours |

Croquis d'une ligne (choisie, survolée, au repos) :

```
 ←10→┌──────────────────────────────────────┐←10→
     │←8→┌──────┐←10→ Voix (14 semibold)    │  fond #E0E0E0, rayon 8, h 36
     │   │ ◖))  │ 26×26 citron, rayon 7     │
     │   └──────┘                           │
     └──────────────────────────────────────┘
       2 pt
     ┌──────────────────────────────────────┐
     │   ┌──────┐   Affichage (14 regular)  │  survol : #E9E9E9
     │   │  Aa  │ glyphe #666666, sans fond │
     └──────────────────────────────────────┘
```

### 1.4 Bandeau « config.toml illisible » (`ConfigUnreadableBanner`)

Condition : le moteur dit `configUnreadable`.
- Pleine largeur de la fenêtre, au-dessus de la barre latérale et du volet.
- Fond `#FBF3DB` / `#3A3220`. Padding gauche/droite 40, haut 40, bas 14.
- VStack espacement 6, aligné à gauche :
  1. Texte (13 regular, couleur de texte système par défaut — pas `ink`) :
     clé `Unreadable configuration: config.toml could not be read. Settings still apply, but they are not saved until it is fixed or replaced.`
     → « Configuration illisible : config.toml n'a pas pu être lu. Les réglages s'appliquent, mais ne sont pas enregistrés tant qu'il n'est pas corrigé ou remplacé. »
  2. Bouton secondaire : `Replace config.toml with the current settings…` → « Remplacer config.toml par les réglages actuels… »
  3. ErrorText (erreur du remplacement).
- Le bouton ouvre une alerte système :
  - titre `Replace config.toml?` → « Remplacer config.toml ? »
  - message `The current file is kept alongside, named config.toml.illisible. The settings shown will be written in its place.` → « Le fichier actuel est gardé à côté, sous le nom config.toml.illisible. Les réglages affichés seront écrits à sa place. »
  - boutons : `Cancel` → « Annuler » (bouton par défaut : Retour et Échap) ;
    `Replace` → « Remplacer » (destructif).
- Annoncé une fois à VoiceOver.

```
┌──────────────────────────────────────────────────────────────────────────┐
│ ●                                                     fond #FBF3DB       │
│ ←40→ Configuration illisible : config.toml n'a pas pu être lu. Les…      │ y=40
│      ┌───────────────────────────────────────────────┐                   │
│      │ Remplacer config.toml par les réglages actuels… │ (secondaire, h32) │
│      └───────────────────────────────────────────────┘                   │
│                                                          ↕ 14            │
├──────────────────┬┬──────────────────────────────────────────────────────┤
│ (barre, haut 12) ││   Voix …                                             │
```

### 1.5 Bas du volet (hors défilement)

- **ErrorText « erreur-reglages »** : l'échec d'écriture d'un réglage
  (`store.error`), 13 regular, `ErrorStyle.color`, padding h 36, haut 8.
  Messages possibles venant du moteur, par ex. `Volume not saved: %@` →
  « Volume non enregistré : %@ », `Audio output not saved: %@` → « Sortie
  audio non enregistrée : %@ » (texte de l'erreur : `localizedDescription`).
- **VoiceStatusLine** : padding h 36, v 10. HStack espacement 8, police 12
  regular, couleur `muted` :
  - si téléchargement : barre de progression native linéaire, largeur 100
    (teinte par défaut du système, pas citron) ;
  - texte (2 lignes au plus) selon l'état :
    - téléchargement : `Installing the voice: %@ of %@ — the system voice reads in the meantime` → « Installation de la voix : %@ sur %@ — la voix du système lit en attendant »
    - échec : `The voice could not be installed: %@` → « La voix ne s'est pas installée : %@ »
    - muette : `Voice unavailable: %@` → « Voix indisponible : %@ »
    - repli : `System voice as a fallback: %@` → « Voix du système en repli : %@ »
    - préparation : `Preparing the voice (first time)…` → « Voix en préparation (première fois)… »
  - si échec : bouton secondaire `Retry` → « Réessayer » (VoiceOver :
    `Retry installing the voice` → « Réessayer l'installation de la voix »).
  - Rien quand la voix va bien.

### 1.6 Comportements de fenêtre

- L'état du lecteur est relu à 4 Hz (250 ms) tant que la fenêtre est
  visible ; arrêt dès qu'elle est fermée, réduite ou couverte.
- Changer de section remet le volet en haut (`.id(section)`).
- VoiceOver entend la progression d'un téléchargement tous les 25 % :
  `Downloading %@: %lld%%` → « Téléchargement de %1$@ : %2$lld % ».
- Aucune animation de transition entre sections (remplacement instantané).

---

## 2. Section « Voix »

Titre du volet : « Voix » (`Voice`). Une carte (`SettingsGroup`), dans cet
ordre :

1. **Table des modèles de lecture** (`ModelsTable`, lignes `kind == "speech"`) — voir §8.
   Repli annoncé à la suppression du modèle utilisé : `Reading will switch to the macOS voice.` → « La lecture passera à la voix de macOS. »
2. **Ligne « Voix »** — condition : le modèle a des voix ET la voix n'est ni en
   repli ni muette.
   - Titre `Voice` → « Voix » ; description `Reads all the text, whatever its language` → « Lit tout le texte, quelle que soit sa langue ».
   - Contrôle : HStack espacement **8** :
     - Menu (`PopUpPicker`) largeur fixe **260**, VoiceOver « Voix ».
       Valeurs : Kokoro → les voix du modèle (libellés du moteur) ; voix de
       macOS → `macOS default voice` « Voix par défaut de macOS » en tête,
       puis les voix Premium, puis Améliorées, puis les autres (noms donnés
       par `say`, ex. « Zoe (Premium) », « Audrey (Améliorée) »).
     - Bouton secondaire « ▶ Écouter » : HStack espacement 5 — SF `play.fill`
       10 pt (Lucide `play`, rempli) + `Listen` → « Écouter ». Taille fixe.
       VoiceOver `Listen to the voice` → « Écouter la voix ».
3. **Ligne d'état de l'écoute** — condition : refus, erreur, préparation ou
   lecture de l'aperçu. Pas de filet, pas de `SettingRow` :
   HStack (espacement par défaut), padding vertical 8, horizontal 20 :
   - texte 12 regular `muted` :
     refus/erreur (texte du moteur), `Preparing the preview…` → « Synthèse de l'aperçu… », `Listening…` → « Écoute… » ;
   - ressort ;
   - bouton **plat** `Stop` → « Arrêter », désactivé sauf préparation ou
     lecture ; VoiceOver `Stop listening` → « Arrêter l'écoute ».
4. **Lien** — condition : la famille est la voix de macOS.
   `Add voices in System Settings…` → « Ajouter des voix dans Réglages Système… »,
   12 regular, couleur de lien système, padding horizontal 20, bas 8. Ouvre
   Réglages Système › Accessibilité.
5. **Ligne « Bibliothèque des voix »** — titre `Voice library` → « Bibliothèque des voix » ;
   description `All installed voices, to try on your text before choosing` → « Toutes les voix installées, à écouter sur votre texte avant de choisir » ;
   bouton secondaire `Browse voices…` → « Parcourir les voix… » → ouvre la
   feuille §9.
6. **Place occupée** — texte seul, 12 regular `muted`, padding h 20, v 10,
   sans filet : `%@ used by models%@` → « %1$@ utilisés par les modèles%2$@ »,
   la 2ᵉ partie `' · %@ free'` → « · %@ libres » si l'espace libre est connu.
   Ex. : « 1,2 Go utilisés par les modèles · 84,3 Go libres ».
   Tailles : base 1000, « octet(s) / Ko / Mo / Go / To », une décimale sous
   100, aucune au-delà, virgule française.
7. **Ligne « Vitesse »** — titre `Speed` → « Vitesse » ; description
   `In the reader: + and −, or the speed in the bar` → « Dans le lecteur : + et −, ou la vitesse de la barre ».
   Contrôle : curseur 180 pt, plage 0,5 → 3, pas 0,05 ; puis (20 pt) valeur
   `ValueText` « 1,25× » (deux décimales au plus, virgule). VoiceOver :
   `Reading speed` « Vitesse de lecture », valeur `%@× speed` → « %@ fois ».
8. **Ligne « Sortie audio »** — titre `Audio output` → « Sortie audio » ;
   description `Sound plays only through this device; if it's unplugged, reading pauses` → « Le son ne sort que par là : débranchée, la lecture se met en pause ».
   Contrôle : menu largeur **240**. Valeurs : `System Output (%@)` → « Sortie
   du système (%@) » (ou `System Output` → « Sortie du système » si le
   système n'en dit pas le nom), puis chaque sortie branchée, puis la sortie
   choisie mais débranchée : `%@ (disconnected)` → « %@ (débranché) ».

Croquis (617 pt de large, voix Kokoro, aperçu en cours) :

```
┌──────────────────────────────────────────────────────────────────────────┐
│←20→                Modèle                                Taille   ←58→ ←20│  en-tête 12 medium muted
│    ───────────────────────────────────────────────────────────────────   │
│    (◉) [K]  Kokoro                                       342 Mo     ✕    │  ligne ≥ 64
│             Français, anglais · 8 bits                                   │
│    ───────────────────────────────────────────────────────────────────   │
│    (○) []  Voix de macOS                                  —             │
│    ───────────────────────────────────────────────────────────────────   │
│    ───────────────────────────────────────────────────────────────────   │
│    Voix                                   ┌──────────────── ⌃⌄┐┌▶ Écouter┐│
│    Lit tout le texte, quelle que soit…    └─── 260 ───────────┘└────────┘│
│    Synthèse de l'aperçu…                                       Arrêter   │  h ≈ 8+15+8
│    ───────────────────────────────────────────────────────────────────   │
│    Bibliothèque des voix                            ┌ Parcourir les voix… ┐│
│    Toutes les voix installées, à écouter…           └─────────────────────┘│
│    1,2 Go utilisés par les modèles · 84,3 Go libres                      │  12 muted
│    ───────────────────────────────────────────────────────────────────   │
│    Vitesse                            ●━━━━━━━━━○──────────     1,25×    │
│    Dans le lecteur : + et −, …        ← 180 →          ←20→ ←48→         │
│    ───────────────────────────────────────────────────────────────────   │
│    Sortie audio                     ┌ Sortie du système (MacBook Pro… ⌃⌄┐│
│    Le son ne sort que par là : …    └───────────── 240 ──────────────────┘│
└──────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Section « Affichage »

Titre du volet : « Affichage » (`Display`). Une carte (titre de groupe
`Reading` « Lecture » masqué) :

1. **Police** — titre `Font` → « Police », sans description. Menu à sa taille
   (`fixedSize`), VoiceOver `Reading font` « Police de lecture ». Valeurs :
   « Literata », « Atkinson Hyperlegible », « OpenDyslexic » (noms propres,
   non traduits). Valeur inconnue → Literata.
2. **Taille** — titre `Size` → « Taille », sans description. Curseur 180,
   plage 14 → 40, pas 1 ; valeur « 18 pt » (`ValueText`, min 48). VoiceOver
   `Text size` « Taille du texte », valeur `%lld points`.
3. **Interlignage** — titre `Line spacing` → « Interlignage » ; description
   `The space between two lines` → « L'air entre deux lignes ».
   Contrôle : valeur `ValueText` largeur min **20** (« 1 »), puis 20 pt, puis
   compteur natif (`Stepper`, flèches haut/bas) 0 → 3. **La valeur est à
   gauche du compteur.**
4. **Règle de lecture** — titre `Reading ruler` → « Règle de lecture » ;
   description `A band under the line being read, so you don't lose your place` → « Une bande sous la ligne lue, pour ne pas la perdre ».
   Interrupteur.

```
┌──────────────────────────────────────────────────────────────────────────┐
│    Police                                         ┌ Literata        ⌃⌄ ┐ │  h 56
│    ───────────────────────────────────────────────────────────────────   │
│    Taille                             ●━━━━━━○───────────────    18 pt   │  h 56
│    ───────────────────────────────────────────────────────────────────   │
│    Interlignage                                               1   [▴▾]   │  h ≈ 63
│    L'air entre deux lignes                                               │
│    ───────────────────────────────────────────────────────────────────   │
│    Règle de lecture                                             (●══)    │  h ≈ 63
│    Une bande sous la ligne lue, pour ne pas la perdre                    │
└──────────────────────────────────────────────────────────────────────────┘
```

---

## 4. Section « Dictée » (macOS 26 seulement)

Titre du volet : « Dictée » (`Dictation`). Une carte, dans cet ordre :

1. **Table des modèles de dictée** (`ModelsTable`, §8) : en tête la ligne
   « Dictée de macOS » (`macOS dictation` → « Dictée de macOS », résumé
   `On this Mac, no download.` → « Sur ce Mac, sans téléchargement. »,
   langues `French, English` → « Français, anglais », taille « — », logo
   Apple), puis les modèles de dictée. La ligne utilisée vient du réglage
   `dictationModel`. Repli annoncé : `Dictation will switch to macOS dictation.` → « La dictée passera à celle de macOS. »
   **Toute la table est désactivée pendant un essai du micro.**
   Les lignes de dictée portent les jauges (§8.4).
2. **Avis de verrou** — condition : un essai du micro tourne. 13 regular
   `muted`, padding h 20, v 8, sans filet :
   `A microphone trial is running: the model table waits until it is done.` → « Un essai du micro est en cours : la table des modèles attend qu'il soit fini. »
3. **Avis de repli** — condition : le modèle choisi n'a pas pu servir. 12
   regular `ErrorStyle.color`, padding h 20, v 8 : texte du routeur, ex.
   `%@ unavailable: macOS dictation` → « %@ indisponible : dictée de macOS ».
4. **Ligne « Bibliothèque des modèles »** — `Model library` → « Bibliothèque des modèles » ;
   description `All dictation models, to search, download and choose` → « Tous les modèles de dictée, à chercher, télécharger et choisir » ;
   bouton secondaire `Browse models…` → « Parcourir les modèles… » → feuille §10.
5. **Bloc « Essai du micro »** (`MicTrialBlock`, §4.1).
6. **Ligne « Dicter »** (`DictationShortcutRow`) — titre `Dictate` → « Dicter » ;
   description `Press once to open dictation, again to type the text where you're writing; Esc cancels. A single key (right Option…) requires Accessibility access` → « Un appui ouvre la dictée, un second saisit le texte là où vous écrivez ; Échap annule. Une touche seule (Option droite…) demande l'Accessibilité ».
   Contrôle : enregistreur de raccourci (§5.1), cible « dictée », VoiceOver
   `Dictation shortcut` → « Raccourci de la dictée ».
7. **Ligne « Langue »** — titre `Language` → « Langue » ; description :
   `Recognized on your Mac: nothing leaves it.` → « Reconnue sur votre Mac : rien n'en sort. »
   + pour Parakeet v3, Phonon-2, Voxtral, Parakeet v2 : « » + `%@ ignores this setting: it guesses the language on its own.` → « %@ ignore ce réglage : il devine la langue seul. »
   Menu à sa taille, VoiceOver `Dictation language` « Langue de la dictée » :
   `French` « Français », `English` « Anglais ».
8. **Avertissement de langue** — condition : Phonon-2 choisi et langue
   française. 12 regular rouge erreur, padding h 20, v 8 :
   `Phonon-2 is trained for English: French may come out as English. Parakeet v3 is better at French.` → « Phonon-2 est entraîné pour l'anglais : le français peut sortir en anglais. Parakeet v3 est meilleur en français. »
9. **Ligne « Micro »** — titre `Microphone` → « Micro » ; description
   `The microphone of Bluetooth headphones switches them to call mode: music cuts out and comes back muffled. The Mac microphone avoids it` → « Le micro d'écouteurs Bluetooth les fait passer en mode appel : la musique se coupe et revient étouffée. Le micro du Mac l'évite ».
   Menu à sa taille, VoiceOver `Dictation microphone` « Micro de la dictée » :
   `Mac microphone with Bluetooth headphones` « Micro du Mac avec des écouteurs Bluetooth » (défaut), `System input` « Entrée du système ».
10. **Ligne « Délai et mémoire »** — `Delay and memory` → « Délai et mémoire » ;
    description `In the dictation window: the text delay and the memory the model uses` → « Dans la fenêtre de dictée : le délai du texte et la mémoire occupée par le modèle ».
    Interrupteur.

### 4.1 Bloc « Essai du micro » (`MicTrialBlock`)

Dans la carte, entre la ligne « Bibliothèque des modèles » et « Dicter ».
- VStack alignée à gauche, **espacement 16**, padding horizontal 20,
  vertical 20, filet 1 pt en haut (inset 20).
- Enfants, dans l'ordre :

a) **En-tête** — VStack espacement 4 :
   - `Microphone trial` → « Essai du micro », 14 semibold `ink`, en-tête.
   - 13 regular `muted` : `Read the sentence aloud: the trial stops by itself once it has been said, or when you go quiet. The recognized text appears here: it is not typed anywhere. The model you try does not change the one used for dictation.`
     → « Lisez la phrase à voix haute : l'essai s'arrête seul quand elle est dite, ou quand vous vous taisez. Le texte reconnu s'affiche ici : il n'est saisi nulle part. Le modèle essayé ne change pas celui de la dictée. »

b) **Réglages de l'essai** — HStack espacement 20 :
   - HStack espacement 8 : « Modèle » (`Model`, 13 medium `ink`, caché à
     VoiceOver) + menu à sa taille (VoiceOver `Trial model` « Modèle de
     l'essai ») : « Dictée de macOS » puis les modèles de dictée installés.
     Désactivé pendant l'essai.
   - Interrupteur « Texte libre » (`Free text`) — `notionSwitch` masque le
     libellé : **seul l'interrupteur est visible** (voir Points ambigus).
     VoiceOver `Free text: say whatever you like, with no accuracy score` →
     « Texte libre : dire ce que vous voulez, sans précision ». Désactivé
     pendant l'essai.
   - ressort.

c) **Boîte de la phrase** — VStack espacement 10, padding 20, pleine largeur,
   fond `control` rayon **12** :
   - étiquette 12 medium `muted` : `Sentence to read` « Phrase à lire » ou,
     en texte libre, `Say whatever you like` « Dites ce que vous voulez » ;
   - phrase : 24 medium `ink`, interligne +8, sélectionnable (texte fourni
     par `TrialSentences`, dans la langue de la dictée) ;
     en texte libre : 17 regular `ink`, interligne +5 :
     `Speak freely: accuracy is not computed; delays, throughput and memory are.` → « Parlez librement : la précision n'est pas calculée, les délais, le débit et la mémoire le sont. »
   - (hors texte libre) bouton **plat** `Another sentence` → « Une autre phrase », désactivé pendant l'essai.

d) **Commandes** — VStack espacement 8 :
   - HStack espacement 16 :
     - **Niveau du micro** : 8 barres, chacune 6 de large, 5 d'écart (83 × 36
       au total) ; hauteur de 6 (repos) à 36, centrées verticalement, coins
       ronds rayon 3 ; couleur `ink` micro ouvert, `faint` fermé. Ordre des
       bandes « en colline » : 6 4 2 0 1 3 5 7 (graves au centre).
       Mouvement : montée rapide (taux 28/s), retombée douce (9/s), 60 i/s ;
       **avec « Réduire les animations » : les barres sautent directement à
       leur valeur, sans lissage.** Immobiles micro fermé.
     - **État** : 13 regular, `ink` (ou rouge erreur si échec), retour à la
       ligne. Textes :
       - repos : `Ready.` « Prêt. » ou `Trial finished.` « Essai terminé. »
       - préparation : `Opening the microphone…` « Ouverture du micro… »,
         `Loading the model…` « Chargement du modèle… »,
         `The language is installing: %lld%%` « La langue s'installe : %lld % »
       - écoute : `Speak now.` « Parlez maintenant. » puis
         `I can hear you. The trial will stop by itself at the end.` « Je vous entends. L'essai s'arrêtera seul à la fin. »
       - fin : `The final text is coming…` « Le texte final arrive… »
       - échec : `%@ isn’t installed: the trial can’t start.` « %@ n'est pas installé : l'essai ne peut pas commencer. »,
         `The trial didn’t complete: no final text arrived (nothing was heard, or the model didn’t respond). The previous result is kept.` « L'essai n'a pas abouti : aucun texte final n'est arrivé (rien n'a été entendu, ou le modèle n'a pas répondu). Le résultat précédent est gardé. », ou un message du moteur.
     - ressort min 12.
     - Bouton **principal** : `Start the trial` « Démarrer l'essai » / pendant
       l'essai `Stop` « Arrêter ». Désactivé si une dictée tourne (et pas
       d'essai) ou pendant la phase « fin ».
   - si une dictée tourne : 13 regular `muted` :
     `A dictation is running: the trial can start when it’s done.` → « Une dictée est en cours : l'essai pourra commencer quand elle sera finie. »

e) **Texte reconnu** — VStack espacement 8 :
   - 12 medium `muted` : `Recognized text` « Texte reconnu » ;
   - 17 regular, interligne +5, hauteur min 48, sélectionnable :
     vide → `The text will appear here while you speak.` « Le texte apparaîtra ici pendant que vous parlez. » en `muted` ; sinon le texte en `ink`.

f) **Carte de résultats** — condition : un résultat pour le modèle essayé et
   pas d'essai en cours. VStack espacement 12, padding 20, fond `control`
   rayon 12 :
   - `Results for %@` « Résultats de %@ », 13 medium `ink` ;
   - HStack alignée en haut, espacement 24, 4 colonnes de même largeur.
     Chaque colonne : VStack espacement 4 — titre 12 medium `muted`, valeur
     20 semibold chiffres fixes `ink`, détail 13 regular `muted`.
     | Titre | Valeur | Détail |
     |---|---|---|
     | `Accuracy` « Précision » | « 96 % » ou `Free text` « Texte libre » | `correct words` « mots justes » |
     | `Delay` « Délai » | « 0,8 s puis 0,3 s » (`%@ then %@`) | `first text after speech starts, then final text after “Stop”` « premier texte après le début de la parole, puis texte final après « Arrêter » » ou `first text after the microphone opens, then final text after “Stop”` « premier texte après l'ouverture du micro, puis texte final après « Arrêter » » |
     | `Throughput` « Débit » | « 12,4× » ou « — » | `not measured with macOS dictation` « non mesuré pour la dictée de macOS » ou `during dictation, re-reads included: seconds of speech per second of compute (not comparable to a speed measured in a single pass)` « pendant la dictée, relectures comprises : secondes de parole par seconde de calcul (pas comparable à une vitesse mesurée en une seule passe) » |
     | `Memory` « Mémoire » | « 1,2 Go » ou « — » | `not available with macOS dictation` « non mesurée pour la dictée de macOS » / `used by the loaded model` « occupée par le modèle chargé » / `estimated: the model's size` « estimée : le poids du modèle » |

g) **Derniers essais** — condition : au moins un résultat gardé.
   VStack espacement 0 :
   - `Latest trials` « Derniers essais », 13 medium `ink`, bas 6 ;
   - filet 1 pt (pleine largeur du bloc, sans inset supplémentaire) ;
   - pour chaque modèle : padding vertical 10 — `%@ on %@` « %1$@, le %2$@ »
     (ex. « Parakeet v3, le 27 novembre ») 13 medium `ink` ; puis les valeurs
     jointes par « `   ·   ` » 13 regular `ink` chiffres fixes, interligne +4 :
     « Précision : 96 % » (`Accuracy: %@`) ou « Texte libre », « Délai : %@ »
     (+ ` (since the microphone opened)` « (depuis l'ouverture du micro) »),
     « Débit : %@ », « Mémoire : %@ » (ou `about %@` « environ %@ ») ;
     puis un filet ;
   - note 13 regular `muted`, haut 8 :
     `Delay: the first text, then the final text after “Stop”. Throughput: measured during dictation, re-reads included.` → « Délai : le premier texte, puis le texte final après « Arrêter ». Débit : mesuré pendant la dictée, relectures comprises. »

Comportements : l'essai s'annule si la section change, si la fenêtre se ferme
ou si une fenêtre de Dysflow est réduite dans le Dock ; il s'annule aussi si
le modèle de dictée change ou si un modèle est supprimé. VoiceOver :
`Speak now.`, `The final text is coming.` « Le texte final arrive. », l'échec,
puis le résumé de fin (`%@ trial finished.` « Essai de %@ terminé. », etc.).

Croquis de la section (largeur 617) :

```
┌──────────────────────────────────────────────────────────────────────────┐
│    Modèle                                                Taille          │
│    ───────────────────────────────────────────────────────────────────   │
│    (◉) []  Dictée de macOS                                  —           │
│             Français, anglais                                            │
│    ───────────────────────────────────────────────────────────────────   │
│    (○) [◩]  Parakeet v3                                  640 Mo     ✕    │
│             Français, anglais · 8 bits                                   │
│             ⚡▬▬▬▬ 100 %      ◎▬▬▬▬ 95 %                                  │
│    ───────────────────────────────────────────────────────────────────   │
│    ───────────────────────────────────────────────────────────────────   │
│    Bibliothèque des modèles                     ┌ Parcourir les modèles… ┐│
│    Tous les modèles de dictée, à chercher…      └────────────────────────┘│
│    ───────────────────────────────────────────────────────────────────   │
│    Essai du micro  (14 semibold)                                         │
│    Lisez la phrase à voix haute : l'essai s'arrête seul… (13 muted)      │
│                                                            ↕16           │
│    Modèle ┌ Dictée de macOS ⌃⌄┐  ←20→  (○══)                             │
│    ┌──────────────────────────────────────────────────────────────┐      │
│    │ Phrase à lire (12 medium muted)                    fond #F2F2F2│    │
│    │ Le petit chat dort au soleil… (24 medium)          rayon 12    │    │
│    │ [Une autre phrase]                                              │    │
│    └──────────────────────────────────────────────────────────────┘      │
│    ▮▮▯▮▮▮▯▮  Prêt.                                 ┌ Démarrer l'essai ┐  │
│    (83×36)                                         └──── principal ───┘  │
│    Texte reconnu                                                         │
│    Le texte apparaîtra ici pendant que vous parlez.  (17 muted, h≥48)    │
│    ┌ Résultats de Parakeet v3 ────────────────────────────────────┐      │
│    │ Précision     Délai          Débit         Mémoire           │      │
│    │ 96 %          0,8 s puis…    12,4×         1,2 Go   (20 semi)│      │
│    │ mots justes   premier texte… pendant la…   occupée par…      │      │
│    └──────────────────────────────────────────────────────────────┘      │
│    Derniers essais                                                       │
│    ──────────────────────────────────────────────────────────────        │
│    Parakeet v3, le 27 novembre                                           │
│    Précision : 96 %   ·   Délai : 0,8 s puis 0,3 s   ·   Débit : …       │
│    ──────────────────────────────────────────────────────────────        │
│    Délai : le premier texte, puis… (13 muted)                            │
│    ───────────────────────────────────────────────────────────────────   │
│    Dicter                                     ┌ Option droite ou ⌃⌥D ┐ ⊗ │
│    Un appui ouvre la dictée, un second…       └──────── ≥150 ────────┘   │
│    ───────────────────────────────────────────────────────────────────   │
│    Langue                                             ┌ Français    ⌃⌄ ┐ │
│    Reconnue sur votre Mac : rien n'en sort. …                            │
│    ───────────────────────────────────────────────────────────────────   │
│    Micro                          ┌ Micro du Mac avec des écouteurs…  ⌃⌄┐ │
│    Le micro d'écouteurs Bluetooth…                                       │
│    ───────────────────────────────────────────────────────────────────   │
│    Délai et mémoire                                             (○══)    │
│    Dans la fenêtre de dictée : le délai du texte…                        │
└──────────────────────────────────────────────────────────────────────────┘
```

---

## 5. Section « Raccourcis »

Titre du volet : « Raccourcis » (`Shortcuts`). VStack espacement 0 :

1. **Carte** :
   - **Lire la sélection** — `Read the selection` « Lire la sélection » ;
     description `The selected text, or the clipboard if nothing is selected` → « Le texte sélectionné, sinon le presse-papiers ».
     Enregistreur (cible raccourci, combinaison seulement). Défaut : ⌃⌥Espace
     (affiché « ⌃⌥Espace »).
   - **Afficher / masquer le lecteur** — `Show / hide the reader` « Afficher / masquer le lecteur » ;
     description `At its last size` → « Dans sa dernière taille ». Défaut : ⌃⌥S.
   - **Dicter** (si macOS 26) — même ligne que §4 point 6. Défaut : Option
     droite + ⌃⌥D, affiché « Option droite ou ⌃⌥D ».
2. **Encadré** (`Callout`, marge haute 14) : icône SF `info.circle` (Lucide
   `info`), 14 pt, `muted` ; texte :
   `⌃⌥ is also the VoiceOver key: with VoiceOver on, choose other keys.` → « ⌃⌥ est aussi la touche de VoiceOver : avec VoiceOver actif, choisissez d'autres touches. »

```
   Raccourcis
   ┌──────────────────────────────────────────────────────────────────────┐
   │ Lire la sélection                            ┌──── ⌃⌥Espace ────┐ ⊗  │
   │ Le texte sélectionné, sinon le presse-papiers└──────────────────┘    │
   │ ──────────────────────────────────────────────────────────────────── │
   │ Afficher / masquer le lecteur                ┌────── ⌃⌥S ───────┐ ⊗  │
   │ Dans sa dernière taille                      └──────────────────┘    │
   │ ──────────────────────────────────────────────────────────────────── │
   │ Dicter                                  ┌ Option droite ou ⌃⌥D ┐ ⊗   │
   │ Un appui ouvre la dictée, un second…    └──────────────────────┘     │
   └──────────────────────────────────────────────────────────────────────┘
                                                                 ↕ 14
   ┌──────────────────────────────────────────────────────────────────────┐
   │←16→ ⓘ ←10→ ⌃⌥ est aussi la touche de VoiceOver : avec VoiceOver…      │ padding 16
   └──────────────────────────────────────────────────────────────────────┘ rayon 16, blanc
```

### 5.1 L'enregistreur de raccourci (`ShortcutRecorder`) — utilisé §4 et §5

- HStack espacement 6 :
  1. **Bouton-champ** : texte 13 medium, une ligne, tronqué au milieu ;
     largeur min **150**, padding horizontal 14, hauteur **32**, fond
     `control` rayon **10**. Pas d'état de survol (fond constant), main au
     survol.
     - Repos avec raccourci : le raccourci en `ink` (« ⌃⌥S », « ⌃⌥Espace »
       — `Space` → « Espace » —, « Option droite ou ⌃⌥D » — `' or '` → « ou »).
     - Repos sans raccourci : `None` → « Aucun » en `muted`.
     - Enregistrement : `Press the shortcut…` → « Tapez le raccourci… » en
       `muted`, **contour intérieur 2 pt `accent` (citron)**, rayon 10.
     - Touche refusée (lettre seule…) : bip système, texte `Add ⌘, ⌥ or ⌃` →
       « Ajoutez ⌘, ⌥ ou ⌃ » en `muted`, contour citron gardé.
  2. **Effacer** — visible si un raccourci existe et qu'on n'enregistre pas :
     SF `xmark.circle.fill` 14 pt `muted` (Lucide `circle-x` rempli, ou SVG à
     dessiner), cadre 22 × 22, cercle cliquable, main au survol, pas de
     changement au survol. Aide `Clear the shortcut` « Effacer le raccourci »,
     VoiceOver `Clear: %@` « Effacer : %@ ».
- Bulle d'aide et indice VoiceOver :
  - dictée : `Click, then press a single modifier key (Option, Command, Control, Shift, Fn) or a combination (⌥D). Esc cancels.` → « Cliquez, puis tapez une touche de modification seule (Option, Commande, Contrôle, Maj, Fn) ou une combinaison (⌥D). Échap annule. »
  - autres : `Click, then press a combination (⌃⌥S) or a function key. Esc cancels.` → « Cliquez, puis tapez une combinaison (⌃⌥S) ou une touche de fonction. Échap annule. »
- Valeur VoiceOver : le raccourci, `none` « aucun » ou « Tapez le raccourci… ».
- Règles : clic = commencer / arrêter ; Échap (sans modificateur) annule ;
  pendant l'enregistrement, les raccourcis globaux sont coupés. Accepté :
  ⌘, ⌥ ou ⌃ + une touche, ou F1–F20 seule ; pour la dictée aussi une touche
  de modification seule (appuyée puis relâchée seule). Noms des touches seules :
  « Option droite / gauche », « Commande droite / gauche », « Contrôle droit /
  gauche », « Maj droite / gauche », « Fn », « Aucune » (clés `Right Option`…,
  `No key`). Quitter la vue arrête l'enregistrement.

```
 ┌────────────────────────┐      ┌────────────────────────┐
 │←14→   ⌃⌥S        ←14→  │  ⊗   │  Tapez le raccourci…   │   (contour 2 pt citron)
 └──── min 150, h 32 ─────┘ 22²  └════════════════════════┘
```

---

## 6. Section « Autorisations »

Titre du volet : « Autorisations » (`Permissions`). Une carte :

| Ligne | Titre | Description | Condition |
|---|---|---|---|
| Accessibilité | `Accessibility` « Accessibilité » | `To read the selection and type dictation where you write` « Pour lire la sélection et saisir la dictée là où vous écrivez » | toujours |
| Micro | `Microphone` « Micro » | `For dictation; your voice is transcribed on your Mac` « Pour la dictée ; la voix est transcrite sur votre Mac » | macOS 26 |

Contrôle de chaque ligne :
- accordée : étiquette verte `Allowed` → « Autorisé » (Tag `.green`, 20 de
  haut, fond `#C6F36B`, texte `#141414`, clair comme sombre) ;
- jamais demandée : bouton **principal** `Allow…` → « Autoriser… » ;
- refusée (micro) : bouton **principal** `Open System Settings…` → « Ouvrir les réglages… ».
- VoiceOver du bouton : `Allow: %@` « Autoriser : %@ ».
- L'état est relu chaque seconde tant que la fenêtre est visible.

```
   ┌──────────────────────────────────────────────────────────────────────┐
   │ Accessibilité                                          ( Autorisé )  │  tag citron
   │ Pour lire la sélection et saisir la dictée là où vous écrivez        │
   │ ──────────────────────────────────────────────────────────────────── │
   │ Micro                                              ┏━ Autoriser… ━┓  │  principal (noir)
   │ Pour la dictée ; la voix est transcrite sur votre Mac┗━━━━━━━━━━━━━┛ │
   └──────────────────────────────────────────────────────────────────────┘
```

---

## 7. Section « Démarrage »

Titre du volet : « Démarrage » (`Startup`). Une carte, une ligne :
- `Open Dysflow at login` « Ouvrir Dysflow à la connexion » ; description
  `In the menu bar, ready to read` « Dans la barre des menus, prêt à lire » ;
  interrupteur. Si macOS refuse l'inscription, l'interrupteur revient à
  l'état réel.

```
   Démarrage
   ┌──────────────────────────────────────────────────────────────────────┐
   │ Ouvrir Dysflow à la connexion                                (●══)   │
   │ Dans la barre des menus, prêt à lire                                 │
   └──────────────────────────────────────────────────────────────────────┘
```

---

## 8. La table des modèles (`ModelsTable`) — Voix et Dictée

Pas une `Table` : des lignes à colonnes fixes, dans la carte.

### 8.1 Géométrie

Constantes : rond 22, taille 80, actions 58, cadre de survol qui déborde de 8,
pastille d'éditeur 28.

- **En-tête** (caché à VoiceOver) : HStack espacement 14 : vide de
  22 + 14 + 28 = 64 ; « Modèle » (`Model`) flexible, aligné à gauche ;
  « Taille » (`Size`) largeur 80, aligné à droite ; vide 58.
  Police 12 medium `muted`. Padding h 20, haut 14, bas 10.
- Filet (inset 20).
- **Chaque ligne** puis un filet (inset 20). Ligne : padding h 20 ; contenu
  VStack espacement 4 (colonnes + message d'échec) ; padding vertical 8 ;
  cadre de survol (§8.3) ; padding vertical 3 ; hauteur min **64**.
- **Colonnes** : HStack espacement 14 :
  1. **Zone de choix** (un seul bouton) : HStack espacement 14 :
     - symbole (13 pt, police héritée), cadre 22 : utilisé
       `largecircle.fill.circle` en `accent` (Lucide `circle-dot`) ; installé
       ou système non utilisé `circle` en `muted` (Lucide `circle`) ; à
       télécharger `arrow.down.circle` en `muted` (Lucide `circle-arrow-down`) ;
     - `MakerBadge` 28 × 28 ;
     - VStack espacement 2, flexible : nom 13 medium `ink` ; détail
       « langues · précision » 12 regular `muted` (ex. « Français, anglais ·
       8 bits ») ; ligne de jauges (dictée) ;
     - colonne taille, largeur 80, à droite : taille 13 regular chiffres
       fixes **`ink`** (installé : place sur le disque ; sinon : à
       télécharger ; système : « — ») ; **pendant le téléchargement, une
       barre de progression native linéaire teintée `accent` la remplace**.
  2. **Actions** : HStack espacement 6, largeur 58, alignées à droite :
     - système, à télécharger : rien ;
     - téléchargement : `xmark.circle.fill` (Lucide `circle-x` rempli), aide
       `Cancel downloading %@` « Annuler le téléchargement de %@ » ;
     - échec : `arrow.clockwise` (Lucide `rotate-cw`), aide
       `Retry downloading %@` « Réessayer de télécharger %@ » ;
     - installé : `xmark` (Lucide `x`), aide `Delete %@` « Supprimer %@ » ;
     - en plus, si des fichiers d'un téléchargement incomplet restent : la
       croix `xmark` de suppression.
     Tous en `IconButton` (26 × 26, rayon 4).
- **Échec** : sous les colonnes, 12 regular rouge erreur, retrait gauche
  22 + 14 + 28 + 14 = 78 : `Download failed: %@` → « Échec du téléchargement : %@ ».
- Sous la dernière ligne : `ErrorText` de la table (13 regular rouge),
  padding h 20, haut 8. Puis padding bas 8 de la table.

### 8.2 Logos d'éditeurs (`MakerBadge`)

Images gabarit SVG fournies : `macos/Resources/Assets.xcassets/logo-*.imageset/logo-*.svg`
(apple, nvidia, openai, mistral, qwen, cohere) → **réutiliser ces SVG**.
Préfixes d'id : parakeet/canary/magpie/nemotron → NVIDIA ; whisper → OpenAI ;
voxtral → Mistral ; qwen → Qwen ; cohere → Cohere ; système → Apple. Sans
logo : initiale 13 semibold — « K » (Kokoro, hexgrad), « F » (Phonon,
Fermion Research), sinon la 1ʳᵉ lettre du nom.

### 8.3 États d'une ligne

| État | Rond | Taille | Action | Clic sur la zone de choix |
|---|---|---|---|---|
| système, utilisé | `largecircle.fill.circle` citron | « — » | — | désactivé |
| système, non utilisé | `circle` muted | « — » | — | utilise |
| non installé | `arrow.down.circle` muted | à télécharger | — (ou ✕ si fichiers restants) | télécharge, si aucun autre téléchargement ; sinon désactivé, aide `A download is in progress` « Un téléchargement est en cours » |
| téléchargement | `arrow.down.circle` | barre citron | ⊗ annuler | désactivé |
| échec | `arrow.down.circle` | taille | ↻ (+ ✕ si fichiers) | télécharge à nouveau |
| installé, non utilisé | `circle` | taille disque | ✕ | utilise |
| installé, utilisé | `largecircle.fill.circle` citron | taille disque | ✕ | désactivé |

- **Survol** : si la ligne se choisit ou se télécharge, fond `hover`
  (`#E9E9E9` / `#2C2C2C`) **rayon 4** sur toute la ligne (actions comprises),
  qui déborde de 8 à gauche et à droite du contenu (le texte reste aligné sur
  l'en-tête). Sinon pas de fond.
- **Appui** sur la zone de choix : opacité 0,7. Main au survol si active.
- **Désactivé** : le texte garde sa couleur (pas d'opacité réduite) ; en
  dictée, pendant un essai du micro, toute la table est désactivée (opacité
  système des contrôles désactivés — voir Points ambigus).
- Bulle d'aide du bouton : `Download %@ (%@)` « Télécharger %@ (%@) » quand un
  clic télécharge.
- VoiceOver : « nom, utilisé|non utilisé, [jauges], état, taille » (clés
  `in use` « utilisé », `in use (feminine)` « utilisée » pour la voix / la
  dictée de macOS, `not in use` « non utilisé », `on this Mac` « sur ce Mac »,
  `not installed, %@ to download` « non installé, %@ à télécharger »,
  `downloading %lld%%` « téléchargement %lld % », `download failed: %@`,
  `installed, %@` « installé, %@ », `incomplete download, %@ on disk`
  « téléchargement incomplet, %@ sur le disque »).

**Alerte de suppression** (système) : titre `Delete %@?` « Supprimer %@ ? » ;
message `%@ will be freed. You will need to download it again to use it.`
« %@ seront libérés. Il faudra le retélécharger pour l'utiliser. » + le texte de
repli si le modèle est utilisé ; boutons « Annuler » (par défaut, Retour et
Échap) et « Supprimer » (destructif).

### 8.4 Jauges (`ModelScoreLine`, modèles de dictée publiés seulement)

- Sous le détail, padding haut 2. Côte à côte (HStack espacement 14) si la
  place le permet, sinon l'une sous l'autre (VStack espacement 4).
- Jauge : HStack espacement 5, largeur fixe :
  - icône 10 pt semibold `accent`, cadre 12 : vitesse `bolt.fill` (Lucide
    `zap` rempli), justesse `scope` (Lucide `crosshair`) ;
  - barre 40 × 4 : capsule `muted` 25 %, partie remplie capsule `accent`
    (valeur/100 × 40) ;
  - pourcentage 12 regular chiffres fixes `muted`, largeur 38, à gauche :
    `%lld%%` → « 95 % » ;
  - justesse d'un modèle mesuré en anglais : étiquette « EN » 9 semibold
    `muted`, padding h 3, contour 1 pt `muted` 50 % rayon 3 (place de 22
    réservée même sans étiquette).
  - Largeurs : vitesse 100, justesse 127. Vitesse absente : place vide gardée.
- Bulles d'aide : vitesse `%lld× real time on a server GPU (H200, Open ASR leaderboard, 21 Oct 2026): %lld%% of the fastest. Not measured on a Mac` → « %lld× le temps réel sur un GPU de serveur (H200, classement Open ASR, 21 oct. 2026) : %lld % du plus rapide. Pas mesuré sur un Mac » ;
  justesse : « %@ % de mots faux sur FLEURS en français (classement Open ASR, 21 oct. 2026) », « … (article de Whisper, 2022 : absent du classement Open ASR) », ou « %@ % de mots faux, moyenne en anglais (classement Open ASR, 21 oct. 2026). Aucun chiffre publié en français ».
- VoiceOver : `Speed %lld%%` « Vitesse %lld % », `Accuracy %lld%%` « Justesse %lld % »,
  `Accuracy (English) %lld%%` « Justesse (anglais) %lld % ».
- Valeurs (justesse = 100 − WER arrondi ; vitesse = RTFx / 6132) : Parakeet v3
  95/100, Phonon-2 93 EN/32, Whisper tiny 59/—, Whisper small 85/—,
  Whisper large-v3-turbo 95/13, Canary 1b-v2 96/30, Voxtral Realtime 92/2,
  Parakeet v2 94 EN/98, Nemotron 3.5 Streaming 90/22, Qwen3-ASR 0.6B 93/12,
  Qwen3-ASR 1.7B 96/13, Cohere Transcribe 96/15.

Croquis d'une ligne (avec dimensions) :

```
 ←20→←8→┌──────────────────────────────────────────────────────────────┐←8→←20→
        │(◉)←14→┌──┐←14→ Parakeet v3              ←14→  640 Mo ←14→ [✕]│  survol #E9E9E9 r4
        │ 22    │◩ │28   Français, anglais · 8 bits      ← 80 →    ← 58 →│
        │       └──┘     ⚡━━━━ 100 %  ←14→ ◎━━━━ 95 %                    │
        └──────────────────────────────────────────────────────────────┘
          ↕ 3 + 8 … 8 + 3 ; hauteur min 64
```

---

## 9. Feuille « Bibliothèque des voix » (`VoiceLibrarySheet`)

- Ouverture : bouton « Parcourir les voix… » ; feuille modale SwiftUI
  (`.sheet`) attachée à la fenêtre des réglages (descend sous la barre de
  titre, animation système). Taille fixe **760 × 680**. Fond `page`. Police
  par défaut 13. Padding **28** sur les 4 côtés.
- Échap ferme sans rien changer (même depuis le texte à lire). À la
  fermeture : l'aperçu se tait, le modèle chargé pour lui est relâché.
- VStack espacement 0, dans l'ordre :
  1. **En-tête** — VStack espacement 4 : `Voice library` « Bibliothèque des voix »
     22 heavy `ink` ; `Listen to each voice on your text, then choose the one that will read.`
     « Écoutez chaque voix sur votre texte, puis choisissez celle qui lira. » 13 `muted`.
  2. **Filtres** (haut 16) — HStack espacement 14 :
     - champ `NotionField`, largeur min 180, invite `Search for a voice`
       « Rechercher une voix » (VoiceOver « Rechercher une voix par son nom »).
       Retour : passe le clavier à la liste. Recherche sans casse ni accents
       sur le nom.
     - 3 filtres, chacun HStack espacement 6 : libellé 12 medium `muted` +
       menu à sa taille :
       - `Model` « Modèle » : « Tous » (`All`) puis chaque modèle (le modèle
         qui lit d'abord) ;
       - `Accent` « Accent » : « Tous » puis les accents présents, triés
         (textes du moteur, ex. « française ») ;
       - `Gender` « Genre » : « Tous », `Woman` « Femme », `Man` « Homme ».
  3. **Liste** (haut 12, prend toute la hauteur restante) : `List` native,
     style `inset`, fond de défilement masqué, posée sur une carte `sidebar`
     rayon 16 et coupée à ce rayon ; sélection unique native (↑ ↓) ;
     Espace écoute la ligne choisie. Vide (après chargement) : texte centré
     `No voice matches these filters.` « Aucune voix ne correspond à ces filtres. »
     `muted` sur la même carte.
     Ordre : modèle qui lit d'abord, puis par modèle, voix recommandées
     d'abord, puis par nom.
     **Ligne** (`VoiceLibraryRow`) — HStack espacement 12, padding vertical 6 :
     - bouton secondaire carré : `play.fill` (Lucide `play`) ou, en lecture,
       `stop.fill` (Lucide `square` rempli), 11 pt, cadre 14 → bouton ≈ 46 ×
       32 ; aide « Écouter » / « Arrêter » ; VoiceOver `Listen to %@`
       « Écouter %@ » / `Stop %@` « Arrêter %@ » ;
     - VStack espacement 3 : HStack espacement 6 — nom 13 medium `ink`,
       étiquette bleue « Premium » / « Améliorée » (voix de macOS), étiquette
       verte `Recommended` « Recommandée » ; puis « modèle · accent · genre »
       12 `muted` (genre `woman` « femme », `man` « homme ») ;
     - ressort min 8 ;
     - voix qui lit : HStack espacement 4 — `checkmark` 12 semibold (Lucide
       `check`) + `In use (feminine)` « Utilisée » 12 medium, `ink`.
  4. **Ligne d'état** (haut 8) : 12 regular, rouge erreur si refus/échec,
     sinon `muted` ; une espace quand rien (la hauteur reste réservée).
     Textes : refus ou erreur du moteur, `Preparing the voice…` « Préparation
     de la voix… », `Preparing the preview…` « Synthèse de l'aperçu… »,
     `Listening…` « Écoute… ».
  5. **Texte et vitesse** (haut 12) — carte `sidebar` rayon 16 :
     - VStack espacement 6, padding h 16, v 12 :
       `Text to read` « Texte à lire » 13 medium `ink` ; éditeur multiligne
       13 regular, padding interne 6, hauteur 64, fond `control` rayon 10,
       prérempli « Bonjour, voici un aperçu de la voix sélectionnée, à cette
       vitesse. » (dans la langue de la voix) ; compteur 12 :
       `%lld characters` + `%@ (up to %lld)` → « 68 caractères sur 500 au plus »
       en `muted`, ou au-delà de 500, en rouge :
       `%lld characters: only the first %lld will be read` → « %1$lld caractères : seuls les %2$lld premiers seront lus ».
     - `SettingRow` (filet en haut, inset 20) : `Preview speed` « Vitesse de
       l'essai » ; `For previews only: reading keeps its own` « Pour l'écoute
       seulement : la lecture garde la sienne » ; curseur 180, 0,5 → 3, pas
       0,05 + `ValueText` « 1× ».
  6. **Pied** (haut 16) — HStack espacement 10 : `Selected voice: %@`
     « Choisie : %@ » 12 `muted` une ligne ; ressort ; bouton secondaire
     « Annuler » (Échap) ; bouton principal « Utiliser » (Retour, sauf si le
     clavier est dans la recherche ou le texte), désactivé sans voix choisie
     ou pendant l'action. VoiceOver `Use %@` « Utiliser %@ ».
     « Utiliser » : arrête l'aperçu, passe au modèle de la voix s'il le faut,
     écrit la voix, ferme ; en cas d'échec, l'erreur s'affiche dans la ligne
     d'état et la feuille reste.

```
┌──────────────────────────────── 760 ───────────────────────────────────┐
│←28→                                                                ←28→│
│ Bibliothèque des voix  (22 heavy)                                       │
│ Écoutez chaque voix sur votre texte, puis choisissez celle qui lira.    │
│                                                              ↕16        │
│ ┌ Rechercher une voix ──────┐ Modèle ┌Tous⌃⌄┐ Accent ┌Tous⌃⌄┐ Genre ┌Tous⌃⌄┐│
│ └──────── h30, r10 ─────────┘                                            │
│                                                              ↕12        │
│ ┌───────────────────────────────────────────────────────────────────┐   │
│ │ [▶]  Zoe (Premium)  (Premium)                       ✓ Utilisée    │   │
│ │      Voix de macOS · américaine · femme                           │   │
│ │ [▶]  Siwis  (Recommandée)                                         │   │  carte blanche r16
│ │      Kokoro · française · femme                                   │   │  (List inset)
│ │ …                                                                 │   │
│ └───────────────────────────────────────────────────────────────────┘   │
│ Écoute…  (12 muted)                                          ↕8         │
│ ┌───────────────────────────────────────────────────────────────────┐   │ ↕12
│ │←16→ Texte à lire                                                  │   │
│ │ ┌───────────────────────────────────────────────────────────────┐ │   │
│ │ │ Bonjour, voici un aperçu de la voix sélectionnée, à cette …   │ │   │ h64 r10
│ │ └───────────────────────────────────────────────────────────────┘ │   │
│ │ 68 caractères sur 500 au plus                                     │   │
│ │ ───────────────────────────────────────────────────────────────── │   │
│ │ Vitesse de l'essai                    ●━━━━○────────     1×       │   │
│ │ Pour l'écoute seulement : la lecture…                             │   │
│ └───────────────────────────────────────────────────────────────────┘   │
│                                                              ↕16        │
│ Choisie : Zoe (Premium)                      ┌ Annuler ┐ ┏ Utiliser ┓   │
│                                              └─────────┘ ┗━━━━━━━━━━┛   │
└─────────────────────────────────────────────────────────────── 680 ─────┘
```

---

## 10. Feuille « Bibliothèque des modèles » (`ModelLibrarySheet`, dictée)

Même gabarit que §9 : **760 × 680**, padding 28, fond `page`, Échap ferme.

1. **En-tête** : `Model library` « Bibliothèque des modèles » 22 heavy ;
   `All dictation models: download the ones you like, then choose the one that will write.`
   « Tous les modèles de dictée : téléchargez ceux qui vous intéressent, puis choisissez celui qui écrira. » 13 `muted`.
2. **Filtres** (haut 16) — HStack espacement 14 : champ largeur min **160**,
   invite `Search for a model` « Rechercher un modèle » ; filtres :
   - `Developer` « Éditeur » : « Tous », puis chaque éditeur présent (Apple,
     Cohere, Fermion Research, hexgrad, Mistral, NVIDIA, OpenAI, Qwen…) ;
   - `Language` « Langue » : `All languages` « Toutes », `French` « Français »,
     `English only` « Anglais seulement » ;
   - `Status` « État » : « Tous », `Installed` « Installés », `To download`
     « À télécharger ».
3. **Liste** (haut 12) : `List` inset sur carte blanche r16 ; vide :
   `No model matches these filters.` « Aucun modèle ne correspond à ces filtres. »
   Ordre : utilisé, puis présents (dictée de macOS comprise), puis par éditeur,
   puis par nom. Le modèle utilisé est choisi d'avance.
   **Ligne** (`ModelLibraryRow`) — HStack espacement 12, padding vertical 6 :
   - `MakerBadge` 28 ;
   - VStack espacement 3, flexible :
     - HStack espacement 6 : nom 13 medium `ink` ; si utilisé : HStack
       espacement 3 — `checkmark` 11 semibold + « Utilisé » / « Utilisée »
       (dictée de macOS) 12 medium, `ink` ;
     - détail « langues · précision » 12 `muted`, une ligne ;
     - jauges (§8.4) ;
     - résumé 12 `muted`, une ligne, tronqué en fin, bulle d'aide = résumé
       entier ;
     - échec : « Échec du téléchargement : %@ » 12 rouge, retour à la ligne.
   - taille 13 regular chiffres fixes `ink`, largeur 76, à droite ;
   - zone d'action, largeur **180**, alignée à gauche, HStack espacement 8 :
     | État | Contenu |
     |---|---|
     | système | « Sur ce Mac » (`On this Mac`) en `muted` |
     | non installé | bouton secondaire « Télécharger » (`Download`), désactivé si un autre téléchargement court (aide « Un téléchargement est en cours ») |
     | téléchargement | barre de progression native largeur 80 (teinte système) + bouton plat « Annuler » |
     | échec | bouton secondaire « Réessayer » |
     | installé | bouton plat « Supprimer… » (`Delete…`) |
     | + fichiers incomplets | « Supprimer… » en plus |
     Toute la zone est désactivée pendant un essai du micro.
4. **Ligne d'état** (haut 8) : 12 ; erreur en rouge, sinon pendant un essai
   l'avis « Un essai du micro est en cours : la table des modèles attend
   qu'il soit fini. » en `muted` ; sinon une espace.
5. **Pied** (haut 16) — HStack 10 : `Selected model: %@` « Choisi : %@ » 12
   `muted` ; ressort ; « Annuler » (secondaire, Échap) ; « Utiliser »
   (principal, Retour hors recherche), désactivé si le modèle choisi n'est pas
   là ou pendant un essai ; aide `Download it first` « Téléchargez-le
   d'abord » si non installé.
- Alerte de suppression : celle de §8.3, repli « La dictée passera à celle de macOS. »

```
┌──────────────────────────────── 760 ───────────────────────────────────┐
│ Bibliothèque des modèles                                                │
│ Tous les modèles de dictée : téléchargez ceux qui vous intéressent, …   │
│ ┌ Rechercher un modèle ┐ Éditeur ┌Tous⌃⌄┐ Langue ┌Toutes⌃⌄┐ État ┌Tous⌃⌄┐ │
│ ┌───────────────────────────────────────────────────────────────────┐   │
│ │ [◩] Parakeet v3  ✓ Utilisé                 640 Mo  [Supprimer…]    │   │
│ │     Français, anglais · 8 bits             ← 76 → ←──── 180 ────→  │   │
│ │     ⚡━━━━ 100 %   ◎━━━━ 95 %                                       │   │
│ │     Le meilleur en français, rapide…                               │   │
│ │ [] Dictée de macOS                          —     Sur ce Mac      │   │
│ │ [◎] Whisper small                          250 Mo  [Télécharger]   │   │
│ │ [K] …                                      1,1 Go  ▬▬▬▬░░ Annuler  │   │
│ └───────────────────────────────────────────────────────────────────┘   │
│ (ligne d'état)                                                          │
│ Choisi : Parakeet v3                         ┌ Annuler ┐ ┏ Utiliser ┓   │
└────────────────────────────────────────────────────────────── 680 ──────┘
```

---

## 11. Récapitulatif des icônes

| SF Symbol | Où | Taille / graisse | Couleur | Lucide |
|---|---|---|---|---|
| `speaker.wave.2` | barre latérale, Voix | 13 medium | muted / #141414 sur citron | `volume-2` |
| `textformat.size` | barre latérale, Affichage | 13 medium | idem | `a-large-small` |
| `mic` | barre latérale, Dictée | 13 medium | idem | `mic` |
| `command` | barre latérale, Raccourcis | 13 medium | idem | `command` |
| `hand.raised` | barre latérale, Autorisations | 13 medium | idem | `hand` |
| `power` | barre latérale, Démarrage | 13 medium | idem | `power` |
| `play.fill` | bouton « Écouter » | 10 regular | ink | `play` (rempli) |
| `play.fill` / `stop.fill` | ligne de la bibliothèque des voix | 11 regular | ink | `play` / `square` (remplis) |
| `largecircle.fill.circle` | rond « utilisé » | 13 regular | accent | `circle-dot` (SVG à dessiner pour l'exactitude : anneau + gros point) |
| `circle` | rond « non utilisé » | 13 regular | muted | `circle` |
| `arrow.down.circle` | rond « à télécharger » | 13 regular | muted | `circle-arrow-down` |
| `xmark` | supprimer (table) | 13 medium | muted → ink au survol | `x` |
| `xmark.circle.fill` | annuler le téléchargement (table) | 13 medium | muted → ink | `circle-x` rempli — SVG à dessiner |
| `xmark.circle.fill` | effacer un raccourci | 14 regular | muted | `circle-x` rempli — SVG à dessiner |
| `arrow.clockwise` | réessayer (table) | 13 medium | muted → ink | `rotate-cw` |
| `checkmark` | « Utilisé(e) » | 11–12 semibold | ink | `check` |
| `bolt.fill` | jauge de vitesse | 10 semibold | accent | `zap` (rempli) |
| `scope` | jauge de justesse | 10 semibold | accent | `crosshair` |
| `info.circle` | encadré VoiceOver | 14 regular | muted | `info` |
| logos d'éditeurs | `MakerBadge` | 16 × 16 | ink (gabarit) | réutiliser `logo-*.svg` |
| chevrons des menus, flèches du compteur, interrupteurs | natifs AppKit | — | système | `chevrons-up-down` / SVG à dessiner |

---

## 12. Animations et « Réduire les animations »

- Aucune animation explicite (`withAnimation`, transition) dans les réglages :
  survols, sélections, appuis et changements de section sont instantanés.
- Animations système seulement : apparition des feuilles, alertes, bascule
  des interrupteurs natifs, mouvement du curseur, barres de progression,
  défilement.
- Seule animation propre : le **niveau du micro** de l'essai (60 i/s, montée
  28/s, retombée 9/s). Avec « Réduire les animations », les barres sautent à
  leur valeur sans lissage (elles bougent quand même avec la voix).
- Pour GPUI : ne rien animer d'autre ; respecter « réduire les animations »
  pour les équivalents des animations système (feuille, interrupteur).

---

## 13. Inventaire

- **Fenêtre** : cadre, barre latérale (6 lignes), bandeau, bas du volet.
- **Sections** : 6 (Voix, Affichage, Dictée, Raccourcis, Autorisations, Démarrage).
- **Feuilles** : 2 (bibliothèque des voix, bibliothèque des modèles) + 2
  alertes (remplacer config.toml, supprimer un modèle).
- **Contrôles décrits** (types) : bouton de fermeture, ligne de barre latérale,
  bouton secondaire, bouton principal, bouton plat, bouton d'icône, menu
  local, curseur, compteur, interrupteur, champ de recherche, éditeur
  multiligne, enregistreur de raccourci + effacer, lien, étiquette, encadré,
  ligne de table de modèles (zone de choix + actions), barre de progression,
  jauge, niveau du micro, liste native à sélection, alerte.
  Instances : ≈ 48 (Voix 9, Affichage 4, Dictée 13, Raccourcis 4 + encadré,
  Autorisations 2, Démarrage 1, feuille des voix 10, feuille des modèles 11,
  bandeau 1, alertes 2).

---

## 14. Points ambigus (le code ne permet pas de trancher)

1. **Contrôles natifs AppKit** : dimensions et dessin exacts de
   `NSPopUpButton` (taille de contrôle par défaut, hauteur ≈ 20–24 pt selon
   macOS 15/26), de l'interrupteur `small` (≈ 32 × 18 ?), du curseur `small`
   (forme et taille du bouton), du `Stepper` (≈ 13 × 22), des barres de
   progression (≈ 4–6 pt de haut). Le code ne les fixe pas : c'est macOS qui
   les dessine (fond, bord, chevrons, couleur de la partie non remplie).
2. **Anneaux de focus** : seuls la barre latérale (1,5 pt `ink` 40 %) et
   l'enregistreur (2 pt citron, mais c'est l'état « enregistre », pas le
   focus) sont dessinés par le code. Les boutons Felt, l'enregistreur au
   repos, les champs `.plain` n'ont pas d'anneau propre ; les contrôles
   natifs ont l'anneau système (couleur d'accent de l'utilisateur, ≈ 3 pt).
   Que les boutons Felt reçoivent l'anneau système quand « navigation au
   clavier » est activée dépend de macOS.
3. **Champ de recherche `.plain`** : l'affichage d'un anneau de focus et la
   couleur de l'invite (placeholder) ne sont pas fixés par le code.
4. **Interrupteur « Texte libre »** de l'essai du micro : `notionSwitch()`
   masque son libellé ; à l'écran, l'interrupteur apparaît seul, sans le mot
   « Texte libre ». Il n'est pas dit si c'est voulu.
5. **Bouton secondaire sur fond `page`** (pied des feuilles, bandeau) : en
   clair, `control` (#F2F2F2) = `page` (#F2F2F2) ; « Annuler » n'a donc
   aucun fond visible avant le survol. Fidèle au code, mais peut-être pas
   voulu.
6. **Couleur de sélection des listes des feuilles** (`List` `.inset`) :
   fond, rayon et retraits de la ligne choisie sont ceux de macOS (accent de
   l'utilisateur, bleu par défaut, gris si la liste n'a pas le focus) ; le
   code ne dit pas si les textes à couleur fixe (`ink`, `muted`) passent en
   blanc sur la sélection.
7. **Teinte des barres de progression** : citron dans la table des modèles,
   mais teinte système (bleu accent) dans la ligne d'état de la voix et dans
   la bibliothèque des modèles : incohérence possible.
8. **Lien « Ajouter des voix dans Réglages Système… »** : couleur de lien
   système (accent), pas un jeton Felt.
9. **Texte du bandeau « config illisible »** : couleur de texte système par
   défaut (`labelColor`), pas `Palette.ink` (proches : #000000 d'opacité ≈
   0,85 contre #141414).
10. **VoiceStatusLine vide** : si la voix va bien, la vue est vide ; il est
    probable que son padding vertical de 10 ne réserve aucune hauteur, mais
    le code ne le garantit pas visiblement.
11. **Coins et position du bouton de fermeture** : non fixés (macOS 26 a des
    coins de fenêtre plus ronds que macOS 15). La marge haute de 44 de la
    barre latérale suppose la position standard.
12. **Hauteur de ligne exacte** des textes SF Pro (13 pt ≈ 16 pt de ligne,
    12 pt ≈ 15) : dépend du moteur de texte ; les hauteurs de lignes données
    (56 min, ≈ 63 avec description, 64 min pour la table) en découlent.
13. **Contraste élevé** : aucune variante Felt ; les contrôles natifs se
    durcissent seuls. À décider pour GPUI s'il faut imiter ces bords.
14. **Option « SettingsGroup » à titre visible** : jamais utilisée dans la
    fenêtre (tous les titres de groupe sont masqués), mais le code la garde
    (titre 14 semibold, haut 28, bas 10).
15. **Phrases de l'essai du micro** (`TrialSentences`) : le texte exact vient
    de `Dictation/MicTrial.swift` / du moteur et change à chaque essai ; non
    recopié ici.
16. **Libellés des voix, accents, résumés et précisions des modèles** : donnés
    par le moteur Rust (`VoiceModel`, `LibraryVoice`), pas par
    `Localizable.xcstrings`.
