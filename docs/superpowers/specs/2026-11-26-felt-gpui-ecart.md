# Écart de style : app Mac (Felt) contre app GPUI

Relevé fait en lecture seule, le 2026-11-26. Chemins relatifs à la racine du dépôt.
« Mac » désigne `macos/Sources/`. « GPUI » désigne `app/src/`.

Point de départ : la direction GPUI vient d'un autre choix. `app/src/theme.rs:4-9` dit
« un papier chaud, jamais blanc pur… l'ambre du mot lu… le bleu pour le focus ».
Felt (`Style/Theme.swift:20-24`, `Style/Kit.swift:4-9`) dit l'inverse : des gris neutres,
des zones pleines sans bordure, un vert citron pour ce qui est lu, l'action principale à
l'encre. Les specs anciennes (`docs/superpowers/specs/2026-10-05-interface-macos-design.md:240-265`,
direction « Papier » crème, puis « encre calme » sans pastille, l. 291-315) sont **périmées** :
le code Swift (Felt, 15 oct. 2026) les remplace. Il faut porter le code, pas ces specs.

---

## 1. Palette et thèmes

### Mac

Trois thèmes de lecture (`Style/Theme.swift:54-75`). Le choix est fait par
`Theme.resolve(dark:increaseContrast:)` (`Theme.swift:92-95`) : **contraste dès que macOS
« Augmenter le contraste » est actif**, sinon l'apparence du système, nuit ou papier. C'est
suivi en direct par `NSWorkspace.accessibilityDisplayOptionsDidChangeNotification`
(`Panel/PanelContent.swift:8,42-45`). Il n'y a **aucun choix de thème dans les réglages** :
l'app suit le système.

| Rôle | Papier | Nuit | Contraste |
|---|---|---|---|
| background | `#FFFFFF` | `#161616` | `#000000` |
| text | `#1A1A1A` | `#E6E6E6` | `#FFFFFF` |
| past (déjà lu) | `#9A9A9A` | `#7A7A7A` | `#B0B0B0` |
| wordFill (teinte de la bande) | lime `#C6F36B` | blanc `#FFFFFF` | `#FFE600` |
| bandAlpha | 0,22 | 0,06 | 0,20 |
| pill (pastille du mot) | lime `#C6F36B` | lime `#C6F36B` | `#FFE600` |
| pillAlpha | 0,45 | 0,20 | 0,35 |
| wipeAlpha (en plus, part dite) | 0,55 | 0,30 | 0 (pas de remplissage) |
| wordText (encre du mot lu) | `#0A0A0A` | `#FFFFFF` | `#FFFFFF` |
| line (part lue de la frise, disque, curseur de volume, soulignement des liens) | `#141414` | lime `#C6F36B` | `#FFE600` |
| onLine (ce qui s'écrit sur `line`) | `#FFFFFF` | `#141414` | `#000000` |
| chrome (texte des contrôles) | `#4A4A4A` | `#B5B5B5` | `#FFFFFF` |
| border | `#EBEBEB` | `#2A2A2A` | `#FFFFFF` |
| surface (barre, sommaire) | `#F3F3F3` | `#222222` | `#000000` (+ filet blanc 1 pt, `ReaderView.swift:250-264`) |

La palette de l'interface (réglages, boutons, `Style/Kit.swift:23-46`) est adaptative,
clair puis sombre :

| Rôle | Clair | Sombre |
|---|---|---|
| page | `#F2F2F2` | `#0E0E0E` |
| sidebar / cartes / callout | `#FFFFFF` | `#1C1C1C` |
| ink | `#141414` | `#EDEDED` |
| muted (légendes) | `#666666` | `#A0A0A0` |
| faint (icônes seulement) | `#8F8F8F` | `#7A7A7A` |
| divider | `#EDEDED` | `#2A2A2A` |
| hover | `#E9E9E9` | `#2C2C2C` |
| selected | `#E0E0E0` | `#343434` |
| control (champ, bouton secondaire) | `#F2F2F2` | `#2A2A2A` |
| accent (interrupteurs, curseurs, « recommandé ») | `#A6E35A` | `#C6F36B` |
| primary (action principale) | `#141414` | `#F2F2F2` |
| primaryPressed | `#3A3A3A` | `#C8C8C8` |
| onPrimary | `#FFFFFF` | `#141414` |
| erreur (`Settings/ErrorText.swift:40-46`) | `#A8140C` | `#FFA8A3` |

Les étiquettes (`Kit.swift:233-238`) : grise `#EAE4DA`/`#2E2A25` (sombre `#3A3632`/`#E9E4DC`),
bleue `#E6E0FA`/`#3A2C7A` (sombre `#2E2650`/`#DCD3FF`), verte `#C6F36B`/`#141414`.

### GPUI

Deux palettes seulement, `LIGHT` « Papier » et `DARK` « Nuit » (`app/src/theme.rs:164-221`) :
- Papier : fond crème `#FBF8F1`, surface `#F2EDE2`, carte `#FFFDF8`, texte `#1F1D1A`,
  chrome `#45413A`, muted `#5C564C`, border `#E4DDCF`, accent ambre `#B7791F`.
- Mot lu : `#F2C94C` à 0,6. Phrase : idem à 0,25. Règle : **bleu** `#8AB4F8` à 0,2.
  Focus et sélection en bleu `#2B5797`. Lien `#1D4F91`.
- Nuit : brun `#1A1815`, surface `#24211D`, texte crème `#ECE6DA`, accent `#E5A93F`,
  mot à 0,28, règle bleue à 0,12.

Le thème se choisit dans les réglages (Système, Clair, Sombre : `theme.rs:94-101`, `settings.rs:1164-1175`).
**Pas de thème contraste**, et rien ne lit « Augmenter le contraste ».

### Écart et correspondance proposée

- Toute la teinte est à refaire. Le crème et l'ambre deviennent des gris neutres et du citron.
  Le bleu de la règle disparaît : la bande est citron à 22 % le jour, blanche à 6 % la nuit.
- Il manque des rôles dans `Palette` (GPUI) : `past`, `word_text`, `pill`+`pill_alpha`+`wipe_alpha`,
  `band` (teinte et alpha à part de la pastille), `line`, `on_line`. Il manque aussi le thème `contrast`.
- Il faut deux familles de couleurs, comme le Mac. `Theme` pour la page de lecture, avec
  background, surface et chrome. `Palette` de Kit pour les réglages et les composants, avec
  page `#F2F2F2` et cartes blanches.
- Correspondance avec gpui-component (`theme.rs:474-640`) :
  - `background` = Theme.background ;
  - `foreground` = text ;
  - `primary` / `button_primary` = Kit.primary, avec `primaryPressed` à l'appui et une
    opacité de 0,88 au survol (`Kit.swift:330-331`). Aujourd'hui, le survol est à `chrome` ;
  - `secondary` / `button` = Kit.control ;
  - `secondary_hover` = Kit.hover et `secondary_active` = Kit.selected. Ce sont des **couleurs
    pleines**, pas des teintes translucides ;
  - `slider_bar`, `switch` (allumé), `progress_bar` = Kit.accent (citron), pas l'ambre ;
  - `ring` / focus : le Mac n'a pas de bleu propre. Il prend le focus système, et dans la
    liste des réglages un liseré `ink` à 40 % de 1,5 pt (`ReglagesView.swift:~265`) ;
  - `list_active` (sommaire) : le Mac prend la sélection système de `List(.sidebar)`, sans
    AccentColor dans les assets, donc la couleur d'accent de macOS ;
  - `popover`, `group_box` = Kit.sidebar (blanc ou `#1C1C1C`), **sans bordure**.
- Ajouter un réglage de thème que le Mac n'a pas est un choix produit à trancher. Sans ce
  réglage, il faut suivre le système, plus le contraste.

---

## 2. Vue de lecture

### Mac (`Reading/ReadingTextView.swift`, `ReadingUnderlay.swift`, `DocumentLayout.swift`)

- **Bande de lecture** : un calque sous la ligne du mot lu (`ReadingUnderlay.swift:12,56`).
  - Pleine largeur de la vue (`ReadingTextView.swift:345`).
  - Hauteur : la boîte des glyphes (ascender − descender de la police, `:294-301`), plus
    7 pt de chaque côté (`pad.height 4 + 3`, `:344`).
  - Rayon `min(12, h/2)` (`ReadingUnderlay.swift:56`), coins continus.
  - Couleur `wordFill × bandAlpha`.
  - Montrée si la règle est active (réglage `reading_ruler`, vrai par défaut, `src/config.rs:196`),
    en lecture comme en pause.
- **Pastille du mot** :
  - Boîte des glyphes du mot, élargie de 5 × 4 pt (`pillPadding`, `ReadingTextView.swift:291,350`).
  - Rayon `min(9, h/2)` (`ReadingUnderlay.swift:58`). Couleur `pill × pillAlpha`.
- **Remplissage (wipe)** : un sous-calque de la pastille, rogné par elle (`masksToBounds`).
  - Il va du bord gauche jusqu'au point de la voix, plus 5 pt (`ReadingTextView.swift:315,395`),
    à `pill × wipeAlpha` (`ReadingUnderlay.swift:48,64-74`).
  - Le point = début du mot + largeur × `word_progress` (`CursorLine.swift:16-23`). Il ne
    recule jamais dans un même mot (`:385-388`).
  - Mis à jour **à chaque image** par un lien d'affichage (`DisplayLinkFrames`, `:84-95,398-415`),
    seulement en lecture, fenêtre visible, mouvement permis.
  - En pause, pas de remplissage. Avec « Réduire les animations », il saute mot par mot.
- **Glissement** : CATransaction de **0,16 s pour la pastille** et **0,24 s pour la bande**
  (`ReadingUnderlay.swift:19-20`), courbe **cubic-bezier(0.2, 0.8, 0.2, 1)** (`:89`).
  - Il n'y a pas d'animation au premier mot, après un saut lointain (plus de 3 hauteurs,
    `ReadingTextView.swift:308-311`), hors lecture, ni avec « Réduire les animations » (`:304`).
- **Le trait « encre calme » de 2 pt n'est plus dessiné** : `CursorLine` ne sert qu'à
  calculer le remplissage (`:283-286`).
- **Déjà-lu** : tout le texte avant le mot lu passe à `past` (`:465-483`). Le mot lu prend
  `wordText`, couleur seule, même graisse (`:487-501`).
- **Défilement** : la ligne lue se tient à **35 %** de la hauteur (`:608-621`).
  - Animation de **0,2 s** (`NSAnimationContext`), sauf avec « Réduire les animations ».
  - FollowPolicy : suspendue au défilement à la main, reprise à la commande suivante, ou à
    une nouvelle phrase après 4 s (`FollowPolicy.swift`).
  - Ascenseur système qui se cache seul (`ReadingView.swift:31-32`).
- **Mise en page** (`DocumentLayout.swift`) :
  - `lineHeightMultiple = 1,35 + 0,25 × line_spacing` (`:176`), soit 1,6 par défaut
    (line_spacing = 1, `src/config.rs:195`). Ce multiple s'applique à la **hauteur naturelle
    de la police** (TextKit), pas à la taille.
  - Espace après un paragraphe : `size × 0,6`. Avant un titre : `size × 0,8` (`:177-180`).
  - Titres en gras, × 1,6 / 1,35 / 1,15 (`:149-153`).
  - Liste : préfixe « • » ou « 1. », retrait `size × 1,2 × (profondeur+1)`, première ligne
    à −0,9 × size (`:165-184`). Citation : retrait `size × 1,2` (`:185-187`).
  - Code et tableaux en `monospacedSystemFont(size × 0,85)` (`:43`).
  - Lien : souligné, de la couleur `line` ; le texte garde sa couleur (`:85-88`).
  - Toute la prose est à `text` (`:161-163`).
- **Marges** :
  - `textContainerInset` 4 × 8 pt (`ReadingTextView.swift:101`), plus le
    `lineFragmentPadding` par défaut (5 pt) ;
  - le panneau ajoute 22 pt de chaque côté (`PanelGeometry.horizontalPadding`,
    `ReadingPanel.swift:7`) ;
  - largeur de fenêtre max 760 pt (`ReadingPanel.swift:5`), donc une colonne d'environ
    700 pt au plus. Pas d'espacement de lettres ni de mots ajouté.
- Le texte se sélectionne (glisser, double-clic). Menu contextuel « Copier » et
  « Lire à partir d'ici » (`:160-191`).

### GPUI (`app/src/reading.rs`, `layout.rs`)

- **Pas de bande** au sens Felt. La « règle » est un quad **bleu** (`p.ruler()`), **rayon 0**,
  de `line_top − 2` sur `line.height + 4`, pleine largeur (`reading.rs:686-697`). Elle épouse
  la hauteur de ligne, pas les glyphes.
- **Pastille** :
  - ambre `#F2C94C` à 0,6, **rayon fixe 6** (`:36,754-765`) ;
  - hauteur estimée `size × 1,3`, plus 4 pt (`:682-684`), pas la boîte réelle des glyphes.
- **Pas de remplissage**. `word_progress` existe dans le `Snapshot` (`src/reader/view.rs:46`)
  mais il n'est pas lu.
- **Pas d'animation** : la pastille saute d'un mot à l'autre. Le défilement saute aussi, sans
  les 0,2 s (`place`, `:587-604`). L'instantané est relu toutes les 16 ms en lecture, toutes
  les 250 ms sinon (`:41-42`).
- **Pas de déjà-lu atténué**. Pas d'encre propre au mot lu : tout est à `p.text()`, les liens
  à `p.link()` bleu sans soulignement (`:169-186`).
- Fond de phrase ambre à 0,25 quand aucun mot n'est lu (`:747-753`). Le Mac ne le fait pas :
  il pose la bande sur le bloc annoncé.
- **Mise en page** (`layout.rs:66-140`) :
  - hauteur de ligne `size × (1,35 + 0,25n)` (`reading.rs:121,134-136`), donc multiple de la
    **taille** et pas de la hauteur naturelle. Les lignes sont plus serrées que sur le Mac,
    d'environ 20 à 30 % selon la police (à mesurer) ;
  - **aucun espace entre paragraphes**, aucun avant les titres, **pas de puces ni de
    numéros**, **pas de retrait** de liste ni de citation ;
  - code dans la police mono du thème, à la taille pleine (pas × 0,85).
- **Marges** : `PAD = 24` tout autour (`reading.rs:33`). Pas de colonne max : la fenêtre fait
  900 de large (`lib.rs:168`), donc des lignes d'environ 850 px.
- Ancre à 35 % : identique (`:39`). FollowPolicy : reprise identique (`:50-77`). Pas de
  barre de défilement. Pas de sélection de texte, pas de menu contextuel.

### Écart

C'est l'écart le plus visible. Il faut :
- la bande citron arrondie, serrée aux glyphes ;
- la pastille au rayon `min(9, h/2)`, dans la boîte réelle des glyphes (les métriques
  ascent/descent sont dans `WindowTextSystem`) ;
- le remplissage image par image ;
- le glissement à 0,16 / 0,24 s ;
- le déjà-lu à `past` et l'encre `wordText` ;
- les espacements de blocs, les puces, les retraits ;
- la hauteur de ligne sur la métrique de la police ;
- la colonne bornée à environ 700 pt ;
- le défilement animé à 0,2 s.

---

## 3. Typographie

| | Mac | GPUI |
|---|---|---|
| Polices de lecture | Literata (défaut), Atkinson Hyperlegible, OpenDyslexic, embarquées (`Style/ReadingFont.swift:5-16`) | les mêmes, embarquées (`fonts.rs:32-62`) ; le libellé dit « Atkinson » au lieu de « Atkinson Hyperlegible » (`fonts.rs:58`) |
| Taille par défaut / bornes | 22 pt, de 14 à 40 (`src/config.rs:157-159`, curseur pas 1, `SettingsSections.swift:293`) | idem |
| Gras | `NSFontManager`, graisse 9 (`ReadingFont.swift:24-25`) | `font().bold()` |
| **Police de l'interface** | **police système (SF Pro)**, 13 pt fixe partout (`Kit.swift:48-57`, `ReaderView.swift:166,239`) | **Atkinson Hyperlegible** (`theme.rs:438,454`) |
| Échelle UI | titre de page 26 heavy, section 14 semibold, titre de ligne 13 medium, corps 13, détail 12, légende 12 medium (`Kit.swift:50-57`) ; titre de l'en-tête 13 semibold (`ReaderView.swift:119`) ; mini : titre 15 semibold (`MiniPlayerView.swift:116`) ; ligne du modèle 11 (`VoiceStatus.swift:102`) | titre de l'en-tête 14 semibold (`window.rs:1003-1004`), barre 13, chiffres 12 (`transport.rs:~270`), titre des réglages 17 bold (`settings.rs:848-849`), invitation 20 semibold (`window.rs:1130`) |
| Chiffres du temps | `monospacedDigit`, graisse medium, à la couleur `chrome` (`ReaderView.swift:225-230`) | `tnum`, medium, 12 pt, à la couleur `muted` |

Écart : la police d'interface change tout le grain de l'app. Sur Mac, GPUI peut prendre
`.SystemUIFont`. Ailleurs, il faut une police système, ou Inter embarquée : à décider.
Les tailles sont à recaler sur `Typo`.

---

## 4. Fenêtre, panneau, modes, barre

### Mac

- **Fenêtre** : un `NSPanel` flottant non activant (`Panel/ReadingPanel.swift:26-50`).
  - Barre de titre transparente et cachée, boutons du système (feux) **cachés**, déplaçable
    par le fond, `backgroundColor = .clear`, ombre système.
  - Le contenu est un rectangle arrondi de **20 pt**, rempli de `background`, avec un
    **filet `border` de 1 pt** (`PanelContent.swift:26-31`).
  - Taille : `min(760, 60 % de l'écran)` × `min(560, 60 %)`, à 20 % du haut
    (`WindowPlacements.swift:56-59`). Minimum 420 × 260 (`:51`).
- **Modes** (`Panel/DisplayMode.swift`) : `reader` (le « moyen » de la spec), `mini`,
  `hidden`. ⌘M bascule lecteur et mini.
  - Le mini fait **340 × 128** (`WindowPlacements.swift:26`), sur 4 rangées
    (`MiniPlayerView.swift:43-98`).
  - Rangée 1 : titre 15 semibold centré, avec « Réduire dans le Dock » et « Fermer » à droite.
  - Rangée 2 : temps écoulé, frise de 9 pt de haut, temps restant.
  - Rangée 3 : à gauche Coller et le volume (secondaires, 64 pt) ; au centre ⏮, **disque
    lime ou encre de 36 pt**, ⏭ ; à droite la sortie audio et Agrandir.
  - Rangée 4 : ligne du modèle, 11 pt.
- **Lecteur** (`Panel/ReaderView.swift:9-45`) : une pile verticale, espacement 12, marges
  22 sur les côtés, 18 en haut, 10 en bas (`PanelContent.swift:64-68`).
  1. **En-tête** (`:96-200`), HStack avec un espacement de 4 :
     - logo 16 pt à la couleur `past` ;
     - fil d'Ariane « Section ▸ Sous-section », 13 semibold, `text`, coupé au milieu ;
     - champ de recherche (200 pt) s'il est ouvert, puis « n / m » ;
     - les boutons titrés **Coller** (`doc.on.clipboard`), **Sommaire** (`list.bullet`),
       **Rechercher** (`magnifyingglass`) et **Modifier** (`pencil`), qui perdent leur titre
       sous 660 pt (870 pt si la recherche est ouverte, `:106-108`) ;
     - puis `gearshape` (Réglages), `minus` (Dock), `xmark` (Fermer).
  2. Un **filet `border` de 1 pt** sous l'en-tête (`:14`).
  3. Le texte. Le sommaire, s'il est ouvert, est à gauche : 220 pt, espacement 20, sur une
     surface arrondie de 16 (`Sidebar.swift:50-51`).
  4. **La barre de lecture**, une pilule (`:204-246`) : fond `surface`, **rayon 22**,
     marges 6 × 8, espacement 10. Dans l'ordre :
     - ⏮ (`backward.end.fill`), **▶ (`play.fill` / `pause.fill`) : un bouton de barre
       ordinaire de 32 pt, pas un disque** (`PlayButton(model:)` sans `prominent`,
       `:215` et `PlayerBar.swift:42-61`), ⏭ (`forward.end.fill`) ;
     - la **frise cliquable** (`:219-224`, `PlayerBar.swift:13-39`) : une capsule de 6 pt à
       `text` 12 %, la part lue à `line` (encre le jour, citron la nuit), des **repères de
       section** de 2 pt à la couleur `background`, une cible de 20 pt, **pas de pouce** ;
     - le temps « 0:56 / ~2:56 », monospacé, medium ;
     - la vitesse, un menu sans flèche (0,75 · 1 · 1,25 · 1,5 · 2), medium ;
     - le **volume** (`speaker.wave.3` à valeur variable, ou `speaker.slash`), avec une bulle :
       curseur 180 × 6 pt, pouce de 14 pt à `line`, et le pourcentage (`BarControls.swift:239-364`) ;
     - la **sortie audio** (menu) ;
     - **Réduire** (`arrow.down.right.and.arrow.up.left`).
  5. Les lignes d'état, sous la barre, 13 pt à `chrome` (`:31-42`) : le message (hauteur de
     16 toujours réservée), la ligne du modèle (11 pt) et l'état de la voix (12 pt, avec une
     jauge système de 100 pt pendant un téléchargement et « Réessayer »).
- **Boutons de barre** (`PlayerBar.swift:64-124`) :
  - cible 32 × 32, glyphe 16 (secondaire 14 dans un cadre de 20, `.secondary`) ;
  - fond arrondi de **10**, à `text` : **8 % au survol ou quand il est choisi, 14 % à l'appui** ;
  - désactivé à 40 % d'opacité, main au survol, pas de focus clavier (`.focusable(false)`) ;
  - le disque (mini seulement) : 36 pt, glyphe 18, `line` ; opacité 0,85 au survol, 0,7 à
    l'appui ; glyphe à `onLine` ;
  - infobulle « nom (touche) ».

### GPUI

- **Fenêtre** : fenêtre normale de 900 × 680 avec la **barre de titre du système** et ses feux
  (`lib.rs:165-172`), titre « Doc — Dysflow » (`window.rs:955-961`). Fond plein, ni cadre
  arrondi ni filet.
- **Pas de mini**, pas de mode réduit (`grep mini` ne trouve que des commentaires). Pas de
  volume, de sortie audio ni de Réduire.
- **En-tête** (`window.rs:967-1115`) : hauteur 48, marges 16, **filet bas**.
  - Titre du document (pas le fil d'Ariane), 14 semibold.
  - Ensuite, dans l'ordre : **Ouvrir** (FolderOpen, titré), **Coller** (ClipboardPaste,
    titré), **Sommaire** (TableOfContents, titré), **Rechercher** (Search, titré),
    **Modifier** (Pencil, icône seule), **Aide** (CircleQuestionMark).
  - Pas de logo. Pas de Réglages (il est dans la barre). Pas de Dock ni de Fermer. Pas de
    repli en icônes seules quand c'est étroit.
  - Boutons `ghost` de gpui-component : h 32, rayon 10.
- **Barre** (`transport.rs:~260-330`) : une pilule `surface`, rayon 22, marges 8 × 6,
  espacement 10. Les marges de 16 sont en dehors (`window.rs:1313-1324`). Dans l'ordre :
  - ⏮ (Lucide SkipBack, contour), **disque ambre de 36** (Play/Pause, glyphe 18,
    `transport.rs:~185-205`), ⏭ ;
  - temps écoulé (12 pt, muted) ;
  - **`Slider` de gpui-component** : piste ambre à 20 %, part lue ambre, **pouce de 16 px
    avec un anneau** (`gpui-component/src/slider.rs:240-345`), sans repères de section ;
  - temps restant « −2:00 » ;
  - vitesse (menu déroulant avec coches) ;
  - **Réglages** (Settings).
- **Barre d'état** (`window.rs:1168-1245`) : hauteur 28, marges 16, 12 pt muted, jauge de
  80 × 4 ambre, « Réessayer » en `ghost xsmall`.

### Écart

- Le cadre change : le Mac montre un panneau flottant arrondi sans titre, GPUI une fenêtre
  classique avec sa barre de titre.
- L'ordre et le contenu de l'en-tête diffèrent : il manque le logo, le fil d'Ariane, Réglages,
  Dock et Fermer, et Ouvrir et Aide sont en trop.
- Dans la barre :
  - le disque ambre de GPUI ne vient pas du mode moyen, où c'est un simple bouton ;
  - la frise a un pouce au lieu d'une capsule plate avec repères ;
  - GPUI affiche deux temps au lieu de « x / ~y » ;
  - il manque le volume, la sortie et Réduire ;
  - Réglages a changé de place.
- Il faut aussi les lignes d'état empilées et le filet sous l'en-tête. GPUI a les deux
  filets, en haut et en bas.

---

## 5. Composants (Kit.swift)

| Composant | Mac | GPUI aujourd'hui |
|---|---|---|
| Bouton (`NotionButtonStyle`, `Kit.swift:293-351`) | 13 pt (semibold en primaire, medium sinon), marges 16 × 6, **h min 32, rayon 10**. Primaire : fond `primary` (`primaryPressed` à l'appui, opacité 0,88 au survol), texte `onPrimary`. Secondaire : `control`, puis `hover`, puis `selected`. Plain : transparent, puis `hover`, puis `selected`. Danger : fond `control`, texte erreur. Désactivé : 0,45. Main au survol. | `Button` de gpui-component, en ghost / outline / primary. Primaire au survol = `chrome` (`theme.rs:510-512`). Les **boutons outline ont un bord** (invitation, réglages : `window.rs:1151`, `settings.rs:922,1091,1099`) : Felt n'en a pas. |
| Champ (`NotionFieldStyle`, `:356-365`) | plein `control`, **pas de filet**, h 30, rayon 10, marges 10, 13 pt | `Input` de gpui-component, **avec un bord** `input = control #857E71` (`theme.rs:491`) |
| Interrupteur (`:374-376`) | `Toggle(.switch)` système, `controlSize(.small)`, teinté `accent` citron | `Switch` à `p.control()` (gris-brun, `theme.rs:612`) ; la page des réglages n'en utilise pas |
| Curseur (`:379-381`) | `Slider` système, small, citron, 180 pt de large, valeur `ValueText` 13 pt muted monospacée à droite (48 pt) | `Slider` de gpui-component : piste ambre, pouce et anneau |
| Pas à pas (interligne) | `Stepper` système, 0 à 3 (`SettingsSections.swift:304-311`) | absent (l'interligne ne se règle pas dans GPUI) |
| Menus | `NSPopUpButton` système 13 pt (`PopUpPicker.swift`) ; menus de barre `.borderlessButton` sans flèche, coche `checkmark` | `DropdownMenu` / `PopupMenu` de gpui-component, `popover = card` crème avec bord |
| Segments | **aucun** dans Felt | `segments()` (`settings.rs:779-830`) : fond `hover`, segment choisi `card` avec ✓, h 30, rayon 8 |
| Bulle | `.popover` système, flèche en haut, marges 12 (`BarControls.swift:261-297`) | `Popover` de gpui-component |
| Callout | icône 14 dans 18, texte 13, marges 16, fond `callout`, rayon 16, sans bord (`Kit.swift:180-209`) | absent ; bandeau `drop_target` ambre, rayon 10 (`settings.rs:1365-1370`) |
| Tag | capsule h 20, marges 8, 12 medium (`Kit.swift:218-240`) | « Actif » en texte + CircleCheck (`settings.rs:1068-1072`) |
| Keycap | 12 medium **arrondi (design .rounded)**, marges 5, min 20 × 20, rayon 4, fond 7 % (`Kit.swift:243-256`) | rayon 6, marges 7 × 2 (aide) ou 5 × 1 (éditeur), fond `keycap` 7 % |
| Filet | 1 pt `divider` (`Kit.swift:172-176`) | `border` |
| Curseur de souris | main sur tout ce qui se clique (`Kit.swift:263-288`) | défaut de gpui-component (à vérifier) |

---

## 6. Écrans secondaires

### Réglages

**Mac** (`Settings/ReglagesView.swift`, `Kit.swift:62-169`) : une **fenêtre à part**, façon
Réglages Système, 880 × 640 idéal, 860 × 520 minimum.
- Barre de titre transparente, sans séparateur. On ne garde que le bouton fermer
  (`DysflowApp.swift:62-73`).
- **Liste à gauche, 190 pt**, sur fond blanc ou `#1C1C1C`, 44 pt en haut pour les feux.
  - Une ligne : une icône SF de 13 medium dans une tuile de 26 × 26 (rayon 7) qui devient
    **citron quand elle est choisie**, glyphe `#141414` ; le titre 14 (semibold si choisi).
  - Ligne : min h 36, rayon 8, fond `selected` ou `hover`.
  - Sections et icônes : Voix `speaker.wave.2`, Affichage `textformat.size`, Dictée `mic`,
    Raccourcis `command`, Autorisations `hand.raised`, Démarrage `power` (`SettingsNavigation.swift:24-32`).
- Filet vertical de 1 pt.
- **Volet de droite** sur la page `#F2F2F2` :
  - titre 26 heavy, marges 36 sur les côtés, 40 en haut, 32 en bas ;
  - groupes : titre 14 semibold, 28 au-dessus, 10 en dessous ;
  - **carte blanche de rayon 16, sans bord** ;
  - lignes de 56 pt minimum, marges 14 × 20 : **titre et description à gauche, contrôle à
    droite**, filet entre les lignes.
- En bas, l'erreur, puis la ligne d'état de la voix.
- Bandeau `config.toml` illisible sur `#FBF3DB` / `#3A3220`.

**GPUI** (`settings.rs`) : un **panneau de 380 px à droite** du texte, sur `surface`, avec un
filet à gauche (`:43,1416-1420`).
- En-tête de 56, titre 17 bold, fermer en X.
- Sections en petits titres 12 semibold muted, cartes **rayon 14 avec bord** `card` crème.
- Lignes « libellé au-dessus, contrôle dessous » (`:731-740`). Voix : un gros bouton outline
  de 40 avec chevron, et « Écouter » à l'accent.
- Thème et langue en segments. Police en **tuiles** de 22 pt avec bord de 2. Taille avec un
  `Slider`, et un échantillon de 22.
- Pas de liste de sections, pas d'icônes, pas de Raccourcis, Dictée, Autorisations ni
  Démarrage. Ces trois derniers sont propres au Mac, donc acceptables.

Écart : toute la grammaire diffère : panneau latéral au lieu d'une fenêtre à liste, libellé
au-dessus au lieu d'une ligne à deux colonnes, cartes bordées au lieu de cartes pleines,
segments et tuiles au lieu de menus locaux. Le panneau latéral peut rester si la fenêtre
séparée coûte trop. Il faut alors au moins des cartes blanches sans bord sur la page
`#F2F2F2`, des lignes à deux colonnes et des menus.

### Recherche

**Mac** : rien de séparé. Un champ `notion` de **200 pt dans l'en-tête**, avant les boutons,
puis « n / m » ou « Aucun résultat » monospacé (`ReaderView.swift:129-148`). Pas de boutons
précédent, suivant ou fermer : N, P et Échap font le travail.

**GPUI** (`search.rs:280-350`) : une **barre de 48** sous l'en-tête, fond `surface`, filet bas.
Elle contient un `Input` de 320 avec loupe et bord, le rang (avec une icône d'alerte en rouge
s'il n'y a rien), les chevrons haut et bas, et un X à droite.

### Sommaire

**Mac** (`Panel/Sidebar.swift`) :
- 220 pt, sur `PanelSurface` (`surface`, **rayon 16**), une carte posée à côté du texte, à
  20 pt de lui.
- Titre « Sommaire » 12 semibold `chrome`, marges 16 à gauche et 12 en haut.
- Une `List(.sidebar)` système : lignes 13 pt, retrait de 12 par niveau, sélection système
  qui suit la section lue. « Aucun titre » 13 `chrome` au centre.

**GPUI** (`contents.rs`) :
- 256 px, `surface` pleine hauteur, **filet à droite**, sans rayon (`:305-309`).
- Titre 12 semibold `chrome`, marges 16 × 14.
- Lignes de 32, rayon 8, **14 pt**, retrait de 14.
- **Barre d'accent ambre de 3 × 16** devant la section lue, mise en gras (`:97-120`).

### Aide (?)

**Mac** (`PanelContent.swift:80-144`) : une carte centrée **sans voile**.
- Fond `background`, rayon 16, filet `border`, **ombre noire 12 %, rayon 18, y 8**, marges 20,
  plus 16 à l'extérieur.
- « Raccourcis » 14 semibold. Grille, espacement 18 × 7 : keycap à `text` sur 7 %, puis le
  libellé 13 `chrome`. Pied 12 `chrome`.

**GPUI** (`help.rs:196-254`, `window.rs:1266-1277`) : la carte est posée sur un **voile**
`overlay` (`#1F1D1A` à 20 % le jour, noir à 50 % la nuit).
- Largeur 460, rayon 16, bord, `shadow_lg`.
- Titre 15 semibold. Colonne de touches de 104, avec un intertitre « Dans l'éditeur ».
- Pied 12 muted.

### Éditeur

**Mac** (`Panel/TextEditingView.swift`) :
- `TextEditor` à la police et à la taille de lecture, sur un fond `text` à **5 %**,
  **rayon 8**, marges 8.
- Barre : « ✎ Modification du texte » `chrome`, keycap « esc » + « valider »,
  **Annuler** (notionPlain), **Terminé** (notionPrimary, à l'encre). 13 pt.
- Même cadre que le texte : les marges du panneau.

**GPUI** (`editor.rs:335-470`) :
- Marges 32 × 24, colonne max 760, `Input` sans bord sur `editing` 5 %, **rayon 10**,
  marges 16.
- Barre de 40 : en plus, keycaps « Échap valide · F6 boutons ». Annuler en `ghost`, Terminé
  en `primary`.
- C'est l'écran le plus proche du Mac. Seules les couleurs et la police UI changent.

### États et messages

- Mac : un message de 13 pt, à hauteur réservée, sous la barre. La ligne du modèle est en
  11 pt, en semibold erreur pendant un repli. L'état de la voix est en 12 pt avec une jauge
  `ProgressView` système de 100 pt.
- GPUI : une seule barre d'état de 28 px qui fusionne tout (`window.rs:63-75`). L'erreur
  est en rouge avec TriangleAlert, la jauge est ambre de 80 × 4. Pas de ligne du modèle
  distincte.

---

## 7. Autres différences visibles

- **Lecteur vide**
  - Mac (`ReaderView.swift:76-91`) : **logo de 28 pt à `past`**, puis une ligne de 13 pt
    `chrome` : « Colle un texte (⌘V) ou dépose un fichier ». Rien d'autre.
  - GPUI (`window.rs:1117-1166`) : titre « Rien à lire » 20 semibold, phrase 14 muted, puis
    **deux boutons outline**, « Ouvrir un fichier » et « Coller ». C'est plus bavard, et ce
    sont les seuls boutons bordés de l'écran.
- **Dépôt de fichier** : le Mac n'a **aucun indice visuel** (`.dropDestination`,
  `PanelContent.swift:37`). GPUI teinte toute la fenêtre en ambre à 12 % (`window.rs:1290`).
- **Logo** : `LogoMark` dessiné (`Kit.swift:409-496`) dans l'en-tête (16 pt) et le lecteur
  vide (28 pt). Il n'existe pas dans GPUI.
- **Premier lancement** :
  - Mac : rien de spécial à l'écran. La ligne d'état de la voix montre la jauge, puis
    « Réessayer ». La fenêtre des autorisations (`App/Onboarding.swift`) est propre au Mac.
  - GPUI : la même chose, dans la barre d'état (jauge ambre).
- **Défilement** : ascenseur système (Mac) ; GPUI n'en dessine aucun dans la lecture.
- **Focus clavier** : sur Mac, les boutons de barre ne prennent pas le focus. GPUI pose
  `tab_stop(false)`, mais le focus des réglages est **bleu** (`theme.rs:177`). Felt n'a pas
  de bleu.
- **Main au survol** : partout sur Mac. À vérifier dans GPUI (`cursor_pointer`).

---

## Icônes : SF Symbols contre Lucide

GPUI prend **Lucide 1.43** par `gpui-kit-assets 0.11.0` (1 830 icônes, `README.md:51`). On
ajoute des icônes par `icon_assets!` (`app/src/lib.rs:39-50`). Lucide ne dessine **qu'au
trait** : il n'y a pas d'équivalent plein de `play.fill`, `pause.fill`, `backward.end.fill`
et `forward.end.fill`. Il faut **ajouter 4 SVG pleins** à nous, ce que permet le même
mécanisme d'assets.

| SF Symbol (Mac) | Lucide proche |
|---|---|
| `play.fill` / `pause.fill` | `play` / `pause` (au trait ; SVG plein à ajouter) |
| `backward.end.fill` / `forward.end.fill` | `skip-back` / `skip-forward` (au trait ; plein à ajouter) |
| `doc.on.clipboard` (Coller, en-tête) / `clipboard` (mini) | `clipboard-paste` / `clipboard` |
| `list.bullet` | `list` (GPUI prend `table-of-contents`) |
| `magnifyingglass` | `search` |
| `pencil` | `pencil` |
| `gearshape` | `settings` |
| `minus` / `xmark` | `minus` / `x` |
| `speaker.wave.3` (valeur variable) / `speaker.slash` | `volume-2` / `volume-x` (pas de valeur variable : `volume`, `volume-1`, `volume-2` selon le niveau) |
| sortie audio (écouteurs, enceinte) | `headphones`, `speaker`, `cast` |
| `arrow.down.right.and.arrow.up.left` / `arrow.up.left.and.arrow.down.right` | `minimize-2` / `maximize-2` |
| `checkmark` | `check` |
| Réglages : `speaker.wave.2`, `textformat.size`, `mic`, `command`, `hand.raised`, `power` | `volume-2`, `a-large-small`, `mic`, `command`, `hand`, `power` |

Le trait de Lucide (2 px, coins ronds) est plus épais que celui des SF Symbols en
« regular ». À 16 px, le rendu sera plus lourd. On peut régler l'épaisseur des SVG embarqués
(stroke-width 1,5).

---

## Ce qui compte le plus à l'œil

1. La teinte : le crème et l'ambre deviennent des gris neutres, du citron et de l'encre ;
   la règle bleue disparaît.
2. La lecture : bande citron arrondie, pastille qui glisse et se remplit, déjà-lu atténué.
3. Le cadre : panneau arrondi de 20 avec filet, sans barre de titre, largeur max 760.
4. La police de l'interface : SF Pro au lieu d'Atkinson.
5. La barre : bouton ▶ simple dans le mode moyen (pas le disque ambre), frise plate de 6 pt
   à `line` avec repères et sans pouce, volume, sortie, Réduire.
6. L'en-tête : logo, fil d'Ariane, Coller/Sommaire/Rechercher/Modifier, Réglages, Dock, Fermer ;
   recherche dans l'en-tête.
7. La mise en page du texte : espaces de paragraphe, puces, retraits, interligne sur la
   métrique de la police.
8. Les réglages : cartes blanches sans bord sur `#F2F2F2`, lignes à deux colonnes, liste à
   tuiles citron.
9. Les composants sans bord : champs et boutons pleins (`control`), interrupteurs et curseurs
   citron.
10. Le lecteur vide : le logo et une ligne, sans titre ni boutons ; pas de teinte au dépôt.

---

## Limites de GPUI (vérifiées dans les sources)

- **Animation de la pastille et de la bande : faisable, rien n'est fourni.** GPUI n'a pas
  d'animation implicite de calques. Il faut garder le rectangle de départ, celui d'arrivée et
  l'heure de départ, puis appeler `window.request_animation_frame()`
  (`gpui-pre-0.3.14/src/window.rs:3096`) et interpoler.
  - Fonctions d'accélération fournies : `linear`, `quadratic`, `ease_in_out`, `ease_out_quint`
    (`src/elements/animation.rs:490-535`). **Pas de cubic-bezier** : il faut écrire
    (0.2, 0.8, 0.2, 1), une vingtaine de lignes.
  - `with_animation` existe (`animation.rs:84`), mais il sert à animer un élément, pas une
    géométrie qui change de cible en cours de route.
- **Remplissage (wipe)** : faisable. Un quad rogné par `with_content_mask` (déjà utilisé,
  `reading.rs:903-911`), largeur tirée de `Snapshot.word_progress`. La relecture toutes les
  16 ms suffit, ou une demande d'image. Il faut des quads aux coins arrondis rognés par un
  autre quad arrondi : `ContentMask` est rectangulaire, donc il faut dessiner le remplissage
  comme un quad arrondi à gauche et carré ou arrondi à droite, borné à la pastille.
- **« Réduire les animations »** : `App::reduce_motion()` existe (`app.rs:1411`), mais
  **aucune plateforme ne le remplit** : seul `set_reduce_motion` (`app.rs:1417`) l'écrit, et
  `gpui-pre-macos` ne lit pas `accessibilityDisplayShouldReduceMotion`. À lire nous-mêmes par
  plateforme (objc sur Mac, `SPI_GETCLIENTAREAANIMATION` sous Windows, gsettings sous Linux).
- **« Augmenter le contraste »** : **non exposé** par GPUI. `gpui-pre-macos` ne connaît que
  Aqua, Dark et Vibrant (`window_appearance.rs`). Il faut appeler
  `NSWorkspace.accessibilityDisplayShouldIncreaseContrast` et suivre sa notification
  nous-mêmes, ou passer par le contraste élevé de Windows. **C'est un manque, pas un
  blocage.**
- **Fenêtre façon panneau** :
  - `TitlebarOptions { appears_transparent, traffic_light_position }` (`platform.rs:2915-2925`)
    masque la barre de titre, mais il n'y a **pas d'option pour cacher les feux**.
    `WindowBackgroundAppearance::Transparent` et `Blurred` existent (`platform.rs:2989-3010` ;
    `Blurred` est un NSVisualEffectView sur Mac, `gpui-pre-macos/src/window.rs:278,4140`).
  - Il n'y a **ni `NSPanel` non activant ni niveau flottant** au-dessus des autres apps.
    `WindowKind::PopUp` passe au-dessus de tout ; `Floating` passe au-dessus du parent seulement
    (`platform.rs:2929-2955`).
  - Le cadre arrondi de 20 avec filet se dessine dans une fenêtre transparente, mais l'ombre
    de la fenêtre suivra le rectangle et non l'arrondi. À vérifier sur la machine.
  - **Le plus proche : un blocage partiel** pour le « flottant sans activer l'app » et pour
    les feux cachés. Pour l'apparence seule, c'est faisable.
- **SF Symbols** : absents. Il faut Lucide au trait, plus nos SVG pleins (voir plus haut).
  Pas de valeur variable sur l'icône du volume.
- **Police système** : `.SystemUIFont` donne SF Pro sur Mac. Ailleurs, la police système de
  la plateforme, ou une police embarquée.
- **Contrôles natifs** (`NSPopUpButton`, `Toggle(.switch)`, `Slider`, `Stepper`, `List(.sidebar)`,
  `.popover` à flèche) : sans équivalent natif. Il faut les restyler un par un dans
  gpui-component. Le curseur de gpui-component impose une piste à 20 % de `bar_color`, un pouce
  de 16 et un anneau (`gpui-component-0.11.0/src/slider.rs:240-345`). Pour la frise Felt
  (capsule plate, sans pouce, repères), **un élément à nous** vaut mieux qu'un `Slider`
  restylé.
- **Sélection de texte et menu contextuel** dans la vue de lecture : non fournis, puisque la
  vue est dessinée à la main. Hors du style, mais visible.
