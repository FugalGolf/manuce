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
# Un livre illustré : image décrite et légendée, puis image sans description.
cp "$root/docs/images/cover-fr.png" "$out/carte.png"
printf '%s\n\n' '# Chapitre 1' '![La carte](carte.png "Les îles")' 'Il pleuvait.' '![](carte.png)' > "$out/illustre.md"
"$manuce" build "$out/illustre.md" --epub --titre "Les îles" --auteur "Camille Martin"
# Un coffret : le livre à parties, le livre illustré et leurs couvertures.
"$manuce" import "$out/manuscrit-exemple.docx" -o "$out/tome1.manuce" > /dev/null
"$manuce" coffret "$out/tome1.manuce" "$out/illustre.md" --titre "Coffret" --couverture "$out/carte.png" -o "$out/coffret.epub"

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
