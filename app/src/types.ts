import { tn } from "./i18n";

// Types du modèle de livre, miroir de crates/manuce-core/src/model.rs.
// Le format complet est décrit dans docs/FORMAT.md.

export type Align = "justify" | "left" | "center" | "right";

/** Adresse web (ou mailto:), ou lien boutique par son identifiant. */
export type Link = string | { store: string };

export type Inline =
  | { type: "text"; text: string; italic?: boolean; bold?: boolean; small_caps?: boolean; link?: Link }
  | { type: "break" }
  /** Note de bas de page, à l'endroit de son appel. */
  | { type: "note"; inlines: Inline[] };

export type StoreId = "amazon" | "apple" | "kobo" | "google" | "barnes_noble";

/** Lien dont l'adresse dépend de la boutique (un EPUB par boutique). */
export interface StoreLink {
  id: string;
  name: string;
  /** Adresse pour les boutiques sans adresse propre. */
  default: string;
  urls: Partial<Record<StoreId, string>>;
}

export type Block =
  | { type: "paragraph"; inlines: Inline[]; align?: Align }
  | { type: "heading"; level: number; inlines: Inline[] }
  | { type: "scene_break" }
  | { type: "quote"; inlines: Inline[] }
  | ({ type: "image" } & Picture);

/** Image du texte, avec sa légende. */
export interface Picture {
  path: string;
  /** Description pour les lecteurs aveugles. */
  alt?: string;
  caption?: string;
  /** Largeur, en % de celle du texte (100 si absente). */
  width?: number;
  full_page?: boolean;
  /** Empreinte de l'image du manuscrit (absente si elle vient de Manuce). */
  digest?: string;
}

export type ChapterKind =
  | "chapter"
  | "part"
  | "dedication"
  | "epigraph"
  | "foreword"
  | "preface"
  | "afterword"
  | "acknowledgments"
  | "about_author"
  | "also_by";

export interface Signature {
  title: string | null;
  start: string;
}

/** Origine d'une section importée (voir reimport.rs). */
export interface Origin {
  signature: Signature;
  fingerprint: string | null;
  split?: boolean;
  absorbed?: Signature[];
}

export interface Chapter {
  id: string;
  kind: ChapterKind;
  title: string | null;
  subtitle: string | null;
  numbered: boolean;
  blocks: Block[];
  origin?: Origin | null;
}

export interface Source {
  path: string;
  modified_ms: number | null;
}

export interface Metadata {
  title: string;
  subtitle: string | null;
  author: string;
  language: string;
  publisher: string | null;
  year: number | null;
  isbn_ebook: string | null;
  isbn_print: string | null;
  description: string | null;
  copyright_notice: string | null;
  identifier: string;
}

export type SceneBreakStyle =
  | "theme"
  | "asterisks"
  | "asterism"
  | "fleuron"
  | "dots"
  | "diamond"
  | "line"
  | "blank";

export interface CustomFont {
  family: string;
  files: string[];
}

export interface Settings {
  theme: string;
  /** Police du texte imprimé (absente : celle du thème). */
  font?: string | null;
  /** Police personnelle, utilisée quand `font` vaut `custom`. */
  custom_font?: CustomFont | null;
  trim: string;
  font_size_pt: number;
  typography: { smart_quotes: boolean; french_spacing: boolean | null };
  drop_cap?: "none" | "two_lines" | "three_lines";
  scene_break?: SceneBreakStyle;
  pages: {
    title_page: boolean;
    copyright_page: boolean;
    toc_ebook: boolean;
    toc_print: boolean;
    credit: boolean;
  };
}

export type Paper = "white" | "cream" | "standard_color" | "premium_color";

export const PAPER_LABELS: Record<Paper, string> = {
  cream: tn("Crème (romans)"),
  white: tn("Blanc"),
  standard_color: tn("Couleur standard"),
  premium_color: tn("Couleur premium"),
};

/** Imprimeurs dont Manuce connaît les règles de couverture (voir cover.rs). */
export type Printer = "kdp" | "ingram_spark" | "other";

/** Épaisseur du dos donnée par l'imprimeur, pour un nombre de pages. */
export interface PrinterSpine {
  mm: number;
  pages?: number;
}

/** Papier d'un « autre imprimeur ». */
export interface Stock {
  gsm: number;
  bulk: number;
  bleed_mm: number;
}

export const PRINTER_LABELS: Record<Printer, string> = {
  kdp: tn("Amazon KDP"),
  ingram_spark: tn("IngramSpark"),
  other: tn("Autre (CoolLibri, BoD, Lulu, imprimeur local…)"),
};

export interface Cover {
  front_image: string | null;
  paper: Paper;
  back_color: string;
  back_text: string | null;
  spine_text: boolean;
  printer?: Printer;
  spine?: PrinterSpine;
  stock?: Stock;
}

export interface Book {
  format_version: number;
  metadata: Metadata;
  settings: Settings;
  chapters: Chapter[];
  cover?: Cover;
  source?: Source | null;
  store_links?: StoreLink[];
  large_print?: LargePrint;
  box_set?: BoxSet;
}

/** Coffret : plusieurs tomes dans un seul ebook. Un chemin vide désigne ce livre. */
export interface BoxSet {
  title: string;
  volumes: string[];
  cover_image?: string;
  isbn?: string;
  show_covers: boolean;
}

/** Édition en gros caractères : ce qui la distingue du livre courant. */
export interface LargePrint {
  font_size_pt: number;
  trim: string;
  isbn?: string;
  /** Bandeau « Gros caractères » sur la couverture. */
  cover_mention: boolean;
  spine?: PrinterSpine;
}

export interface CoverLayout {
  pages: number;
  paper: Paper;
  trim_w_mm: number;
  trim_h_mm: number;
  bleed_mm: number;
  spine_mm: number;
  total_w_mm: number;
  total_h_mm: number;
  spine_text_allowed: boolean;
}

export interface CoverReport {
  layout: CoverLayout;
  front_dpi: number | null;
  warnings: string[];
  summary: string;
}

export type VersionKind =
  | "open"
  | "auto"
  | "manual"
  | "before_reimport"
  | "before_replace"
  | "before_fix"
  | "before_restore";

export interface VersionInfo {
  id: string;
  time_ms: number;
  kind: VersionKind;
  title: string;
  words: number;
  chapters: number;
  hash: string;
}

export type Severity = "error" | "warning" | "info";

/** Problème relevé par le contrôle avant publication (voir check.rs). */
export interface Issue {
  severity: Severity;
  code: string;
  message: string;
  chapter: number | null;
  block: number | null;
  /** Début et longueur du passage, en unités UTF-16 dans le texte du bloc. */
  range: [number, number] | null;
  excerpt: { before: string; passage: string; after: string } | null;
  fix: string | null;
}

export interface ReimportReport {
  updated: string[];
  unchanged: number;
  added: string[];
  removed: string[];
  manuce_edits_lost: string[];
  kept_titles: string[];
  splits_lost: string[];
}

export interface SourceStatus {
  path: string;
  exists: boolean;
  changed: boolean;
  modified_ms: number | null;
}

/** Endroit de la page où commence un bloc de texte (`block: null` : le début d'une section ; le nombre de blocs : sa fin). */
export interface Place {
  section: string;
  block: number | null;
  /** Page, à partir de 1, et hauteur dans la page (0 en haut, 1 en bas). */
  page: number;
  y: number;
}

export interface PrintReport {
  pages: number;
  width_mm: number;
  height_mm: number;
  inner_margin_mm: number;
  warnings: string[];
}

export interface Catalog {
  themes: { id: string; name: string; description: string }[];
  fonts: { id: string; name: string }[];
  trims: { id: string; label: string }[];
  stores: { id: StoreId; name: string }[];
}

export const KIND_LABELS: Record<ChapterKind, string> = {
  chapter: tn("Chapitre"),
  part: tn("Partie"),
  dedication: tn("Dédicace"),
  epigraph: tn("Épigraphe"),
  foreword: tn("Avant-propos"),
  preface: tn("Préface"),
  afterword: tn("Postface"),
  acknowledgments: tn("Remerciements"),
  about_author: tn("À propos de l’auteur"),
  also_by: tn("Du même auteur"),
};
