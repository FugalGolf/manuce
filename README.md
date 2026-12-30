<p align="center">
  <img src="app/src-tauri/icons/icon.png" width="112" alt="">
</p>

<h1 align="center">Manuce</h1>

<p align="center">
  <strong>Free, open-source book formatting.</strong><br>
  Turn a Word, LibreOffice or Markdown manuscript into an EPUB ebook and a print-ready PDF.<br>
  macOS, Windows and Linux. No account, no subscription, works offline.
</p>

<p align="center">
  <a href="../../releases/latest"><strong>Download</strong></a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="docs/images/editor-en.png" alt="Manuce, Write: the chapters on the left, the text in the middle" width="860">
  <img src="docs/images/layout-en.png" alt="Manuce, Layout: two facing pages of the print book, with the settings on the right" width="860">
</p>

Manuce is an open-source alternative to **Vellum** ($199.99 to $249.99, Mac
only) and **Atticus** ($147). It focuses on what self-published authors need
to publish on Amazon KDP, Apple Books, Kobo and with printers: a clean import of
the manuscript, careful typography, files that pass the stores' checks, and a
print cover with the right spine width. Your files stay on your computer.

> Manuce already produces complete books, but it is young: please
> [report anything that goes wrong](../../issues). What is new in each version is
> in the [changelog](CHANGELOG.md).

## What it does

Three workspaces, one for each stage of the work: **Write** (the chapters and
the text), **Layout** (the pages, the screens and the cover, with their settings)
and **Publish** (the book details, the check and every export).

**Import and edit**
- Imports `.docx`, `.odt` and `.md` and guesses the structure: parts, chapters (heading
  styles, or lines like “Chapter 3”), scene breaks, dedication, prologue,
  acknowledgments, “About the Author”, “Also by”. Italics, bold, small caps,
  centring, quotations, links and footnotes are kept.
- Edit the text in the app, split or merge chapters, find and replace across
  the whole book. Everything can be undone.
- **Reimport** the manuscript after changes without losing anything set
  in Manuce (theme, section types, renamed titles, splits and merges).

**Typography and layout**
- Automatic typography: curly quotes and apostrophes, em dashes, ellipses, and
  the French rules (« guillemets » and thin non-breaking spaces). Also German,
  Spanish and Italian.
- Print PDF typeset by [Typst](https://typst.app): good justification and
  hyphenation, no widows or orphans, chapters on a right-hand page, running
  heads, inside margin adjusted to the page count (KDP rules).
- Drop caps over 2 or 3 lines and a choice of scene-break ornaments
  (* * *, ⁂, ❧, • • •, ◆, rule or blank line).
- Ten trim sizes (5 × 8, 5.25 × 8, 5.5 × 8.5, 6 × 9 and 7 × 10 in; 11 × 18,
  12 × 19, 13 × 20 and 16 × 24 cm; A5) and five themes, with four book fonts
  (Libertinus, EB Garamond, Alegreya, Spectral) or **your own font** (`.ttf`, `.otf`).
- **Parts** (“Part One”) with their own page, and chapters nested under them in
  the table of contents.
- **Pages linked to the text**: the layout opens where you were writing, and a
  click on a printed paragraph takes you back to it.
- **Preview by device**: see each section as on a Kindle, a Kobo, a phone or a
  tablet.

**Publish**
- EPUB 3 that passes EPUBCheck, with table of contents, accessibility metadata
  and Kindle compatibility; footnotes open as pop-ups.
- **Images in the text**: maps, drawings and photos, imported from Word or added
  in the app, with caption, description, chosen width or full page.
- **Store links**: one “Read book 2” link that points to Amazon in the Kindle
  EPUB, to Kobo in the Kobo EPUB… one EPUB per store in a single export.
- **Free sample**: the first chapters as an EPUB or a PDF, with a link to the
  full book, for your website or newsletter.
- **Large print edition**: the same text in 16 points or more, with its own trim
  size, ISBN and cover, to publish as a separate book.
- **Box sets**: several volumes of a series in a single ebook.
- **Print cover**: spine width from page count and paper, bleed, free barcode
  area; full cover PDF ready for KDP, IngramSpark or another printer, or a template for your designer.
- **Pre-publication check**: wrong ISBN, missing metadata, placeholder text
  (TODO, lorem ipsum), repeated words, unclosed quotes, empty sections, cover
  resolution, page count… with a click to the passage and one-click fixes.
- **Export for Word or LibreOffice** for your proofreader, with real footnotes, then reimport
  their corrections (tracked changes included) while keeping your layout.

**Peace of mind**
- Autosave, a recovery copy, and dated versions (go back to yesterday).
- An open project format (`.manuce`, documented JSON): you are never locked in.
- Interface in English and French.

<p align="center">
  <img src="docs/images/themes-en.png" alt="The same chapter in the five themes: Classic, Modern, Aldine, Storybook and Suspense" width="860">
</p>

<p align="center">
  <img src="docs/images/print-en.png" alt="Two facing pages of the print PDF, with a drop cap and a scene ornament" width="420">
  <img src="docs/images/cover-en.png" alt="Print cover with back cover, spine and front cover" width="420">
</p>

## Install

Download the installer for your system from the
[latest release](../../releases/latest):

- **macOS**: `.dmg` (Apple Silicon or Intel). Manuce is not notarized by Apple
  yet: the first time, open it, then go to *System Settings › Privacy &
  Security* and click *Open Anyway*.
- **Windows**: `.exe` or `.msi`. If SmartScreen warns about an unknown
  publisher, click *More info › Run anyway*.
- **Linux**: `.AppImage`, `.deb` or `.rpm`.

The `manuce` command line is in the same release.

## Command line

```sh
manuce build manuscript.docx                    # → manuscript.epub and manuscript.pdf
manuce import manuscript.docx                   # creates manuscript.manuce (editable project)
manuce info book.manuce                         # detected structure, word count
manuce build book.manuce --pdf --theme moderne --format 6x9
manuce build book.manuce --epub --boutique toutes   # one EPUB per store
manuce extrait book.manuce --chapitres 3 --lien https://…   # free sample
manuce gros-caracteres book.manuce --couverture   # large print edition
manuce coffret book1.manuce book2.manuce --titre "The Complete Series"   # box set
manuce couverture book.manuce --image cover.jpg --papier creme
manuce verifier book.manuce                     # pre-publication check
manuce word book.manuce --reference             # .docx (or .odt with -o) for the proofreader
manuce reimport book.manuce                     # after the manuscript changed
```

(The command names are French for now; `manuce --help` lists them all.)

## Build from source

You need [Rust](https://rustup.rs) 1.92 or later and [Node.js](https://nodejs.org)
20 or later. On Linux, also the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)
(WebKitGTK).

```sh
cargo build --release          # engine and command line → target/release/manuce
npm install                    # app dependencies
npm run tauri dev              # run the app in development mode
npm run tauri build            # build the installer for your system
```

The first build takes several minutes (Typst is a big engine).

```
crates/manuce-core   the engine: import, typography, EPUB, PDF, cover, checks (Rust library)
crates/manuce-cli    the `manuce` command
app/                 the desktop app (Tauri 2 + TypeScript + ProseMirror)
themes/              print (Typst) and ebook (CSS) themes
i18n/                interface translations
exemples/            sample manuscripts
docs/                architecture and file format (in French)
```

## Contributing

Help is welcome, especially **themes** (a theme is one Typst file and one CSS
file), **manuscripts that import badly** (send an anonymised sample),
**translations**, and testing on Windows and Linux. See
[CONTRIBUTING.md](CONTRIBUTING.md). The code comments and the docs are in
French for now; issues and pull requests in English are welcome.

## Why “Manuce”?

Aldus Manutius (Alde Manuce in French) was a Venetian printer of the 1500s. He
had italic type cut and printed small, affordable books that people could
carry: the ancestor of the paperback. Making good books cheaper is what this
project is about.

## License

[GPL-3.0-or-later](LICENSE). Manuce will stay free: any modified version that
is distributed must be free too. The books you make with it are yours, under
the license you choose.
