# Contributing to Manuce

*Le français suit plus bas.*

Thank you! All help is useful, even without writing code.

- **A manuscript imports badly?** Open an issue with an anonymised sample of the
  `.docx` (replace the text, keep the styles) and describe what you expected.
- **A typographic detail bothers you?** Attach a screenshot of the PDF and, if
  you can, the typographic rule involved.
- **Themes** are the most wanted contribution: a theme is one Typst file for
  print and one CSS file for ebooks. See “Créer un thème” below (copy
  `themes/classique`, edit, declare it in `crates/manuce-core/src/themes.rs`).
- **Translations**: copy `i18n/en.json` to `i18n/<code>.json` and translate the
  values (see “Traduire l'interface” below).
- **Code**: run `cargo test`, `cargo fmt`, `cargo clippy` and
  `npm --prefix app run build` before opening a pull request. The engine
  (`manuce-core`) must never depend on the interface, and any change to the
  EPUB must still pass EPUBCheck (`scripts/check-epubs.sh`).

The code comments and the docs are in French for now. Issues and pull requests
in English are welcome; so are translations of the docs.

By contributing, you agree that your contribution is published under the
GPL-3.0-or-later license.

---

# Contribuer à Manuce

Merci de votre intérêt ! Toute aide est utile, même sans écrire de code.

## Sans écrire de code

- **Un manuscrit s'importe mal ?** Ouvrez un ticket avec un extrait anonymisé
  du `.docx` (remplacez le texte, gardez les styles) et décrivez le résultat
  attendu.
- **Un rendu typographique vous gêne ?** Joignez une capture du PDF et, si
  possible, la règle typographique concernée.
- **Traductions** de l'interface et des libellés (`export/prepare.rs`, fonction `labels_for`).

## Créer un thème

1. Copiez `themes/classique` vers `themes/mon-theme`.
2. Modifiez `print.typ` : les entrées du style sont décrites dans `themes/base.typ`.
3. Modifiez `ebook.css` (ajouté après `themes/base.css`).
4. Déclarez le thème dans `crates/manuce-core/src/themes.rs`.
5. Essayez-le : `cargo run -p manuce-cli -- build exemples/manuscrit-exemple.docx --theme mon-theme`.

Polices : seules des polices sous licence libre (OFL, Apache) peuvent être
ajoutées au dépôt.

## Code

```sh
cargo test                  # le moteur doit rester entièrement testé sans interface
cargo fmt
cargo clippy
npm --prefix app run build  # TypeScript et interface
scripts/check-epubs.sh      # EPUB d'exemple passés à EPUBCheck (pip install epubcheck)
```

L'intégration continue (`.github/workflows/ci.yml`) refait tout cela à chaque
modification, sur Windows et Linux (et chaque semaine sur macOS).

## Publier une version

1. Mettre à jour le numéro dans `Cargo.toml`, `app/package.json` et
   `app/src-tauri/tauri.conf.json`, et ajouter la section dans `CHANGELOG.md`.
2. `git tag v0.5.0 && git push origin v0.5.0`.
3. GitHub construit les installateurs (Mac, Windows, Linux) et la ligne de
   commande, et prépare un brouillon de version avec les notes du CHANGELOG.
   Il reste à le relire et à cliquer sur « Publish release ».

- Le moteur (`manuce-core`) ne doit jamais dépendre de l'interface.
- Les messages d'erreur sont rédigés pour l'auteur, en français clair.
- Une fonctionnalité qui touche l'EPUB doit continuer à passer EPUBCheck
  sans erreur.

## Licence

En contribuant, vous acceptez que votre contribution soit publiée sous
licence GPL-3.0-or-later.

## Traduire l'interface

Les textes sont écrits en français dans le code (`tr!("…")` côté Rust,
`t("…")` côté application) et dans `app/index.html`. `i18n/en.json` associe à
chaque texte français sa traduction anglaise ; les paramètres s'écrivent entre
accolades (`{pages}`) et doivent être recopiés tels quels.

- Vérifier qu'il ne manque rien : `node scripts/i18n-check.mjs`
- Ajouter une langue : copiez `i18n/en.json` en `i18n/<code>.json`, traduisez
  les valeurs, puis déclarez la langue dans `crates/manuce-core/src/i18n.rs`
  (`LANGUAGES` et `catalog`) et `app/src/i18n.ts` (`LANGS`, `CATALOGS`).
- Un même mot avec deux sens porte un contexte : `"@undo:Annuler"` (« Undo »)
  et `"Annuler"` (« Cancel »).

