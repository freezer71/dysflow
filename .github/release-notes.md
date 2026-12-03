Lecteur à voix haute fait pour être suivi des yeux : markdown, PDF et images
(reconnaissance de texte), lus par Kokoro, sur votre machine.

## Nouveau en 0.7.1

- **Mac** : la dictée colle son texte dans l'application qui a le clavier,
  même après un clic dans le lecteur (elle le copiait parfois sans le
  coller).
- **Linux** : l'icône de Dysflow apparaît dans les lanceurs et la barre des
  tâches ; l'installation pose l'entrée des lanceurs tout de suite.

## Nouveau en 0.7.0

- **L'app de bureau sous Linux** (`dysflow-app`) : elle vit en fond, avec
  une seule instance.
- **La dictée sous Linux**, comme sur Mac : un raccourci global, une pilule
  qui montre le texte, et le texte collé tout seul sous Hyprland et wlroots
  (ailleurs, il est dans le presse-papiers). Tout se calcule sur le
  processeur, sans réseau.
- **Plus de modèles sur le processeur** :
  - pour la dictée, Whisper small et Whisper large-v3-turbo, en 99 langues,
    à côté de Parakeet ;
  - pour la lecture, les voix Piper Siwis (français) et Alba (anglais
    britannique).

## Installer

**Mac (puce Apple) et Linux (x86_64, ARM64)**, une seule commande :

```bash
curl -fsSL https://dysflow.koumalabs.org/install.sh | sh
```

Elle choisit l'archive de votre système, vérifie son empreinte SHA-256 et
installe sans `sudo` : l'app dans `/Applications` et la commande `dysflow` sur
Mac ; sous Linux, dans `~/.local`, le lecteur au terminal (`dysflow`) et
l'app de bureau (`dysflow-app`).

**Ou, sur Mac, le `.dmg`** ci-dessous : l'ouvrir, glisser Dysflow dans
Applications. L'app est signée et notariée par Apple : elle s'ouvre sans
alerte. Au premier lancement, une fenêtre demande le micro et
l'Accessibilité.

**La voix Kokoro se télécharge toute seule** au premier lancement ; la voix du
système lit en attendant.

## Prérequis

- Mac : puce Apple (M1 et suivants), macOS 14 ou plus ; la dictée demande
  macOS 26 ;
- Linux : glibc 2.39 ou plus (Ubuntu 24.04, Debian 13, Fedora 40 ou plus
  récents), ALSA (`libasound2`).

## Désinstaller

```bash
curl -fsSL https://dysflow.koumalabs.org/install.sh | sh -s -- --uninstall
```

Chaque archive a son empreinte SHA-256 (`.sha256`).
