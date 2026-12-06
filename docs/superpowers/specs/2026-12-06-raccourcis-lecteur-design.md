# Les raccourcis du lecteur dans l'app de bureau (Windows et Linux)

Date : 6 décembre 2026. Branche de départ : `fix/windows-entete-et-collage`.

## Pourquoi

Sur le Mac, Dysflow se pilote depuis n'importe quelle app : on sélectionne
un texte, on fait ⌃⌥Espace, et il est lu ; ⌃⌥S montre ou cache le lecteur.
C'est le cœur de l'app pour une personne dyslexique : ne jamais avoir à
copier-coller dans le lecteur. Sous Windows et Linux, l'app de bureau (GPUI)
n'a que le raccourci de la dictée ; les deux lignes « Lire la sélection » et
« Afficher / masquer le lecteur » des réglages sont grisées (« pas encore
disponible »). L'utilisateur l'a constaté sur son PC Windows : Ctrl+Alt+Espace
ne fait rien, et on ne peut pas changer ces raccourcis.

## Ce qui est décidé par l'utilisateur

- Les deux raccourcis existent sous Windows et Linux, modifiables dans les
  réglages comme celui de la dictée.
- **Approche A, « comme le Mac »** : la sélection est lue d'abord sans
  toucher au presse-papiers (l'accessibilité du système), le Ctrl+C simulé
  n'est qu'un repli, et sans sélection on lit le presse-papiers.

## Buts

1. **Lire la sélection** (Ctrl+Alt+Espace par défaut) : depuis n'importe
   quelle app, le texte sélectionné s'ouvre dans le lecteur et la lecture
   démarre. Sans sélection, le presse-papiers (texte, ou image reconnue par
   l'OCR, comme le bouton Coller du lecteur).
2. **Afficher / masquer le lecteur** (Ctrl+Alt+S par défaut).
3. Les deux raccourcis **modifiables** dans Réglages › Raccourcis, avec le
   même enregistreur et les mêmes messages que celui de la dictée.
4. Les mêmes moyens que la dictée selon le système : prise directe (Windows,
   X11), portail `GlobalShortcuts` (GNOME, KDE), ligne à copier dans la
   config (Hyprland), commande (ailleurs).

## Non-buts

- L'icône de l'app qui a le clavier dans la pilule de la dictée : lot à part.
- Le Mac : rien ne change.
- Les mises à jour automatiques, l'installeur Windows : lots à part.
- Un raccourci « lire le presse-papiers » séparé.

## Anti-buts (échec même si ça « marche »)

- **Écraser le presse-papiers de l'utilisateur.** Tout Ctrl+C simulé
  remet le presse-papiers exactement comme avant (c'est ce que le bout en
  bout vérifie), et la remise porte les marqueurs « transitoires » : elle
  n'entre pas dans l'historique Win+V. Limite connue : la copie faite par
  l'app cible elle-même, que Dysflow ne contrôle pas, peut y entrer.
- **Lire un mot de passe.** Champ de mot de passe : rien n'est lu ni copié.
- **Envoyer Ctrl+C à Dysflow lui-même**, ou à une app où Ctrl+C sans
  sélection copie la ligne entière (VS Code, JetBrains) quand l'app a déjà
  répondu « rien de sélectionné ».
- **Voler un raccourci** d'une autre app sans le dire : une prise refusée
  se voit sur sa ligne, comme pour la dictée.
- **Un fil ou un minuteur qui tourne au repos** : rien ne s'éveille entre
  deux appuis (le bout en bout mesure déjà le processeur au repos).

## Comportement attendu

### Lire la sélection

Comme `ReadFlow.swift` du Mac. Une chaîne de sources, essayées dans l'ordre ;
la première qui répond l'emporte :

| Réponse d'une source | Suite |
|---|---|
| du texte | il s'ouvre (source « sélection »), le lecteur s'affiche, la lecture démarre |
| « rien de sélectionné » (l'app l'a dit) | le presse-papiers, sans Ctrl+C |
| « je ne sais pas » | la source suivante ; après la dernière, le presse-papiers |
| veto « champ sécurisé » | message « Champ sécurisé : rien n'est lu », rien d'autre |
| veto « Dysflow au premier plan » | message « Dysflow est devant : sélectionnez du texte dans une autre app » |

Le presse-papiers : texte → ouvert (source « presse-papiers ») ; image →
OCR (le même chemin que le bouton Coller du lecteur) ; vide → message
« Sélectionnez ou copiez du texte ». Les messages sont ceux du Mac, traduits
(fr/en), affichés dans le lecteur qui s'ouvre.

Les sources par système :

- **Windows**
  1. *UI Automation* : l'élément qui a le focus (`GetFocusedElement`) ;
     `IsPassword` → veto ; processus = Dysflow → veto ; `TextPattern` →
     `GetSelection` : texte non vide → texte, vide → « rien de
     sélectionné » ; pas de `TextPattern` → « je ne sais pas ».
  2. *Ctrl+C simulé* : l'app au premier plan n'est pas Dysflow ; le
     presse-papiers est sauvé (le code de `dictation::windows_paste`, formats
     et marqueurs « transitoires » compris), Ctrl+C envoyé (après relâchement
     d'Alt, Maj, Win, comme le collage), attente du changement de
     `GetClipboardSequenceNumber` (250 ms au plus), lecture du texte, puis
     le presse-papiers remis. Rien n'a changé → « je ne sais pas ».
- **Linux, X11** : la sélection *primaire* (le texte surligné, celui du
  clic du milieu) → texte ; vide → « je ne sais pas ». Pas de Ctrl+C.
- **Linux, Wayland avec `ext-data-control` / `wlr-data-control`** (Hyprland,
  Sway, KDE) : la sélection primaire par ce protocole, sans focus (le
  module `dictation::wayland` a déjà la connexion data-control) ; puis le
  presse-papiers par le même protocole.
- **Linux, Wayland sans data-control** (GNOME) : une app sans focus ne peut
  lire ni la primaire ni le presse-papiers. Le raccourci affiche d'abord le
  lecteur ; une fois qu'il a le focus, la primaire puis le presse-papiers
  sont lus par GPUI (`read_from_primary`, `read_from_clipboard`).

Un deuxième appui pendant qu'une capture court est ignoré (comme `readGate`
du Mac). Si une lecture est en cours, le nouveau texte la remplace.

### Afficher / masquer le lecteur

Comme ⌃⌥S du Mac :
- lecteur fermé, réduit, ou derrière une autre fenêtre → il s'affiche
  devant, à sa dernière taille et place ;
- lecteur visible et au premier plan → il se masque : la lecture se met en
  pause, le document et la position restent (le prochain affichage les
  retrouve). Masquer n'est pas fermer : fermer (✕) continue de vider le
  lecteur et d'arrêter la lecture, comme aujourd'hui.

### Les réglages

Réglages › Raccourcis garde ses trois lignes (Lire la sélection, Afficher /
masquer le lecteur, Dicter). Les deux premières deviennent actives, avec
l'enregistreur et les états de la ligne de la dictée (prise, refusée car
tenue par une autre app, perdue, ligne Hyprland à copier, portail). Une
combinaison déjà prise par une autre ligne de Dysflow est refusée avec un
message qui nomme cette ligne.

La configuration gagne `read_shortcut` (défaut `Ctrl+Alt+Space`) et
`reader_shortcut` (défaut `Ctrl+Alt+S`) dans `[app]` ; une config d'avant
les lit avec ces défauts.

### Les commandes

Comme `--dicter` : `dysflow-app --lire` et `dysflow-app --lecteur`, transmises
à l'instance en cours (deux nouveaux `Order`, version du protocole
d'instance montée). Ce sont elles que la ligne Hyprland et le repli
« commande » lient.

### Le journal

Chaque appui et son issue dans `dysflow-app.log` : quelle source a répondu
et comment (« UIA : texte, 312 caractères », « UIA : rien de sélectionné »,
« Ctrl+C : rien n'a changé », « veto : champ sécurisé »), jamais le texte
lui-même.

## Les choix faits pour le constructeur (à vérifier par l'utilisateur)

1. **Masquer = réduire, avec la pause.** La fenêtre est réduite (pas
   fermée) : l'entité du lecteur, son document et sa position restent
   vivants, sans changer leur propriété. « Visible et au premier plan » se
   lit par `is_window_active` de GPUI. Là où GPUI ne sait pas réduire (un
   compositeur Wayland qui l'ignore), le raccourci ne fait qu'afficher.
2. **GNOME sans data-control : la primaire après le focus.** GTK et Qt
   gardent la sélection primaire quand leur fenêtre perd le focus ; le
   lecteur la lit donc une fois devant. Une app qui désélectionne en
   perdant le focus retombe sur le presse-papiers. Pas d'AT-SPI dans ce lot.
3. **Windows : sans `TextPattern`, Ctrl+C sans liste d'exclusion.** Chrome
   et Edge exposent UI Automation ; les apps Electron sans accessibilité
   passent par Ctrl+C. Si rien n'est sélectionné dans VS Code, il copie la
   ligne et c'est elle qui est lue : accepté, comme sur le Mac quand
   l'accessibilité ne répond pas.
4. **Le portail : une seule session pour les trois raccourcis.**
   `BindShortcuts` reçoit la liste des trois. Pendant l'enregistreur d'une
   ligne, les trois prises sont suspendues (une combinaison tapée ne
   déclenche rien), puis reprises. Échap reste pris seulement pendant la
   dictée.
5. **Le protocole d'instance monte de version.** Une instance plus ancienne
   répond « autre version », et `--lire` dit alors de redémarrer Dysflow
   (le message existant de `Answer::Version`).
6. **Wayland data-control.** `ext-data-control-v1` et `wlr-data-control`
   (version 2 et plus) portent tous deux la primaire ; sans elle, le
   presse-papiers seul, sans message de plus.

## Approches considérées

- **A. Comme le Mac (choisie par l'utilisateur)** : accessibilité d'abord,
  Ctrl+C en repli, presse-papiers enfin. Le presse-papiers est le moins
  souvent touché, et « rien de sélectionné » est su sans Ctrl+C ; plus de
  code (UI Automation, primaire sous Linux).
- **B. Ctrl+C partout, puis remise du presse-papiers** : plus simple, mais
  le presse-papiers change à chaque lecture, et sans sélection certaines apps
  copient la ligne entière. Écartée par l'utilisateur.
- **C. Presse-papiers seul** (l'utilisateur copie lui-même) : trop loin du
  Mac, écartée d'emblée.

## Contraintes

- Les règles du dépôt : essais sans tête (aucune vraie fenêtre, aucun vrai
  raccourci, presse-papiers, D-Bus ou portail dans les essais ; des
  doublures derrière des traits, comme `Grabber`, `ShortcutPortal`,
  `Deliverer`). Le vrai Windows est essayé par
  `scripts/bout-en-bout-windows.ps1` sur la CI.
- Le service des raccourcis (`hotkey::service`) gère aujourd'hui une seule
  combinaison ; il doit en tenir trois, chacune avec son état, sans
  dupliquer sa logique (reprises, suspension pendant l'enregistreur, Échap
  pris seulement pendant la dictée).
- UI Automation demande COM : la crate `windows` (déjà dans Cargo.lock par
  GPUI, même version), hors du fil de l'interface, sur un fil COM à soi.
- Le code Windows se vérifie depuis le Mac par un crate de contrôle
  (`cargo clippy --target x86_64-pc-windows-msvc`) ; le tout sur la CI.

## Ce qui est laissé au constructeur

- Le découpage du service des raccourcis en trois (une table d'actions, un
  service par action, ou autre), tant que les états et messages restent ceux
  de la dictée.
- Le fil COM de UI Automation (un fil durable ou un par appui).
- Les étapes ajoutées au bout en bout Windows (au moins : une sélection dans
  le Bloc-notes lue par Ctrl+Alt+Espace, le presse-papiers intact après ;
  Ctrl+Alt+S qui masque puis ré-affiche le lecteur).
