// Appels au moteur Rust (voir app/src-tauri/src/lib.rs).

import { invoke } from "@tauri-apps/api/core";
import type {
  Book,
  Catalog,
  ChapterKind,
  CoverReport,
  CustomFont,
  Issue,
  Place,
  PrintReport,
  ReimportReport,
  SourceStatus,
  StoreId,
  VersionInfo,
  VersionKind,
} from "./types";

export const api = {
  catalog: () => invoke<Catalog>("catalog"),
  /** Langue des menus et des messages du moteur ; renvoie la langue retenue. */
  setUiLanguage: (lang: string) => invoke<string>("set_ui_language", { lang }),
  startupFile: () => invoke<string | null>("startup_file"),
  importManuscript: (path: string) => invoke<Book>("import_manuscript", { path }),
  sourceStatus: (book: Book) => invoke<SourceStatus | null>("source_status", { book }),
  reimport: (book: Book, path: string) =>
    invoke<{ book: Book; report: ReimportReport }>("reimport_manuscript", { book, path }),
  openProject: (path: string) => invoke<Book>("open_project", { path }),
  saveProject: (path: string, book: Book) => invoke<void>("save_project", { path, book }),
  /** Image du texte, sous forme d'adresse `data:`. */
  imageData: (path: string) => invoke<string>("image_data", { path }),
  exportEpub: (path: string, book: Book, store: StoreId | null = null) =>
    invoke<void>("export_epub", { path, book, store }),
  /** Extrait gratuit (EPUB ou PDF selon l'extension du fichier). */
  /** Coffret de `book.box_set` ; renvoie les points à vérifier. */
  exportBoxSet: (path: string, book: Book, store: StoreId | null) =>
    invoke<string[]>("export_box_set", { path, book, store }),
  /** Titre et auteur d'un projet. */
  volumeInfo: (path: string) => invoke<[string, string]>("volume_info", { path }),
  exportSample: (path: string, book: Book, chapters: number, url: string | null) =>
    invoke<void>("export_sample", { path, book, chapters, url }),
  /** `large` : l'édition en gros caractères (aussi pour l'aperçu et la couverture). */
  /** La police que désigne ce fichier, avec l'italique et le gras trouvés à côté. */
  chooseFont: (path: string) => invoke<CustomFont>("choose_font", { path }),
  exportPdf: (path: string, book: Book, large = false) => invoke<PrintReport>("export_pdf", { path, book, large }),
  /** Avec `adopt`, renvoie le livre dont ce fichier est devenu le manuscrit. */
  exportManuscript: (path: string, book: Book, adopt: boolean) =>
    invoke<Book | null>("export_manuscript", { path, book, adopt }),
  /** `at` : une page ou un paragraphe. `reuse` : le livre n'a pas changé, on ne fait que le feuilleter. */
  previewPrint: (
    book: Book,
    at: { first: number } | { section: string; block: number | null },
    count: number,
    large: boolean,
    reuse: boolean,
  ) =>
    invoke<{ pages: string[]; first: number; report: PrintReport; places: Place[] }>("preview_print", {
      book,
      first: 0,
      ...at,
      count,
      large,
      reuse,
    }),
  sectionNumber: (kind: ChapterKind, number: number, language: string, title: string | null) =>
    invoke<{ label: string; repeated: boolean; rest: string | null }>("section_number", { kind, number, language, title }),
  previewEbook: (book: Book, index: number) => invoke<string>("preview_ebook", { book, index }),
  previewCover: (book: Book, template: boolean) =>
    invoke<{ svg: string; report: CoverReport }>("preview_cover", { book, template }),
  exportCover: (path: string, book: Book, template: boolean, large = false) =>
    invoke<CoverReport>("export_cover", { path, book, template, large }),
  checkBook: (book: Book, layout: boolean) => invoke<Issue[]>("check_book", { book, layout }),
  fixBook: (book: Book, fix: string) => invoke<Book>("fix_book", { book, fix }),
  /** Enregistre dans le projet (ou une copie de secours s'il n'a pas encore de fichier). */
  autosave: (path: string | null, book: Book) =>
    invoke<{
      version: VersionInfo | null;
      /** Images rangées à côté du projet : ancien et nouveau chemin. */
      moved: [string, string][];
    }>("autosave", { path, book }),
  saveVersion: (book: Book, kind: VersionKind) => invoke<VersionInfo>("save_version", { book, kind }),
  listVersions: (identifier: string) => invoke<VersionInfo[]>("list_versions", { identifier }),
  loadVersion: (identifier: string, id: string) => invoke<Book>("load_version", { identifier, id }),
  listRecoveries: () => invoke<{ book: Book; saved_ms: number }[]>("list_recoveries"),
  clearRecovery: (identifier: string) => invoke<void>("clear_recovery", { identifier }),
};
