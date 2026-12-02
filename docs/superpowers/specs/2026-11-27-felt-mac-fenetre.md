# L'app Mac au style Felt : la fenêtre, la lecture, le menu, la dictée

Date : 27 novembre 2026. Cahier des charges pour refaire l'app GPUI (`app/src`)
à l'identique de l'app Mac livrée. **Source unique : le code Swift** de
`macos/Sources` (branche `feat/moteurs-modeles`, commit `f98d6d8`). Les
références `fichier:ligne` sont relatives à `macos/Sources/`.

Hors périmètre : la fenêtre des réglages (décrite à part) et le mode mini
(`Panel/MiniPlayerView.swift`, fenêtre fixe de 340 × 128 pt,
`Panel/WindowPlacements.swift:26`). Le mini existe et partage la fenêtre du
lecteur : il est seulement signalé ici.

Conventions :

- Toutes les tailles sont en points (pt) macOS.
- « Couleur sur fond » : quand le code pose une couleur avec une opacité, la
  valeur composée est donnée **à titre indicatif** (calcul sRGB simple,
  arrondi) ; c'est l'opacité qui fait foi.
- Les textes affichés sont donnés en français, suivis de leur clé
  (anglaise) dans `macos/Resources/Localizable.xcstrings`.
- Police de l'interface : **SF Pro** (police système, `Font.system`). Les
  textes de lecture utilisent l'une des trois polices embarquées
  (`Style/ReadingFont.swift`).

---

## 0. Sommaire

1. Les jetons de couleur (Theme du lecteur, Palette de l'interface, erreur)
2. La typographie
3. Les composants communs (`Style/Kit.swift`, boutons de barre)
4. La fenêtre du lecteur (cadre, tailles, placement, niveaux)
5. Le lecteur : arbre complet et croquis
6. L'en-tête (titre, recherche, boutons)
7. La zone de texte : la vue de lecture (bande, pastille, déjà-lu, suivi)
8. Le sommaire (barre latérale)
9. L'éditeur (mode édition)
10. La barre de lecture (transport, progression, temps, vitesse, volume, sortie, mini)
11. Les lignes d'état (message, modèle, voix)
12. Les états : vide, chargement, erreur, voix pas prête, recherche
13. L'aide (surimpression des raccourcis)
14. Le clavier du lecteur
15. Le menu de la barre des menus
16. La fenêtre « Il manque des autorisations »
17. La fenêtre de dictée (pilule)
18. Le panneau « Ouvrir un fichier »
19. Les icônes : table SF Symbols → Lucide
20. Les animations : table récapitulative
21. Points ambigus

---

## 1. Les jetons de couleur

Il y a **deux systèmes de couleurs** qui ne se mélangent pas :

- `Theme` (`Style/Theme.swift`) : les couleurs **du lecteur** (fenêtre
  principale, aide, dictée). Trois thèmes : `paper` (clair), `night`
  (sombre), `contrast` (contraste élevé). Choisi par
  `Theme.resolve(dark:increaseContrast:)` (`Style/Theme.swift:92-95`) :
  « Augmenter le contraste » de macOS l'emporte sur l'apparence ; sinon
  sombre → `night`, clair → `paper`. Suivi en direct
  (`Panel/PanelContent.swift:8,42-45`).
- `Palette` (`Style/Kit.swift:23-46`) : les couleurs **de l'interface**
  (boutons `Notion*`, champ de recherche, fenêtre des autorisations,
  réglages). Adaptatives clair / sombre seulement : **pas de variante
  contraste élevé**.

### 1.1 Theme (lecteur)

| Jeton | Rôle | `paper` (clair) | `night` (sombre) | `contrast` | Réf. |
|---|---|---|---|---|---|
| `background` | Fond de la fenêtre, de l'aide, de la pilule de dictée | `#FFFFFF` | `#161616` | `#000000` | Theme.swift:55,63,71 |
| `text` | Texte lu, titres, texte des boutons sélectionnés | `#1A1A1A` | `#E6E6E6` | `#FFFFFF` | idem |
| `past` | Texte déjà lu ; logo du titre et de l'invitation | `#9A9A9A` | `#7A7A7A` | `#B0B0B0` | :56,64,71 |
| `wordFill` | Teinte de la bande de lecture | `#C6F36B` (lime) | `#FFFFFF` | `#FFE600` | :56,64,72 |
| `bandAlpha` | Opacité de la bande | 0,22 | 0,06 | 0,20 | idem |
| `pill` | Teinte de la pastille du mot lu | `#C6F36B` | `#C6F36B` | `#FFE600` | :57,65,73 |
| `pillAlpha` | Opacité de la pastille | 0,45 | 0,20 | 0,35 | idem |
| `wipeAlpha` | Opacité du remplissage « dit » dans la pastille | 0,55 | 0,30 | 0 (remplissage masqué) | idem |
| `wordText` | Encre du mot lu | `#0A0A0A` | `#FFFFFF` | `#FFFFFF` | :58,66,73 |
| `line` | Part lue de la progression, curseur du volume, soulignement des liens | `#141414` | `#C6F36B` | `#FFE600` | :58,66,74 |
| `onLine` | Ce qui s'écrit sur `line` (disque de lecture du mini) | `#FFFFFF` | `#141414` | `#000000` | :59,67,74 |
| `chrome` | Texte et icônes des contrôles | `#4A4A4A` | `#B5B5B5` | `#FFFFFF` | :59,67,74 |
| `border` | Filet du cadre, filet sous l'en-tête, bord de l'aide | `#EBEBEB` | `#2A2A2A` | `#FFFFFF` | :60,68,74 |
| `surface` | Fond de la barre de lecture et du sommaire | `#F3F3F3` | `#222222` | `#000000` | :60,68,75 |

Le vert citron de l'app : `Theme.lime = #C6F36B` (`Theme.swift:52`).

Composés utiles (indicatifs) :

| Usage | Formule | paper | night | contrast |
|---|---|---|---|---|
| Bande seule sur le fond | `wordFill @ bandAlpha` sur `background` | ≈ `#F3FCDE` | ≈ `#242424` | ≈ `#332E00` |
| Pastille sur la bande | `pill @ pillAlpha` sur la bande | ≈ `#DEF8AA` | ≈ `#444D32` | ≈ `#7A6E00` |
| Pastille sans bande (règle coupée) | `pill @ pillAlpha` sur `background` | ≈ `#E5FABC` | ≈ `#394227` | ≈ `#595000` |
| Part dite dans la pastille | `pill @ wipeAlpha` sur la pastille | ≈ `#D1F588` | ≈ `#6B7F43` | (rien) |
| Rail de progression / volume | `text @ 0,12` sur `surface` | ≈ `#D9D9D9` | ≈ `#3A3A3A` | ≈ `#1F1F1F` |
| Survol bouton de barre, sur `surface` | `text @ 0,08` | ≈ `#E2E2E2` | ≈ `#323232` | ≈ `#141414` |
| Survol bouton de barre, sur `background` (en-tête) | `text @ 0,08` | ≈ `#EDEDED` | ≈ `#272727` | ≈ `#141414` |
| Appui bouton de barre, sur `surface` | `text @ 0,14` | ≈ `#D5D5D5` | ≈ `#3D3D3D` | ≈ `#242424` |
| Appui bouton de barre, sur `background` | `text @ 0,14` | ≈ `#DFDFDF` | ≈ `#333333` | ≈ `#242424` |
| Fond de l'éditeur | `text @ 0,05` sur `background` | ≈ `#F3F3F3` | ≈ `#202020` | ≈ `#0D0D0D` |
| Fond d'une touche (Keycap) dans l'aide | `text @ 0,07` sur `background` | ≈ `#EFEFEF` | ≈ `#252525` | ≈ `#121212` |

### 1.2 Palette (interface)

`Style/Kit.swift:23-46`. Adaptatif via `NSColor.adaptive(light:dark:)`
(`Kit.swift:13-18`) : suit l'apparence Aqua / Dark Aqua.

| Jeton | Rôle | Clair | Sombre | Réf. |
|---|---|---|---|---|
| `page` | Fond des fenêtres (autorisations, réglages) | `#F2F2F2` | `#0E0E0E` | Kit.swift:24 |
| `sidebar` | Fond des cartes | `#FFFFFF` | `#1C1C1C` | :26 |
| `ink` | Texte courant | `#141414` | `#EDEDED` | :28 |
| `muted` | Descriptions, légendes | `#666666` | `#A0A0A0` | :30 |
| `faint` | Icônes seulement | `#8F8F8F` | `#7A7A7A` | :32 |
| `divider` | Filet de 1 pt | `#EDEDED` | `#2A2A2A` | :33 |
| `hover` | Survol d'un bouton secondaire / simple | `#E9E9E9` | `#2C2C2C` | :34 |
| `selected` | Appui d'un bouton secondaire / simple | `#E0E0E0` | `#343434` | :35 |
| `callout` | Fond d'un encadré | `#FFFFFF` | `#1C1C1C` | :37 |
| `control` | Fond plein d'un champ, d'un bouton secondaire | `#F2F2F2` | `#2A2A2A` | :39 |
| `accent` | Vert citron : interrupteurs, curseurs | `#A6E35A` | `#C6F36B` | :41 |
| `primary` | Action principale (fond) | `#141414` | `#F2F2F2` | :43 |
| `primaryPressed` | Action principale appuyée | `#3A3A3A` | `#C8C8C8` | :44 |
| `onPrimary` | Texte sur l'action principale | `#FFFFFF` | `#141414` | :45 |

### 1.3 Erreur

`ErrorStyle.color` (`Settings/ErrorText.swift:39-47`) : clair `#A8140C`,
sombre `#FFA8A3`. Utilisé par le nom du modèle en repli (lecteur et dictée),
le bouton `danger`.

### 1.4 Étiquettes (`Tag`)

`Kit.swift:233-239` :

| Teinte | Fond clair | Texte clair | Fond sombre | Texte sombre |
|---|---|---|---|---|
| `gray` | `#EAE4DA` | `#2E2A25` | `#3A3632` | `#E9E4DC` |
| `blue` | `#E6E0FA` | `#3A2C7A` | `#2E2650` | `#DCD3FF` |
| `green` | `#C6F36B` | `#141414` | `#C6F36B` | `#141414` |

---

## 2. La typographie

### 2.1 Interface

`Typo` (`Kit.swift:50-57`) — SF Pro :

| Jeton | Taille | Graisse |
|---|---|---|
| `pageTitle` | 26 | heavy (800) |
| `sectionTitle` | 14 | semibold (600) |
| `rowTitle` | 13 | medium (500) |
| `body` | 13 | regular (400) |
| `detail` | 12 | regular |
| `caption` | 12 | medium |

Tailles utilisées directement par le lecteur (toutes SF Pro) :

| Élément | Taille | Graisse | Particularités | Réf. |
|---|---|---|---|---|
| En-tête (défaut de la rangée) | 13 | regular | — | ReaderView.swift:166 |
| Titre courant (fil d'Ariane) | 13 | semibold | 1 ligne, coupe au milieu | ReaderView.swift:119-122 |
| Barre (défaut) | 13 | regular | — | ReaderView.swift:239 |
| Temps « 0:12 / ~2:56 » | 13 | medium | chiffres tabulaires | ReaderView.swift:225-230 |
| Vitesse « 1× » | 13 | medium | chiffres tabulaires | BarControls.swift:191-193 |
| Pourcentage du volume | 13 | medium | chiffres tabulaires | BarControls.swift:290-293 |
| Ligne de message | 13 | regular | 1 ligne, coupe à la fin | ReaderView.swift:69 |
| Ligne du modèle | 11 | regular (semibold en repli) | 1 ligne, coupe au milieu | VoiceStatus.swift:102 |
| Ligne de la voix | 12 | regular | 2 lignes max | VoiceStatus.swift:57,67 |
| Invitation | 13 | regular | centrée | ReaderView.swift:85-86 |
| Sommaire : titre | 12 | semibold | — | Sidebar.swift:16 |
| Sommaire : entrées | 13 | regular | 1 ligne | Sidebar.swift:23-25 |
| Aide : titre | 14 | semibold | — | PanelContent.swift:109 |
| Aide : descriptions | 13 | regular | — | PanelContent.swift:138 |
| Aide : pied | 12 | regular | — | PanelContent.swift:120 |
| Touche (Keycap) | 12 | medium | **SF Pro Rounded** | Kit.swift:250 |
| Boutons Notion | 13 | semibold (primaire) / medium | 1 ligne, jamais coupé | Kit.swift:318-321 |
| Champ de recherche | 13 | regular | — | Kit.swift:360 |

Aucune chasse (`tracking`/`kerning`) n'est posée nulle part dans ces écrans :
la chasse est celle par défaut de SF Pro.

### 2.2 Texte de lecture

`Style/ReadingFont.swift`, `Reading/DocumentLayout.swift`,
`Panel/ReadingDisplay.swift` :

- Familles embarquées (`macos/Resources/Fonts/`) : **Literata** (défaut,
  variable `opsz,wght` + italique), **Atkinson Hyperlegible** (4 fichiers),
  **OpenDyslexic** (4 fichiers). `ReadingFont.swift:5-16`.
- Graisse : `NSFontManager` poids 5 (regular) ou 9 (bold)
  (`ReadingFont.swift:24-26`). Repli : police système regular / semibold.
- Taille : réglage `readingSize`, **22 pt par défaut**, bornée 14…40
  (`ReadingDisplay.swift:7,15`).
- Interligne : `lineHeightMultiple = 1,35 + 0,25 × lineSpacing`
  (`DocumentLayout.swift:176`) ; `lineSpacing` vaut **1 par défaut**
  (`ReadingDisplay.swift:8`) → multiple **1,60**. (Valeur 0 → 1,35 ; 2 →
  1,85 ; etc.)
- Espace après paragraphe : `0,6 × taille` (`DocumentLayout.swift:177`) → 13,2 pt à 22 pt.
- Titres : gras, taille × **1,6** (niveau 1), **1,35** (niveau 2), **1,15**
  (niveau 3 et plus) ; espace avant `0,8 × taille` (`DocumentLayout.swift:149-153,179-180`).
- Listes : préfixe `« • »` ou `« 1. »` (`DocumentLayout.swift:165-170`) ;
  retrait `headIndent = taille × 1,2 × (profondeur + 1)`, première ligne
  `headIndent − taille × 0,9` (`:181-184`).
- Citations : retrait `taille × 1,2` sur toutes les lignes, **même couleur**
  que le texte (pas de teinte, pas de filet) (`:158-163,185-187`).
- Code et tableaux : police **SF Mono** (`monospacedSystemFont`) à
  `0,85 × taille`, regular, lignes telles quelles (`:43,57-66`). Le code en
  ligne (mot `code`) aussi.
- Gras / italique par mot ; liens soulignés d'un trait simple couleur
  `theme.line` ; barré simple (`:80-91`).
- Couleur de toute la prose : `theme.text` (`:161-163`).

---

## 3. Les composants communs

### 3.1 `BarButtonStyle` — tous les boutons de barre et d'en-tête

`Panel/PlayerBar.swift:64-124`.

Mesures (`BarButtonMetrics`, `PlayerBar.swift:64-77`) :

| Mesure | Valeur |
|---|---|
| `target` (cible minimale) | 32 × 32 |
| `glyph` (icône) | 16 pt |
| `secondaryGlyph` (mini) | 14 pt |
| `secondaryBox` (mini) | 20 × 20 |
| `disc` (disque de lecture, mini seulement) | 36 × 36 |
| `discGlyph` | 18 pt |

Corps (`PlayerBar.swift:94-123`) :

- Cadre : `minWidth/minHeight = 32` (36 pour le disque). Toute la surface
  est cliquable (`contentShape(Rectangle())`).
- Fond : `RoundedRectangle(cornerRadius: 10)` rempli de `theme.text` à
  l'opacité **0** au repos, **0,08** au survol ou sélectionné, **0,14** à
  l'appui. Pas de bordure, pas d'ombre.
- Couleur de l'icône / du texte : héritée (`theme.chrome`, posée par la
  rangée) ; **`theme.text` si sélectionné** ; `theme.onLine` pour le disque.
- Disque (mini seulement) : cercle `theme.line`, opacité 1 / 0,85 survol /
  0,7 appui.
- Désactivé : opacité **0,4** sur tout le bouton, pas de fond de survol
  (`showsHover`, :76).
- Curseur : main (`pointingHandCursor`, `Kit.swift:263-288`), sauf désactivé.
- Pas d'animation de survol (changement instantané).
- Focus : tous les boutons de barre sont `.focusable(false)` (les touches
  restent à la fenêtre) **sauf** le bouton Lecture de la barre du lecteur
  (`PlayerBar.swift:60`) — voir points ambigus.

### 3.2 `BarIconButton`

`Panel/BarControls.swift:67-86`. Un `Image(systemName:)` à 16 pt
(`barGlyph(secondary: false)`, :94-102) dans un `BarButtonStyle`. Infobulle
(`.help`), libellé VoiceOver, identifiant. Variante `secondary` (mini) :
14 pt dans un cadre 20 × 20, couleur `.secondary`.

### 3.3 `HeaderButton`

`Panel/BarControls.swift:106-133`. Un `Label(titre, systemImage:)` :

- Large : `labelStyle(.titleAndIcon)` + `padding(.horizontal, 8)` →
  icône 13 pt (héritée de la police 13 de la rangée), espace système entre
  icône et texte, texte 13 regular. Hauteur 32 (cible minimale).
- Compact : `labelStyle(.iconOnly)` → icône seule, 32 × 32.
- `BarButtonStyle(selected:)` : fond `text @ 0,08` permanent et encre
  `theme.text` quand le volet est ouvert. Trait VoiceOver « sélectionné ».

### 3.4 `NotionButtonStyle` (boutons de l'interface)

`Style/Kit.swift:293-351`. Utilisé par : « Annuler » / « Terminé » de
l'éditeur, « Réessayer » de la voix, « Autoriser » / « Plus tard » /
« Continuer » des autorisations, « Autoriser » de la dictée.

- Texte 13 pt, **semibold** (primaire) ou **medium** (autres), 1 ligne,
  jamais coupé (`fixedSize`).
- Marges : 16 à gauche et à droite, 6 en haut et en bas ; hauteur min **32**.
- Forme : `RoundedRectangle(cornerRadius: 10)`, sans bordure.
- Couleurs :

| Sorte | Repos | Survol | Appui | Texte |
|---|---|---|---|---|
| `primary` | `primary` (#141414 / #F2F2F2) | même fond à opacité 0,88 | `primaryPressed` (#3A3A3A / #C8C8C8) | `onPrimary` (#FFFFFF / #141414) |
| `secondary` | `control` (#F2F2F2 / #2A2A2A) | `hover` (#E9E9E9 / #2C2C2C) | `selected` (#E0E0E0 / #343434) | `ink` |
| `danger` | comme `secondary` | idem | idem | `ErrorStyle` (#A8140C / #FFA8A3) |
| `plain` | transparent | `hover` | `selected` | `ink` |

- Désactivé : opacité **0,45**, pas de survol, pas de main.
- Curseur main au survol.

### 3.5 `NotionFieldStyle` (champ de recherche)

`Kit.swift:356-369` : texte 13 regular, marge horizontale 10, hauteur **30**,
fond `RoundedRectangle(10)` `Palette.control` (#F2F2F2 / #2A2A2A), sans
filet. Anneau de focus : celui du système (voir points ambigus).

### 3.6 `Keycap`

`Kit.swift:243-256` : texte 12 medium **arrondi** (SF Pro Rounded), marge
horizontale 5, cadre min 20 × 20, fond `RoundedRectangle(4)`. Couleurs par
défaut `Palette.muted` sur `primary @ 0,07` ; dans le lecteur, passées en
paramètre (voir aide et éditeur).

### 3.7 `Tag`

`Kit.swift:218-240` : texte 12 medium (`Typo.caption`), marge horizontale
8, hauteur 20, capsule pleine. Couleurs § 1.4.

### 3.8 `SettingsGroup`, `SettingRow`, `Rule`, `Callout`, `ValueText`

Utilisés ici par la fenêtre des autorisations seulement (voir § 16).

- `SettingsGroup` (`Kit.swift:104-131`) : titre 14 semibold `ink`, marge
  gauche 2, haut 28, bas 10 ; **ou**, titre masqué
  (`settingsGroupTitleHidden`), un vide de 20 pt. Puis une carte
  `RoundedRectangle(16)` `Palette.sidebar`, lignes empilées sans espace,
  rognée au rayon 16, le filet de la première ligne caché (`padding(.top, -1)`).
- `SettingRow` (`Kit.swift:140-169`) : `HStack(alignment: .center, spacing: 20)`
  [ `VStack(leading, spacing 4)` titre 13 medium `ink` + détail 12 `muted`
  (largeur min 160, priorité 1) ; `Spacer(minLength: 12)` ; contrôle ].
  Marges 14 haut/bas, 20 gauche/droite (`Space.inset`), hauteur min **56**
  (`Space.row`). Filet `Rule` en haut, en retrait de 20 de chaque côté.
- `Rule` (`Kit.swift:172-176`) : rectangle 1 pt `Palette.divider`.
- `Callout` (`Kit.swift:180-209`) et `ValueText` (`:385-402`) : non utilisés
  par les écrans de ce périmètre.

### 3.9 `PanelSurface`

`Panel/ReaderView.swift:250-265` : `RoundedRectangle(radius)` (16 par
défaut) rempli de `theme.surface`, **sans filet**, sauf en `contrast` :
filet 1 pt `theme.border` (blanc). Fond de la barre (rayon 22) et du sommaire
(rayon 16).

### 3.10 `LogoMark`

`Kit.swift:409-496`. Le logo, dessiné en vectoriel sur une grille 64 × 64
(tête de profil à main levée + un réseau de nœuds). **SVG à dessiner** à
partir des tracés exacts de `LogoShape` (`Kit.swift:451-496`) :

- `furrow` : chemin de Bézier `M23,55 C22,49 17,44 16.5,36 C15.5,22 24,12.5 34,12.5 C42,12.5 46,18.5 45.5,26 C45.3,27.8 44.3,28.8 44.8,30.5 C46,33 49.5,35 49.8,36.3 C50,37.3 48,37.8 46.8,38 C47.8,39 47.8,40 46.6,40.8 C47.6,41.5 47.4,42.6 46.4,43.3 C46,44 46.6,45.2 46.6,46 C46.4,48 43,48.6 40,48.4 C38.6,50.5 39,53 39.8,55.5`, trait rond (cap et jointure).
- Épaisseurs : trait 3,2 (grand) / 4,6 (petit, sous 32 pt) ; branches 1,5 / 2,4.
- Nœuds (x, y, r) — grand : (30,27,3.8) centre, (22.5,21,2), (23.5,33.5,1.8), (36,18.5,2), (33,35,1.7), (52,21.5,2.1) ; petit : (30,27,5), (22.5,20,2.8), (52,21.5,3).
- Branches : segments du centre vers chaque autre nœud.
- Liseré : branches et nœuds découpés dans le trait (mode `clear`), branche + 3,2 et nœuds + 1,6 de rayon, puis repeints par-dessus.
- Une seule encre (la couleur de premier plan).

Usages : en-tête 16 × 16 petit, `theme.past` ; invitation 28 × 28 grand,
`theme.past` ; autorisations 30 × 30 grand, couleur de premier plan par
défaut (`ink` système) ; barre des menus 18 × 18 petit, image modèle
(`templateImage`, `Kit.swift:437-447`).

### 3.11 Curseur main

`PointingHandCursor` (`Kit.swift:263-288`) : la main au survol de tout ce
qui se clique (boutons, menus, lignes du sommaire, progression, curseur du
volume), jamais sur un contrôle désactivé.

---

## 4. La fenêtre du lecteur

### 4.1 Forme du cadre

`ReadingPanel` (`Panel/ReadingPanel.swift:26-54`), un `NSPanel` :

- `styleMask` : `nonactivatingPanel`, `titled`, `closable`,
  `miniaturizable`, `fullSizeContentView`, `resizable` (:29).
- **Barre de titre invisible** : `titleVisibility = .hidden`,
  `titlebarAppearsTransparent = true` (:35-36) ; le titre « Dysflow » ne
  sert qu'à VoiceOver (:34).
- **Pas de feux tricolores** : fermer, réduire, agrandir masqués (:47-49).
  La fermeture et la réduction passent par les boutons de l'en-tête.
- Fond de fenêtre transparent (`backgroundColor = .clear`,
  `isOpaque = false`) ; **ombre système** (`hasShadow = true`) (:41-43).
- Déplaçable en tirant n'importe où sur le fond (`isMovableByWindowBackground`, :37).
- Flottante : `level = .floating`, `isFloatingPanel`, sur tous les bureaux
  et au-dessus des apps plein écran (`collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`, :31-32,40).
  Passe au niveau normal tant que la fenêtre des réglages est ouverte
  (`PanelLevel`, `ReadingPanel.swift:12-22`, `PanelController.swift:255-259`).
- N'active pas l'app : l'app au premier plan le reste
  (`nonactivatingPanel`) ; la fenêtre prend tout de même le clavier
  (`canBecomeKey`, :52).
- Ne se masque pas quand l'app passe en arrière-plan (`hidesOnDeactivate = false`).

Le dessin du cadre est fait par le contenu SwiftUI
(`Panel/PanelContent.swift:26-31`) :

- `RoundedRectangle(cornerRadius: 20)` rempli de `theme.background`,
- bordé d'un filet **1 pt** `theme.border` (à l'intérieur, `strokeBorder`),
- le contenu ignore la zone sûre de la barre de titre (`ignoresSafeArea`, :35).

### 4.2 Tailles et placement

`Panel/WindowPlacements.swift:50-73`, `Panel/PanelPlacement.swift` :

- **Taille minimale** : 420 × 260 (`ReaderPlacement.minimumSize`, :51).
- **Taille par défaut** : largeur `min(760, 60 % de l'écran)`, hauteur
  `min(560, 60 % de l'écran)`, arrondies à l'entier inférieur
  (`defaultFrame`, :55-60). `PanelGeometry.maximumWidth = 760`
  (`ReadingPanel.swift:5`) — c'est seulement la largeur par défaut, pas un
  maximum de redimensionnement.
- **Position par défaut** : centrée horizontalement sur l'écran principal
  (celui de la barre des menus), le **haut à 20 % de la hauteur** de la zone
  visible depuis le haut.
- Le cadre (position et taille) est retenu d'un lancement à l'autre, après
  0,3 s de calme (`PanelPlacement.swift:20,108-119`), et ramené entier sur
  l'écran qui en montre le plus (`:64-72`).
- Taille de création de la fenêtre avant placement : 720 × 200
  (`ReadingPanel.swift:28`) — jamais vue.
- Redimensionnable dans le lecteur, pas dans le mini
  (`PanelPlacement.swift:47-55`).
- Passage lecteur ↔ mini : le cadre **glisse** vers sa nouvelle place
  (`setFrame(…, animate: true)`, animation système), **sauf « Réduire les
  animations »** : posé d'un coup (`PanelPlacement.swift:59-70`). La
  première apparition n'est pas animée (`PanelController.swift:174`).

### 4.3 Formes et transitions

`Panel/DisplayMode.swift` : une seule fenêtre, deux formes (`reader`,
`mini`) et `hidden`.

| Évènement | Effet | Réf. |
|---|---|---|
| ⌃⌥Espace, ⌘V, fichier ouvert, « Afficher le lecteur » | la dernière forme visible | DisplayMode.swift:26-28,59-60 |
| ⌃⌥S | dernière forme, ou masqué | :29-30,61-63 |
| ⌘M, bouton « Passer en mini » | lecteur ↔ mini | :31-32,64-69 |
| ⌘W, Échap (en dernier), bouton ✕ | masqué ; **le lecteur se vide** | :33-34, PanelController.swift:144-149 |
| Bouton « Réduire dans le Dock » | la fenêtre part dans le Dock, la lecture continue | PanelController.swift:133-138 |
| Lancement manuel / réouverture (Dock, Finder) | lecteur vide en grand, ou la dernière forme s'il y a un document | App/LaunchKind.swift:36-45 |
| Lancement à l'ouverture de session | rien | idem |

Masquer met la lecture en pause et ferme la recherche et l'aide
(`PanelController.swift:191-205`).

---

## 5. Le lecteur : arbre complet

### 5.1 Arbre

`Panel/PanelContent.swift:23-74` puis `Panel/ReaderView.swift:5-45` :

```
PanelContent
└ fond : RoundedRectangle(20) theme.background + filet 1 pt theme.border
└ ReaderView  — padding gauche/droite 22 (PanelGeometry.horizontalPadding), haut 18, bas 10
  VStack(alignment: .leading, spacing: 12)
  ├ ReaderHeader                                   (§ 6) — hauteur 32
  ├ Rectangle 1 pt, theme.border                   (filet pleine largeur du contenu)
  ├ HStack(alignment: .top, spacing: 20)           (zone flexible)
  │ ├ [si sommaire ouvert] Sidebar, 220 de large   (§ 8)
  │ └ [si édition] TextEditingView                 (§ 9)
  │   [sinon]      ReadingView (NSScrollView)      (§ 7)
  │                + en surimpression, sans document : ReaderInvitation (§ 12.1)
  └ VStack(alignment: .leading, spacing: 6)
    ├ [sauf en édition] ReaderBar                  (§ 10) — hauteur 44
    ├ ReaderStatusLine   padding h 4               (§ 11.1) — hauteur fixe 16
    ├ ModelLine          padding h 4               (§ 11.2) — ~13–14
    └ VoiceStatusLine    padding h 4               (§ 11.3) — seulement si la voix n'est pas prête
└ surimpression : [si aide] HelpOverlay, centrée   (§ 13)
```

La **ligne de message** réserve toujours sa hauteur (16) : un message qui
vient ou part ne fait bouger ni le texte ni la barre
(`ReaderView.swift:47-73`). La **ligne du modèle est toujours affichée**.
La ligne de la voix n'existe que si la voix n'est pas prête (elle pousse
alors le texte vers le haut).

### 5.2 Hauteurs (fenêtre par défaut 760 × 560)

| Bloc | Hauteur |
|---|---|
| marge haute | 18 |
| en-tête | 32 |
| espace | 12 |
| filet | 1 |
| espace | 12 |
| zone de texte | reste ≈ 560 − 18 − 32 − 12 − 1 − 12 − 12 − 44 − 6 − 16 − 6 − 13 − 10 ≈ **378** |
| espace | 12 |
| barre | 44 (32 + 2 × 6) |
| espace | 6 |
| message | 16 |
| espace | 6 |
| modèle | ≈ 13 (11 pt, une ligne) |
| marge basse | 10 |

Largeur du contenu : 760 − 2 × 22 = **716**.

### 5.3 Croquis (760 × 560, document ouvert, sommaire fermé, en lecture)

```
╭──────────────────────────────────────────────────────────────────────────────╮  rayon 20, filet 1 pt
│                                                                  (18)        │
│  ◉ Les monades ▸ Exemples           [⎘ Coller][≡ Sommaire][⌕ Rechercher][✎ Modifier] ⚙  —  ✕ │  32
│                                                                  (12)        │
│  ────────────────────────────────────────────────────────────────────────── │  filet 1 pt
│                                                                  (12)        │
│    Une monade est une structure qui encapsule une valeur et un      ▲       │
│    contexte. Les monades permettent d'enchaîner des calculs         │       │
│ ░░░qui░portent░un░contexte,░sans░le▐manipuler▌à░la░main░à░chaque░░░ │ bande │  ← bande pleine largeur
│    étape.                                                           │       │     + pastille sur « manipuler »
│                                                                     │       │
│    Exemples                                                         │ ≈378  │
│    On les retrouve partout : options, listes, promesses.            ▼       │
│                                                                  (12)        │
│  ╭────────────────────────────────────────────────────────────────────────╮ │
│  │ ⏮ ▶ ⏭  ━━━━━━━━━━━━━━╸─────┃──────────────  0:12 / ~2:56  1×  🔊  ⌁  ⤡ │ │  44, rayon 22 (pilule)
│  ╰────────────────────────────────────────────────────────────────────────╯ │
│    Phrase copiée                                                 (16)        │  message (souvent vide)
│    Modèle : Kokoro · MLX                                         (≈13)       │  11 pt
│                                                                  (10)        │
╰──────────────────────────────────────────────────────────────────────────────╯
```

(◉ = logo 16 pt ; « ┃ » = repère de section sur la progression.)

---

## 6. L'en-tête

`Panel/ReaderView.swift:96-200`.

### 6.1 Arbre

```
HStack(spacing: 4)                         police 13 regular, couleur theme.chrome
├ LogoMark(small) 16 × 16, theme.past, padding droite 4
├ Text(titre)  13 semibold, theme.text, 1 ligne, coupe au milieu, layoutPriority −1
├ Spacer(minLength: 8)
├ [si recherche ouverte] TextField « Rechercher », style Notion, largeur 200     (§ 12.4)
├ [si résultat de recherche] Text « 3 / 12 » ou « Aucun résultat », chiffres tabulaires
├ HStack(spacing: 6)
│ ├ HeaderButton « Coller »      doc.on.clipboard
│ ├ HeaderButton « Sommaire »    list.bullet        sélectionné si sommaire ouvert
│ ├ HeaderButton « Rechercher »  magnifyingglass    sélectionné si recherche ouverte
│ └ HeaderButton « Modifier »    pencil             sélectionné en édition ; désactivé sans document ou en édition
├ BarIconButton gearshape   « Réglages »
├ BarIconButton minus       « Réduire dans le Dock »
└ BarIconButton xmark       « Fermer »
```

Espaces : 4 entre tous les éléments de la rangée (y compris entre le groupe
de 4 boutons et la roue), 6 entre les 4 boutons titrés. Hauteur de la
rangée : 32 (cible des boutons). Alignement vertical : centré.

### 6.2 Titre

- `model.breadcrumb`, sinon « Dysflow » (`ReaderView.swift:112`). Le fil
  d'Ariane : les titres parents de la section lue, joints par
  **« ▸ »** entouré d'espaces (`Panel/SectionMarkers.swift:17-28`) ; sans
  section, le titre du document.
- Le titre se coupe (au milieu, « … ») **avant** que les boutons perdent
  leurs intitulés (`layoutPriority(-1)`).

### 6.3 Mode compact

`ReaderHeader.compact(width:searching:)` (`ReaderView.swift:106-108`) :
les 4 boutons titrés passent en icônes seules quand la largeur de l'en-tête
est **< 660**, ou **< 870** quand le champ de recherche est ouvert. Largeur
de l'en-tête = largeur de fenêtre − 44. Fenêtre par défaut (716) : intitulés
visibles ; recherche ouverte : icônes seules.

### 6.4 Boutons

| Bouton | Icône SF | Intitulé (clé) | Infobulle (clé) | Action | Réf. |
|---|---|---|---|---|---|
| Coller | `doc.on.clipboard` | Coller (`Paste`) | Lire le presse-papiers (⌘V) (`Read the clipboard (⌘V)`) | lit le presse-papiers | ReaderView.swift:181-184 |
| Sommaire | `list.bullet` | Sommaire (`Contents`) | Sommaire (t) (`Contents (t)`) | ouvre / ferme le sommaire | :185-188 |
| Rechercher | `magnifyingglass` | Rechercher (`Search`) | Rechercher (/ ou ⌘F) (`Search (/ or ⌘F)`) | ouvre la recherche et y met le focus | :189-192 |
| Modifier | `pencil` | Modifier (`Edit`) | Modifier le texte (e) (`Edit the text (e)`) | mode édition | :193-197 |
| Réglages | `gearshape` | (VoiceOver : Réglages, `Settings`) | Réglages (⌘,) (`Settings (⌘,)`) | ouvre la fenêtre des réglages | :153-156 |
| Réduire | `minus` | (VoiceOver : Réduire dans le Dock, `Minimize to Dock`) | Réduire dans le Dock, la lecture continue (`Minimize to the Dock, reading continues`) | Dock | :157-160 |
| Fermer | `xmark` | (VoiceOver : Fermer, `Close`) | Fermer, la lecture s'arrête (⌘W) (`Close, reading stops (⌘W)`) | masque et vide | :161-164 |

États : § 3.1 et § 3.3. Les trois boutons d'icône à droite : 16 pt,
`theme.chrome`, cible 32 × 32, fond de survol `text @ 0,08` rayon 10.

### 6.5 Croquis de l'en-tête (716 de large, recherche ouverte → compact)

```
◉ Les monades ▸ Exe…   [ Rechercher            ]  3 / 12  [≡][⌕][✎][⎘] ⚙ — ✕
16  13 semibold         200 × 30, rayon 10, #F2F2F2  13 tab.  32×32 chacun
```

(Ordre réel des boutons : Coller, Sommaire, Rechercher, Modifier.)

---

## 7. La zone de texte : la vue de lecture

`Reading/ReadingView.swift`, `Reading/ReadingTextView.swift`,
`Reading/ReadingUnderlay.swift`, `Reading/CursorLine.swift`,
`Reading/FollowPolicy.swift`, `Reading/DocumentLayout.swift`.

### 7.1 Conteneur

- `NSScrollView` sans fond, ascenseur vertical **auto-masqué** (style
  superposé de macOS), pas d'ascenseur horizontal (`ReadingView.swift:28-39`).
- `NSTextView` TextKit 2, **non modifiable, sélectionnable** (glisser,
  double clic = mot, triple clic = paragraphe) (`ReadingTextView.swift:96-99`).
- Sans fond ; marge intérieure `textContainerInset = 4 × 8` (4 à gauche et
  à droite, 8 en haut et en bas) (:101). Le texte suit la largeur de la vue.
  À cela s'ajoute la marge de fragment de ligne par défaut d'AppKit (5 pt,
  non modifiée) → le texte commence à ≈ 22 + 4 + 5 = **31 pt** du bord de la
  fenêtre (voir points ambigus).
- Sélection : couleur de sélection du système (non modifiée).

### 7.2 Les trois mises en valeur

1. **Déjà-lu** : tout le texte avant le mot lu passe à `theme.past`
   (`ReadingTextView.swift:465-483`) ; sans mot (bloc annoncé), jusqu'au
   début de la phrase (`ReadingView.swift:80-82`).
2. **Mot lu** : encre `theme.wordText`, **même graisse** (`:487-501`) ;
   posé sur une **pastille**.
3. **Bande de lecture** (« règle », réglage `readingRuler`, activé par
   défaut) : une bande pleine largeur sous la ligne lue.

Calques sous le texte (`ReadingUnderlay.swift`), dans l'ordre de dessin :
bande, puis pastille (contenant le remplissage « dit »), puis le texte.

| Calque | Géométrie | Rayon | Couleur | Réf. |
|---|---|---|---|---|
| Bande | x = 0, largeur = toute la vue de texte ; y = haut de la boîte des lettres du mot − 7 ; hauteur = boîte + 14 (marge = 4 + 3 de chaque côté). Sans mot : la ligne/bloc, −2 / +4. | `min(12, h/2)`, coins continus | `wordFill @ bandAlpha` | ReadingTextView.swift:331-349, ReadingUnderlay.swift:46,56 |
| Pastille | boîte des lettres du mot (hauteur = `min(hauteur de ligne, ascender − descender)`, collée en bas de la ligne) agrandie de **5** à gauche/droite et **4** en haut/bas | `min(9, h/2)`, coins continus | `pill @ pillAlpha` | :291-301,350 ; Underlay:47,58 |
| Part dite | dans la pastille, du bord gauche jusqu'au point de la voix + 5 ; rognée par la pastille | (celui de la pastille) | `pill @ wipeAlpha` ; masquée si `wipeAlpha = 0` (contraste) | Underlay:48-49,64-74 ; TextView:315,395 |

Le point de la voix (`CursorLine.rect`, `CursorLine.swift:16-23`) :
`x = mot.minX + mot.largeur × progression` (0…1, ne recule jamais dans un
même mot). Le trait de 2 pt sous la ligne n'est **plus dessiné** : il ne sert
qu'à calculer la largeur du remplissage (`ReadingTextView.swift:283-287,390-396`).

Règle coupée : pas de bande, la pastille seule.

### 7.3 Mouvements

| Ce qui bouge | Durée | Courbe | Conditions | Réf. |
|---|---|---|---|---|
| Pastille d'un mot à l'autre | 0,16 s | `cubic-bezier(0.2, 0.8, 0.2, 1)` | en lecture, fenêtre visible, mouvement permis, saut ≤ 3 hauteurs de ligne, pastille déjà visible | Underlay:19,86-89 ; TextView:304-316 |
| Bande d'une ligne à l'autre | 0,24 s | idem | idem | Underlay:20 |
| Remplissage « dit » | à chaque image (30–60 i/s) | linéaire, suit la voix | en lecture, mouvement permis | TextView:370-411 ; FrameSource.swift:50 |
| Défilement qui garde la ligne lue en place | 0,2 s | courbe par défaut de `NSAnimationContext` | à chaque nouvelle ligne ; la ligne lue est tenue à **35 %** de la hauteur visible | TextView:607-621 |

- En pause : pastille et bande **posées** (sans glisser), le remplissage reste
  où il était ; le lien d'affichage s'arrête.
- **Réduire les animations** : pastille et bande posées sans glisser ; le
  remplissage avance **mot par mot** (mot entier rempli d'un coup) ; le
  défilement est immédiat (`CursorLine.swift:18`, `TextView:304,371,612`).
- Saut lointain (> 3 hauteurs de ligne) : posé sans traverser l'écran (`:308-311`).

### 7.4 Suivi et défilement manuel

`FollowPolicy` (`Reading/FollowPolicy.swift`) : un défilement à la main
(molette, trackpad, ascenseur) suspend le suivi. Il reprend à la prochaine
commande de lecture, ou quand la voix passe à une nouvelle phrase après
**4 s** sans défilement.

### 7.5 Menu contextuel

Clic droit sur le texte (`ReadingTextView.swift:160-171`) : un `NSMenu`
natif à deux lignes, sans raccourci affiché :

1. **Copier** (`Copy`) — la sélection, sinon la phrase en cours.
2. **Lire à partir d'ici** (`Read from Here`) — la voix rejoint le mot sous
   le pointeur et lit.

### 7.6 Accessibilité

Libellé « Texte lu » (`Text being read`) ; la phrase lue est la valeur
VoiceOver.

---

## 8. Le sommaire

`Panel/Sidebar.swift`. Fermé à l'ouverture ; « t » ou le bouton l'ouvre ;
Échap le ferme (après aide et recherche).

### 8.1 Arbre

```
VStack(alignment: .leading, spacing: 4)        largeur 220, fond PanelSurface(rayon 16), encre theme.text
├ Text « Sommaire »  12 semibold, theme.chrome, padding gauche 16, haut 12
└ List(style: .sidebar, fond masqué, sélection simple)
   └ par section : Text(titre) 13 regular, 1 ligne, retrait (niveau − 1) × 12, toute la ligne cliquable, main
   └ [si vide] surimpression « Aucun titre » 13 chrome, centrée
```

- Placé à gauche du texte, aligné en haut, 20 pt d'écart
  (`ReaderView.swift:16-19`). Il prend toute la hauteur de la zone.
- Entrées : sections qui ont au moins une phrase
  (`SectionMarkers.swift:13-15`).
- Sélection : la section lue est sélectionnée ; elle suit la lecture, sauf
  pendant qu'on parcourt la liste au clavier (`Sidebar.swift:52-60`).
- Couleur de la ligne choisie : la sélection native de la liste `.sidebar`
  de macOS (voir points ambigus).
- Entrée ou double clic : la voix va à la section (`Sidebar.swift:36-40`).
- Clavier : Tab pour entrer, ↑ ↓ pour parcourir, Entrée pour y aller.

Textes : « Sommaire » (`Contents`), « Aucun titre » (`No headings`).

### 8.2 Croquis

```
╭────────────────────╮  ← 20 →  texte…
│ Sommaire           │  12 semibold
│ ▌Les monades     ▐ │  ligne choisie (sélection système)
│     Exemples       │  retrait 12 par niveau
│                    │
╰────────────────────╯
   220, rayon 16, #F3F3F3 / #222222
```

---

## 9. L'éditeur (mode édition)

`Panel/TextEditingView.swift`, `PanelController.swift:373-408`.

Entrée : bouton « Modifier » ou « e », seulement avec un document. La
lecture se met en pause ; recherche et aide se ferment ; depuis le mini, le
lecteur s'ouvre. La **barre de lecture disparaît** ; les lignes d'état
restent.

### 9.1 Arbre

```
VStack(alignment: .leading, spacing: 12)
├ TextEditor(brouillon)
│   police de lecture à la taille de lecture ; interligne (lineSpacing) = taille × (0,35 + 0,25 × lineSpacing)
│   encre theme.text ; fond de défilement masqué ; ascenseur auto
│   padding 8 ; fond RoundedRectangle(8) theme.text @ 0,05
│   focus automatique à l'apparition
└ EditingBar — HStack(spacing: 10), police 13
  ├ Label « Modification du texte » + icône pencil, theme.chrome
  ├ Spacer(minLength: 8)
  ├ HStack(spacing: 6) [ Keycap « esc » (chrome sur text @ 0,07) ; Text « valider » chrome ]
  ├ Button « Annuler »  NotionButtonStyle .plain
  └ Button « Terminé »  NotionButtonStyle .primary
```

Textes : « Modification du texte » (`Editing text`), « esc » (littéral, non
traduit), « valider » (`confirm`), « Annuler » (`Cancel`), « Terminé »
(`Done`). VoiceOver : « Texte à modifier » (`Text to edit`).

Sortie : Échap, ⌘↩ ou « Terminé » appliquent ; « Annuler » oublie. Message
« Texte modifié » (`Text edited`) 2 s si le texte a changé
(`PanelController.swift:396`).

Les « # » des titres Markdown restent visibles dans l'éditeur.

### 9.2 Croquis

```
╭────────────────────────────────────────────────────────────╮ rayon 8, text @ 5 %
│ # Les monades                                              │
│ Une monade est une structure…|                             │
╰────────────────────────────────────────────────────────────╯
                                    (12)
✎ Modification du texte            [esc] valider   Annuler  [ Terminé ]
                                                    plain     primaire 32 haut
```

---

## 10. La barre de lecture

`Panel/ReaderView.swift:202-246`, `Panel/BarControls.swift`,
`Panel/PlayerBar.swift`.

### 10.1 Arbre

```
HStack(spacing: 10)       police 13 regular, couleur theme.chrome
│ padding haut/bas 6, gauche/droite 8 ; fond PanelSurface(rayon 22) → pilule de 44 de haut
├ HStack(spacing: 0)  — désactivé (opacité 0,4) sans document
│ ├ TransportButton backward.end.fill  16 pt   32 × 32
│ ├ PlayButton      play.fill / pause.fill 16 pt   32 × 32   (pas de disque dans le lecteur)
│ └ TransportButton forward.end.fill   16 pt   32 × 32
├ SeekableTimeline  (largeur flexible, hauteur 20)
├ Text « 0:12 / ~2:56 »  13 medium, chiffres tabulaires, taille fixe
├ SpeedMenu « 1× »       13 medium, chiffres tabulaires, cible min 32 × 32
├ VolumeButton           speaker.wave.3 (variable) / speaker.slash, 16 pt, largeur 22, cible 32 × 32
├ OutputMenu             airplayaudio / headphones, 16 pt, cible 32 × 32
└ BarIconButton          arrow.down.right.and.arrow.up.left, 16 pt, 32 × 32
```

### 10.2 Transport

| Bouton | Icône | Infobulle (clé) | VoiceOver | Action | Réf. |
|---|---|---|---|---|---|
| Phrase précédente | `backward.end.fill` | Phrase précédente (←) (`Previous sentence (←)`) | Phrase précédente | une phrase en arrière | BarControls.swift:38-40 |
| Lecture / pause | `play.fill` ↔ `pause.fill` | Lecture / pause (Espace) (`Play / pause (Space)`) | Lecture / Pause | bascule | PlayerBar.swift:42-62 |
| Phrase suivante | `forward.end.fill` | Phrase suivante (→) (`Next sentence (→)`) | Phrase suivante | une phrase en avant | BarControls.swift:41-43 |

Pas de disque dans la barre du lecteur : le bouton Lecture est un bouton de
barre ordinaire (icône 16 pt `theme.chrome`, fond transparent au repos).
Le disque plein (36 pt, `theme.line`) n'existe que dans le mini.

### 10.3 Progression (`SeekableTimeline` + `Timeline`)

`BarControls.swift:136-169`, `PlayerBar.swift:12-39` :

- Cible cliquable : toute la largeur, **20** de haut ; curseur main si
  document.
- Rail : capsule **6** de haut, `theme.text @ 0,12`, centrée verticalement.
- Part lue : capsule 6 de haut, `theme.line` (clair : **noir #141414** ;
  sombre : lime ; contraste : jaune), largeur = progression × largeur.
- Repères de section : capsules **2 × 6** à la couleur `theme.background`
  (elles « percent » le rail), posées à `x = largeur × position − 1`.
- Pas de poignée, pas de glisser : **un clic** mène à la phrase sous le
  pointeur (`ProgressSeek`, :17-24). Pas d'état de survol.
- VoiceOver : « Progression » (`Progress`), valeur « 42 % » (`%lld%%`).

### 10.4 Temps

`PlayerBar.time` (`PlayerBar.swift:5-9`) : `m:ss`, à la seconde ; inconnu :
« –:–– » (tiret demi-cadratin + deux tirets demi-cadratins). Le texte :
`écoulé + " / ~" + total`, ex. « 0:12 / ~2:56 » (`ReaderView.swift:225`).

### 10.5 Vitesse (`SpeedMenu`)

`BarControls.swift:172-207` :

- Bouton : texte « 1× », « 1,25× » (virgule en français, deux décimales au
  plus, `SpeedFormat`, :5-13 ; `Settings/SettingControls.swift:7-13`), 13
  medium tabulaire, cible min 32 × 32, sans indicateur de menu, style
  `borderlessButton` (pas de fond, pas de survol dessiné), main au survol.
- Menu natif au clic : **0,75× · 1× · 1,25× · 1,5× · 2×** ; la vitesse
  courante porte une coche (`checkmark`).
- Infobulle : « Vitesse (+ −) » (`Speed (+ −)`). VoiceOver : « Vitesse »,
  valeur « 1,25 fois » (`%@× speed`).

### 10.6 Volume (`VolumeButton` + bulle)

`BarControls.swift:209-364` :

- Icône : `speaker.wave.3` dont les ondes s'allument selon le niveau
  (`variableValue = min(volume, 1)`, pleine dès 100 %) ; `speaker.slash` si
  coupé ou à 0 (:231-236). Largeur fixe 22 (la barre ne bouge pas).
- Bouton de barre, **sélectionné** (fond `text @ 0,08`, encre `text`) tant
  que la bulle est ouverte.
- Infobulle « Volume ». VoiceOver : valeur « Son coupé » (`Muted`) ou
  « 100 % » (`%lld%%`).
- Bulle : `popover`, flèche `arrowEdge: .top`. Contenu
  (`VolumePopover`, :268-298) :

```
HStack(spacing: 10)  police 13, padding 12 de chaque côté
├ bouton couper/rétablir  icône 16 pt largeur 22, BarButtonStyle   infobulle « Couper le son » / « Rétablir le son »
├ VolumeSlider  180 × 20
│   rail capsule 6 de haut text @ 0,12 ; part réglée capsule 6 theme.line ; bouton rond 14 × 14 plein theme.line
│   glisser au pas de 5 %, 0 à 200 % ; main ; VoiceOver : ajustable ±5 %
└ Text « 100 % »  13 medium tabulaire, largeur min 44, aligné à droite
```

- Le fond de la bulle : celui du `popover` système (voir points ambigus).
- Le curseur va de 0 à **200 %** : 100 % est au milieu.

### 10.7 Sortie audio (`OutputMenu`)

`BarControls.swift:368-402`, `App/AudioOutput.swift:6-45` :

- Icône : `headphones` si le nom de la sortie choisie contient
  « airpods », « casque », « écouteur », « headphone », « buds », « beats » ;
  sinon `airplayaudio` (:40-44). Jamais un haut-parleur.
- Menu natif : « Sortie du système (Haut-parleurs MacBook Pro) »
  (`System Output (%@)`, ou « Sortie du système » `System Output`) en tête,
  puis chaque sortie branchée, puis la sortie choisie débranchée
  « Nom (débranché) » (`%@ (disconnected)`) ; la sortie courante porte une
  coche.
- Infobulle : « Sortie audio : Nom » (`Audio output: %@`, nom court ou
  « Système » `System`). VoiceOver : « Sortie audio » (`Audio output`).

### 10.8 Passer en mini

`arrow.down.right.and.arrow.up.left`, infobulle « Passer en mini (⌘M) »
(`Collapse to the mini player (⌘M)`), VoiceOver « Passer en mini »
(`Collapse`) (`ReaderView.swift:234-237`).

### 10.9 Croquis (716 de large)

```
╭─────────────────────────────────────────────────────────────────────────────╮
│ ⏮  ▶  ⏭ ··· ━━━━━━━━━━━━━┃━━━━╸─────────┃──────────── ··· 0:12 / ~2:56 ··· 1× ··· 🔊 ··· ⌁ ··· ⤡ │
╰─────────────────────────────────────────────────────────────────────────────╯
 8 |32|32|32| 10 |      rail 6 dans cible 20       | 10 |  texte  | 10 |32| 10 |32| 10 |32| 10 |32| 8
 hauteur 44 = 6 + 32 + 6, rayon 22 ; fond surface #F3F3F3 / #222222 / noir + filet blanc
```

---

## 11. Les lignes d'état

### 11.1 Ligne de message (`ReaderStatusLine`)

`Panel/ReaderView.swift:51-73`, `Panel/PanelContent.swift:149-155` :

- Hauteur **fixe 16**, largeur pleine, alignée à gauche, padding h 4.
- 13 regular, `theme.chrome`, 1 ligne, coupée à la fin ; infobulle = le
  message entier.
- Contenu : le message passager de l'app, sinon l'état du moteur
  (`snapshot.status`, texte venu de Rust), sinon rien (vide réservé).
- Les messages passagers s'effacent après **2 s** (`PanelController.swift:18,423-431`).

Messages passagers de l'app :

| Texte affiché | Clé | Quand | Réf. |
|---|---|---|---|
| Phrase copiée | `Sentence copied` | ⌘C sans sélection | Reading/ReadingCopy.swift:11 |
| Sélection copiée | `Selection copied` | ⌘C avec sélection | :8 |
| Texte modifié | `Text edited` | sortie d'édition avec changement | PanelController.swift:396 |
| Aucune ligne de ce côté | `No line that way` | ↑ / ↓ au bout du texte | :416 |
| Impossible d'ouvrir « nom » | `Can’t open “%@”` | fichier illisible | AppDelegate.swift:102 |
| Champ sécurisé : rien n'est lu | `Secure field: nothing is read` | lecture d'un champ mot de passe | App/ReadFlow.swift:26 |
| Dysflow est au premier plan : sélectionnez dans une autre application | `Dysflow is in front: select text in another app` | ⌃⌥Espace depuis Dysflow | :28 |
| Sélectionnez ou copiez du texte | `Select or copy some text` | rien à lire | :40,44 |
| Presse-papiers protégé : rien n'est lu | `Protected clipboard: nothing is read` | presse-papiers masqué | :42 |
| Volume non enregistré : … | `Volume not saved: %@` | échec d'écriture | Model/ReaderModel.swift:339 |
| Sortie audio non enregistrée : … | `Audio output not saved: %@` | échec d'écriture | :356 |

(Les messages non passagers — « Impossible d'ouvrir », lectures refusées —
restent jusqu'au prochain message : seul `flash` les efface.)

### 11.2 Ligne du modèle (`ModelLine`)

`App/VoiceStatus.swift:74-107` : **toujours affichée**. « Modèle : Kokoro ·
MLX » (`Model: %@`), le moteur qui parle, sinon le modèle choisi. 11 pt
regular, `theme.chrome`, 1 ligne, coupée au milieu, infobulle = le texte.
Pendant un repli (voix de repli ou indisponible) : 11 **semibold**, couleur
**erreur** (#A8140C / #FFA8A3).

### 11.3 Ligne de la voix (`VoiceStatusLine`)

`App/VoiceStatus.swift:41-72`. N'existe que si la voix n'est pas prête.
`HStack(spacing: 8)`, police 12, `theme.chrome` :

- [téléchargement] `ProgressView` linéaire système, largeur 100 ;
- texte, 2 lignes au plus ;
- [échec] bouton « Réessayer » (`Retry`), `NotionButtonStyle` secondaire
  (VoiceOver « Réessayer l'installation de la voix »).

Priorité et textes (`VoiceStatus.swift:14-33`) :

| État | Texte (clé) |
|---|---|
| échec | La voix ne s'est pas installée : raison (`The voice could not be installed: %@`) + Réessayer |
| téléchargement | Installation de la voix : 92,4 Mo sur 342 Mo — la voix du système lit en attendant (`Installing the voice: %@ of %@ — the system voice reads in the meantime`) |
| indisponible | Voix indisponible : raison (`Voice unavailable: %@`) |
| repli | Voix du système en repli : raison (`System voice as a fallback: %@`) |
| préparation | Voix en préparation (première fois)… (`Preparing the voice (first time)…`) |

Tailles : base 1000, « Ko, Mo, Go, To », une décimale sous 100
(`Settings/SettingControls.swift:21-…`).

---

## 12. Les états

### 12.1 Vide (aucun document)

`ReaderView.swift:26-28,75-91` : la vue de lecture reste, vide ; au centre
de la zone de texte :

```
VStack(spacing: 10), centré
├ LogoMark (grand) 28 × 28, theme.past
└ Text « Collez un texte (⌘V) ou déposez un fichier »  13 regular, centré, theme.chrome
```

Clé : `Paste some text (⌘V) or drop in a file`. Le titre de l'en-tête vaut
« Dysflow ». Le transport est désactivé (opacité 0,4), la progression ne
répond pas, le temps affiche « –:–– / ~–:–– », « Modifier » est
désactivé. Un fichier (Markdown, texte, PDF, image) peut être **déposé**
sur la fenêtre (`PanelContent.swift:37`) — aucun retour visuel de survol de
dépôt n'est dessiné.

Croquis :

```
│  ◉ Dysflow                [⎘ Coller][≡ Sommaire][⌕ Rechercher][✎ Modifier] ⚙ — ✕ │
│  ──────────────────────────────────────────────────────────────────────── │
│                                                                          │
│                                   ◉                                      │  28 pt, gris past
│                 Collez un texte (⌘V) ou déposez un fichier               │
│                                                                          │
│  ╭──────────────────────────────────────────────────────────────────╮   │
│  │ ⏮ ▶ ⏭  ───────────────────────────────  –:–– / ~–:––  1×  🔊 ⌁ ⤡ │   │  transport à 40 %
│  ╰──────────────────────────────────────────────────────────────────╯   │
│    Modèle : Kokoro                                                       │
```

### 12.2 Chargement

Aucun indicateur de chargement propre au lecteur : l'état du moteur passe
par la ligne de message (`snapshot.status`) et la voix par la ligne de la
voix (§ 11.3, barre de progression de 100 pt pendant un téléchargement).

### 12.3 Erreur

Messages dans la ligne de message (§ 11.1) ; voix en échec dans la ligne de
la voix avec « Réessayer » ; repli signalé en rouge dans la ligne du modèle.
Aucune alerte, aucune bannière.

### 12.4 Recherche

`ReaderView.swift:129-148,174-176`, `PanelController.swift:327-330` :

- « / », ⌘F ou le bouton : le champ apparaît dans l'en-tête, entre le
  titre et les boutons, **200 × 30**, style Notion (§ 3.5), texte indicatif
  « Rechercher » (`Search`), focus immédiat ; « / » de nouveau y remet le
  focus.
- Entrée : lance la recherche et rend le focus à la fenêtre.
- Après une recherche : compteur à droite du champ, « 3 / 12 » (position /
  total, chiffres tabulaires, 13 chrome) ou « Aucun résultat »
  (`No results`).
- N / P : résultat suivant / précédent.
- Échap ferme ; rouvert, le champ repart vide. Le bouton « Rechercher » est
  sélectionné tant que le champ est ouvert.
- L'en-tête passe en compact sous 870 de large (§ 6.3).

### 12.5 Voix pas prête

§ 11.3.

---

## 13. L'aide (raccourcis)

`Panel/PanelContent.swift:77-144`. « ? » l'ouvre (depuis le mini, le lecteur
s'ouvre d'abord) ; « ? » ou Échap la ferment ; les autres touches agissent
dessous.

### 13.1 Arbre

```
surimpression centrée sur toute la fenêtre
padding extérieur 16
VStack(alignment: .leading, spacing: 12)   padding 20
│ fond RoundedRectangle(16) theme.background ; filet 1 pt theme.border ; ombre noire 12 %, rayon 18, y + 8
│ encre theme.text
├ Text « Raccourcis »  14 semibold
├ Grid(alignment: .leading, horizontalSpacing: 18, verticalSpacing: 7)  — défile si trop haute
│  └ par ligne : Keycap(texte : theme.text, fond : text @ 0,07) | Text 13 regular theme.chrome
└ Text « ? ou Échap pour fermer »  12 regular theme.chrome
```

Si la liste ne tient pas, elle défile entre le titre et le pied, à la
largeur des touches (`ViewThatFits`, :112-118).

### 13.2 Lignes (dans l'ordre)

| Touche | Description (clé) |
|---|---|
| Espace (`Space`) | Lecture / pause (`Play / pause`) |
| ← → | Phrase précédente / suivante (`Previous / next sentence`) |
| ↑ ↓ | Ligne précédente / suivante (`Previous / next line`) |
| Début (`Home`) | Revenir au début (`Back to the start`) |
| n p | Titre suivant / précédent (`Next / previous heading`) |
| / ⌘F | Rechercher (`Search`) |
| N P | Résultat suivant / précédent (`Next / previous result`) |
| t | Sommaire (`Contents`) |
| e | Modifier le texte (`Edit the text`) |
| + − | Vitesse (`Speed`) |
| ⌘C | Copier la sélection, sinon la phrase (`Copy the selection, or else the sentence`) |
| ⌘V | Lire le presse-papiers (`Read the clipboard`) |
| ⌘O | Ouvrir un fichier (`Open a file`) |
| ⌘M | Mini / agrandir (`Collapse / expand`) |
| ⌘W | Fermer (la lecture s'arrête) (`Close (reading stops)`) |
| Échap (`Esc`) | Fermer la recherche ou le sommaire, sinon fermer (`Close search or contents, otherwise close`) |
| ? | Cette aide (`This help`) |
| ⌘, | Réglages (`Settings`) |

Titre : « Raccourcis » (`Shortcuts`). Pied : « ? ou Échap pour fermer »
(`? or Esc to close`).

Aucune animation d'apparition (apparaît et disparaît d'un coup).

### 13.3 Croquis

```
        ╭────────────────────────────────────────────╮  rayon 16, filet, ombre
        │ Raccourcis                                 │  14 semibold
        │                                            │  (12)
        │ [Espace]  Lecture / pause                  │
        │ [← →]     Phrase précédente / suivante     │  touches 12 rounded, ≥20×20, rayon 4
        │ [↑ ↓]     Ligne précédente / suivante      │  (7 entre lignes, 18 entre colonnes)
        │  …                                         │
        │ [⌘,]      Réglages                         │
        │                                            │  (12)
        │ ? ou Échap pour fermer                     │  12 chrome
        ╰────────────────────────────────────────────╯
```

---

## 14. Le clavier du lecteur

`Input/KeyMap.swift:66-111`, `Panel/PanelKeyRouter.swift`,
`PanelController.swift:309-351`. Les touches sont prises par un moniteur
local tant que la fenêtre est montrée ; un champ de saisie garde les siennes
(sauf Échap), le sommaire garde ↑ ↓ Entrée.

| Touche | Action |
|---|---|
| Espace | lecture / pause |
| ← / → | phrase précédente / suivante (pas avec Maj) |
| ↑ / ↓ | ligne affichée précédente / suivante |
| Début | début du texte |
| n / p | titre suivant / précédent |
| N / P | résultat suivant / précédent |
| + / - | vitesse ± 0,1 |
| / , ⌘F | recherche |
| t | sommaire |
| e | édition |
| ? | aide |
| Échap | valide l'édition, sinon ferme l'aide, sinon la recherche, sinon le sommaire, sinon ferme le lecteur |
| ⌘C ⌘V ⌘O ⌘M ⌘W ⌘, | copier, lire le presse-papiers, ouvrir, mini, fermer, réglages |
| ⌘↩ (édition) | valide |

---

## 15. Le menu de la barre des menus

`DysflowApp.swift:7-17`, `MenuContent.swift`. L'app n'a **pas d'icône dans
le Dock** (`LSUIElement = YES`, `macos/project.yml:117`) ; elle vit dans la
barre des menus.

- Icône : `LogoMark` petit, **image modèle 18 × 18**, rendue à ×2, teintée
  par macOS (`Kit.swift:437-447`) ; VoiceOver « Dysflow ».
- Style : `MenuBarExtra` par défaut → **menu natif** macOS (pas de fenêtre).

Lignes, dans l'ordre (`MenuContent.swift:11-42`) :

| Ligne (clé) | Raccourci affiché | Condition |
|---|---|---|
| Lire la sélection (`Read Selection`) | ⌃⌥Espace (raccourci global, modifiable) | toujours |
| Dicter (`Dictate`) | ⌃⌥D (global) | dictée disponible (macOS 26) |
| Copier la dernière dictée (`Copy Last Dictation`) | — | dictée disponible ; grisé sans dictée récente |
| Ouvrir un fichier… (`Open File…`) | ⌘O | toujours |
| Afficher le lecteur (`Show Reader`) | ⌃⌥S (global) | toujours |
| Autoriser la lecture de la sélection… (`Allow Reading the Selection…`) | — | Accessibilité refusée et pas encore rappelé (une fois) |
| — séparateur — | | |
| Réglages… (`Settings…`) | ⌘, | toujours |
| Quitter Dysflow (`Quit Dysflow`) | ⌘Q | toujours |

Raccourcis globaux par défaut : `App/Shortcuts.swift:7-11`.

Croquis :

```
 ◉  (barre des menus)
┌──────────────────────────────────────┐
│ Lire la sélection          ⌃⌥Espace │
│ Dicter                          ⌃⌥D │
│ Copier la dernière dictée            │  (grisé si rien)
│ Ouvrir un fichier…               ⌘O │
│ Afficher le lecteur             ⌃⌥S │
├──────────────────────────────────────┤
│ Réglages…                        ⌘, │
│ Quitter Dysflow                  ⌘Q │
└──────────────────────────────────────┘
```

---

## 16. La fenêtre « Il manque des autorisations »

`App/PermissionsPrompt.swift`, `App/Permissions.swift`, `App/Onboarding.swift`.

Quand : au lancement, une fois par version, s'il manque une autorisation
(`Onboarding.swift:21-24`). Le lecteur vient à sa fermeture.

### 16.1 Cadre

- `NSWindow` ordinaire (non flottante), `titled`, `closable`,
  `fullSizeContentView` ; titre « Autorisations » (`Permissions`) masqué,
  barre de titre transparente (`PermissionsPrompt.swift:18-23`).
- **Feux tricolores visibles** (non masqués) : seul « fermer » est actif
  (la fenêtre n'est ni réductible ni redimensionnable).
- Largeur **480**, hauteur ajustée au contenu ; centrée ; app activée.
- Fond `Palette.page` (#F2F2F2 / #0E0E0E). Suit l'apparence clair /
  sombre, pas le contraste élevé.

### 16.2 Arbre

```
VStack(alignment: .leading, spacing: 0)  — padding gauche/droite 28, haut 34, bas 24 ; largeur 480
├ HStack(spacing: 12)
│ ├ LogoMark (grand) 30 × 30, couleur de premier plan par défaut
│ └ Text titre  26 heavy, Palette.ink
├ Text sous-titre  13 regular, Palette.muted, padding haut 10
├ SettingsGroup (titre masqué → 20 de vide), carte rayon 16 Palette.sidebar
│  └ par autorisation : SettingRow(titre, détail)
│       contrôle : Tag « Autorisé » vert   — si accordée
│                  Button « Autoriser » primaire — sinon
├ [si Accessibilité demandée et pas encore accordée]
│   Text « Activez Dysflow dans les Réglages Système, puis revenez ici. »  13 ink, padding haut 14
└ HStack(spacing: 10), padding haut 22
  ├ Spacer
  ├ [si tout n'est pas accordé] Button « Plus tard »  secondaire, Échap
  └ Button « Continuer »  primaire, Entrée, désactivé (opacité 0,45) tant que tout n'est pas accordé
```

### 16.3 Textes

| Élément | Texte (clé) |
|---|---|
| Titre (manque) | Il manque des autorisations (`Permissions are missing`) |
| Titre (tout accordé) | Tout est prêt (`All set`) |
| Sous-titre (manque) | Dysflow en a besoin pour lire ce que vous sélectionnez et écrire ce que vous dictez. Tout reste sur votre Mac. |
| Sous-titre (tout accordé) | Dysflow peut lire et écrire pour vous. (`Dysflow can read and write for you.`) |
| Ligne 1 | Accessibilité (`Accessibility`) — Pour lire la sélection et saisir la dictée là où vous écrivez |
| Ligne 2 (dictée disponible) | Micro (`Microphone`) — Pour la dictée ; la voix est transcrite sur votre Mac |
| Étiquette | Autorisé (`Allowed`) |
| Bouton | Autoriser (`Allow`) ; VoiceOver « Autoriser : Accessibilité » (`Allow: %@`) |
| Aide | Activez Dysflow dans les Réglages Système, puis revenez ici. |
| Boutons | Plus tard (`Later`), Continuer (`Continue`) |

L'état est relu chaque seconde ; quand tout est accordé, la fenêtre revient
devant (`PermissionsPrompt.swift:121-132`).

### 16.4 Croquis (480 de large)

```
╭─ ● ○ ○ ─────────────────────────────────────────╮  fond page #F2F2F2
│                                       (34)      │
│  ◉  Il manque des autorisations                 │  30 pt + 26 heavy
│     (10)                                        │
│  Dysflow en a besoin pour lire ce que vous      │  13 muted
│  sélectionnez et écrire ce que vous dictez. …   │
│                                       (20)      │
│  ╭───────────────────────────────────────────╮  │  carte blanche rayon 16
│  │ Accessibilité                 [Autoriser] │  │  ligne ≥ 56
│  │ Pour lire la sélection et saisir…         │  │
│  │ ───────────────────────────────────────── │  │  filet en retrait de 20
│  │ Micro                         (Autorisé)  │  │  étiquette verte
│  │ Pour la dictée ; la voix est transcrite…  │  │
│  ╰───────────────────────────────────────────╯  │
│                                       (22)      │
│                         [Plus tard] [Continuer] │
│                                       (24)      │
╰─────────────────────────────────────────────────╯
 ← 28 →                                    ← 28 →
```

---

## 17. La fenêtre de dictée (pilule)

`Dictation/DictationWindow.swift`, `Dictation/DictationView.swift`,
`Dictation/DictationController.swift`.

### 17.1 Cadre

`DictationPanel` (`DictationWindow.swift:29-51`) :

- `NSPanel` **sans bordure**, non activant, niveau `statusBar`, sur tous les
  bureaux, stationnaire, hors du cycle des fenêtres ; **ne prend jamais le
  clavier** (`canBecomeKey = false`).
- Fond transparent, **sans ombre** (`hasShadow = false`, :40-42).
- Fenêtre **328 × 104** = carte **300 × 76** + marge 14 autour
  (`DictationMetrics`, :10-24).
- Position : centrée en bas de l'écran **où se trouve le pointeur**, la
  carte à **24** du bas de la zone visible (au-dessus du Dock) (:183-190).
- Les clics la traversent, sauf quand « Autoriser » est affiché (:108).
- La carte est un calque : `cornerRadius 16` continu, fond
  `theme.background`, filet **1 pt** `theme.border` (:92-99,128-134) ; le
  thème suit clair / sombre / contraste.

### 17.2 Arbre

`DictationView.swift:22-67` :

```
VStack(spacing: 6) — padding gauche/droite 14, haut/bas 10 ; cadre 300 × 76 aligné en haut
├ ZStack — hauteur 16
│ ├ centre : [si autorisation manquante] Button « Autoriser » primaire (controlSize mini)
│ │          [sinon] VoiceBars : 8 barres
│ ├ gauche : HStack(spacing: 6), largeur ≈ 109,5, aligné à gauche
│ │   ├ TargetIcon 14 × 14 : icône de l'app cible, sinon SF « text.cursor » 10 medium
│ │   ├ [si moteur connu] DictationModelName  10 medium, chrome @ 0,8 (repli : 10 semibold, erreur) — « Parakeet (repli) »
│ │   └ ModelLoadTime : SF « hourglass » 8 semibold + « 1,4 s » 10 medium tabulaire, chrome (0,8 une fois fini)
│ └ droite : [si stats activées] DictationStats « 120 ms · 506 Mo »  10 medium tabulaire, chrome @ 0,8
└ DictationLine — hauteur 32, 12 medium, interligne +1, 2 lignes max
```

### 17.3 Barres (`VoiceBars`)

`DictationView.swift:206-280` : 8 barres de **2,5** de large, **3**
d'écart (41 au total), hauteur de **4** (repos) à **16**, coins arrondis
(rayon 1,25), centrées verticalement. Couleur `theme.text` à **0,9** en
écoute, **0,4** sinon. Ordre en colline : les bandes graves au centre
(`[6,4,2,0,1,3,5,7]`). Montée rapide (taux 28/s), retombée douce (9/s) ;
60 i/s max ; en pause hors écoute. **Réduire les animations** : hauteurs
posées sans lissage.

### 17.4 Texte (`DictationLine`)

`DictationView.swift:288-423` :

- Rien d'entendu : « Parlez, le texte s'écrit ici. »
  (`Speak, and the text appears here.`), centré, `theme.chrome @ 0,7`.
- Un état : centré, `theme.text` — « Installation de la langue… 42 % »
  (`Installing the language… %lld%%`), messages d'avis ou d'échec.
- La transcription : alignée à gauche, le texte arrêté en `theme.text`, les
  mots provisoires en `theme.chrome`, précédée de « … » quand le début est
  monté hors de la carte. Sur deux lignes pleines, le texte monte d'une
  ligne entière.
- Écriture lettre à lettre : au moins 25 lettres/s, rattrapage en 0,5 s ;
  **réduire les animations** : tout d'un coup.

Messages d'avis et d'échec :

| Texte (clé) | Réf. |
|---|---|
| Texte copié : ⌘V pour le coller (autorisez l'Accessibilité pour la saisie directe) | TextInserter.swift:46 |
| Texte copié : ⌘V pour le coller | :47 |
| Dysflow n'a pas accès au micro : autorisez-le pour dicter | DictationEngine.swift:37 |
| Aucun micro branché | :39 |
| Cette langue n'est pas disponible pour la dictée | :41 |
| La dictée n'a pas pu démarrer : raison | :43 |

Infobulles : « Saisie dans Notes » (`Typing into %@`), « Le modèle se
charge : 1,4 s. Votre voix est enregistrée pendant ce temps », « Modèle
chargé en 1,4 s », « Délai : 120 ms, de la fin d'une phrase à son texte
définitif. Mémoire : 506 Mo, occupée par le modèle et ses calculs ».
Durées : « 120 ms » sous la seconde, « 1,4 s » au-delà.

### 17.5 Animations d'ouverture et de fermeture

`DictationWindow.swift:71-180` :

| Phase | Ce qui bouge | Durée | Courbe | Délai |
|---|---|---|---|---|
| Ouverture | largeur de la carte (et du masque du contenu) 0 → 300, depuis le centre | 0,5 s | `cubic-bezier(0.22, 1, 0.36, 1)` | 0 |
| Ouverture | opacité du contenu 0 → 1 | 0,28 s | ease-out | 0,1 s |
| Fermeture | largeur 300 → 0 | 0,34 s | `cubic-bezier(0.65, 0, 0.35, 1)` | 0,05 s |
| Fermeture | opacité du contenu → 0 | 0,12 s | ease-in | 0 |

**Réduire les animations** : la largeur est posée sans animation (durée
0,15 s mais valeur de départ = valeur d'arrivée), aucun délai ; le fondu
reste (0,28 / 0,12 s).

### 17.6 Croquis

```
            ╭──────────────────────────────────────────╮  300 × 76, rayon 16, filet 1 pt, sans ombre
            │ ▣ Parakeet ⌛1,4 s     ▮▮▮█▮▮▮▮    120 ms · 506 Mo │  rangée 16
            │                  (6)                    │
            │ … les monades permettent d'enchaîner    │  12 medium, 2 lignes, 32
            │ des calculs qui portent un contexte     │
            ╰──────────────────────────────────────────╯
                         24 au-dessus du bas de l'écran visible
```

---

## 18. Le panneau « Ouvrir un fichier »

`AppDelegate.swift:112-124` : `NSOpenPanel` système, un seul fichier,
types de `OpenableFiles.types`, message « Choisissez un texte, un PDF ou
une image à lire » (`Choose a text, a PDF or an image to read`), au-dessus
du lecteur (niveau flottant + 1), app activée avant.

---

## 19. Les icônes

| SF Symbol | Où | Taille / graisse | Couleur | Lucide le plus proche |
|---|---|---|---|---|
| `doc.on.clipboard` | Coller (en-tête) | 13 regular (titre) / 13 (compact) | chrome ; text si sélectionné | `clipboard-paste` (forme : `clipboard-copy`) |
| `list.bullet` | Sommaire | 13 | idem | `list` |
| `magnifyingglass` | Rechercher | 13 | idem | `search` |
| `pencil` | Modifier ; éditeur | 13 | idem / chrome | `pencil` |
| `gearshape` | Réglages | 16 regular | chrome | `settings` |
| `minus` | Réduire dans le Dock | 16 | chrome | `minus` |
| `xmark` | Fermer | 16 | chrome | `x` |
| `backward.end.fill` | Phrase précédente | 16 | chrome | `skip-back` (rempli) |
| `play.fill` | Lecture | 16 | chrome | `play` (rempli) |
| `pause.fill` | Pause | 16 | chrome | `pause` (rempli) |
| `forward.end.fill` | Phrase suivante | 16 | chrome | `skip-forward` (rempli) |
| `speaker.wave.3` (valeur variable) | Volume | 16, largeur 22 | chrome ; ondes éteintes selon niveau | `volume-2` (3 ondes variables : **SVG à dessiner**) |
| `speaker.slash` | Son coupé | 16 | chrome | `volume-off` |
| `airplayaudio` | Sortie audio | 16 | chrome | **SVG à dessiner** (le plus proche : `airplay`, mais c'est l'écran vidéo) |
| `headphones` | Sortie écouteurs | 16 | chrome | `headphones` |
| `arrow.down.right.and.arrow.up.left` | Passer en mini | 16 | chrome | `minimize-2` |
| `checkmark` | Coche des menus vitesse / sortie | menu natif | menu | `check` |
| `text.cursor` | Dictée : pas d'app cible | 10 medium | héritée | `text-cursor` |
| `hourglass` | Dictée : chargement du modèle | 8 semibold | chrome | `hourglass` |
| Logo (`LogoMark`) | En-tête, invitation, autorisations, barre des menus | 16 / 28 / 30 / 18 | past / past / premier plan / modèle | **SVG à dessiner** (§ 3.10) |

Les icônes SF prennent la graisse de la police de la rangée (regular) et
l'échelle moyenne par défaut.

---

## 20. Les animations : récapitulatif

| Élément | Durée | Courbe | Réduire les animations |
|---|---|---|---|
| Pastille du mot | 0,16 s | (0.2, 0.8, 0.2, 1) | posée |
| Bande de ligne | 0,24 s | (0.2, 0.8, 0.2, 1) | posée |
| Remplissage « dit » | continu | — | mot par mot |
| Défilement de suivi | 0,2 s | défaut NSAnimationContext | immédiat |
| Fenêtre lecteur ↔ mini | animation système `setFrame(animate:)` | système | posée |
| Dictée : ouverture | 0,5 s + fondu 0,28 s après 0,1 s | (0.22, 1, 0.36, 1) / ease-out | largeur posée, fondu gardé |
| Dictée : fermeture | 0,34 s après 0,05 s + fondu 0,12 s | (0.65, 0, 0.35, 1) / ease-in | largeur posée, fondu gardé |
| Barres de dictée | lissage 28/s montée, 9/s descente | exponentielle | sans lissage |
| Texte dicté | ≥ 25 lettres/s | linéaire | tout d'un coup |
| Survol, appui, sélection des boutons | instantané | — | — |
| Aide, sommaire, recherche, éditeur | apparition sans animation | — | — |
| Messages passagers | disparaissent après 2 s, sans fondu | — | — |

---

## 21. Points ambigus

1. **Coins de la fenêtre du lecteur.** Le contenu dessine un rectangle à
   coins de 20 pt sur une fenêtre transparente, mais la fenêtre reste
   `.titled` : macOS peut rogner ou ombrer selon son propre rayon de
   fenêtre. L'ombre système suit-elle le rayon 20 ou le rectangle de la
   fenêtre ? Le code ne le dit pas ; à vérifier à l'œil.
2. **Animation lecteur ↔ mini** : `setFrame(…, animate: true)` utilise
   `animationResizeTime` du système (≈ 0,2 s, dépend de la distance) ; ni
   durée ni courbe ne sont fixées par l'app.
3. **Espace entre icône et texte des `HeaderButton`** : celui par défaut de
   `Label(.titleAndIcon)` sur macOS (non fixé dans le code).
4. **Focus clavier** : tous les boutons de barre sont `focusable(false)`,
   sauf le bouton Lecture de la barre du lecteur ; les boutons Notion
   (éditeur, autorisations) et le champ de recherche gardent l'anneau de
   focus **du système** (couleur d'accent de macOS, ~3 pt, dessiné par
   AppKit) — aucune couleur, épaisseur ni décalage n'est fixé par l'app.
   Pour le champ de recherche, il n'est pas certain que l'anneau soit visible
   avec `textFieldStyle(.plain)`.
5. **Sélection du sommaire** : la liste `.sidebar` native dessine sa propre
   pastille de sélection (couleur d'accent système, ou gris quand la liste
   n'a pas le focus). Le projet n'a pas d'`AccentColor` dans ses assets :
   c'est l'accent choisi par l'utilisateur (bleu par défaut). Marges et
   rayon de la pastille de ligne : ceux de macOS.
6. **Bulle du volume** : fond, rayon, flèche et matériau du `popover`
   système (non thématisés) ; `arrowEdge: .top` alors que la barre est en
   bas de la fenêtre — macOS peut la retourner. Les menus vitesse et sortie
   sont des menus natifs (fond, coche et police du système).
7. **Contraste élevé** : le thème `contrast` ne vaut que pour les couleurs
   `Theme`. Les boutons Notion (« Annuler », « Terminé », « Réessayer ») et
   le champ de recherche utilisent `Palette`, qui n'a que clair / sombre ;
   en contraste élevé, ils prennent les couleurs claires ou sombres selon
   l'apparence du système, sur un fond noir.
8. **Marge gauche du texte lu** : `textContainerInset` vaut 4 × 8, mais
   la marge de fragment de ligne (`lineFragmentPadding`, 5 pt par défaut
   d'AppKit) n'est pas modifiée ; l'alignement exact du texte avec l'en-tête
   (22 pt) dépend de cette valeur implicite.
9. **Hauteur de la ligne du modèle** : 11 pt sans hauteur fixée ; ≈ 13 pt
   selon les métriques de SF Pro.
10. **Défilement de suivi** : la courbe de `NSAnimationContext` n'est pas
    fixée (défaut système).
11. **Ascenseur** : auto-masqué, style « superposé » ou « hérité » selon le
    réglage « Afficher les barres de défilement » de macOS.
12. **Réduire dans le Dock avec `LSUIElement`** : l'app n'a pas d'icône de
    Dock, mais la fenêtre réduite y apparaît comme vignette ; le rendu exact
    dépend de macOS.
13. **Bouton « Autoriser » de la dictée** : `controlSize(.mini)` est posé,
    mais `NotionButtonStyle` fixe police (13) et hauteur min (32) : le
    bouton dépasse la rangée de 16 et la carte de 76 ; rendu réel à
    vérifier.
14. **Messages non passagers** (« Impossible d'ouvrir », refus de lecture)
    : posés directement dans `model.message`, sans minuterie ; ils restent
    jusqu'au message suivant. Voulu ou non, le code ne le dit pas.
15. **Textes du moteur** (`snapshot.status`, raisons de repli, nom du
    moteur « Kokoro · MLX ») : viennent de Rust, pas du catalogue Swift ;
    leur libellé exact n'est pas dans `Localizable.xcstrings`.
16. **Couleurs composées** : les valeurs « ≈ » de ce document sont calculées
    à la main (sRGB, sans gestion de profil) ; seules les couleurs de base
    et les opacités font foi.
17. **Sélection du texte lu** : couleur de sélection système, non
    thématisée (y compris en sombre et en contraste élevé).
18. **Retour visuel de dépôt de fichier** : aucun n'est dessiné ; à garder
    tel quel ou non.
