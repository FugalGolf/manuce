#!/usr/bin/env bash
# Produit les EPUB d'exemple (générique et un par boutique) et les valide avec
# EPUBCheck, avertissements compris. Utilisé par l'intégration continue ;
# en local : `pip install epubcheck` puis `scripts/check-epubs.sh`.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

cargo build --release -p manuce-cli --manifest-path "$root/Cargo.toml"
manuce="$root/target/release/manuce"

jar="$(python3 -c 'import epubcheck, os; print(os.path.join(os.path.dirname(epubcheck.__file__), "epubcheck.jar"))')"

cp "$root/exemples/manuscrit-exemple.docx" "$root/exemples/sample-manuscript.md" "$out/"
"$manuce" build "$out/manuscrit-exemple.docx" --epub --auteur "Camille Martin" --boutique toutes
"$manuce" build "$out/sample-manuscript.md" --epub

status=0
for epub in "$out"/*.epub; do
  if java -jar "$jar" --failonwarnings --quiet "$epub"; then
    echo "OK    $(basename "$epub")"
  else
    echo "ÉCHEC $(basename "$epub")"
    status=1
  fi
done
exit $status
