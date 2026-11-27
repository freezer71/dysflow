#!/usr/bin/env bash
# Le banc de captures « Felt » : les mêmes scènes rendues par l'app Mac et
# par l'app GPUI, sans aucune fenêtre visible, pour les comparer à l'œil.
#
#   ./scripts/captures-felt.sh            # target/captures-felt/<date-heure>
#   ./scripts/captures-felt.sh dossier    # ailleurs
#   DYSFLOW_CAPTURES_SEUIL=24 ./scripts/captures-felt.sh   # écart toléré (0-255)
#
# Produit, dans le dossier :
#   mac/<scène>-<variante>.png    l'app Mac (macos/Tests/FeltCapturesTests.swift)
#   gpui/<scène>-<variante>.png   l'app GPUI (app/tests/captures.rs)
#   cote-a-cote/…png              le Mac à gauche, GPUI à droite, même échelle
#   diff/…png                     en rouge, les pixels qui diffèrent (× 4)
#   rapport.txt                   par scène, la part des pixels qui diffèrent
#   mac.log, gpui.log             la sortie des deux tests
#
# Variantes : clair, sombre, contraste. Scènes : lecture-repos,
# lecture-en-cours (pause au 12e mot), vide, sommaire (ouvert), recherche
# (« pa » validée : « 1 / 3 »), aide (les raccourcis), edition (l'éditeur
# ouvert), reglages-<section> (chaque section de la fenêtre des réglages,
# 880 × 640), reglages-bibliotheque-modeles et reglages-bibliotheque-voix
# (les feuilles de la Dictée et de la Voix, 760 × 680, sur des voix et des
# modèles de doublure). Toutes à 2 pixels par point. Le texte :
# tests/fixtures/felt-captures.md.
#
# Côté Mac : ./scripts/test-macos.sh, l'hôte des tests sans fenêtre visible ;
# le dossier de sortie passe par TEST_RUNNER_DYSFLOW_CAPTURES_DIR (xcodebuild
# le remet à l'hôte sous le nom DYSFLOW_CAPTURES_DIR). Si macos/Generated
# manque : ./scripts/build-ffi.sh d'abord. Côté GPUI : cargo test, la
# plateforme de test de GPUI et le rendu Metal hors écran. Les deux builds
# se suivent, jamais en même temps.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD

dir=${1:-target/captures-felt/$(date +%Y%m%d-%H%M%S)}
mkdir -p "$dir"
dir=$(cd "$dir" && pwd)
rm -rf "$dir/mac" "$dir/gpui" "$dir/cote-a-cote" "$dir/diff" "$dir/rapport.txt"
mkdir -p "$dir/mac" "$dir/gpui"

export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
export ORT_DISABLE_TELEMETRY=1

echo "captures : app Mac (journal : $dir/mac.log)"
mac=0
TEST_RUNNER_DYSFLOW_CAPTURES_DIR="$dir/mac" ./scripts/test-macos.sh FeltCapturesTests >"$dir/mac.log" 2>&1 || mac=$?
if [ "$mac" -ne 0 ]; then
    echo "captures : le test Mac a échoué (code $mac) :" >&2
    grep -E "error:|failed|XCTAssert" "$dir/mac.log" | head -20 >&2 || true
fi

echo "captures : app GPUI (journal : $dir/gpui.log)"
gpui=0
DYSFLOW_CAPTURES_DIR="$dir/gpui" cargo test -p dysflow-app --test captures >"$dir/gpui.log" 2>&1 || gpui=$?
if [ "$gpui" -ne 0 ]; then
    echo "captures : le test GPUI a échoué (code $gpui) :" >&2
    grep -E "^error|captures :|panicked" "$dir/gpui.log" | head -20 >&2 || true
fi

echo "captures : assemblage"
cargo build -q -p felt-compare
"${CARGO_TARGET_DIR:-$root/target}/debug/felt-compare" "$dir" "${DYSFLOW_CAPTURES_SEUIL:-16}"

echo "captures : $dir"
[ "$mac" -eq 0 ] && [ "$gpui" -eq 0 ]
