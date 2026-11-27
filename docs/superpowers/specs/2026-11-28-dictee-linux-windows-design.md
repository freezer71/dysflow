# La dictée dans l'app GPUI, sous Linux et Windows

## Pourquoi

Dysflow sert aux personnes dyslexiques à lire et à **écrire**. L'app Mac a
une dictée système : un raccourci, on parle, le texte s'écrit là où l'on
écrit, dans n'importe quelle app. L'app GPUI (Linux, Windows) n'a que la
lecture ; sa section Dictée est grisée (« pas encore disponible »).
L'utilisateur, sous Linux, veut la même dictée. C'est le premier lot du
projet 3 (« intégration au système », `2026-11-24-interface-gpui-design.md`,
« Hors V1 »).

## Ce qui est décidé (par l'utilisateur, 2026-11-28)

- **Une version généraliste :** toutes les plateformes visées par l'app GPUI
  (Linux et Windows) et **tous les environnements de bureau Linux** (GNOME,
  KDE, Hyprland / Sway et autres wlroots, X11). Pas une version « Hyprland
  d'abord ».
- **Approche A, en couches avec repli** (voir « Approches »).
- **L'app vit en fond**, avec une icône dans la zone de notification et le
  lancement à la connexion (voir « L'app en fond »).
- **Le portail RemoteDesktop** reste le moyen principal de saisie sur GNOME
  et KDE, expliqué avant sa demande (voir « Saisir »).
- Le Mac garde sa dictée Swift ; rien ne change sur Mac.

## Le geste, repris du Mac

`macos/Sources/Dictation/DictationController.swift`, `TextInserter.swift`,
spec de l'interface Mac `2026-11-27-felt-mac-fenetre.md` § 17.

1. Un appui sur le raccourci, depuis n'importe quelle app : la pilule de
   dictée apparaît en bas de l'écran, le micro s'ouvre ; l'app où l'on
   écrivait reste celle qui recevra le texte.
2. On parle : le texte s'écrit dans la pilule (arrêté en encre, provisoire
   en gris), les barres suivent la voix.
3. Second appui : la pilule part d'abord (400 ms), les derniers mots
   arrivent pendant ce temps, puis le texte est **collé** dans l'app cible.
   Échap annule (rien n'est saisi).
4. Si la saisie directe est impossible : le texte va au presse-papiers et
   la pilule dit, un moment, « Texte copié : Ctrl+V pour le coller ».
5. « Copier la dernière dictée » reste possible.

Comme le Mac, la saisie se fait **par le presse-papiers** : on garde son
contenu, on y écrit le texte (marqué transitoire quand le système le
permet), on envoie le raccourci de collage, puis on remet l'ancien contenu
s'il n'a pas changé entre-temps. On ne tape pas le texte caractère par
caractère : un seul raccourci à envoyer, aucun souci de disposition de
clavier (AZERTY, accents) ni d'Unicode.

## Objectifs

- Le geste ci-dessus, identique sous Windows et sous chaque bureau Linux.
- La pilule a l'aspect de celle du Mac (§ 17 : 300 × 76, barres, texte,
  nom du modèle, temps de chargement), dans les trois thèmes, avec
  « réduire les animations ».
- Le moteur : `src/stt/` (`Dictation`, découpe aux silences) avec Parakeet v3
  int8 par `sherpa-onnx`, déjà utilisé par le terminal. Délai court et
  borné (`2026-11-21-moteurs-par-plateforme-design.md`).
- La section Dictée des réglages devient active : modèle (télécharger,
  choisir), raccourci, langue, micro.
- La dictée ne tombe jamais en panne : à défaut de tout autre moyen, le
  presse-papiers, et au pire le texte reste dans la pilule avec « Copier ».

## Non-objectifs

- Le Mac (sa dictée Swift reste).
- D'autres modèles de dictée que Parakeet v3 int8 (Whisper small par
  sherpa-onnx est le lot 8 de la spec des moteurs, s'il est gardé).
- La carte graphique (CUDA, DirectML) : processeur seul.
- Les commandes vocales, la ponctuation dictée, la correction après coup.
- Les lecteurs d'écran (hors V1 de l'app GPUI).

## Anti-objectifs (un échec même si « ça marche »)

- La pilule prend le clavier et le texte se colle dans la pilule, ou nulle
  part.
- Le contenu du presse-papiers de l'utilisateur est perdu.
- Une installation qui demande des droits de super-utilisateur, un groupe
  `input` ou une règle udev (l'approche C est écartée pour cela).
- La voix quitte la machine.
- Deux copies d'ONNX Runtime de versions différentes dans le même binaire.
- Une dictée silencieusement cassée sur un bureau : chaque chemin qui
  échoue doit retomber sur le presse-papiers avec un message.

## Approches

- **A. En couches, avec repli (retenue par l'utilisateur).** Pour chaque
  besoin (raccourci global, saisie), le meilleur moyen du bureau, puis un
  repli universel. Pour : marche partout sans rien installer, la mieux
  intégrée. Contre : le plus de code, un chemin à tester par famille de
  bureau.
- B. Presse-papiers seulement : l'utilisateur colle lui-même. Écartée comme
  but (pas la dictée du Mac) ; c'est le repli de A.
- C. Clavier virtuel du noyau (uinput, comme `ydotool`) : un seul chemin
  Linux, mais droits de super-utilisateur ou groupe `input`, une app qui
  peut taper partout, et les dispositions de clavier qui faussent les
  accents. Écartée.

## L'app en fond (décidé par l'utilisateur)

Un raccourci global suppose un processus qui tourne. Aujourd'hui, fermer
la dernière fenêtre quitte l'app (`app/src/lib.rs`, `on_window_closed`).
Comme le Mac, qui vit dans la barre des menus :

- Fermer la fenêtre du lecteur ne quitte plus l'app ; elle reste en fond.
- Une icône dans la zone de notification (StatusNotifierItem sous Linux,
  `Shell_NotifyIcon` sous Windows), avec un menu repris de `MenuContent.swift` :
  Afficher le lecteur, Dicter, Copier la dernière dictée, Réglages…,
  Quitter. Sur un bureau sans zone de notification (GNOME sans extension),
  l'app le détecte et garde l'ancien comportement : fermer la fenêtre
  quitte, et la commande `--dicter` relance l'app.
- « Ouvrir Dysflow à la connexion » (section Démarrage, aujourd'hui grisée)
  fonctionne : fichier `.desktop` dans `~/.config/autostart` (XDG) sous
  Linux, clé `Run` de l'utilisateur sous Windows. L'app lancée ainsi
  démarre en fond, sans fenêtre.
- `dysflow-app --dicter` sans instance qui tourne lance l'app en fond et
  n'ouvre que la pilule.

C'est un lot à part, avant la dictée.

## Les couches de A

### Déclencher : le raccourci global

| Système | Moyen principal | Repli |
|---|---|---|
| Windows | `RegisterHotKey` | — |
| Linux, portail `GlobalShortcuts` (KDE, GNOME ≥ 48, Hyprland) | `org.freedesktop.portal.GlobalShortcuts` (ashpd, déjà dans le graphe pour les réglages) ; le bureau montre sa propre fenêtre pour confirmer ou changer la touche | commande |
| Linux, X11 sans portail | `XGrabKey` (x11rb, déjà dans le graphe de GPUI) | commande |
| Linux, autres (Sway, wlroots sans portail…) | — | commande |

**La commande :** `dysflow-app --dicter` (et `--dicter-annuler`) envoie
l'ordre à l'instance qui tourne. Tout bureau sait associer une commande à
un raccourci ; les réglages affichent la commande exacte à copier, avec
l'endroit où la mettre pour les bureaux connus (GNOME, KDE, Hyprland,
Sway, Xfce…). Elle suppose une **instance unique** : la seconde
`dysflow-app` lancée passe l'ordre à la première par un canal local
(socket Unix dans `$XDG_RUNTIME_DIR` ; tube nommé sous Windows), puis se
termine. Sans instance qui tourne, la commande lance l'app, qui ouvre
aussitôt la dictée.

Défaut : `Ctrl+Alt+D` (comme les réglages l'affichent déjà).

### Saisir : envoyer le collage à l'app cible

| Système | Moyen principal | Repli |
|---|---|---|
| Windows | `SendInput` (Ctrl+V) | presse-papiers + message |
| Linux, portail `RemoteDesktop` (GNOME, KDE) | `NotifyKeyboardKeysym` ; le bureau demande l'autorisation une fois, puis le jeton de restauration la garde | presse-papiers + message |
| Linux, wlroots (Hyprland, Sway…) | protocole `zwp_virtual_keyboard_v1` (celui de `wtype`) | presse-papiers + message |
| Linux, X11 | XTest | presse-papiers + message |

Le choix se fait à l'exécution, dans cet ordre, selon ce que le bureau
annonce ; le premier qui échoue passe au suivant. Le raccourci de collage
est Ctrl+V ; certains terminaux collent par Ctrl+Maj+V : voir « Laissé au
constructeur ».

**Le portail RemoteDesktop (décidé par l'utilisateur : gardé, expliqué).**
Sa fenêtre d'autorisation parle de « contrôle à distance », et le bureau
affiche un indicateur tant que la session est ouverte. Avant la première
demande, Dysflow dit dans ses propres mots ce qui va être demandé et
pourquoi (« Pour coller votre dictée là où vous écrivez, Dysflow doit
pouvoir appuyer sur Ctrl+V à votre place. Votre bureau va vous le
demander. ») ; un refus mène au plancher ci-dessous, sans redemander à
chaque dictée (un bouton dans les réglages relance la demande). La session
ne s'ouvre que le temps du collage, avec le jeton de restauration gardé :
l'indicateur n'apparaît qu'un instant, et l'autorisation n'est demandée
qu'une fois.

**Le presse-papiers sans focus (Wayland).** GPUI n'écrit le presse-papiers
Wayland que si l'une de ses fenêtres a le focus et un « serial » d'appui
(`gpui-pre-linux` 0.3.14, `wayland/client.rs`) ; une pilule sans clavier ne
peut donc ni garder, ni écrire, ni remettre le presse-papiers par GPUI.
*Décision du concepteur :* hors de GPUI, par ordre :
`ext-data-control-v1` / `wlr-data-control-unstable-v1` (KDE, wlroots), puis
le portail `Clipboard` dans la session RemoteDesktop (GNOME, KDE). X11 et
Windows passent par GPUI. **Plancher**, quand aucun de ces moyens n'existe
(GNOME Wayland si l'utilisateur refuse l'autorisation) : la pilule reste
affichée avec le texte et un bouton « Copier » ; le clic donne le serial,
la copie passe par GPUI, et la pilule dit « Texte copié : Ctrl+V pour le
coller ». Rien n'est perdu, la pilule ne vole jamais le clavier.

### La pilule

- Une fenêtre qui **ne prend pas le clavier** et reste au-dessus :
  - Wayland avec `wlr-layer-shell` (KDE, Hyprland, Sway…) : une couche
    `overlay` ancrée en bas, sans clavier (`WindowKind::LayerShell` de GPUI
    0.3.14) ;
  - GNOME (pas de layer-shell) et X11 : une fenêtre sans décoration, non
    focalisable si le système le permet ;
  - Windows : `WS_EX_NOACTIVATE | WS_EX_TOPMOST`.
- Si un système donne quand même le clavier à la pilule, la saisie doit
  rester juste : la pilule part avant le collage (comme sur Mac, 400 ms),
  le focus revient à l'app cible, puis le collage part. Ce cas est mesuré
  sur GNOME.
- Annuler (*décision du concepteur*) : Échap là où il peut se capter sans
  prendre le clavier à l'app cible, pendant la dictée seulement — Windows
  (`RegisterHotKey` temporaire), X11 (`XGrabKey` temporaire) ; partout, un
  clic sur la croix de la pilule (elle prend les clics, pas le clavier) et
  la commande `dysflow-app --dicter-annuler`. Le portail GlobalShortcuts ne
  sert pas pour Échap : il lie une touche une fois pour toutes.
- Position : centrée en bas de l'écran du pointeur quand le système le dit
  (X11, Windows, layer-shell), sinon en bas de l'écran courant.

### Le micro

`cpal` (déjà dans le graphe par rodio), 16 kHz mono f32 vers `Dictation`.
Le micro choisi dans les réglages, sinon celui du système. Sous Windows,
l'accès refusé dans « Confidentialité › Micro » donne le message du Mac
(« Dysflow n'a pas accès au micro : autorisez-le pour dicter ») et un lien
vers ce réglage.

### Le moteur et ONNX Runtime

- `Dictation` et Parakeet v3 int8 (`Runtime::ParakeetSherpa`) dans l'app :
  la feature `stt-sherpa` entre dans l'app sous Linux et Windows ;
  `Runtime::loadable` cesse d'exclure l'app.
- Une seule copie d'ONNX Runtime ≥ 1.31 pour `ort` (Kokoro) et
  `sherpa-onnx` : déjà faite pour le terminal (`sherpa-onnx` en `shared`,
  `scripts/sherpa-onnx.sh`, `examples/ort_single_copy.rs`). Reste à
  construire `dysflow-app` avec les `--config` de sherpa dans
  `scripts/package.sh`, et à retirer `!app_mlx` de `Runtime::loadable`
  (`src/models.rs:771`) pour l'app GPUI ; à vérifier sous Linux et Windows.
- Le modèle (≈ 640 Mo) se télécharge depuis les réglages, ou au premier
  appui (la pilule montre « Installation de la langue… 42 % », comme sur
  Mac).

### Les réglages

La section Dictée (déjà dessinée, grisée) devient active : table des
modèles et bibliothèque, raccourci, langue, micro, « Délai et mémoire ».

- Raccourci (*décision du concepteur*) : sous Windows et X11, un champ qui
  capte une combinaison (comme l'enregistreur du Mac), avec un message si
  la combinaison est déjà prise ; sur les bureaux à portail, un bouton qui
  ouvre la fenêtre du bureau ; ailleurs, la commande à copier. Les touches
  de modification seules (Option droite du Mac) ne sont pas de ce projet.
- Langue (*décision du concepteur*) : Parakeet v3 reconnaît la langue seul
  (`src/stt/sherpa/parakeet.rs`) ; la ligne devient une information,
  « Détectée automatiquement », sans menu. La ligne Autorisations › Micro dit l'état
réel sous Windows ; sous Linux, elle dit qu'il n'y a rien à autoriser
(sauf Flatpak, hors de ce projet). Une ligne « Saisie » dit le moyen
trouvé sur ce bureau (« Collage direct » ou « Par le presse-papiers »).

## Contraintes

- Tout en Rust ; l'interface ne bloque jamais ; tout au clavier ; chaînes
  par `tr!` ; contrastes WCAG ; style Felt (banc `scripts/captures-felt.sh`
  pour la pilule et la section).
- Tests sans fenêtre, sans son, sans focus, **sans micro** (audio fixé en
  entrée), sans raccourci global réel, sans téléchargement. Les couches
  système se testent derrière des traits avec doublures ; les vrais chemins
  se vérifient à la main par l'utilisateur, par bureau.
- `ORT_DISABLE_TELEMETRY=1` partout où ORT se charge.
- Le paquet Linux garde son plancher glibc 2.39.

## Laissé au constructeur

- Le découpage en lots. Ordre proposé : l'app en fond (icône, démarrage,
  instance unique et commande) ; moteur dans l'app (sherpa dans le paquet)
  + micro + pilule avec le plancher « Copier » ; puis chaque couche de
  presse-papiers, de saisie et de raccourci, une famille de bureau à la
  fois.
- La détection du bureau et des portails à l'exécution.
- Les terminaux (Ctrl+Maj+V) : reconnaître la classe de la fenêtre cible
  quand le système la donne, sinon s'en tenir à Ctrl+V.
- Le canal de l'instance unique et son format.
