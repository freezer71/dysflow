#!/bin/sh
# Installe Dysflow en une commande, depuis la dernière publication GitHub :
#
#   curl -fsSL https://dysflow.koumalabs.org/install.sh | sh
#
# Sur un Mac à puce Apple : l'app dans /Applications (ou ~/Applications), et la
# commande `dysflow` qui l'ouvre. Sous Linux (x86_64, ARM64) : le lecteur au
# terminal dans ~/.local/lib/dysflow, et la commande `dysflow`. L'empreinte
# SHA-256 de chaque archive est vérifiée avant d'installer quoi que ce soit.
#
# Relancé, il met à jour : la dernière version remplace l'installée (modèles et
# réglages restent), ou il dit qu'elle est déjà là. `dysflow --update` le
# relance.
#
#   … | sh -s -- --force         réinstalle même si la version est déjà là
#   … | sh -s -- --uninstall     retire Dysflow, ses modèles et ses réglages
#                                 (--desinstaller marche aussi)
#   … | sh -s -- --uninstall --keep-data
#                                 retire Dysflow mais garde modèles et réglages
#
# DYSFLOW_VERSION=0.6.0 : une version précise plutôt que la dernière (0.6.0 ou
# plus : avant, le lecteur s'appelait sillage, et avant encore sillon).
# PREFIX=/usr/local    : où poser la commande (défaut ~/.local).
#
# Les messages sont en anglais, sauf en français si LC_ALL, LC_MESSAGES ou LANG
# (le premier qui n'est pas vide) a pour langue fr : même règle que le
# terminal et l'app.
#
# Pour compiler depuis les sources, voir scripts/install.sh et
# scripts/build-macos.sh.
# Apostrophes typographiques voulues dans les messages ; $PATH affiché tel quel.
# shellcheck disable=SC1112,SC2016
set -eu
# Défense en profondeur : aucun ONNX Runtime lancé d'ici (le binaire du
# paquet : --version, --show-config, --check-kokoro) n'écrit ni n'envoie sa
# télémétrie (onnx::NO_TELEMETRY).
export ORT_DISABLE_TELEMETRY=1

# DYSFLOW_DEPOT : un autre dépôt (ou un serveur local, pour les tests).
DEPOT="${DYSFLOW_DEPOT:-https://github.com/freezer71/dysflow}"
PREFIX="${PREFIX:-$HOME/.local}"

# La langue : ce qui précède le premier _, -, . ou @ du premier de LC_ALL,
# LC_MESSAGES, LANG qui n'est pas vide ; fr (sans tenir compte de la casse) →
# français, tout le reste (C, POSIX, rien) → anglais.
langue=""
for variable in "${LC_ALL:-}" "${LC_MESSAGES:-}" "${LANG:-}"; do
    if [ -n "$variable" ]; then
        langue=$variable
        break
    fi
done
langue=$(printf '%s' "$langue" | sed 's/[_.@-].*//' | tr '[:upper:]' '[:lower:]')
FR=""
if [ "$langue" = fr ]; then FR=1; fi
# t "English" "Français" : le message dans la langue choisie.
t() { if [ -n "$FR" ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

if [ -t 2 ]; then
    gras=$(printf '\033[1m') ; vert=$(printf '\033[32m') ; rouge=$(printf '\033[31m') ; fin=$(printf '\033[0m')
else
    gras="" ; vert="" ; rouge="" ; fin=""
fi
etape() { printf '%s›%s %s\n' "$gras" "$fin" "$*" >&2; }
echec() { printf '%s%s%s %s\n' "$rouge" "$(t 'Error:' 'Erreur :')" "$fin" "$*" >&2; exit 1; }

# Les anciens noms : sillage (de 0.3.0 à 0.5.0), sillon (jusqu'à 0.2.1). Leur
# app, leur commande et leur dossier, s'ils viennent d'eux. Leurs modèles et
# réglages, eux, sont repris par Dysflow au premier lancement. Jamais en test
# (DYSFLOW_APPLICATIONS).
retirer_anciens() {
    [ -z "${DYSFLOW_APPLICATIONS:-}" ] || return 0
    for nom in sillage sillon; do
        ancienne="$PREFIX/bin/$nom"
        if [ -L "$ancienne" ] && readlink "$ancienne" | grep -q "lib/$nom/$nom"; then
            rm -f "$ancienne"
        elif [ -f "$ancienne" ] && grep -q "ouvre l'app" "$ancienne" 2>/dev/null; then
            rm -f "$ancienne"
        fi
        rm -rf "${PREFIX:?}/lib/${nom:?}"
        [ "$(uname -s)" = Darwin ] || continue
        App="$(printf '%s' "$nom" | cut -c1 | tr '[:lower:]' '[:upper:]')$(printf '%s' "$nom" | cut -c2-)"
        osascript -e "quit app \"$App\"" >/dev/null 2>&1 || true
        for vieille in "/Applications/$App.app" "$HOME/Applications/$App.app"; do
            if [ -d "$vieille" ]; then
                rm -rf "$vieille" && etape "$(t "Old app removed: $vieille" "Ancienne app retirée : $vieille")"
            fi
        done
    done
}

# --uninstall (ou --desinstaller) : retire ce que ce script a posé, et aussi ce
# que le lecteur a rangé chez l'utilisateur (modèles, réglages, positions,
# cache) : les modèles pèsent des gigaoctets, inutile de les laisser derrière
# une app partie. --keep-data les garde, pour une réinstallation.
FORCER=""
DESINSTALLER=""
GARDER=""
for option in "$@"; do
    case "$option" in
    --force) FORCER=1 ;;
    --uninstall | --desinstaller) DESINSTALLER=1 ;;
    --keep-data | --garder-donnees) GARDER=1 ;;
    *) echec "$(t "unknown option: $option (--force, --uninstall, --keep-data)" "option inconnue : $option (--force, --uninstall, --keep-data)")" ;;
    esac
done

# Les répertoires du lecteur qui existent, un par ligne : configuration,
# données (dont les modèles) et cache, sous le nom actuel comme sous les
# anciens (src/paths.rs). Sous macOS, config et données sont tous deux dans
# Application Support.
repertoires_du_lecteur() {
    if [ "$(uname -s)" = Darwin ]; then
        set -- "$HOME/Library/Application Support" "$HOME/Library/Caches"
    else
        set -- "${XDG_CONFIG_HOME:-$HOME/.config}" "${XDG_DATA_HOME:-$HOME/.local/share}" "${XDG_CACHE_HOME:-$HOME/.cache}"
    fi
    for base in "$@"; do
        for nom in dysflow sillage sillon rs-reader; do
            if [ -d "$base/$nom" ]; then printf '%s\n' "$base/$nom"; fi
        done
    done
}

# bin/dysflow-app, seulement s'il est notre lien vers ../lib/dysflow/dysflow-app
# (comme scripts/install.sh) : un fichier ou un lien d'ailleurs reste.
retirer_lien_app() {
    lien="$PREFIX/bin/dysflow-app"
    if [ -L "$lien" ] && [ "$(readlink "$lien")" = ../lib/dysflow/dysflow-app ]; then
        rm -f "$lien"
    fi
}

# L'entrée du bureau et les icônes que dysflow-app pose (--entree-bureau, et
# le portail du raccourci) : les lanceurs n'afficheraient plus qu'une entrée
# morte.
retirer_entree_bureau() {
    donnees=${XDG_DATA_HOME:-}
    case "$donnees" in /*) ;; *) donnees="$HOME/.local/share" ;; esac
    rm -f "$donnees/applications/org.koumalabs.Dysflow.desktop" \
        "$donnees/icons/hicolor/scalable/apps/org.koumalabs.Dysflow.svg" \
        "$donnees/icons/hicolor/512x512/apps/org.koumalabs.Dysflow.png"
}

if [ -n "$DESINSTALLER" ]; then
    if [ "$(uname -s)" = Darwin ]; then
        osascript -e 'quit app "Dysflow"' >/dev/null 2>&1 || true
        rm -rf /Applications/Dysflow.app "$HOME/Applications/Dysflow.app"
    else
        rm -rf "$PREFIX/lib/dysflow"
        # Le lien de l'app de bureau (paquet Linux qui la porte), seulement
        # s'il est le nôtre : un autre bin/dysflow-app reste.
        retirer_lien_app
        retirer_entree_bureau
    fi
    rm -f "$PREFIX/bin/dysflow"
    retirer_anciens
    printf '%s✓ %s%s\n' "$vert$gras" "$(t 'Dysflow is uninstalled.' 'Dysflow est désinstallé.')" "$fin" >&2
    repertoires=$(repertoires_du_lecteur)
    if [ -n "$GARDER" ]; then
        if [ -n "$repertoires" ]; then
            printf '%s\n%s\n' "$(t 'Models and settings stay in:' 'Les modèles et les réglages restent dans :')" "$repertoires" >&2
        fi
        exit 0
    fi
    if [ -n "$repertoires" ]; then
        ko=$(printf '%s\n' "$repertoires" | while IFS= read -r rep; do du -sk "$rep" 2>/dev/null | cut -f1; done | awk '{ s += $1 } END { print s + 0 }')
        printf '%s\n' "$repertoires" | while IFS= read -r rep; do rm -rf "${rep:?}"; done
        # 1.2 GB en anglais, 1,2 Go en français.
        taille=$(awk -v ko="$ko" -v fr="$FR" 'BEGIN {
            if (ko >= 1048576) { t = sprintf("%.1f %s", ko / 1048576, fr ? "Go" : "GB"); if (fr) sub(/\./, ",", t) }
            else t = sprintf("%d %s", ko / 1024, fr ? "Mo" : "MB")
            print t }')
        printf '%s\n' "$(t "Models, settings and cache removed ($taille freed)." "Modèles, réglages et cache retirés ($taille libérés).")" >&2
    fi
    # Les préférences de l'app (UserDefaults) et ce que macOS range à son nom.
    if [ "$(uname -s)" = Darwin ] && [ -z "${DYSFLOW_APPLICATIONS:-}" ]; then
        for domaine in fr.dysflow.app fr.sillage.app fr.sillon.app; do
            defaults delete "$domaine" >/dev/null 2>&1 || true
            rm -rf "$HOME/Library/Caches/$domaine" "$HOME/Library/HTTPStorages/$domaine" \
                "$HOME/Library/Saved Application State/$domaine.savedState"
        done
    fi
    exit 0
fi

command -v curl >/dev/null 2>&1 || echec "$(t 'curl is required' 'curl est nécessaire')"
command -v tar >/dev/null 2>&1 || echec "$(t 'tar is required' 'tar est nécessaire')"

# La version : celle demandée, sinon celle de la dernière publication (la
# redirection de /releases/latest donne son tag, sans passer par l'API).
if [ -n "${DYSFLOW_VERSION:-}" ]; then
    version=${DYSFLOW_VERSION#v}
    case "$version" in
    0.[0-5].*) echec "$(t "Dysflow starts at 0.6.0 (before, it was called sillage)" "Dysflow commence à 0.6.0 (avant, il s'appelait sillage)")" ;;
    esac
else
    tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$DEPOT/releases/latest") \
        || echec "$(t 'cannot reach GitHub' 'impossible de joindre GitHub')"
    version=${tag##*/v}
    case "$version" in
    "" | */*) echec "$(t "no release found at $DEPOT/releases" "aucune publication trouvée sur $DEPOT/releases")" ;;
    esac
fi

systeme=$(uname -s)
arch=$(uname -m)
# Un terminal sous Rosetta répond x86_64 sur un Mac à puce Apple.
if [ "$systeme" = Darwin ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ]; then
    arch=arm64
fi
case "$systeme/$arch" in
Darwin/arm64) archive="dysflow-macos-arm64.zip" ;;
Darwin/*) echec "$(t 'the app needs an Apple silicon Mac (M1 or later)' "l'app demande un Mac à puce Apple (M1 et suivants)")" ;;
Linux/x86_64 | Linux/amd64) archive="dysflow-linux-x86_64.tar.gz" ;;
Linux/aarch64 | Linux/arm64) archive="dysflow-linux-aarch64.tar.gz" ;;
*) echec "$(t "$systeme $arch is not supported (Apple silicon macOS, Linux x86_64 or ARM64)" "$systeme $arch n'est pas pris en charge (macOS à puce Apple, Linux x86_64 ou ARM64)")" ;;
esac

# Déjà à jour ? La version de l'app (Info.plist) ou du binaire installé.
installee=""
if [ "$systeme" = Darwin ]; then
    for dossier in ${DYSFLOW_APPLICATIONS:+"$DYSFLOW_APPLICATIONS"} /Applications "$HOME/Applications"; do
        plist="$dossier/Dysflow.app/Contents/Info.plist"
        if [ -f "$plist" ]; then
            installee=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist" 2>/dev/null || true)
            break
        fi
    done
elif [ -x "$PREFIX/lib/dysflow/dysflow" ]; then
    installee=$("$PREFIX/lib/dysflow/dysflow" --version 2>/dev/null | cut -d' ' -f2 || true)
fi
if [ -n "$installee" ] && [ "$installee" = "$version" ] && [ -z "$FORCER" ]; then
    printf '%s✓ %s%s\n' "$vert$gras" "$(t "Dysflow $version is already up to date." "Dysflow $version est déjà à jour.")" "$fin" >&2
    printf '%s %scurl -fsSL https://dysflow.koumalabs.org/install.sh | sh -s -- --force%s\n' "$(t 'To reinstall anyway:' 'Pour réinstaller quand même :')" "$gras" "$fin" >&2
    exit 0
fi
if [ -n "$installee" ] && [ "$installee" != "$version" ]; then
    etape "$(t "Updating: $installee → $version" "Mise à jour : $installee → $version")"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

url="$DEPOT/releases/download/v$version/$archive"
etape "$(t "Downloading Dysflow $version ($archive)" "Téléchargement de Dysflow $version ($archive)")"
curl -fL --progress-bar -o "$tmp/$archive" "$url" || echec "$(t "download failed: $url" "téléchargement impossible : $url")"
curl -fsSL -o "$tmp/$archive.sha256" "$url.sha256" || echec "$(t "checksum not found: $url.sha256" "empreinte introuvable : $url.sha256")"

attendue=$(cut -d' ' -f1 <"$tmp/$archive.sha256")
if command -v sha256sum >/dev/null 2>&1; then
    obtenue=$(sha256sum "$tmp/$archive" | cut -d' ' -f1)
else
    obtenue=$(shasum -a 256 "$tmp/$archive" | cut -d' ' -f1)
fi
[ "$attendue" = "$obtenue" ] || echec "$(t 'the archive checksum does not match: corrupted download' "l'empreinte de l'archive ne correspond pas : téléchargement corrompu")"
etape "$(t 'SHA-256 checksum verified' 'Empreinte SHA-256 vérifiée')"

mkdir -p "$PREFIX/bin"
retirer_anciens

if [ "$systeme" = Darwin ]; then
    # /Applications si on peut y écrire, sinon ~/Applications : jamais de sudo.
    # DYSFLOW_APPLICATIONS (tests) : un autre dossier, sans fermer ni ouvrir l'app.
    apps=${DYSFLOW_APPLICATIONS:-/Applications}
    if [ ! -w "$apps" ]; then
        apps="$HOME/Applications"
        mkdir -p "$apps"
    fi
    if [ -z "${DYSFLOW_APPLICATIONS:-}" ] && pgrep -xq Dysflow; then
        etape "$(t 'Closing Dysflow, which is open' 'Fermeture de Dysflow, ouvert')"
        osascript -e 'quit app "Dysflow"' >/dev/null 2>&1 || true
        sleep 1
    fi
    ditto -x -k "$tmp/$archive" "$tmp/app"
    [ -d "$tmp/app/Dysflow.app" ] || echec "$(t 'the archive does not contain Dysflow.app' "l'archive ne contient pas Dysflow.app")"
    rm -rf "$apps/Dysflow.app"
    mv "$tmp/app/Dysflow.app" "$apps/"
    # Téléchargée par curl, l'app n'est pas mise en quarantaine ; on retire
    # quand même l'attribut, au cas où.
    xattr -dr com.apple.quarantine "$apps/Dysflow.app" 2>/dev/null || true
    etape "$(t "Dysflow.app installed in $apps" "Dysflow.app installée dans $apps")"

    # La commande `dysflow`, qui ouvre l'app — sauf si elle est déjà le
    # lecteur au terminal (installé depuis les sources), qu'on ne remplace pas.
    commande="$PREFIX/bin/dysflow"
    if [ -L "$commande" ] && readlink "$commande" | grep -q 'lib/dysflow/dysflow'; then
        etape "$(t "$commande is the terminal reader: left as is" "$commande est le lecteur au terminal : laissé tel quel")"
    else
        introuvable=$(t 'not found' 'introuvable')
        cat >"$commande" <<EOF
#!/bin/sh
$(t "# The Mac \`dysflow\` command: opens the app, not the terminal.
# Installed by install.sh. To remove it: rm \"$commande\"" "# La commande \`dysflow\` du Mac : ouvre l'app, pas le terminal.
# Installée par install.sh. Pour la retirer : rm \"$commande\"")
APP="\${DYSFLOW_APP:-$apps/Dysflow.app}"
if [ "\${1:-}" = --update ]; then
    curl -fsSL https://dysflow.koumalabs.org/install.sh | PREFIX="$PREFIX" sh
    exit
fi
[ -d "\$APP" ] || { echo "Dysflow: \$APP $introuvable" >&2; exit 1; }
[ \$# -eq 0 ] && exec open -a "\$APP"
exec open -a "\$APP" -- "\$@"
EOF
        chmod +x "$commande"
    fi
    [ -n "${DYSFLOW_APPLICATIONS:-}" ] || open "$apps/Dysflow.app" 2>/dev/null || true
else
    mkdir "$tmp/paquet"
    tar -xzf "$tmp/$archive" -C "$tmp/paquet"
    # Un seul dossier dans l'archive (dysflow-<version>-linux-<arch>).
    dossier=$(find "$tmp/paquet" -mindepth 1 -maxdepth 1 -type d | head -1)
    if [ -z "$dossier" ] || [ ! -x "$dossier/dysflow" ]; then
        echec "$(t 'the archive does not contain the dysflow binary' "l'archive ne contient pas le binaire dysflow")"
    fi
    # Le binaire exige ses bibliothèques (la dictée : sherpa-onnx, à côté de
    # lui) : il doit démarrer depuis l'archive avant de remplacer quoi que ce
    # soit.
    "$dossier/dysflow" --version >/dev/null 2>&1 \
        || echec "$(t 'the binary of the archive does not start (a library of the package is missing): nothing was replaced' "le binaire de l'archive ne démarre pas (il manque une bibliothèque du paquet) : rien n'est remplacé")"
    mkdir -p "$PREFIX/lib"
    rm -rf "$PREFIX/lib/dysflow"
    mv "$dossier" "$PREFIX/lib/dysflow"
    ln -sfn ../lib/dysflow/dysflow "$PREFIX/bin/dysflow"
    # L'app de bureau, quand le paquet la porte : son lien comme celui du
    # terminal ; sinon, un ancien lien vers elle ne pointerait sur rien.
    if [ -x "$PREFIX/lib/dysflow/dysflow-app" ]; then
        ln -sfn ../lib/dysflow/dysflow-app "$PREFIX/bin/dysflow-app"
        # L'entrée des lanceurs (touche Super) et l'icône, dès maintenant :
        # sans fenêtre, sans instance.
        "$PREFIX/lib/dysflow/dysflow-app" --entree-bureau \
            || etape "$(t 'Warning: the launcher entry was not installed' "Attention : l'entrée des lanceurs n'a pas été installée")"
    else
        retirer_lien_app
        retirer_entree_bureau
    fi
    etape "$(t "Installed in $PREFIX/lib/dysflow" "Installé dans $PREFIX/lib/dysflow")"
    "$PREFIX/bin/dysflow" --check-kokoro >/dev/null 2>&1 \
        || etape "$(t "Warning: Kokoro does not load ($PREFIX/bin/dysflow --check-kokoro); the system voice will be used instead" "Attention : Kokoro ne se charge pas ($PREFIX/bin/dysflow --check-kokoro) ; la voix du système lira")"
fi

printf '\n%s✓ %s%s\n' "$vert$gras" "$(t "Dysflow $version is installed." "Dysflow $version est installé.")" "$fin" >&2
case ":$PATH:" in
*":$PREFIX/bin:"*) ;;
*)
    printf '\n%s\n' "$(t "$PREFIX/bin is not in your PATH. Add this to your ~/.zshrc or ~/.bashrc:" "$PREFIX/bin n’est pas dans votre PATH. Ajoutez à votre ~/.zshrc ou ~/.bashrc :")" >&2
    printf '  export PATH="%s/bin:$PATH"\n' "$PREFIX" >&2
    ;;
esac
if [ "$systeme" = Darwin ]; then
    printf '\n%s\n' "$(t 'Dysflow is open in the menu bar. The Kokoro voice is installed automatically.' 'Dysflow est ouvert dans la barre des menus. La voix Kokoro s’installe toute seule.')" >&2
    printf '%s %sdysflow document.pdf%s\n' "$(t 'To read a file:' 'Pour lire un fichier :')" "$gras" "$fin" >&2
else
    printf '\n%s %sdysflow document.md%s   ·   cat notes.md | dysflow\n' "$(t 'To read a file:' 'Pour lire un fichier :')" "$gras" "$fin" >&2
    printf '%s\n' "$(t 'The Kokoro voice (108 MB) is downloaded automatically the first time you read.' 'La voix Kokoro (108 Mo) se télécharge toute seule à la première lecture.')" >&2
    printf '%s %sdysflow --install-model parakeet_tdt_v3_int8%s, %s %sdysflow --transcribe note.wav%s\n' \
        "$(t 'To dictate a file:' 'Pour dicter un fichier :')" "$gras" "$fin" "$(t 'then' 'puis')" "$gras" "$fin" >&2
fi
printf '%s %scurl -fsSL https://dysflow.koumalabs.org/install.sh | sh -s -- --uninstall%s\n' "$(t 'To uninstall:' 'Pour désinstaller :')" "$gras" "$fin" >&2
