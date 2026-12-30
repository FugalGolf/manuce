# Changelog

All notable changes to Manuce. Dates are in YYYY-MM-DD format.

## [0.11.0] — 2026-12-30

### Added

- **LibreOffice manuscripts**: open and reimport `.odt` files, with chapters,
  italics, footnotes, links, images and their captions. Tracked
  changes are accepted and comments left out, as with Word.
- **Export for a proofreader in `.odt`** as well as `.docx`; corrections can be
  reimported from both.
- **Your own font** for the printed book: *Layout* › *Settings* › *Choose a
  font…* takes a `.ttf`, `.otf` or `.ttc` file and finds its italic and bold in
  the same folder. Manuce warns you when a style or a character is missing, when
  the file has moved, or when the license does not allow embedding. The project
  remembers where the font is and does not copy it.
- Command line: `--police` accepts a font file, and `manuce word -o file.odt`
  writes a LibreOffice document.

### Fixed

- Quotations written in LibreOffice and saved as `.docx` were imported as
  ordinary paragraphs.

## [0.10.0] — 2026-12-22

### Added

- **Pages linked to the text**: *Layout* opens on the page of the paragraph you
  were writing. Click a paragraph on the page to go back to it in the text.
- The chapter list and the settings can be hidden (⇧⌘L / Ctrl+Shift+L).
- **Text size in *Write***: − 100 % + at the bottom right, ⌘+ / ⌘− / ⌘0 (Ctrl on
  Windows and Linux) or a pinch on the trackpad. The book itself does not change.
- The automatic number (“Chapter 2”) now shows above the title in *Write*, as in
  the book, and the title is marked as optional. A number typed again in the
  title is removed, with an explanation; the pre-publication check finds and
  fixes the ones already in your books.
- *Delete image* button in the image settings (double-click an image).
- Arrow keys turn the pages of the previews; on the device previews, the next
  chapter follows the last page.

### Changed

- A new chapter no longer gets “New chapter” as a title, which could end up in print.
- **New interface in three workspaces**, one for each stage of the work:
  - *Write* (⌘1): the text has the window to itself, next to the chapters. The
    title and subtitle are at the top of the page.
  - *Layout* (⌘2): two facing pages, the large print edition, the device
    previews or the cover, as large as the window allows, next to their settings.
  - *Publish* (⌘3): the book details, the pre-publication check (it runs by
    itself) and every export in one place.
- Buttons say what they do in words instead of symbols.
- Turning the pages of the print preview no longer typesets the book again.
- *Open* and *Reimport* are in the *File* menu.

## [0.9.0] — 2026-12-22

### Added

- **Box sets**: several volumes of a series in a single EPUB. Each volume opens
  on its own page (with its cover, if you like) and keeps its chapter numbers;
  the table of contents is nested by volume, and the pages about the author
  appear once, at the end. In the app: *Layout* tab or *File* menu; command line:
  `manuce coffret`.
- **Covers for other printers**: IngramSpark, and any other printer (CoolLibri,
  BoD, Lulu, a local printer…) with its own bleed. Enter the spine width given by
  the printer; until then Manuce shows an estimate and says so. It also warns you
  when the page count has changed since.
- Trim sizes 11 × 18, 12 × 19 and 16 × 24 cm.

### Changed

- The page limits of Amazon KDP are only checked when the book is printed there.

## [0.8.0] — 2026-12-22

### Added

- **Large print edition**: the same book for readers with low vision, to be
  published as a separate edition. Text of 16 points or more, wider line
  spacing, left-aligned and without hyphenation, with its own trim size, ISBN
  and cover (adjusted spine, optional “Large Print” banner). In the app: *Layout*
  tab or *File* menu; command line: `manuce gros-caracteres`.
- **On-screen preview by device**: the current section page by page on a Kindle,
  a Kobo, a phone or a tablet, with adjustable text size and gray images on
  e-ink readers.
- Trim size 7 × 10 in (17.8 × 25.4 cm).

## [0.7.0] — 2026-12-22

### Added

- **Images in the text** (JPEG and PNG): maps, drawings, photos. They are
  imported from Word (with their size, description and caption) and Markdown,
  or added in the app with the *Image* button or by dropping a file. Each image
  has a width, an optional caption and a description for blind readers, and can
  take a full page of the print book. They are kept in the EPUB, the PDF and the
  Word export, and keep their settings when the manuscript is reimported.
- Images are copied to a `<project>-images` folder next to the project when it
  is saved, so the project no longer depends on the original files.
- The pre-publication check reports images that cannot be read, that are too
  small to print well (under 200 dpi) or that have no description.

### Notes

- Manuce 0.6 and earlier cannot open a project that contains an image in the
  text.

## [0.6.0] — 2026-12-22

### Added

- **Parts.** A book can be divided into parts (“Part One: The House”), each
  with its own page, its own numbering, and its chapters nested under it in the
  table of contents (PDF and EPUB). Recognised when importing Word and Markdown
  (“Part 2”, “Part Two — The Storm”, « Deuxième partie »…), kept in the Word
  export, and added in the app with the § button.
- **Three new themes**: *Aldine* (Garamond, italic titles, fleurons),
  *Storybook* (Alegreya, framed titles) and *Suspense* (Spectral, narrow
  capitals, large numbers).
- **Print fonts**: EB Garamond, Alegreya and Spectral are now included next to
  Libertinus, and can be used with any theme.
- **Free sample**: the first chapters of the book as an EPUB or a PDF, with a
  “To be continued” page linking to the full book. Command line:
  `manuce extrait`.

### Fixed

- The accessibility summary inside the EPUB is written in the language of the
  book (it was always in French).
- Drop caps keep the right height when a theme sets them in another font.
- Drop-down lists look the same on every system.
- Tabs and page arrows stay visible while scrolling the preview, and the
  toolbar stays on one line in a narrow window.

### Note

- A project that contains a part cannot be opened with Manuce 0.5.

## [0.5.1] — 2026-12-20

### Fixed

- macOS: `.manuce` files show Manuce's document icon in the Finder, instead of
  a preview of their text.

## [0.5.0] — 2026-12-20

First public release.

### Added

- **Export for Word (proofreading).** A clean `.docx` for a proofreader or an
  editor: one chapter per page, Word heading styles, italics, subheadings,
  quotations, centred text, real Word footnotes and links. The file can become
  the book's manuscript: when it comes back corrected, *File › Reimport from
  Another File…* applies the corrections section by section (tracked changes
  included) and keeps your layout, settings and section types. Command line:
  `manuce word book.manuce --reference`.
- *File › Reimport from Another File…* to reimport any manuscript, not only the
  one the book was imported from.
- Installers for macOS (Apple Silicon and Intel), Windows and Linux, built
  automatically for each release, and the `manuce` command line for each system.
- English sample manuscript (`exemples/sample-manuscript.md`).

### Changed

- The project is now called **Manuce** (it was developed as “Recto”, a name
  already used by other book tools). Projects are saved as `.manuce` files;
  `.recto` projects still open.

### Fixed

- Clicking “Note” with text selected no longer replaces the selection: the note
  is inserted after it.
- No more gap around footnote calls in justified text in the editor.
- Windows: paths saved relative to the project and manuscript paths are now
  rebuilt correctly.

## [0.4.0] — 2026-12-20

- Autosave, recovery copy of an unsaved import, and dated versions (every
  10 minutes while working, one a day for a month, then one a week, plus before
  each reimport or automatic fix); restoring a version can be undone.
- Drop caps over 2 or 3 lines (PDF and EPUB) and a choice of scene-break
  ornaments.
- Links, and store links: one link that points to Amazon in the Kindle EPUB, to
  Kobo in the Kobo EPUB, and so on; one EPUB per store in a single export.
- Find and replace across the whole book.
- English interface (View › Interface Language), engine messages included.
- Footnotes: imported from Word (footnotes and endnotes) and Markdown; at the
  foot of the page in the PDF, as pop-ups in the EPUB; edited in a bubble.

## [0.3.0] — 2026-12-20

- Print cover: spine width from page count and paper, bleed, barcode area;
  full cover PDF or a template for a designer; cover image in the EPUB.
- Pre-publication check: ISBN, metadata, cover, placeholder text, repeated
  words, punctuation, sections, print rules; click to jump to the passage,
  one-click fixes.
- Open button for projects and manuscripts, recent projects, drag and drop,
  file association and document icon on macOS.

## [0.2.0] — 2026-12-19

- Text editor in the app (italic, bold, small caps, subheadings, quotations,
  centring, scene breaks, pasting from Word).
- Split a chapter at the cursor, merge sections, add sections.
- Undo and redo for everything, native menus and shortcuts.
- Reimport a changed manuscript while keeping everything set in the app.

## [0.1.0] — 2026-12-19

- Import `.docx` and `.md`, with chapter, scene-break and front/back matter
  detection.
- Automatic typography for French, English, German, Spanish and Italian.
- EPUB 3 export (EPUBCheck clean) and print-ready PDF typeset with Typst.
- Two themes and six trim sizes; inside margin adjusted to the page count.
- Command line and desktop app (Tauri).
