// Interface de Manuce.
//
// Volontairement sans framework : un état global, des fonctions de rendu,
// un éditeur ProseMirror pour le texte et le moteur Rust pour tout le
// travail lourd (import, composition, export).
//
// Règle importante pour l'historique d'annulation : on ne modifie jamais un
// chapitre sur place. On le remplace par une copie (`updateChapter`).

import "prosemirror-view/style/prosemirror.css";
import "prosemirror-gapcursor/style/gapcursor.css";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask, message, open, save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { DEVICES, DevicePreview } from "./devices";
import { ChapterEditor, type CommandName, activeState, loadPicture } from "./editor";
import { History, type Snapshot } from "./history";
import { type Lang, getLang, initialLang, locale, num, setLang, t, tn, translatePage } from "./i18n";
import { mergedOrigin, splitOrigins } from "./origin";
import { type Match, type SearchOptions, findAll, replaceInChapter } from "./search";
import {
  KIND_LABELS,
  PAPER_LABELS,
  type Block,
  type Book,
  type Catalog,
  type Chapter,
  type ChapterKind,
  type Cover,
  type Issue,
  type Paper,
  type Stock,
  type Printer,
  type PrinterSpine,
  type BoxSet,
  PRINTER_LABELS,
  type LargePrint,
  type Picture,
  type Place,
  type ReimportReport,
  type SceneBreakStyle,
  type Settings,
  type Severity,
  type StoreId,
  type StoreLink,
  type VersionInfo,
  type VersionKind,
} from "./types";

/** Pages composées d'avance : quatre doubles pages, plus la première, seule. */
const PREVIEW_PAGES = 9;

/** Les trois moments du travail, un écran chacun. */
type Space = "write" | "layout" | "publish";
const SPACES: Space[] = ["write", "layout", "publish"];
type PreviewMode = "print" | "large" | "ebook";

const state = {
  book: null as Book | null,
  projectPath: null as string | null,
  selected: 0,
  dirty: false,
  catalog: null as Catalog | null,
  space: "write" as Space,
  /** Dans « Mettre en page » : l'intérieur du livre ou sa couverture. */
  part: "inside" as "inside" | "cover",
  previewMode: "print" as PreviewMode,
  /** Section montrée par l'aperçu à l'écran. */
  previewChapter: "",
  /** Indice de la première page de la double page affichée. */
  previewFirst: 0,
  /** Paragraphe à montrer au prochain aperçu, et position du curseur au dernier passage. */
  previewTarget: null as { section: string; block: number } | null,
  previewCursor: "",
  previewTimer: 0,
  listTimer: 0,
  coverTemplate: false,
  coverSeq: 0,
  /** Pages du dernier aperçu de la couverture, puis de la dernière édition en gros caractères. */
  coverPages: undefined as number | undefined,
  largePages: undefined as number | undefined,
  /** Résultat du dernier contrôle avant publication. */
  issues: null as Issue[] | null,
  /** Identifiant de la section de chaque problème (les indices changent si on réorganise). */
  issueChapters: [] as (string | null)[],
  issuesStale: false,
  /** Incrémenté à chaque modification (pour savoir si un enregistrement est à jour). */
  revision: 0,
  autosaveTimer: 0,
  autosaving: null as Promise<boolean> | null,
};

/** Délai d'enregistrement automatique après la dernière modification. */
const AUTOSAVE_DELAY_MS = 1500;

const DEFAULT_COVER: Cover = {
  front_image: null,
  paper: "cream",
  back_color: "#1f2a3a",
  back_text: null,
  spine_text: true,
};

function cover(): Cover {
  const book = state.book!;
  book.cover ??= structuredClone(DEFAULT_COVER);
  return book.cover;
}

const history = new History();
let editor: ChapterEditor | null = null;

// --- Outils -------------------------------------------------------------------

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

function setStatus(text: string) {
  $("status").textContent = text;
}

function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function withExtension(path: string | null, title: string, ext: string): string {
  const base = path ? path.replace(/\.[^./\\]+$/, "") : title.replace(/[\\/:*?"<>|]/g, "").trim() || "livre";
  return `${base}.${ext}`;
}

/** Dossier d'un chemin (avec son séparateur final), ou chaîne vide. */
function dirOf(path: string | null | undefined): string {
  if (!path) return "";
  const i = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return i >= 0 ? path.slice(0, i + 1) : "";
}

async function showError(e: unknown) {
  const text = typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
  setStatus(t("Erreur."));
  await message(text, { title: "Manuce", kind: "error" });
}

function wordCount(blocks: Block[]): number {
  let n = 0;
  for (const b of blocks) {
    if (!("inlines" in b)) continue;
    for (const i of b.inlines) if (i.type === "text") n += i.text.split(/\s+/).filter(Boolean).length;
  }
  return n;
}

function newChapterId(book: Book): string {
  const taken = new Set(book.chapters.map((c) => c.id));
  let id: string;
  do id = `ch-${Math.random().toString(36).slice(2, 8)}`;
  while (taken.has(id));
  return id;
}

const isMac = navigator.platform.toUpperCase().includes("MAC");
const MOD = isMac ? "⌘" : "Ctrl+";

// --- Modifications et historique -----------------------------------------------------

function snapshot(): Snapshot {
  return { book: state.book!, selected: state.selected };
}

/** Applique une modification en l'enregistrant dans l'historique. */
function change(key: string | null, apply: () => void) {
  if (!state.book) return;
  history.record(snapshot(), key);
  apply();
  markDirty();
}

function updateChapter(index: number, patch: Partial<Chapter>) {
  const book = state.book!;
  book.chapters = book.chapters.map((c, i) => (i === index ? { ...c, ...patch } : c));
}

function current(): Chapter {
  return state.book!.chapters[state.selected];
}

/**
 * Met à jour les images du livre et de l'éditeur sans que ce soit une
 * modification (ni étape d'annulation, ni nouvel enregistrement).
 */
function syncPictures(change: (picture: Picture) => Picture) {
  const book = state.book!;
  book.chapters = book.chapters.map((ch) =>
    ch.blocks.some((b) => b.type === "image")
      ? { ...ch, blocks: ch.blocks.map((b) => (b.type === "image" ? { type: "image", ...change(b) } : b)) }
      : ch,
  );
  editor?.syncPictures(change);
}

/** Les images que l'enregistrement a rangées à côté du projet. */
function applyMoved(book: Book, moved: [string, string][]) {
  if (!moved.length || state.book?.metadata.identifier !== book.metadata.identifier) return;
  const paths = new Map(moved);
  syncPictures((p) => (paths.has(p.path) ? { ...p, path: paths.get(p.path)! } : p));
}

function markDirty() {
  state.dirty = true;
  state.revision++;
  scheduleAutosave();
  updateTitle();
  updateUndoButtons();
  schedulePreview();
  if (find.open) scheduleFindRefresh();
  if (state.issues && !state.issuesStale) {
    state.issuesStale = true;
    renderCheckSummary();
  }
}

function updateTitle() {
  const name = state.projectPath ? baseName(state.projectPath) : state.book?.metadata.title || "Manuce";
  document.title = `${state.dirty ? "• " : ""}${name} — Manuce`;
  $("btn-book").textContent = state.book?.metadata.title.trim() || t("(sans titre)");
}

function updateUndoButtons() {
  ($("btn-undo") as HTMLButtonElement).disabled = !history.canUndo;
  ($("btn-redo") as HTMLButtonElement).disabled = !history.canRedo;
}

function restore(s: Snapshot | null, label: string) {
  if (!s) return;
  const sameChapter = s.book.chapters[s.selected]?.id === current()?.id;
  state.book = s.book;
  state.selected = Math.min(s.selected, s.book.chapters.length - 1);
  renderList();
  renderChapterProps();
  editor?.setBlocks(current().blocks, sameChapter);
  renderInspector();
  markDirty();
  setStatus(label);
}

function undo() {
  restore(history.undo(snapshot()), t("Annulé."));
}

function redo() {
  restore(history.redo(snapshot()), t("Rétabli."));
}

// --- Chargement --------------------------------------------------------------------

function loadBook(book: Book, projectPath: string | null) {
  book.cover ??= structuredClone(DEFAULT_COVER);
  window.clearTimeout(state.autosaveTimer);
  // L'état au début de la séance de travail : on pourra toujours y revenir.
  void api.saveVersion(book, "open").catch(() => {});
  state.book = book;
  state.issues = null;
  state.issuesStale = false;
  state.projectPath = projectPath;
  state.selected = 0;
  state.dirty = projectPath === null;
  state.previewFirst = 0;
  state.previewCursor = "";
  state.coverPages = state.largePages = undefined;
  state.previewChapter = "";
  history.clear();
  for (const id of ["btn-book", "spaces", "book-actions"]) $(id).hidden = false;
  $("empty").hidden = true;
  showSpace("write");
  void checkSource();
  if (!editor) {
    editor = new ChapterEditor($("editor-mount"), current().blocks, {
      onChange: (blocks) => {
        change(`text:${current().id}`, () => updateChapter(state.selected, { blocks }));
        scheduleListRender();
      },
      onSelection: (s) => {
        const active = activeState(s);
        document.querySelectorAll<HTMLButtonElement>("[data-cmd]").forEach((b) => {
          b.classList.toggle("active", active[b.dataset.cmd as CommandName]);
        });
      },
      undo: () => runAction("undo"),
      redo: () => runAction("redo"),
      link: () => openLinkDialog(),
      picture: () => openPictureDialog(),
    });
  }
  renderAll();
  updateTitle();
  updateUndoButtons();
  // Un manuscrit tout juste importé est mis en lieu sûr sans attendre.
  if (projectPath === null) scheduleAutosave();
}

// --- Rendu -----------------------------------------------------------------------

/** Les parties et les chapitres ont chacun leur numérotation (voir `section_numbers` dans model.rs). */
function sectionNumber(index: number): number {
  const chapters = state.book!.chapters;
  return chapters.slice(0, index + 1).filter((c) => c.kind === chapters[index].kind && c.numbered).length;
}

function isNumbered(ch: Chapter): boolean {
  return ch.numbered && (ch.kind === "chapter" || ch.kind === "part");
}

/** Au-dessus du titre, le numéro que Manuce écrit dans le livre : inutile de le taper. */
async function renderNumber() {
  const ch = current();
  const line = $("ch-number");
  const numbered = isNumbered(ch);
  ($("ch-title") as HTMLTextAreaElement).placeholder = !numbered
    ? t("Ajouter un titre")
    : ch.kind === "part"
      ? t("Titre de la partie (facultatif)")
      : t("Titre du chapitre (facultatif)");
  line.hidden = !numbered;
  if (!numbered) return;
  line.title = t("Écrit par Manuce d’après la place de la section. Décochez « Numéroté » pour l’enlever.");
  const key = `${ch.kind} ${sectionNumber(state.selected)} ${state.book!.metadata.language}`;
  if (line.dataset.key === key) return;
  line.dataset.key = key;
  const { label } = await api.sectionNumber(ch.kind, sectionNumber(state.selected), state.book!.metadata.language, null);
  if (line.dataset.key === key) line.textContent = label;
}

/** Un « Chapitre 2 » tapé dans le titre serait imprimé deux fois : on le retire, en l'expliquant. */
async function dropRepeatedNumber() {
  const ch = current();
  if (!ch?.title || !isNumbered(ch)) return;
  const { label, repeated, rest } = await api.sectionNumber(ch.kind, sectionNumber(state.selected), state.book!.metadata.language, ch.title);
  const index = state.book?.chapters.findIndex((c) => c.id === ch.id) ?? -1;
  if (!repeated || index < 0 || state.book!.chapters[index].title !== ch.title) return;
  change(null, () => updateChapter(index, { title: rest }));
  renderList();
  if (index === state.selected) renderChapterProps();
  setStatus(t("Manuce écrit déjà « {label} » au-dessus du titre : le numéro tapé a été retiré. Pour l’écrire vous-même, décochez « Numéroté ».", { label }));
}

function chapterLabel(index: number): string {
  const book = state.book!;
  const ch = book.chapters[index];
  const n = sectionNumber(index);
  if (ch.kind === "part" && ch.numbered) {
    return ch.title ? t("Partie {n} : {title}", { n, title: ch.title }) : t("Partie {n}", { n });
  }
  if (ch.kind === "chapter" && ch.numbered) return ch.title ? `${n}. ${ch.title}` : t("Chapitre {n}", { n });
  return ch.title ?? (ch.kind === "chapter" ? t("(sans titre)") : t(KIND_LABELS[ch.kind]));
}

function renderList() {
  const book = state.book!;
  void renderNumber();
  const list = $("chapter-list");
  const focused = list.contains(document.activeElement);
  list.innerHTML = book.chapters
    .map((ch, i) => {
      // La nature n'est utile que si le titre ne dit pas déjà de quoi il s'agit.
      const kind =
        ch.kind === "chapter" || ch.kind === "part" || !ch.title || ch.title.toLowerCase() === t(KIND_LABELS[ch.kind]).toLowerCase() ? "" : `<span class="ch-kind">${esc(t(KIND_LABELS[ch.kind]))}</span>`;
      const words = wordCount(ch.blocks);
      const selected = i === state.selected;
      const classes = [selected ? "selected" : "", ch.kind === "part" ? "part" : ""].join(" ").trim();
      return `<li data-index="${i}" class="${classes}">
        <button class="ch-row"${selected ? ' aria-current="true"' : ""}>
          <span><span class="ch-title">${esc(chapterLabel(i))}</span>${kind}</span>
          ${ch.kind === "part" && words === 0 ? "" : `<span class="ch-words">${t("{n} mots", { n: num(words) })}</span>`}
        </button>
        ${selected ? `<button class="ch-more" aria-haspopup="menu" aria-expanded="${!$("chapter-menu").hidden}">${t("Déplacer, fusionner…")}</button>` : ""}</li>`;
    })
    .join("");
  if (focused) list.querySelector<HTMLElement>(".selected .ch-row")?.focus({ preventScroll: true });
  const total = book.chapters.reduce((n, ch) => n + wordCount(ch.blocks), 0);
  $("word-count").textContent = t("{sections} sections · {words} mots", { sections: book.chapters.length, words: num(total) });
  const last = book.chapters.length - 1;
  ($("btn-up") as HTMLButtonElement).disabled = state.selected === 0;
  ($("btn-down") as HTMLButtonElement).disabled = state.selected >= last;
  ($("btn-merge") as HTMLButtonElement).disabled = state.selected >= last;
  ($("btn-delete") as HTMLButtonElement).disabled = last === 0;
}

/** Actions sur la section choisie, à côté de son bouton « Déplacer, fusionner… ». */
function toggleChapterMenu(open: boolean) {
  const menu = $("chapter-menu");
  const button = document.querySelector<HTMLElement>(".ch-more");
  if (menu.hidden === !open) return;
  menu.hidden = !open;
  button?.setAttribute("aria-expanded", String(open));
  if (!open || !button) return;
  const at = button.getBoundingClientRect();
  menu.style.left = `${at.left}px`;
  menu.style.top = `${Math.min(at.bottom + 4, window.innerHeight - menu.offsetHeight - 8)}px`;
  menu.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
}

/** Le titre et le sous-titre prennent la hauteur de leur texte. */
function fitTitles() {
  for (const id of ["ch-title", "ch-subtitle"]) {
    const field = $(id);
    field.style.height = "auto";
    field.style.height = `${field.scrollHeight}px`;
  }
}

// --- Taille du texte à l'écran (« Écrire ») ---------------------------------------------
//
// Un confort de lecture : le livre et ses pages ne changent pas.

const ZOOM = { min: 70, max: 200, step: 10, key: "manuce.text-zoom" };
let textZoom = 100;

function setTextZoom(value: number, save = true) {
  textZoom = Math.min(ZOOM.max, Math.max(ZOOM.min, Math.round(value)));
  // La ligne en haut de l'écran y reste.
  const box = $("editor");
  const top = box.getBoundingClientRect().top;
  const anchor =
    box.scrollTop > 0
      ? [...document.querySelectorAll<HTMLElement>("#editor-mount .manuscript > *")].find((el) => el.getBoundingClientRect().bottom > top)
      : undefined;
  const before = anchor?.getBoundingClientRect();
  document.documentElement.style.setProperty("--text-zoom", String(textZoom / 100));
  fitTitles();
  if (anchor && before) {
    const after = anchor.getBoundingClientRect();
    // Même endroit du paragraphe, s'il commence au-dessus de l'écran.
    const read = Math.max(0, top - before.top) / (before.height || 1);
    const offset = Math.max(0, before.top - top);
    box.scrollTop += after.top + read * after.height - top - offset;
  }
  $("zoom-reset").textContent = `${textZoom} %`;
  ($("zoom-out") as HTMLButtonElement).disabled = textZoom <= ZOOM.min;
  ($("zoom-in") as HTMLButtonElement).disabled = textZoom >= ZOOM.max;
  if (!save) return;
  try {
    localStorage.setItem(ZOOM.key, String(textZoom));
  } catch {
    // Sans stockage, la taille vaut pour la séance.
  }
}

/** Un cran de plus ou de moins : le texte dans « Écrire », celui de l'appareil dans l'aperçu des écrans. */
function zoomStep(direction: 1 | -1) {
  if (!state.book) return;
  if (state.space === "write") {
    const { step } = ZOOM;
    setTextZoom(direction > 0 ? (Math.floor(textZoom / step) + 1) * step : (Math.ceil(textZoom / step) - 1) * step);
  } else if (state.space === "layout" && state.part === "inside" && state.previewMode === "ebook") {
    $(direction > 0 ? "pv-bigger" : "pv-smaller").click();
  }
}

function wireZoom() {
  let saved = NaN;
  try {
    saved = Number(localStorage.getItem(ZOOM.key) ?? NaN);
  } catch {
    // Taille normale.
  }
  setTextZoom(saved || 100, false);
  $("zoom-out").onclick = () => zoomStep(-1);
  $("zoom-in").onclick = () => zoomStep(1);
  $("zoom-reset").onclick = () => setTextZoom(100);
  // Pincement : « gesture » sur macOS, molette avec Ctrl ailleurs.
  const box = $("editor");
  let start = 100;
  box.addEventListener("gesturestart", (e) => {
    e.preventDefault();
    start = textZoom;
  });
  box.addEventListener("gesturechange", (e) => {
    e.preventDefault();
    setTextZoom(start * (e as Event & { scale: number }).scale);
  });
  box.addEventListener("gestureend", (e) => e.preventDefault());
  let wheel = 0;
  box.addEventListener(
    "wheel",
    (e) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      wheel += e.deltaY;
      if (Math.abs(wheel) < 20) return;
      zoomStep(wheel < 0 ? 1 : -1);
      wheel = 0;
    },
    { passive: false },
  );
}

function scheduleListRender() {
  window.clearTimeout(state.listTimer);
  state.listTimer = window.setTimeout(renderList, 300);
}

function renderChapterProps() {
  const ch = current();
  if (!ch) return;
  ($("ch-title") as HTMLTextAreaElement).value = ch.title ?? "";
  ($("ch-subtitle") as HTMLInputElement).value = ch.subtitle ?? "";
  ($("ch-kind") as HTMLSelectElement).value = ch.kind;
  const numbered = $("ch-numbered") as HTMLInputElement;
  numbered.checked = ch.numbered;
  $("ch-numbered-row").hidden = ch.kind !== "chapter" && ch.kind !== "part";
  void renderNumber();
  fitTitles();
}

function selectChapter(index: number) {
  if (!state.book || index < 0 || index >= state.book.chapters.length) return;
  history.breakGroup();
  state.selected = index;
  renderList();
  document.querySelector("#chapter-list .selected")?.scrollIntoView({ block: "nearest" });
  renderChapterProps();
  editor?.setBlocks(current().blocks);
  $("editor").scrollTop = 0;
  if (state.previewMode === "ebook") schedulePreview(0);
}

function renderInspector() {
  const book = state.book!;
  const m = book.metadata as unknown as Record<string, unknown>;
  document.querySelectorAll<HTMLInputElement>("[data-meta]").forEach((el) => {
    const v = m[el.dataset.meta!];
    el.value = v === null || v === undefined ? "" : String(v);
  });
  const s = book.settings;
  ($("set-theme") as HTMLSelectElement).value = s.theme;
  $("theme-desc").textContent = state.catalog?.themes.find((t) => t.id === s.theme)?.description ?? "";
  renderFonts();
  ($("set-trim") as HTMLSelectElement).value = s.trim;
  ($("set-size") as HTMLInputElement).value = String(s.font_size_pt);
  ($("set-smart") as HTMLInputElement).checked = s.typography.smart_quotes;
  const fs = s.typography.french_spacing;
  ($("set-french") as HTMLSelectElement).value = fs === null ? "auto" : fs ? "yes" : "no";
  document.querySelectorAll<HTMLInputElement>("[data-page]").forEach((el) => {
    el.checked = (s.pages as unknown as Record<string, boolean>)[el.dataset.page!];
  });
  ($("set-dropcap") as HTMLSelectElement).value = s.drop_cap ?? "none";
  ($("set-scene") as HTMLSelectElement).value = s.scene_break ?? "theme";
  $("scene-note").hidden = s.scene_break !== "blank";
  renderCover();
  renderLarge();
  renderStoresCount();
  renderExports();
}

/** Les polices fournies, celle de l'auteur, et de quoi en choisir une autre. */
function renderFonts() {
  const s = state.book!.settings;
  const options: [string, string][] = [["", t("Celle du thème")]];
  for (const f of state.catalog?.fonts ?? []) options.push([f.id, f.name]);
  if (s.custom_font) options.push([CUSTOM_FONT, s.custom_font.family]);
  options.push([CHOOSE_FONT, t("Choisir une police…")]);
  const select = $("set-font") as HTMLSelectElement;
  select.innerHTML = options.map(([k, v]) => `<option value="${esc(k)}">${esc(v)}</option>`).join("");
  select.value = options.some(([k]) => k === s.font) ? s.font! : "";
}

const CUSTOM_FONT = "custom";
const CHOOSE_FONT = "choose";

/** Une police de l'ordinateur pour le texte imprimé. */
async function chooseFont() {
  const book = state.book!;
  try {
    const path = await open({
      multiple: false,
      title: t("Choisir une police"),
      filters: [{ name: t("Polices"), extensions: ["ttf", "otf", "ttc", "otc"] }],
    });
    if (typeof path !== "string" || state.book !== book) return;
    const font = await api.chooseFont(path);
    if (state.book !== book) return;
    change(null, () => {
      book.settings.custom_font = font;
      book.settings.font = CUSTOM_FONT;
    });
    setStatus(t("Police du texte imprimé : {name}", { name: font.family }));
  } catch (e) {
    await showError(e);
  } finally {
    if (state.book) renderFonts();
  }
}

/** Ce que contiendra chaque fichier, dans « Publier ». */
function renderExports() {
  const book = state.book!;
  const trim = state.catalog?.trims.find((tr) => tr.id === book.settings.trim)?.label ?? "";
  $("ex-print").textContent = t("PDF de l’intérieur, {trim}", { trim });
  const printer = PRINTER_LABELS[cover().printer ?? "kdp"];
  $("ex-cover").textContent = t("PDF déplié, pour {printer}", { printer: t(printer) });
}

function renderAll() {
  renderList();
  renderChapterProps();
  editor?.setBlocks(current().blocks);
  renderInspector();
  renderIssues();
  schedulePreview(0);
}

// --- Aperçu ----------------------------------------------------------------------

function showSpace(space: Space) {
  if (!state.book) return;
  const from = state.space;
  // On arrive dans la mise en page à l'endroit du texte où l'on travaillait.
  if (space === "layout" && from === "write") aimPreview();
  state.space = space;
  for (const s of SPACES) $(`space-${s}`).hidden = s !== space;
  document.querySelectorAll<HTMLElement>("[data-space]").forEach((b) => {
    const active = b.dataset.space === space;
    b.classList.toggle("active", active);
    if (active) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  });
  toggleChapterMenu(false);
  $("text-zoom").hidden = space !== "write";
  if (space === "write") fitTitles();
  if (space === "layout") showLayout();
  // Le contrôle est à jour dès qu'on ouvre l'écran.
  if (space === "publish" && (!state.issues || state.issuesStale)) void runCheck();
}

/** Montre l'aperçu demandé et les réglages qui vont avec. */
function showLayout(part = state.part, mode = state.previewMode) {
  if (mode !== state.previewMode) keepPlace(mode);
  state.part = part;
  state.previewMode = mode;
  const visible =
    part === "cover" ? ["cover"] : ["inside", mode === "ebook" ? "screens" : "print", mode === "large" ? "large" : "settings"];
  document.querySelectorAll<HTMLElement>("[data-for]").forEach((el) => (el.hidden = !visible.includes(el.dataset.for!)));
  document.querySelectorAll<HTMLElement>("[data-part]").forEach((b) => b.classList.toggle("active", b.dataset.part === part));
  for (const m of ["print", "large", "ebook"]) $(`pv-${m}`).classList.toggle("active", m === mode);
  schedulePreview(0);
}

/** La fiche du livre (titre, auteur, ISBN…), dans « Publier ». */
function showBook(field = "title") {
  showSpace("publish");
  const el = document.querySelector<HTMLInputElement>(`[data-meta="${field}"]`);
  el?.focus();
  el?.select();
}

const PANELS = { write: ["sidebar", "btn-chapters"], layout: ["settings", "btn-settings"] } as const;

/** Ouvre ou replie le panneau latéral de l'espace ; le choix est gardé d'une séance à l'autre. */
function togglePanel(space: "write" | "layout", open = $(PANELS[space][0]).hidden) {
  const [panel, button] = PANELS[space];
  $(panel).hidden = !open;
  $(button).setAttribute("aria-expanded", String(open));
  $(button).classList.toggle("active", open);
  toggleChapterMenu(false);
  try {
    localStorage.setItem(`manuce.panel.${panel}`, open ? "open" : "closed");
  } catch {
    // Tant pis : le choix ne sera pas mémorisé.
  }
}

function restorePanels() {
  for (const space of ["write", "layout"] as const) {
    let saved: string | null = null;
    try {
      saved = localStorage.getItem(`manuce.panel.${PANELS[space][0]}`);
    } catch {
      // Stockage indisponible : panneaux ouverts.
    }
    togglePanel(space, saved !== "closed");
  }
}

/** Les aperçus (pages, couverture) se recomposent peu après chaque modification. */
function schedulePreview(delay = 700) {
  window.clearTimeout(state.previewTimer);
  if (!state.book || state.space !== "layout") return;
  state.previewTimer = window.setTimeout(state.part === "cover" ? refreshCover : refreshPreview, delay);
}

/** Place `el` au plus grand dans son cadre, aux proportions `ratio` (largeur / hauteur). */
function fitStage(el: HTMLElement, ratio: number) {
  const room = el.parentElement!;
  const width = Math.min(room.clientWidth, room.clientHeight * ratio);
  if (width <= 0) return;
  el.style.width = `${Math.floor(width)}px`;
  el.style.height = `${Math.floor(width / ratio)}px`;
}

let devicePreview: DevicePreview | null = null;
/** Où ouvrir le chapitre suivant dans l'aperçu à l'écran. */
let screenPlace: "start" | "end" = "start";

async function refreshPreview(): Promise<void> {
  const book = state.book;
  if (!book) return;
  if (state.previewMode !== "ebook") {
    const target = state.previewTarget;
    state.previewTarget = null;
    return loadPages(target ?? anchor(), false, target);
  }
  try {
    const { id } = current();
    const html = await api.previewEbook(book, state.selected);
    if (state.previewMode !== "ebook" || current().id !== id) return;
    devicePreview?.show(html, state.previewChapter === id ? "stay" : screenPlace);
    screenPlace = "start";
    state.previewChapter = id;
  } catch (e) {
    setStatus(`${t("L’aperçu a échoué.")} ${String(e)}`);
  }
}

/** Tourne la page à l'écran ; au bout du chapitre, on passe au voisin. */
function turnScreen(step: 1 | -1) {
  if (devicePreview?.turn(step)) return;
  const next = state.selected + step;
  if (!state.book?.chapters[next]) return;
  screenPlace = step > 0 ? "start" : "end";
  selectChapter(next);
}

// --- Pages imprimées ---
//
// Une double page à la fois. Le moteur indique où commence chaque paragraphe :
// l'aperçu s'ouvre là où l'on écrivait, et un clic ramène au texte.

type Target = { first: number } | { section: string; block: number | null };

const paper = {
  /** Adresses des pages déjà dessinées, par indice. */
  drawn: new Map<number, string>(),
  total: 0,
  ratio: 1.3,
  places: [] as Place[],
  seq: 0,
};

/** Vise le paragraphe du curseur, s'il a bougé depuis le dernier aperçu. */
function aimPreview() {
  const section = current().id;
  const block = editor?.currentBlockIndex() ?? 0;
  const cursor = `${section}:${block}`;
  if (cursor === state.previewCursor) return;
  state.previewCursor = cursor;
  state.previewTarget = { section, block };
}

/** On change d'aperçu (imprimé, gros caractères, écrans) sans perdre l'endroit qu'on regardait. */
function keepPlace(next: PreviewMode) {
  if (state.space !== "layout" || state.previewTarget) return;
  if (state.previewMode === "ebook") {
    state.previewTarget = { section: current().id, block: 0 };
    return;
  }
  const place = firstPlace();
  if (!place) return;
  if (next !== "ebook") {
    state.previewTarget = { section: place.section, block: place.block ?? 0 };
    return;
  }
  const chapter = state.book!.chapters.findIndex((c) => c.id === place.section);
  if (chapter >= 0 && chapter !== state.selected) selectChapter(chapter);
}

/** Le premier paragraphe qui commence dans la double page affichée. */
function firstPlace(): Place | undefined {
  const [first, last] = [state.previewFirst + 1, state.previewFirst + 2];
  return paper.places.find((p) => p.page >= first && p.page <= last);
}

/** Après un changement de réglage : le paragraphe qu'on regardait, même s'il a changé de page. */
function anchor(): Target {
  const place = firstPlace();
  return place ? { section: place.section, block: place.block } : { first: state.previewFirst };
}

/** Compose les pages autour de `at` et montre la double page ; `flash` : le paragraphe à signaler. */
async function loadPages(at: Target, reuse: boolean, flash: { section: string; block: number } | null = null): Promise<void> {
  const book = state.book;
  if (!book) return;
  const seq = ++paper.seq;
  const mode = state.previewMode;
  if (!reuse) setStatus(t("Mise en page de l’aperçu…"));
  const stage = $("pv-pages").parentElement!;
  stage.classList.add("busy");
  try {
    const { pages, first, places, report } = await api.previewPrint(book, at, PREVIEW_PAGES, mode === "large", reuse);
    if (seq !== paper.seq || state.previewMode !== mode) return; // un autre aperçu a été demandé entre-temps
    if (!reuse) {
      paper.drawn.forEach((url) => URL.revokeObjectURL(url));
      paper.drawn.clear();
    }
    if (mode === "large") state.largePages = report.pages;
    paper.total = report.pages;
    paper.places = places;
    paper.ratio = (2 * report.width_mm) / report.height_mm;
    // Le livre a raccourci : on montre la dernière double page.
    if (pages.length === 0 && first > 0) return loadPages({ first: leftPage(report.pages - 1) }, true);
    pages.forEach((svg, i) => {
      if (!paper.drawn.has(first + i))
        paper.drawn.set(first + i, URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" })));
    });
    state.previewFirst = first;
    renderSpread();
    if (flash) flashPlace(flash);
    $("pv-report").innerHTML = report.warnings.map((w) => `<p class="warn">⚠ ${esc(w)}</p>`).join("");
    if (!reuse) setStatus(t("Aperçu : {pages} pages, marge intérieure {mm} mm.", { pages: report.pages, mm: mm(report.inner_margin_mm) }));
  } catch (e) {
    if (seq !== paper.seq) return;
    $("pv-report").innerHTML = `<p class="warn">${esc(String(e))}</p>`;
    setStatus(t("L’aperçu a échoué."));
  } finally {
    if (seq === paper.seq) stage.classList.remove("busy");
  }
}

/** Page de gauche de la double page (indices à partir de 0 ; la page 1 est seule, à droite). */
const leftPage = (page: number) => (page <= 0 ? 0 : page - ((page + 1) % 2));

const spreadPages = (first: number) => (first === 0 ? [0] : [first, first + 1]).filter((p) => p < paper.total);

function renderSpread() {
  const first = state.previewFirst;
  const pages = spreadPages(first);
  const box = $("pv-pages");
  box.replaceChildren(
    ...pages.map((p) => {
      const page = document.createElement("div");
      page.className = "page";
      page.dataset.page = String(p + 1);
      const img = document.createElement("img");
      img.src = paper.drawn.get(p) ?? "";
      img.alt = t("Page {n}", { n: p + 1 });
      const band = document.createElement("div");
      band.className = "band";
      page.append(img, band);
      return page;
    }),
  );
  box.classList.toggle("first", first === 0);
  fitStage(box, paper.ratio);
  $("pv-range").textContent =
    pages.length > 1
      ? t("Pages {a} et {b} sur {total}", { a: first + 1, b: first + 2, total: paper.total })
      : t("Page {a} sur {total}", { a: first + 1, total: paper.total });
  ($("pv-prev") as HTMLButtonElement).disabled = first === 0;
  ($("pv-next") as HTMLButtonElement).disabled = first + pages.length >= paper.total;
}

function turnPages(step: 1 | -1) {
  const first = state.previewFirst;
  const next = step > 0 ? first + spreadPages(first).length : leftPage(first - 1);
  if (next >= paper.total || first + step < 0) return;
  if (spreadPages(next).every((p) => paper.drawn.has(p))) {
    state.previewFirst = next;
    renderSpread();
  } else {
    void loadPages({ first: next }, true);
  }
}

/** `findLastIndex` n'existe pas sur les Mac plus anciens. */
function lastIndex(test: (p: Place) => boolean): number {
  let i = paper.places.length - 1;
  while (i >= 0 && !test(paper.places[i])) i--;
  return i;
}

/** Le paragraphe imprimé à cet endroit : son rang dans `paper.places` (-1 : aucun). */
function placeAt(page: number, y: number): number {
  // Une demi-ligne de tolérance : le repère est au ras de la première ligne.
  return lastIndex((p) => p.page < page || (p.page === page && p.y <= y + 0.008));
}

/** Zone d'un paragraphe sur une page, en fractions de la hauteur. */
function bandOf(index: number, page: number): [number, number] | null {
  const place = paper.places[index];
  if (!place || place.block === null || place.page > page) return null;
  const next = paper.places[index + 1];
  // Le dernier repère d'une section en marque la fin : ce n'est pas un paragraphe.
  if (!next || next.section !== place.section || next.page < page) return null;
  const top = place.page === page ? place.y : 0.06;
  const bottom = next.page === page ? next.y : 0.93;
  return bottom > top ? [top, bottom] : null;
}

function showBand(page: HTMLElement, index: number) {
  const band = page.querySelector<HTMLElement>(".band")!;
  const zone = bandOf(index, Number(page.dataset.page));
  band.style.display = zone ? "block" : "none";
  if (!zone) return;
  band.style.top = `${zone[0] * 100}%`;
  band.style.height = `${(zone[1] - zone[0]) * 100}%`;
}

/** Signale brièvement, dans la page, le paragraphe où se trouve le curseur. */
function flashPlace(target: { section: string; block: number }) {
  const index = lastIndex((p) => p.section === target.section && (p.block ?? -1) <= target.block);
  document.querySelectorAll<HTMLElement>("#pv-pages .page").forEach((page) => {
    showBand(page, index);
    const band = page.querySelector<HTMLElement>(".band")!;
    if (band.style.display !== "block") return;
    band.classList.add("flash");
    window.setTimeout(() => {
      band.classList.remove("flash");
      band.style.display = "none";
    }, 1600);
  });
}

const pageUnder = (e: MouseEvent): [HTMLElement, number] | null => {
  const page = (e.target as HTMLElement).closest<HTMLElement>("#pv-pages .page");
  if (!page) return null;
  const box = page.getBoundingClientRect();
  return [page, placeAt(Number(page.dataset.page), (e.clientY - box.top) / box.height)];
};

/** Clic dans une page : on retrouve le paragraphe dans le texte. */
function openPlace(e: MouseEvent) {
  const hit = pageUnder(e);
  if (!hit) return;
  const place = paper.places[hit[1]];
  // Avant la première section : page de titre, copyright.
  if (!place) return showBook();
  const chapter = state.book!.chapters.findIndex((c) => c.id === place.section);
  if (chapter < 0) return;
  showSpace("write");
  if (chapter !== state.selected) selectChapter(chapter);
  if (place.block === null) $("ch-title").focus();
  else editor?.selectBlock(Math.min(place.block, current().blocks.length - 1), [0, 0]);
  // Revenir aussitôt à la mise en page montre la même page.
  state.previewCursor = `${place.section}:${editor?.currentBlockIndex() ?? 0}`;
}

// --- Couverture --------------------------------------------------------------------

function renderCover() {
  const c = cover();
  $("cv-image").textContent = c.front_image ? baseName(c.front_image) : t("Aucune image");
  $("cv-image").title = c.front_image ?? "";
  ($("cv-remove") as HTMLButtonElement).disabled = !c.front_image;
  const printer = c.printer ?? "kdp";
  const stock = c.stock ?? DEFAULT_STOCK;
  ($("cv-printer") as HTMLSelectElement).value = printer;
  $("cv-paper-row").hidden = printer === "other";
  $("cv-stock").hidden = printer !== "other";
  $("cv-spine-row").hidden = printer === "kdp";
  ($("cv-paper") as HTMLSelectElement).value = c.paper;
  for (const [id, value] of [
    ["cv-gsm", stock.gsm],
    ["cv-bulk", stock.bulk],
    ["cv-bleed", stock.bleed_mm],
    ["cv-spine-mm", c.spine?.mm],
  ] as const) {
    const input = $(id) as HTMLInputElement;
    if (document.activeElement !== input) input.value = value === undefined ? "" : String(value);
  }
  ($("cv-color") as HTMLInputElement).value = /^#[0-9a-f]{6}$/i.test(c.back_color) ? c.back_color : "#1f2a3a";
  ($("cv-spine") as HTMLInputElement).checked = c.spine_text;
  const back = $("cv-back") as HTMLTextAreaElement;
  if (document.activeElement !== back) back.value = c.back_text ?? "";
  $("cv-mode-cover").classList.toggle("active", !state.coverTemplate);
  $("cv-mode-template").classList.toggle("active", state.coverTemplate);
}

const DEFAULT_STOCK: Stock = { gsm: 80, bulk: 1.3, bleed_mm: 5 };

/** Le dos saisi (`undefined` : aucun), avec le nombre de pages connu au moment de la saisie. */
function readSpine(id: string, pages: number | undefined): PrinterSpine | undefined {
  const input = $(id) as HTMLInputElement;
  const value = input.valueAsNumber;
  return input.validity.valid && value > 0 ? { mm: value, ...(pages ? { pages } : {}) } : undefined;
}

const mm = (x: number) => (getLang() === "fr" ? x.toFixed(1).replace(".", ",") : x.toFixed(1));

let coverRatio = 1.3;

async function refreshCover(): Promise<void> {
  const book = state.book;
  if (!book) return;
  const seq = ++state.coverSeq;
  try {
    setStatus(t("Mise en page de la couverture…"));
    const { svg, report } = await api.previewCover(book, state.coverTemplate);
    if (seq !== state.coverSeq) return; // une mise à jour plus récente est en route
    const box = $("cv-preview");
    box.querySelectorAll("img").forEach((img) => URL.revokeObjectURL(img.src));
    const img = document.createElement("img");
    img.src = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
    img.alt = state.coverTemplate ? t("Gabarit de couverture") : t("Aperçu de la couverture");
    box.replaceChildren(img);
    coverRatio = report.layout.total_w_mm / report.layout.total_h_mm;
    fitStage(box, coverRatio);
    state.coverPages = report.layout.pages;
    $("cv-summary").textContent = report.summary;
    $("cv-report").innerHTML = report.warnings.map((w) => `<p class="warn">⚠ ${esc(w)}</p>`).join("");
    const dpi = report.front_dpi === null ? "" : t(" · image à {dpi} ppp", { dpi: Math.round(report.front_dpi) });
    setStatus(
      t("Couverture : dos de {mm} mm pour {pages} pages{dpi}.", { mm: mm(report.layout.spine_mm), pages: report.layout.pages, dpi }),
    );
  } catch (e) {
    if (seq !== state.coverSeq) return;
    $("cv-report").innerHTML = `<p class="warn">${esc(String(e))}</p>`;
    setStatus(t("L’aperçu de la couverture a échoué."));
  }
}

async function chooseCoverImage() {
  if (!state.book) return;
  const path = await open({
    multiple: false,
    filters: [{ name: t("Image (JPEG ou PNG)"), extensions: ["jpg", "jpeg", "png"] }],
  });
  if (typeof path !== "string") return;
  change(null, () => (cover().front_image = path));
  renderCover();
}

async function exportCover(template: boolean) {
  const book = state.book;
  if (!book) return;
  const suffix = template ? t("gabarit") : t("couverture");
  const path = await save({
    defaultPath: withExtension(state.projectPath, book.metadata.title, "pdf").replace(/\.pdf$/, `-${suffix}.pdf`),
    filters: [{ name: "PDF", extensions: ["pdf"] }],
  });
  if (!path) return;
  try {
    setStatus(template ? t("Création du gabarit…") : t("Mise en page de la couverture…"));
    const report = await api.exportCover(path, book, template);
    setStatus(
      t(template ? "Gabarit créé : {name} · {summary}" : "Couverture créée : {name} · {summary}", {
        name: baseName(path),
        summary: report.summary,
      }),
    );
    if (report.warnings.length) await message(report.warnings.join("\n\n"), { title: t("Points à vérifier") });
  } catch (e) {
    await showError(e);
  }
}

// --- Rechercher / remplacer -------------------------------------------------------------

const find = { open: false, matches: [] as Match[], index: -1, timer: 0 };

function findOptions(): SearchOptions {
  return {
    matchCase: ($("fd-case") as HTMLInputElement).checked,
    matchAccents: ($("fd-accents") as HTMLInputElement).checked,
    wholeWord: ($("fd-word") as HTMLInputElement).checked,
  };
}

type FindKey = [number, number, number];

/** Ordre d'une occurrence dans le livre (titre, sous-titre, puis blocs). */
function matchKey(m: Pick<Match, "chapter" | "place" | "start">): FindKey {
  const place = m.place.kind === "title" ? -2 : m.place.kind === "subtitle" ? -1 : m.place.block;
  return [m.chapter, place, m.start];
}

function isBefore(a: FindKey, b: FindKey): boolean {
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] < b[i];
  return false;
}

function openFind(replace = false) {
  if (!state.book) return;
  showSpace("write");
  $("find-bar").hidden = false;
  find.open = true;
  const selected = editor?.selectedText() ?? "";
  const query = $("fd-query") as HTMLInputElement;
  if (selected && selected.length <= 80 && !selected.includes("\n")) query.value = selected;
  const input = (replace && query.value ? $("fd-replace") : query) as HTMLInputElement;
  input.focus();
  input.select();
  refreshFind(null);
}

function closeFind() {
  $("find-bar").hidden = true;
  find.open = false;
  find.matches = [];
  find.index = -1;
  editor?.setHighlights([]);
  $("ch-title").classList.remove("find-hit");
  $("ch-subtitle").classList.remove("find-hit");
  editor?.focus();
}

function scheduleFindRefresh() {
  window.clearTimeout(find.timer);
  const currentMatch = find.matches[find.index];
  find.timer = window.setTimeout(() => refreshFind(currentMatch ? matchKey(currentMatch) : null, false), 250);
}

/**
 * Recalcule les occurrences. `from` : position à partir de laquelle reprendre
 * (sinon, le début de la section en cours). `go` : aller à l'occurrence trouvée.
 */
function refreshFind(from: FindKey | null, go = true) {
  if (!find.open || !state.book) return;
  const query = ($("fd-query") as HTMLInputElement).value;
  find.matches = query ? findAll(state.book, query, findOptions()) : [];
  const start: FindKey = from ?? [state.selected, -3, 0];
  const i = find.matches.findIndex((m) => !isBefore(matchKey(m), start));
  find.index = find.matches.length ? (i >= 0 ? i : 0) : -1;
  if (go) showMatch();
  else renderFind();
}

function showMatch() {
  const m = find.matches[find.index];
  if (m && m.chapter !== state.selected) selectChapter(m.chapter);
  renderFind();
}

function renderFind() {
  const n = find.matches.length;
  const query = ($("fd-query") as HTMLInputElement).value;
  const sections = new Set(find.matches.map((m) => m.chapter)).size;
  $("fd-count").textContent = n
    ? t(sections > 1 ? "{i} sur {n} · {s} sections" : "{i} sur {n}", { i: find.index + 1, n, s: sections })
    : query
      ? t("Aucun résultat")
      : "";
  for (const id of ["fd-prev", "fd-next", "fd-one", "fd-all"]) ($(id) as HTMLButtonElement).disabled = n === 0;
  const currentMatch = find.matches[find.index];
  editor?.setHighlights(
    find.matches
      .filter((m) => m.chapter === state.selected && m.place.kind === "block")
      .map((m) => ({
        block: (m.place as { block: number }).block,
        start: m.start,
        length: m.length,
        current: m === currentMatch,
      })),
  );
  for (const field of ["title", "subtitle"] as const) {
    const input = $(field === "title" ? "ch-title" : "ch-subtitle") as HTMLInputElement;
    const hit = !!currentMatch && currentMatch.chapter === state.selected && currentMatch.place.kind === field;
    input.classList.toggle("find-hit", hit);
    if (hit) input.setSelectionRange(currentMatch.start, currentMatch.start + currentMatch.length);
  }
}

function stepFind(delta: number) {
  if (!find.open) return openFind();
  if (!find.matches.length) return refreshFind(null);
  find.index = (find.index + delta + find.matches.length) % find.matches.length;
  showMatch();
}

function replaceOne() {
  const book = state.book;
  const m = find.matches[find.index];
  if (!book || !m) return;
  const replacement = ($("fd-replace") as HTMLInputElement).value;
  if (m.chapter !== state.selected) selectChapter(m.chapter);
  if (m.place.kind === "block") {
    history.breakGroup();
    editor?.replaceText(m.place.block, m.start, m.length, replacement);
    history.breakGroup();
  } else {
    const field = m.place.kind;
    const value = current()[field] ?? "";
    change(null, () =>
      updateChapter(m.chapter, { [field]: value.slice(0, m.start) + replacement + value.slice(m.start + m.length) }),
    );
    renderChapterProps();
    renderList();
  }
  // On reprend après le texte remplacé (qui peut contenir lui-même ce qu'on cherche).
  refreshFind([m.chapter, matchKey(m)[1], m.start + replacement.length]);
}

async function replaceAll() {
  const book = state.book;
  if (!book) return;
  const query = ($("fd-query") as HTMLInputElement).value;
  const matches = query ? findAll(book, query, findOptions()) : [];
  if (!matches.length) return;
  const replacement = ($("fd-replace") as HTMLInputElement).value;
  const byChapter = new Map<number, Match[]>();
  for (const m of matches) byChapter.set(m.chapter, [...(byChapter.get(m.chapter) ?? []), m]);
  await snapshot_("before_replace");
  change(null, () => {
    book.chapters = book.chapters.map((ch, i) => {
      const list = byChapter.get(i);
      return list ? replaceInChapter(ch, list, replacement) : ch;
    });
  });
  renderAll();
  refreshFind(null, false);
  setStatus(
    t(matches.length > 1 ? "{n} remplacements dans {s} section(s). {mod}Z pour annuler." : "1 remplacement. {mod}Z pour annuler.", {
      n: matches.length,
      s: byChapter.size,
      mod: MOD,
    }),
  );
}

// --- Liens et liens boutiques -------------------------------------------------------

function storeLinks(): StoreLink[] {
  const book = state.book!;
  book.store_links ??= [];
  return book.store_links;
}

function truncate(text: string, n: number): string {
  const t = text.replace(/\s+/g, " ").trim();
  return t.length > n ? `${t.slice(0, n - 1)}…` : t;
}

function renderStoreSelect(selected?: string) {
  const select = $("lk-store") as HTMLSelectElement;
  const links = storeLinks();
  select.innerHTML = links.length
    ? links.map((l) => `<option value="${esc(l.id)}">${esc(l.name || t("(sans nom)"))}</option>`).join("")
    : `<option value="">${esc(t("Aucun lien boutique : cliquez sur « Gérer… »"))}</option>`;
  if (selected) select.value = selected;
}

function openLinkDialog() {
  if (!state.book || !editor) return;
  const target = editor.linkTarget();
  if (!target || !target.text.trim()) {
    setStatus(t("Sélectionnez le texte du lien (dans un seul paragraphe), puis cliquez sur « Lien »."));
    editor.focus();
    return;
  }
  const href = target.href;
  const isStore = !!href?.startsWith("store:");
  $("lk-text").textContent = t("« {text} »", { text: truncate(target.text, 90) });
  (document.querySelector(`input[name="lk-kind"][value="${isStore ? "store" : "url"}"]`) as HTMLInputElement).checked = true;
  ($("lk-url") as HTMLInputElement).value = href && !isStore ? href : "";
  renderStoreSelect(isStore ? href!.slice(6) : undefined);
  $("lk-remove").hidden = !href;
  ($("link-dialog") as HTMLDialogElement).showModal();
  (isStore ? $("lk-store") : $("lk-url")).focus();
}

function applyLinkDialog() {
  const kind = (document.querySelector('input[name="lk-kind"]:checked') as HTMLInputElement).value;
  let href: string | null = null;
  if (kind === "url") {
    let url = ($("lk-url") as HTMLInputElement).value.trim();
    if (url && !/^(https?:|mailto:)/i.test(url)) {
      url = url.includes("@") && !url.includes("/") ? `mailto:${url}` : `https://${url}`;
    }
    href = url || null;
  } else {
    const id = ($("lk-store") as HTMLSelectElement).value;
    if (!id) {
      setStatus(t("Créez d’abord un lien boutique avec « Gérer… »."));
      return;
    }
    href = `store:${id}`;
  }
  ($("link-dialog") as HTMLDialogElement).close();
  editor?.setLink(href);
  setStatus(href ? t("Lien posé.") : t("Lien retiré."));
}

// --- Images du texte --------------------------------------------------------------------

async function pickPicture(): Promise<string | null> {
  const path = await open({
    multiple: false,
    filters: [{ name: t("Image (JPEG ou PNG)"), extensions: ["jpg", "jpeg", "png"] }],
  });
  return typeof path === "string" ? path : null;
}

/** Bouton « Image » : règle l'image sélectionnée, ou en ajoute une. */
async function pictureButton() {
  if (!editor) return;
  if (editor.selectedPicture()) return openPictureDialog();
  const chapter = current().id;
  const path = await pickPicture();
  if (path && state.book && current().id === chapter) await insertPicture(path);
}

async function insertPicture(path: string) {
  try {
    await loadPicture(path); // refuse tout de suite un fichier illisible
  } catch (e) {
    return showError(e);
  }
  history.breakGroup();
  editor?.insertPicture({ path });
  openPictureDialog();
}

/**
 * Image choisie avec « Remplacer… », pas encore appliquée. Sinon on garde celle
 * du texte, dont le fichier a pu être déplacé par l'enregistrement automatique.
 */
let replacement: string | null = null;

function renderPictureDialog() {
  const img = $("im-preview") as HTMLImageElement;
  img.removeAttribute("src");
  const path = replacement ?? editor?.selectedPicture()?.path;
  if (!path) return;
  loadPicture(path).then(
    (src) => {
      if (path === (replacement ?? editor?.selectedPicture()?.path)) img.src = src;
    },
    () => {},
  );
  const full = ($("im-full") as HTMLInputElement).checked;
  const width = $("im-width") as HTMLInputElement;
  width.disabled = full;
  $("im-width-value").textContent = full ? "" : `${width.value} %`;
}

function openPictureDialog() {
  const picture = editor?.selectedPicture();
  if (!picture) return;
  replacement = null;
  ($("im-alt") as HTMLTextAreaElement).value = picture.alt ?? "";
  ($("im-caption") as HTMLInputElement).value = picture.caption ?? "";
  ($("im-width") as HTMLInputElement).value = String(picture.width ?? 100);
  ($("im-full") as HTMLInputElement).checked = !!picture.full_page;
  renderPictureDialog();
  ($("image-dialog") as HTMLDialogElement).showModal();
  $("im-alt").focus();
}

function applyPictureDialog() {
  const old = editor?.selectedPicture();
  ($("image-dialog") as HTMLDialogElement).close();
  if (!old) return;
  const alt = ($("im-alt") as HTMLTextAreaElement).value.replace(/\s+/g, " ").trim();
  const caption = ($("im-caption") as HTMLInputElement).value.trim();
  const width = Number(($("im-width") as HTMLInputElement).value);
  const picture: Picture = { path: replacement ?? old.path };
  if (alt) picture.alt = alt;
  if (caption) picture.caption = caption;
  if (width < 100) picture.width = width;
  if (($("im-full") as HTMLInputElement).checked) picture.full_page = true;
  // Une image remplacée n'est plus celle du manuscrit.
  if (old.digest && !replacement) picture.digest = old.digest;
  history.breakGroup();
  editor!.setPicture(picture);
  editor!.focus();
}

/** Nombre d'utilisations d'un lien boutique dans le texte. */
function storeLinkUses(id: string): number {
  let n = 0;
  for (const ch of state.book!.chapters)
    for (const b of ch.blocks)
      if ("inlines" in b)
        for (const i of b.inlines) if (i.type === "text" && typeof i.link === "object" && i.link.store === id) n++;
  return n;
}

function renderStoreLinks() {
  const links = storeLinks();
  const stores = state.catalog?.stores ?? [];
  $("st-list").innerHTML = links.length
    ? links
        .map(
          (l, i) => `<div class="store-link" data-i="${i}">
        <div class="head">
          <input data-f="name" value="${esc(l.name)}" placeholder="${esc(t("Nom, pour vous y retrouver (ex. : Tome 2)"))}" />
          <span class="muted small">${t("{n} utilisation(s)", { n: storeLinkUses(l.id) })}</span>
          <button data-del="${i}">${t("Supprimer")}</button>
        </div>
        <div class="grid">
          <span>${t("Adresse par défaut")}</span><input data-f="default" value="${esc(l.default)}" placeholder="https://…" />
          ${stores
            .map(
              (st) =>
                `<span>${esc(st.name)}</span><input data-f="${st.id}" value="${esc(l.urls[st.id] ?? "")}" placeholder="https://…" />`,
            )
            .join("")}
        </div>
      </div>`,
        )
        .join("")
    : `<p class="muted">${t("Aucun lien boutique pour l’instant.")}</p>`;
  renderStoresCount();
}

function renderStoresCount() {
  const n = state.book?.store_links?.length ?? 0;
  $("stores-count").textContent = n ? t(n > 1 ? "{n} liens" : "1 lien", { n }) : "";
}

function openStoresDialog() {
  if (!state.book) return;
  renderStoreLinks();
  ($("stores-dialog") as HTMLDialogElement).showModal();
}

function addStoreLink() {
  const links = storeLinks();
  let id: string;
  do id = `sl-${Math.random().toString(36).slice(2, 8)}`;
  while (links.some((l) => l.id === id));
  change(null, () => storeLinks().push({ id, name: "", default: "", urls: {} }));
  renderStoreLinks();
  ($("st-list").querySelector(`.store-link:last-child input[data-f="name"]`) as HTMLInputElement | null)?.focus();
}

async function deleteStoreLink(index: number) {
  const link = storeLinks()[index];
  if (!link) return;
  const uses = storeLinkUses(link.id);
  if (
    uses > 0 &&
    !(await ask(
      t("« {name} » est utilisé {n} fois dans le livre. Ces liens seront retirés (le texte reste).", {
        name: link.name || t("Ce lien boutique"),
        n: uses,
      }),
      { title: t("Supprimer le lien boutique"), kind: "warning", okLabel: t("Supprimer"), cancelLabel: t("Annuler") },
    ))
  )
    return;
  change(null, () => {
    const book = state.book!;
    book.store_links = storeLinks().filter((l) => l.id !== link.id);
    if (uses > 0) {
      book.chapters = book.chapters.map((ch) => ({
        ...ch,
        blocks: ch.blocks.map((b) =>
          !("inlines" in b)
            ? b
            : {
                ...b,
                inlines: b.inlines.map((i) =>
                  i.type === "text" && typeof i.link === "object" && i.link.store === link.id ? { ...i, link: undefined } : i,
                ),
              },
        ),
      }));
    }
  });
  if (uses > 0) editor?.setBlocks(current().blocks, true);
  renderStoreLinks();
}

/** Plusieurs EPUB (un par boutique) quand le livre a des liens boutiques. */
function openExportDialog() {
  const stores = state.catalog?.stores ?? [];
  $("ex-stores").innerHTML = [{ id: "", name: t("Générique (autres boutiques, votre site)") }, ...stores]
    .map((st) => `<label class="check"><input type="checkbox" value="${st.id}" checked /> ${esc(st.name)}</label>`)
    .join("");
  ($("export-dialog") as HTMLDialogElement).showModal();
}

async function exportEpubs() {
  const book = state.book;
  if (!book) return;
  const chosen = [...$("ex-stores").querySelectorAll<HTMLInputElement>("input:checked")].map((c) => c.value);
  if (chosen.length === 0) return;
  ($("export-dialog") as HTMLDialogElement).close();
  const dir = await open({ directory: true, defaultPath: dirOf(state.projectPath ?? book.source?.path) || undefined });
  if (typeof dir !== "string") return;
  const base = baseName(withExtension(state.projectPath, book.metadata.title, "epub")).replace(/\.epub$/, "");
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  try {
    const names: string[] = [];
    for (const id of chosen) {
      const name = `${base}${id ? `-${id.replace("_", "-")}` : ""}.epub`;
      setStatus(t("Création de {name}…", { name }));
      await api.exportEpub(`${dir.replace(/[\\/]$/, "")}${sep}${name}`, book, (id || null) as StoreId | null);
      names.push(name);
    }
    setStatus(t("{n} EPUB créés dans {dir} : {names}", { n: names.length, dir: baseName(dir), names: names.join(", ") }));
  } catch (e) {
    await showError(e);
  }
}

// --- Contrôle avant publication -----------------------------------------------------

const SEVERITY: Record<Severity, { icon: string; group: string }> = {
  error: { icon: "⛔", group: tn("Bloquant") },
  warning: { icon: "⚠️", group: tn("À corriger") },
  info: { icon: "ℹ️", group: tn("À vérifier") },
};

/** Champ de la fiche du livre concerné par un problème de métadonnées. */
function fieldFor(issue: Issue): string | null {
  switch (issue.code) {
    case "title_missing":
      return "title";
    case "author_missing":
      return "author";
    case "isbn_print_invalid":
      return "isbn_print";
    case "isbn_ebook_invalid":
      return "isbn_ebook";
    case "isbn_shared":
      return "isbn_ebook";
    case "description_missing":
      return "description";
    default:
      return null;
  }
}

function setIssues(book: Book, issues: Issue[]) {
  state.issues = issues;
  state.issueChapters = issues.map((i) => (i.chapter === null ? null : (book.chapters[i.chapter]?.id ?? null)));
  state.issuesStale = state.book !== book;
  renderIssues();
}

function renderCheckSummary() {
  const issues = state.issues;
  const badge = $("ck-badge");
  if (!issues) {
    badge.hidden = true;
    $("ck-summary").textContent = "";
    $("ck-run").textContent = t("Vérifier le livre");
    return;
  }
  const n = { error: 0, warning: 0, info: 0 };
  for (const i of issues) n[i.severity]++;
  const serious = n.error + n.warning;
  badge.hidden = false;
  badge.textContent = serious ? String(serious) : "✓";
  badge.classList.toggle("ok", serious === 0);
  $("ck-run").textContent = t("Vérifier à nouveau");
  $("ck-summary").textContent = state.issuesStale
    ? t("Le livre a changé depuis la vérification.")
    : issues.length === 0
      ? t("Aucun problème détecté.")
      : [
          n.error && t(n.error > 1 ? "{n} bloquants" : "{n} bloquant", { n: n.error }),
          n.warning && t("{n} à corriger", { n: n.warning }),
          n.info && t("{n} à vérifier", { n: n.info }),
        ]
          .filter(Boolean)
          .join(" · ");
}

function renderIssues() {
  renderCheckSummary();
  const issues = state.issues;
  const list = $("ck-list");
  $("ck-intro").hidden = issues !== null;
  if (!issues || !state.book) {
    list.innerHTML = "";
    return;
  }
  if (issues.length === 0) {
    list.innerHTML = `<li class="all-good">✓ ${t("Rien à signaler : votre livre est prêt à publier.")}</li>`;
    return;
  }
  let html = "";
  let group: Severity | null = null;
  issues.forEach((issue, index) => {
    if (issue.severity !== group) {
      group = issue.severity;
      html += `<li class="group">${t(SEVERITY[group].group)}</li>`;
    }
    const id = state.issueChapters[index];
    const chapter = id ? state.book!.chapters.findIndex((c) => c.id === id) : -1;
    const where = chapter >= 0 ? chapterLabel(chapter) : "";
    const ex = issue.excerpt;
    const field = fieldFor(issue) !== null;
    const goto = chapter >= 0 || field || /^(cover_|print_|font_|spine_|source_changed|isbn_large)/.test(issue.code);
    html += `<li class="issue ${issue.severity}${goto ? " goto" : ""}" data-issue="${index}">
      <span class="sev">${SEVERITY[issue.severity].icon}</span>
      <div>
        <div class="msg">${esc(issue.message)}</div>
        ${where ? `<div class="where">${esc(where)}</div>` : ""}
        ${ex ? `<div class="excerpt">${esc(ex.before)}<mark>${esc(ex.passage)}</mark>${esc(ex.after)}</div>` : ""}
      </div>
      <div class="issue-actions">${issue.fix ? `<button data-fix="${esc(issue.fix)}" title="${esc(t("Corriger dans tout le livre ({mod}Z pour annuler)", { mod: MOD }))}">${t("Corriger")}</button>` : ""}
      ${goto ? `<button class="link" data-go>${field ? t("Remplir") : t("Voir")}</button>` : ""}</div>
    </li>`;
  });
  list.innerHTML = html;
}

async function runCheck(layout = true) {
  const book = state.book;
  if (!book) return;
  const button = $("ck-run") as HTMLButtonElement;
  button.disabled = true;
  setStatus(layout ? t("Vérification du livre et de sa mise en page…") : t("Vérification du livre…"));
  try {
    const issues = await api.checkBook(book, layout);
    setIssues(book, issues);
    const n = issues.filter((i) => i.severity !== "info").length;
    setStatus(
      issues.length === 0
        ? t("Vérification terminée : rien à signaler.")
        : n === 0
          ? t("Vérification terminée : seulement quelques points à vérifier.")
          : t(n > 1 ? "Vérification terminée : {n} points à corriger." : "Vérification terminée : 1 point à corriger.", { n }),
    );
  } catch (e) {
    await showError(e);
  } finally {
    button.disabled = false;
  }
}

function goToIssue(index: number) {
  const issue = state.issues?.[index];
  const book = state.book;
  if (!issue || !book) return;
  const id = state.issueChapters[index];
  if (id) {
    const chapter = book.chapters.findIndex((c) => c.id === id);
    if (chapter < 0) {
      setStatus(t("Cette section n’existe plus."));
      return;
    }
    showSpace("write");
    selectChapter(chapter);
    if (issue.block !== null) editor?.selectBlock(issue.block, issue.range);
    else $("editor").scrollTo({ top: 0, behavior: "smooth" });
    return;
  }
  const field = fieldFor(issue);
  if (field) {
    showBook(field);
  } else if (issue.code.startsWith("cover_") || issue.code === "spine_text_omitted") {
    showLayout("cover");
    showSpace("layout");
  } else if (issue.code === "source_changed") {
    runAction("reimport");
  } else if (issue.code.startsWith("print_") || issue.code.startsWith("font_")) {
    showLayout("inside", "print");
    showSpace("layout");
  } else if (issue.code.startsWith("isbn_large")) {
    showLarge();
  }
}

async function applyFix(fix: string) {
  const book = state.book;
  if (!book) return;
  try {
    const fixed = await api.fixBook(book, fix);
    await snapshot_("before_fix");
    change(null, () => (state.book = fixed));
    renderAll();
    await runCheck();
    setStatus(t("Corrigé dans tout le livre. {mod}Z pour annuler.", { mod: MOD }));
  } catch (e) {
    await showError(e);
  }
}

/** Contrôle rapide avant d'exporter : on ne prévient que des problèmes bloquants. */
async function confirmExport(): Promise<boolean> {
  const book = state.book;
  if (!book) return false;
  let issues: Issue[];
  try {
    issues = await api.checkBook(book, false);
  } catch {
    return true;
  }
  const blocking = issues.filter((i) => i.severity === "error");
  if (blocking.length === 0) return true;
  const list = blocking
    .slice(0, 5)
    .map((i) => `• ${i.message}`)
    .join("\n");
  const rest = blocking.length - 5;
  const more = rest > 0 ? `\n${t(rest > 1 ? "… et {n} autres." : "… et un autre.", { n: rest })}` : "";
  const ok = await ask(
    `${t(blocking.length > 1 ? "Le contrôle avant publication a relevé {n} problèmes bloquants :" : "Le contrôle avant publication a relevé un problème bloquant :", { n: blocking.length })}\n\n${list}${more}\n\n${t("Un revendeur risque de refuser le fichier.")}`,
    {
      title: t("Avant d’exporter"),
      kind: "warning",
      okLabel: t("Exporter quand même"),
      cancelLabel: t("Voir les problèmes"),
    },
  );
  if (!ok) {
    setIssues(book, issues);
    showSpace("publish");
  }
  return ok;
}

// --- Enregistrement automatique et versions ---------------------------------------------

/** Crée une version de l'état actuel (avant une opération qui touche tout le livre). */
async function snapshot_(kind: VersionKind): Promise<VersionInfo | null> {
  if (!state.book) return null;
  try {
    return await api.saveVersion(state.book, kind);
  } catch (e) {
    setStatus(t("Impossible de créer une version : {error}", { error: String(e) }));
    return null;
  }
}

function scheduleAutosave() {
  window.clearTimeout(state.autosaveTimer);
  state.autosaveTimer = window.setTimeout(() => void autosave(), AUTOSAVE_DELAY_MS);
}

/**
 * Enregistre le projet (ou sa copie de secours s'il n'a pas encore de fichier).
 * Renvoie `true` si l'état enregistré est l'état actuel.
 */
async function autosave(): Promise<boolean> {
  window.clearTimeout(state.autosaveTimer);
  if (state.autosaving) await state.autosaving;
  const book = state.book;
  if (!book) return true;
  const revision = state.revision;
  const path = state.projectPath;
  state.autosaving = (async () => {
    try {
      const { moved } = await api.autosave(path, book);
      if (state.projectPath === path) applyMoved(book, moved);
      if (path && state.revision === revision && state.projectPath === path) {
        state.dirty = false;
        updateTitle();
      }
      return state.revision === revision;
    } catch (e) {
      setStatus(t("Enregistrement automatique impossible : {error}", { error: String(e) }));
      return false;
    }
  })();
  try {
    return await state.autosaving;
  } finally {
    state.autosaving = null;
  }
}

const VERSION_LABELS: Record<VersionKind, string> = {
  open: tn("Ouverture du projet"),
  auto: tn("Enregistrement automatique"),
  manual: tn("Version créée à la main"),
  before_reimport: tn("Avant le réimport du manuscrit"),
  before_replace: tn("Avant « Tout remplacer »"),
  before_fix: tn("Avant une correction automatique"),
  before_restore: tn("Avant la restauration d’une version"),
};

let versionList: VersionInfo[] = [];

function dayLabel(time: number): string {
  const d = new Date(time);
  const today = new Date();
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((start(today) - start(d)) / 86_400_000);
  if (days === 0) return t("Aujourd’hui");
  if (days === 1) return t("Hier");
  const label = d.toLocaleDateString(locale(), {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: days > 300 ? "numeric" : undefined,
  });
  return label.charAt(0).toUpperCase() + label.slice(1);
}

function timeLabel(time: number): string {
  return new Date(time).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
}

async function showVersions() {
  const book = state.book;
  if (!book) return;
  const dialog = $("versions-dialog") as HTMLDialogElement;
  $("vs-list").innerHTML = `<li class="muted">${t("Chargement…")}</li>`;
  if (!dialog.open) dialog.showModal();
  try {
    // L'état actuel d'abord, pour qu'il figure dans la liste.
    await autosave();
    versionList = await api.listVersions(book.metadata.identifier);
    renderVersions();
  } catch (e) {
    $("vs-list").innerHTML = `<li class="warn">${esc(String(e))}</li>`;
  }
}

function renderVersions() {
  if (versionList.length === 0) {
    $("vs-list").innerHTML = `<li class="muted">${t("Aucune version pour l’instant.")}</li>`;
    return;
  }
  let html = "";
  let day = "";
  versionList.forEach((v, i) => {
    const label = dayLabel(v.time_ms);
    if (label !== day) {
      day = label;
      html += `<li class="group">${esc(day)}</li>`;
    }
    const older = versionList[i + 1];
    const delta = older ? v.words - older.words : 0;
    const deltaText = older && delta !== 0 ? ` (${delta > 0 ? "+" : "−"}${num(Math.abs(delta))})` : "";
    html += `<li class="version">
      <span class="v-time">${timeLabel(v.time_ms)}</span>
      <span class="v-what">${esc(t(VERSION_LABELS[v.kind] ?? v.kind))}
        <span class="muted small">${t("{words} mots{delta} · {sections} sections", { words: num(v.words), delta: deltaText, sections: v.chapters })}</span></span>
      <span class="v-actions">
        <button data-restore="${v.id}">${t("Restaurer")}</button>
        <button data-copy="${v.id}" title="${esc(t("Enregistrer cette version dans un projet séparé"))}">${t("Copie…")}</button>
      </span>
    </li>`;
  });
  $("vs-list").innerHTML = html;
}

async function restoreVersion(id: string) {
  const book = state.book;
  const info = versionList.find((v) => v.id === id);
  if (!book || !info) return;
  try {
    const old = await api.loadVersion(book.metadata.identifier, id);
    old.cover ??= structuredClone(DEFAULT_COVER);
    await snapshot_("before_restore");
    const selectedId = current()?.id;
    change(null, () => {
      state.book = old;
      const index = old.chapters.findIndex((c) => c.id === selectedId);
      state.selected = index >= 0 ? index : 0;
    });
    renderAll();
    ($("versions-dialog") as HTMLDialogElement).close();
    setStatus(
      t("Version de {day} à {time} restaurée. {mod}Z pour revenir à l’état précédent.", {
        day: dayLabel(info.time_ms).toLowerCase(),
        time: timeLabel(info.time_ms),
        mod: MOD,
      }),
    );
  } catch (e) {
    await showError(e);
  }
}

async function copyVersion(id: string) {
  const book = state.book;
  const info = versionList.find((v) => v.id === id);
  if (!book || !info) return;
  const stamp = new Date(info.time_ms).toISOString().slice(0, 16).replace("T", " ").replace(":", "h");
  const path = await save({
    defaultPath: dirOf(state.projectPath ?? book.source?.path) + `${book.metadata.title || "livre"} (${stamp}).manuce`,
    filters: [{ name: t("Projet Manuce"), extensions: ["manuce"] }],
  });
  if (!path) return;
  try {
    const old = await api.loadVersion(book.metadata.identifier, id);
    await api.saveProject(path, old);
    setStatus(t("Version enregistrée dans {name}.", { name: baseName(path) }));
  } catch (e) {
    await showError(e);
  }
}

/** Au démarrage : propose de récupérer un livre importé jamais enregistré (fermeture inattendue). */
async function offerRecovery() {
  let list: { book: Book; saved_ms: number }[];
  try {
    list = await api.listRecoveries();
  } catch {
    return;
  }
  const latest = list[0];
  if (!latest || state.book) return;
  const recover = await ask(
    t("« {title} » n’avait pas encore été enregistré quand Manuce s’est fermé ({day} à {time}). Manuce en a gardé une copie.", {
      title: latest.book.metadata.title || t("Sans titre"),
      day: dayLabel(latest.saved_ms).toLowerCase(),
      time: timeLabel(latest.saved_ms),
    }),
    { title: t("Récupérer votre travail"), okLabel: t("Récupérer"), cancelLabel: t("Supprimer la copie") },
  );
  if (recover) {
    loadBook(latest.book, null);
    setStatus(t("Travail récupéré. Enregistrez-le ({mod}S) pour créer le projet .manuce.", { mod: MOD }));
  } else {
    await api.clearRecovery(latest.book.metadata.identifier).catch(() => {});
  }
}

// --- Fichiers -------------------------------------------------------------------

/**
 * Avant de quitter le livre en cours (ouvrir un autre fichier, fermer la fenêtre).
 * Un projet qui a un fichier est simplement enregistré ; un import jamais
 * enregistré demande confirmation.
 */
async function confirmDiscard(): Promise<boolean> {
  const book = state.book;
  if (!book) return true;
  if (state.projectPath) {
    if (!state.dirty || (await autosave())) return true;
  } else if (!state.dirty) {
    return true;
  }
  const ok = await ask(
    state.projectPath
      ? t("Les dernières modifications n’ont pas pu être enregistrées.")
      : t("Ce livre importé n’a pas encore été enregistré comme projet Manuce."),
    {
      title: "Manuce",
      kind: "warning",
      okLabel: t("Continuer sans enregistrer"),
      cancelLabel: t("Annuler"),
    },
  );
  if (ok && !state.projectPath) await api.clearRecovery(book.metadata.identifier).catch(() => {});
  return ok;
}

const MANUSCRIPT_EXTENSIONS = ["docx", "odt", "md", "markdown", "txt"];
/** `.recto` : ancien nom des projets, avant que Recto ne devienne Manuce. */
const isProject = (path: string) => /\.(manuce|recto)$/i.test(path);

// --- Projets récents (mémorisés dans la fenêtre, sur cet ordinateur) ---

interface Recent {
  path: string;
  title: string;
  /** Manuscrit d'origine du projet. */
  source: string | null;
}

const RECENT_KEY = "manuce.recent";

function loadRecents(): Recent[] {
  try {
    const list = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

function saveRecents(list: Recent[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list.slice(0, 8)));
  } catch {
    // Stockage indisponible : la liste ne sera simplement pas mémorisée.
  }
  renderRecents();
}

function addRecent(path: string) {
  const book = state.book;
  const entry: Recent = { path, title: book?.metadata.title || baseName(path), source: book?.source?.path ?? null };
  saveRecents([entry, ...loadRecents().filter((r) => r.path !== path)]);
}

function renderRecents() {
  const list = loadRecents();
  $("recent").hidden = list.length === 0;
  $("recent-list").innerHTML = list
    .map(
      (r, i) => `<li><button data-recent="${i}" title="${esc(r.path)}">
        <span class="r-title">${esc(r.title)}</span><span class="r-path">${esc(r.path)}</span></button></li>`,
    )
    .join("");
}

// --- Ouvrir ---

/** Boîte de dialogue « Ouvrir… » : projet .manuce ou manuscrit. */
async function openDialog() {
  if (!(await confirmDiscard())) return;
  const path = await open({
    multiple: false,
    filters: [{ name: t("Projet Manuce ou manuscrit"), extensions: ["manuce", "recto", ...MANUSCRIPT_EXTENSIONS] }],
  });
  if (typeof path === "string") await openPath(path, false);
}

/** Ouvre un projet .manuce, ou importe un manuscrit, selon l'extension du fichier. */
async function openPath(path: string, askFirst = true) {
  if (askFirst && !(await confirmDiscard())) return;
  try {
    if (isProject(path)) {
      setStatus(t("Ouverture du projet…"));
      loadBook(await api.openProject(path), path);
      addRecent(path);
      setStatus(t("{name} ouvert.", { name: baseName(path) }));
      return;
    }
    // Un projet existe déjà pour ce manuscrit : on propose de l'ouvrir plutôt
    // que de repartir de zéro (Manuce proposera ensuite de le mettre à jour).
    const existing = loadRecents().find((r) => r.source === path);
    if (existing) {
      const reopen = await ask(
        `${t("Vous avez déjà un projet pour ce manuscrit : « {name} ».", { name: baseName(existing.path) })}\n\n${t(
          "Ouvrez-le pour retrouver vos réglages ; si le manuscrit a changé, Manuce vous proposera de le réimporter.",
        )}`,
        { title: "Manuce", okLabel: t("Ouvrir le projet"), cancelLabel: t("Nouvel import") },
      );
      if (reopen) return openPath(existing.path, false);
    }
    setStatus(t("Import du manuscrit…"));
    const book = await api.importManuscript(path);
    loadBook(book, null);
    setStatus(
      t("{name} importé : {n} sections. Enregistrez ({mod}S) pour créer le projet .manuce, que vous rouvrirez ensuite.", {
        name: baseName(path),
        n: book.chapters.length,
        mod: MOD,
      }),
    );
  } catch (e) {
    if (String(e).includes("os error 2")) saveRecents(loadRecents().filter((r) => r.path !== path));
    await showError(e);
  }
}

async function saveProject(saveAs = false): Promise<boolean> {
  const book = state.book;
  if (!book) return false;
  let path = saveAs ? null : state.projectPath;
  if (!path) {
    const chosen = await save({
      // Par défaut, le projet va à côté du manuscrit : on le retrouve facilement.
      defaultPath: state.projectPath
        ? withExtension(state.projectPath, book.metadata.title, "manuce")
        : dirOf(book.source?.path) + withExtension(null, book.metadata.title, "manuce"),
      filters: [{ name: t("Projet Manuce"), extensions: ["manuce"] }],
    });
    if (!chosen) return false;
    path = chosen;
  }
  try {
    window.clearTimeout(state.autosaveTimer);
    const revision = state.revision;
    const { moved } = await api.autosave(path, book);
    applyMoved(book, moved);
    state.projectPath = path;
    state.dirty = state.revision !== revision;
    updateTitle();
    addRecent(path);
    setStatus(t("Enregistré : {name}. Les modifications suivantes seront enregistrées automatiquement.", { name: baseName(path) }));
    return true;
  } catch (e) {
    await showError(e);
    return false;
  }
}

async function exportFile(kind: "epub" | "pdf") {
  const book = state.book;
  if (!book || !(await confirmExport())) return;
  if (kind === "epub" && (book.store_links?.length ?? 0) > 0) return openExportDialog();
  const path = await save({
    defaultPath: withExtension(state.projectPath, book.metadata.title, kind),
    filters: [{ name: kind.toUpperCase(), extensions: [kind] }],
  });
  if (!path) return;
  try {
    setStatus(kind === "pdf" ? t("Mise en page du PDF…") : t("Création de l’EPUB…"));
    if (kind === "epub") {
      await api.exportEpub(path, book);
      setStatus(t("EPUB créé : {name}", { name: baseName(path) }));
    } else {
      const report = await api.exportPdf(path, book);
      setStatus(t("PDF créé : {name} ({pages} pages)", { name: baseName(path), pages: report.pages }));
      if (report.warnings.length) await message(report.warnings.join("\n\n"), { title: t("Points à vérifier") });
    }
  } catch (e) {
    await showError(e);
  }
}

// --- Édition en gros caractères ---------------------------------------------------------

const DEFAULT_LARGE: LargePrint = { font_size_pt: 16, trim: "6x9", cover_mention: true };

/** Aperçu et réglages de l'édition en gros caractères. */
function showLarge() {
  showLayout("inside", "large");
  showSpace("layout");
}

function renderLarge() {
  const large = state.book!.large_print ?? DEFAULT_LARGE;
  ($("lp-size") as HTMLSelectElement).value = String(large.font_size_pt);
  ($("lp-trim") as HTMLSelectElement).value = large.trim;
  ($("lp-isbn") as HTMLInputElement).value = large.isbn ?? "";
  ($("lp-mention") as HTMLInputElement).checked = large.cover_mention;
  $("lp-spine-row").hidden = (state.book!.cover?.printer ?? "kdp") === "kdp";
  ($("lp-spine-mm") as HTMLInputElement).value = large.spine ? String(large.spine.mm) : "";
}

/** Garde les réglages dans le projet, s'ils ont changé. */
function applyLarge() {
  const book = state.book!;
  const old = book.large_print ?? DEFAULT_LARGE;
  const next: LargePrint = {
    // Une taille réglée hors de l'application (ligne de commande) n'est pas dans la liste.
    font_size_pt: Number(($("lp-size") as HTMLSelectElement).value) || old.font_size_pt,
    trim: ($("lp-trim") as HTMLSelectElement).value || old.trim,
    cover_mention: ($("lp-mention") as HTMLInputElement).checked,
  };
  const isbn = ($("lp-isbn") as HTMLInputElement).value.trim();
  if (isbn) next.isbn = isbn;
  // Même épaisseur : on garde le nombre de pages pour lequel elle a été donnée.
  const spine = readSpine("lp-spine-mm", state.largePages);
  if (spine) next.spine = spine.mm === old.spine?.mm ? old.spine : spine;
  const same = (Object.keys({ ...old, ...next }) as (keyof LargePrint)[]).every((k) => old[k] === next[k]);
  if (!same) change(null, () => (book.large_print = next));
}

async function exportLarge(kind: "pdf" | "cover") {
  const book = state.book;
  if (!book) return;
  const suffix = kind === "pdf" ? t("gros caractères") : t("gros caractères, couverture");
  const path = await save({
    defaultPath: withExtension(state.projectPath, book.metadata.title, "pdf").replace(/\.pdf$/, ` (${suffix}).pdf`),
    filters: [{ name: "PDF", extensions: ["pdf"] }],
  });
  if (!path) return;
  try {
    setStatus(t("Mise en page du PDF…"));
    const report =
      kind === "pdf" ? await api.exportPdf(path, book, true) : await api.exportCover(path, book, false, true);
    const pages = "layout" in report ? report.layout.pages : report.pages;
    state.largePages = pages;
    setStatus(t("PDF créé : {name} ({pages} pages)", { name: baseName(path), pages }));
    if (report.warnings.length) await message(report.warnings.join("\n\n"), { title: t("Points à vérifier") });
  } catch (e) {
    await showError(e);
  }
}

// --- Coffret -------------------------------------------------------------------------

/** Titre et auteur des tomes déjà lus (`null` : projet illisible). */
const volumeInfo = new Map<string, [string, string] | null>();

function boxSet(): BoxSet {
  return state.book?.box_set ?? { title: "", volumes: [""], show_covers: true };
}

function changeBoxSet(patch: Partial<BoxSet>, key: string | null = null) {
  const next = { ...boxSet(), ...patch };
  change(key, () => (state.book!.box_set = next));
  renderBoxDialog();
}

function renderBoxDialog() {
  const set = boxSet();
  const title = $("bx-title") as HTMLInputElement;
  if (document.activeElement !== title) title.value = set.title;
  const isbn = $("bx-isbn") as HTMLInputElement;
  if (document.activeElement !== isbn) isbn.value = set.isbn ?? "";
  ($("bx-covers") as HTMLInputElement).checked = set.show_covers;
  $("bx-cover-name").textContent = set.cover_image ? baseName(set.cover_image) : t("Aucune image");
  ($("bx-cover-remove") as HTMLButtonElement).disabled = !set.cover_image;
  ($("bx-export") as HTMLButtonElement).disabled = set.volumes.length < 2 || !set.title.trim();

  const move = (from: number, to: number) => {
    const volumes = [...set.volumes];
    volumes.splice(to, 0, ...volumes.splice(from, 1));
    changeBoxSet({ volumes });
  };
  const items = set.volumes.map((path, i) => {
    const li = document.createElement("li");
    const text = document.createElement("div");
    const name = document.createElement("span");
    const detail = document.createElement("span");
    detail.className = "muted small";
    const info = path === "" ? undefined : volumeInfo.get(path);
    name.textContent = path === "" ? state.book!.metadata.title || t("(sans titre)") : info?.[0] || baseName(path);
    detail.textContent = path === "" ? t("Ce livre") : info === null ? t("Fichier introuvable ou illisible") : baseName(path);
    detail.classList.toggle("warn", info === null);
    text.append(name, detail);
    text.title = path;
    const button = (label: string, title: string, disabled: boolean, action: () => void) => {
      const b = document.createElement("button");
      b.className = "icon";
      b.textContent = label;
      b.title = title;
      b.setAttribute("aria-label", title);
      b.disabled = disabled;
      b.onclick = action;
      return b;
    };
    li.append(
      text,
      button("↑", t("Monter"), i === 0, () => move(i, i - 1)),
      button("↓", t("Descendre"), i === set.volumes.length - 1, () => move(i, i + 1)),
      button("✕", t("Retirer du coffret"), false, () =>
        changeBoxSet({ volumes: set.volumes.filter((_, j) => j !== i) }),
      ),
    );
    return li;
  });
  $("bx-volumes").replaceChildren(...items);
}

async function readVolumes(paths: string[]) {
  await Promise.all(
    paths
      .filter((p) => p !== "")
      .map(async (p) => volumeInfo.set(p, await api.volumeInfo(p).catch(() => null))),
  );
  if (($("box-dialog") as HTMLDialogElement).open) renderBoxDialog();
}

function openBoxDialog() {
  if (!state.book) return;
  renderBoxDialog();
  ($("box-dialog") as HTMLDialogElement).showModal();
  void readVolumes(boxSet().volumes);
}

async function addVolumes() {
  const chosen = await open({
    multiple: true,
    defaultPath: dirOf(state.projectPath) || undefined,
    filters: [{ name: t("Projet Manuce"), extensions: ["manuce", "recto"] }],
  });
  if (!chosen) return;
  const known = boxSet().volumes;
  const added = (Array.isArray(chosen) ? chosen : [chosen])
    .map((p) => (p === state.projectPath ? "" : p))
    .filter((p) => !known.includes(p));
  if (added.length === 0) return;
  changeBoxSet({ volumes: [...known, ...added] });
  await readVolumes(added);
}

async function exportBoxSet() {
  const book = state.book;
  if (!book) return;
  const store = (($("bx-store") as HTMLSelectElement).value || null) as StoreId | null;
  const path = await save({
    defaultPath: `${dirOf(state.projectPath)}${withExtension(null, boxSet().title, "epub")}`,
    filters: [{ name: "EPUB", extensions: ["epub"] }],
  });
  if (!path) return;
  try {
    setStatus(t("Création du coffret…"));
    const warnings = await api.exportBoxSet(path, book, store);
    setStatus(t("Coffret créé : {name}", { name: baseName(path) }));
    if (warnings.length) await message(warnings.join("\n\n"), { title: t("Points à vérifier") });
  } catch (e) {
    await showError(e);
  }
}

/** Chapitres qui ont du texte, prologue compris (comme `chapter_count` dans sample.rs). */
function sampleChapterCount(book: Book): number {
  return book.chapters.filter((c) => c.kind === "chapter" && wordCount(c.blocks) > 0).length;
}

async function openSampleDialog() {
  const book = state.book;
  if (!book) return;
  const total = sampleChapterCount(book);
  if (total < 2) {
    await message(t("Il faut au moins deux chapitres pour faire un extrait."), { title: t("Extrait gratuit") });
    return;
  }
  const input = $("sa-chapters") as HTMLInputElement;
  input.max = String(total - 1);
  input.value = String(Math.min(Number(input.value) || 3, total - 1));
  $("sa-count").textContent = t("Le livre compte {n} chapitres.", { n: total });
  ($("sample-dialog") as HTMLDialogElement).showModal();
}

async function exportSample() {
  const book = state.book;
  const input = $("sa-chapters") as HTMLInputElement;
  if (!book || !input.reportValidity()) return;
  const chapters = Number(input.value);
  const url = ($("sa-url") as HTMLInputElement).value.trim() || null;
  const ext = document.querySelector<HTMLInputElement>('input[name="sa-format"]:checked')!.value;
  ($("sample-dialog") as HTMLDialogElement).close();
  const path = await save({
    defaultPath: withExtension(state.projectPath, book.metadata.title, ext).replace(/\.\w+$/, `-${t("extrait")}.${ext}`),
    filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
  });
  if (!path) return;
  try {
    setStatus(t("Création de l’extrait…"));
    await api.exportSample(path, book, chapters, url);
    setStatus(t("Extrait créé : {name}", { name: baseName(path) }));
  } catch (e) {
    await showError(e);
  }
}

/** Document Word ou LibreOffice pour la relecture ; il peut devenir le manuscrit du livre. */
async function exportManuscript() {
  const book = state.book;
  if (!book) return;
  const adopt = ($("wd-adopt") as HTMLInputElement).checked;
  const ext = ($("wd-format") as HTMLSelectElement).value;
  ($("word-dialog") as HTMLDialogElement).close();
  let path: string | null = withExtension(state.projectPath, book.metadata.title, ext).replace(
    /\.\w+$/,
    `-${t("relecture")}.${ext}`,
  );
  // L'extension décide du format. Si elle manque, on propose le nom complet :
  // la fenêtre d'enregistrement prévient alors si ce fichier existe déjà.
  for (;;) {
    path = await save({
      defaultPath: path,
      filters: [{ name: ext === "odt" ? "LibreOffice" : "Word", extensions: [ext] }],
    });
    if (!path) return;
    if (path.toLowerCase().endsWith(`.${ext}`)) break;
    path += `.${ext}`;
  }
  const samePath = (a: string, b: string) => a.normalize("NFC").toLowerCase() === b.normalize("NFC").toLowerCase();
  if (book.source && samePath(path, book.source.path)) {
    const ok = await ask(
      t("« {name} » est le manuscrit d’origine. Le remplacer par le texte du livre tel qu’il est dans Manuce ?", {
        name: baseName(path),
      }),
      { title: t("Exporter pour un correcteur"), kind: "warning", okLabel: t("Remplacer"), cancelLabel: t("Annuler") },
    );
    if (!ok) return;
  }
  try {
    setStatus(t("Création du document…"));
    const revision = state.revision;
    const next = await api.exportManuscript(path, book, adopt);
    if (next && state.book === book && state.revision === revision) {
      // Le livre ne change pas : seules l'origine des sections et la source changent.
      change(null, () => {
        book.source = next.source;
        book.chapters = book.chapters.map((ch, i) => ({ ...ch, origin: next.chapters[i]?.origin ?? ch.origin }));
        // Les images ajoutées dans Manuce font maintenant partie du manuscrit.
        const digests = new Map(
          next.chapters.flatMap((ch) => ch.blocks).map((b) => (b.type === "image" ? [b.path, b.digest] : ["", undefined])),
        );
        syncPictures((p) => (p.digest || !digests.get(p.path) ? p : { ...p, digest: digests.get(p.path) }));
      });
      hideBanner();
    }
    setStatus(
      next
        ? t("Document créé : {name}. C’est désormais le manuscrit du livre.", { name: baseName(path) })
        : t("Document créé : {name}", { name: baseName(path) }),
    );
  } catch (e) {
    await showError(e);
  }
}

// --- Réimport du manuscrit ------------------------------------------------------------

let bannerDismissed: string | null = null;

function hideBanner() {
  $("source-banner").hidden = true;
}

/** Affiche le bandeau si le manuscrit d'origine a changé depuis le dernier import. */
async function checkSource() {
  const book = state.book;
  if (!book?.source) return hideBanner();
  try {
    const status = await api.sourceStatus(book);
    const key = status ? `${status.path}|${status.modified_ms}` : "";
    if (status?.exists && status.changed && bannerDismissed !== key) {
      $("source-banner-text").textContent =
        t("Le manuscrit « {name} » a été modifié depuis le dernier import.", { name: baseName(status.path) });
      $("source-banner").hidden = false;
      $("banner-dismiss").onclick = () => {
        bannerDismissed = key;
        hideBanner();
      };
    } else {
      hideBanner();
    }
  } catch {
    hideBanner();
  }
}

function describeReport(report: ReimportReport, path: string): string {
  const names = (items: string[]) =>
    items.slice(0, 5).join(", ") + (items.length > 5 ? `… (+${items.length - 5})` : "");
  const count = (n: number, one: string, many: string) => t(n > 1 ? many : one, { n });
  const lines = [t("Depuis « {name} » :", { name: baseName(path) })];
  if (report.updated.length)
    lines.push(`• ${count(report.updated.length, tn("1 section modifiée"), tn("{n} sections modifiées"))} : ${names(report.updated)}`);
  if (report.added.length)
    lines.push(`• ${count(report.added.length, tn("1 nouvelle section"), tn("{n} nouvelles sections"))} : ${names(report.added)}`);
  if (report.removed.length)
    lines.push(`• ${count(report.removed.length, tn("1 section retirée"), tn("{n} sections retirées"))} : ${names(report.removed)}`);
  lines.push(`• ${count(report.unchanged, tn("{n} section inchangée"), tn("{n} sections inchangées"))}`);
  lines.push(
    "",
    t("Vos réglages, métadonnées, types de sections, titres renommés et sections ajoutées dans Manuce sont conservés."),
  );
  if (report.manuce_edits_lost.length)
    lines.push(
      "",
      `⚠ ${t("Corrections faites dans Manuce qui seront remplacées par la version du manuscrit :")} ${names(report.manuce_edits_lost)}`,
    );
  if (report.splits_lost.length)
    lines.push("", `⚠ ${t("Coupes faites dans Manuce qu’il faudra refaire :")} ${names(report.splits_lost)}`);
  lines.push("", t("Vous pourrez revenir en arrière avec {mod}Z.", { mod: MOD }));
  return lines.join("\n");
}

async function reimportManuscript(other = false) {
  const book = state.book;
  if (!book) return;
  let path: string | null = null;
  const status = other ? null : await api.sourceStatus(book);
  if (status?.exists) {
    path = status.path;
  } else {
    if (status) {
      await message(t("Le manuscrit « {name} » est introuvable. Choisissez-le à nouveau.", { name: baseName(status.path) }), {
        title: "Manuce",
      });
    }
    const chosen = await open({
      multiple: false,
      filters: [{ name: t("Manuscrit"), extensions: MANUSCRIPT_EXTENSIONS }],
    });
    if (typeof chosen !== "string") return;
    path = chosen;
  }
  try {
    setStatus(t("Lecture du manuscrit…"));
    const { book: next, report } = await api.reimport(book, path);
    const nothing = !report.updated.length && !report.added.length && !report.removed.length;
    if (!nothing) {
      const risky = report.manuce_edits_lost.length > 0 || report.splits_lost.length > 0;
      const ok = await ask(describeReport(report, path), {
        title: t("Réimporter le manuscrit"),
        kind: risky ? "warning" : "info",
        okLabel: t("Réimporter"),
        cancelLabel: t("Annuler"),
      });
      if (!ok) {
        setStatus(t("Réimport annulé."));
        return;
      }
    }
    const selectedId = current()?.id;
    await snapshot_("before_reimport");
    change(null, () => {
      state.book = next;
      const index = next.chapters.findIndex((c) => c.id === selectedId);
      state.selected = index >= 0 ? index : 0;
    });
    renderAll();
    hideBanner();
    setStatus(
      nothing
        ? t("Le texte du manuscrit n’a pas changé : rien à mettre à jour.")
        : t("Manuscrit réimporté. {mod}Z pour revenir en arrière.", { mod: MOD }),
    );
  } catch (e) {
    await showError(e);
  }
}

// --- Sections -------------------------------------------------------------------

function moveChapter(delta: number) {
  const book = state.book;
  if (!book) return;
  const i = state.selected;
  const j = i + delta;
  if (j < 0 || j >= book.chapters.length) return;
  change(null, () => {
    const chapters = book.chapters.slice();
    [chapters[i], chapters[j]] = [chapters[j], chapters[i]];
    book.chapters = chapters;
    state.selected = j;
  });
  renderList();
}

function deleteChapter() {
  const book = state.book;
  if (!book || book.chapters.length <= 1) return;
  const label = chapterLabel(state.selected);
  change(null, () => {
    book.chapters = book.chapters.filter((_, i) => i !== state.selected);
    state.selected = Math.min(state.selected, book.chapters.length - 1);
  });
  selectChapter(state.selected);
  setStatus(t("« {label} » supprimé. {mod}Z pour annuler.", { label, mod: MOD }));
}

function addChapter() {
  const book = state.book;
  if (!book) return;
  const chapter: Chapter = {
    id: newChapterId(book),
    kind: "chapter",
    title: null,
    subtitle: null,
    numbered: true,
    blocks: [{ type: "paragraph", inlines: [] }],
  };
  change(null, () => {
    const chapters = book.chapters.slice();
    chapters.splice(state.selected + 1, 0, chapter);
    book.chapters = chapters;
  });
  selectChapter(state.selected + 1);
  $("ch-title").focus();
  setStatus(t("Chapitre ajouté. Il porte déjà son numéro ; son titre est facultatif."));
}

/** Ajoute, avant la section choisie, la page qui ouvre une nouvelle partie. */
function addPart() {
  const book = state.book;
  if (!book) return;
  const part: Chapter = {
    id: newChapterId(book),
    kind: "part",
    title: null,
    subtitle: null,
    numbered: true,
    blocks: [{ type: "paragraph", inlines: [] }],
  };
  change(null, () => {
    const chapters = book.chapters.slice();
    chapters.splice(state.selected, 0, part);
    book.chapters = chapters;
  });
  selectChapter(state.selected);
  ($("ch-title") as HTMLInputElement).focus();
  setStatus(t("Partie ajoutée. Les chapitres qui suivent lui appartiennent ; son titre est facultatif."));
}

/** Coupe le chapitre au paragraphe qui contient le curseur. */
function splitChapter() {
  const book = state.book;
  if (!book || !editor) return;
  const at = editor.currentBlockIndex();
  const ch = current();
  if (at <= 0 || at >= ch.blocks.length) {
    setStatus(t("Placez le curseur dans le paragraphe qui doit ouvrir le nouveau chapitre."));
    editor.focus();
    return;
  }
  const before = ch.blocks.slice(0, at);
  const after = ch.blocks.slice(at);
  // Les origines permettent de refaire cette coupe après un réimport du manuscrit.
  const [firstOrigin, secondOrigin] = splitOrigins(ch.origin, before, after);
  const second: Chapter = {
    id: newChapterId(book),
    kind: "chapter",
    title: null,
    subtitle: null,
    numbered: true,
    blocks: after,
    origin: secondOrigin,
  };
  change(null, () => {
    const chapters = book.chapters.slice();
    chapters.splice(state.selected, 1, { ...ch, blocks: before, origin: firstOrigin }, second);
    book.chapters = chapters;
  });
  selectChapter(state.selected + 1);
  ($("ch-title") as HTMLInputElement).focus();
  setStatus(t("Chapitre coupé. Donnez un titre au nouveau chapitre si besoin."));
}

/** Fusionne la section avec la suivante, sans perdre de texte. */
function mergeWithNext() {
  const book = state.book;
  if (!book || state.selected >= book.chapters.length - 1) return;
  const a = current();
  const b = book.chapters[state.selected + 1];
  // Le titre de la seconde section devient un paragraphe : si l'import l'a pris
  // à tort pour un titre de chapitre, c'était sans doute une ligne de texte.
  const junction: Block[] = [b.title, b.subtitle]
    .filter((t): t is string => !!t)
    .map((t) => ({ type: "paragraph", inlines: [{ type: "text", text: t }] }));
  const blocks = [...a.blocks, ...junction, ...b.blocks];
  change(null, () => {
    const chapters = book.chapters.slice();
    chapters.splice(state.selected, 2, { ...a, blocks, origin: mergedOrigin(a, b, blocks) });
    book.chapters = chapters;
  });
  selectChapter(state.selected);
  setStatus(
    junction.length
      ? t("Sections fusionnées. L’ancien titre est devenu un paragraphe : supprimez-le s’il est inutile.")
      : t("Sections fusionnées."),
  );
}

// --- Actions (boutons, menus, raccourcis) -----------------------------------------------

let lastAction = { id: "", time: 0 };

/** Point d'entrée unique : un même raccourci peut arriver par le clavier et par le menu. */
function runAction(id: string) {
  const now = performance.now();
  if (id === lastAction.id && now - lastAction.time < 250) return;
  lastAction = { id, time: now };
  if ((id === "undo" || id === "redo") && ($("image-dialog") as HTMLDialogElement).open) {
    // On annule la saisie dans la fenêtre, pas l'image qu'elle est en train de régler.
    document.execCommand(id);
    return;
  }
  switch (id) {
    case "open":
    case "import":
      return void openDialog();
    case "reimport":
      return void reimportManuscript();
    case "reimport-other":
      return void reimportManuscript(true);
    case "export-manuscript":
      if (!state.book) return;
      // Le correcteur reçoit d'office le format du manuscrit.
      ($("wd-format") as HTMLSelectElement).value = /\.odt$/i.test(state.book.source?.path ?? "") ? "odt" : "docx";
      return void ($("word-dialog") as HTMLDialogElement).showModal();
    case "box-set":
      return openBoxDialog();
    case "large-print":
      return state.book ? showLarge() : undefined;
    case "export-large":
      return void exportLarge("pdf");
    case "export-large-cover":
      return void exportLarge("cover");
    case "space-write":
    case "space-layout":
    case "space-publish":
      return showSpace(id.slice(6) as Space);
    case "side-panel":
      if (state.book && state.space !== "publish") togglePanel(state.space);
      return;
    case "zoom-in":
      return zoomStep(1);
    case "zoom-out":
      return zoomStep(-1);
    case "zoom-reset":
      return state.space === "write" ? setTextZoom(100) : undefined;
    case "export-sample":
      return void openSampleDialog();
    case "save":
      return void saveProject();
    case "save-as":
      return void saveProject(true);
    case "export-epub":
      return void exportFile("epub");
    case "export-pdf":
      return void exportFile("pdf");
    case "export-cover":
      return void exportCover(false);
    case "export-template":
      return void exportCover(true);
    case "check":
      if (!state.book) return;
      // L'écran lance lui-même un contrôle périmé ; sinon, on le refait à la demande.
      if (state.issues && !state.issuesStale) void runCheck();
      return showSpace("publish");
    case "versions":
      return void showVersions();
    case "lang-fr":
    case "lang-en":
      return void applyLanguage(id.slice(5) as Lang, true);
    case "find":
      return openFind();
    case "replace":
      return openFind(true);
    case "find-next":
      return stepFind(1);
    case "find-prev":
      return stepFind(-1);
    case "undo":
      return undo();
    case "redo":
      return redo();
  }
}

/** Infobulles qui mentionnent un raccourci (selon le système et la langue). */
function applyDynamicTitles() {
  const side = isMac ? "⇧⌘L" : t("Ctrl+Maj+L");
  $("btn-chapters").title = t("Afficher ou masquer les chapitres ({key})", { key: side });
  $("btn-settings").title = t("Afficher ou masquer les réglages ({key})", { key: side });
  $("btn-find").title = t("Rechercher et remplacer dans tout le livre ({key})", { key: `${MOD}F` });
  $("btn-save").title = `${MOD}S`;
  document.querySelectorAll<HTMLElement>("[data-space]").forEach((b, i) => (b.title = `${MOD}${i + 1}`));
  $("btn-undo").title = t("Annuler ({key})", { key: `${MOD}Z` });
  $("btn-redo").title = t("Rétablir ({key})", { key: isMac ? "⇧⌘Z" : "Ctrl+Y" });
  $("zoom-in").title = t("Agrandir le texte ({key})", { key: `${MOD}+` });
  $("zoom-out").title = t("Réduire le texte ({key})", { key: `${MOD}−` });
  $("zoom-reset").title = t("Taille normale ({key})", { key: `${MOD}0` });
  const tips: Record<string, string> = { italic: `${MOD}I`, bold: `${MOD}B` };
  document.querySelectorAll<HTMLButtonElement>("[data-cmd]").forEach((btn) => {
    const tip = tips[btn.dataset.cmd!];
    if (tip && !btn.title.endsWith(`(${tip})`)) btn.title += ` (${tip})`;
  });
  const link = $("btn-link");
  if (!link.title.endsWith(`(${MOD}K)`)) link.title += ` (${MOD}K)`;
}

/** Listes déroulantes dont les libellés viennent du code ou du moteur. */
function fillSelects() {
  const fill = (id: string, options: [string, string][]) => {
    const select = $(id) as HTMLSelectElement;
    const value = select.value;
    select.innerHTML = options.map(([k, v]) => `<option value="${esc(k)}">${esc(v)}</option>`).join("");
    if (value) select.value = value;
  };
  fill("ch-kind", Object.entries(KIND_LABELS).map(([k, v]) => [k, t(v)]));
  fill("pv-device", DEVICES.map((d) => [d.id, t(d.label)]));
  fill("lp-size", [16, 18, 20, 22, 24].map((n) => [String(n), `${n} points`]));
  fill("cv-paper", Object.entries(PAPER_LABELS).map(([k, v]) => [k, t(v)]));
  fill("cv-printer", Object.entries(PRINTER_LABELS).map(([k, v]) => [k, t(v)]));
  if (state.catalog) {
    fill("set-theme", state.catalog.themes.map((th) => [th.id, th.name]));
    if (state.book) renderFonts();
    fill("set-trim", state.catalog.trims.map((tr) => [tr.id, tr.label]));
    fill("lp-trim", state.catalog.trims.map((tr) => [tr.id, tr.label]));
    fill("bx-store", [["", t("Toutes (EPUB générique)")], ...state.catalog.stores.map((st): [string, string] => [st.id, st.name])]);
  }
}

/** Change la langue de l'interface (menus, moteur, page). */
async function applyLanguage(lang: Lang, remember: boolean) {
  setLang(lang, remember);
  translatePage();
  applyDynamicTitles();
  try {
    await api.setUiLanguage(lang);
    state.catalog = await api.catalog();
  } catch (e) {
    setStatus(String(e));
  }
  fillSelects();
  renderRecents();
  if (state.book) {
    renderAll();
    updateTitle();
    if (find.open) renderFind();
    // Les messages du contrôle viennent du moteur : on les redemande dans la nouvelle langue.
    if (state.issues) void runCheck();
  }
}

function wire() {
  $("btn-open-empty").onclick = () => runAction("open");
  $("recent-list").addEventListener("click", (e) => {
    const button = (e.target as HTMLElement).closest<HTMLButtonElement>("[data-recent]");
    const recent = button ? loadRecents()[Number(button.dataset.recent)] : undefined;
    if (recent) void openPath(recent.path);
  });
  $("banner-reimport").onclick = () => runAction("reimport");
  window.addEventListener("focus", () => void checkSource());
  $("btn-save").onclick = () => runAction("save");
  $("wd-ok").onclick = () => void exportManuscript();
  $("wd-cancel").onclick = () => ($("word-dialog") as HTMLDialogElement).close();
  $("wd-close").onclick = () => ($("word-dialog") as HTMLDialogElement).close();
  $("sa-ok").onclick = () => void exportSample();
  $("sa-cancel").onclick = () => ($("sample-dialog") as HTMLDialogElement).close();
  $("sa-close").onclick = () => ($("sample-dialog") as HTMLDialogElement).close();
  document.querySelectorAll<HTMLElement>("[data-action]").forEach((b) => (b.onclick = () => runAction(b.dataset.action!)));

  // Espaces et panneaux latéraux.
  document.querySelectorAll<HTMLElement>("[data-space]").forEach((b) => (b.onclick = () => showSpace(b.dataset.space as Space)));
  $("btn-book").onclick = () => showBook();
  $("btn-chapters").onclick = () => togglePanel("write");
  $("btn-settings").onclick = () => togglePanel("layout");
  document.querySelectorAll<HTMLElement>("[data-toggle-panel]").forEach((b) => {
    b.onclick = () => {
      const space = b.closest("#sidebar") ? "write" : "layout";
      togglePanel(space, false);
      $(PANELS[space][1]).focus();
    };
  });
  restorePanels();
  wireZoom();
  window.addEventListener("resize", fitTitles);

  // Menus « Paragraphe » et « Insérer » de la fenêtre étroite.
  const closeDrops = (except?: Element) =>
    document.querySelectorAll(".drop.open").forEach((d) => {
      if (d === except) return;
      d.classList.remove("open");
      d.querySelector(".drop-btn")!.setAttribute("aria-expanded", "false");
    });
  document.querySelectorAll<HTMLElement>(".drop-btn").forEach((b) => {
    b.addEventListener("mousedown", (e) => e.preventDefault());
    b.onclick = () => {
      const drop = b.parentElement!;
      closeDrops(drop);
      b.setAttribute("aria-expanded", String(drop.classList.toggle("open")));
    };
  });
  document.addEventListener("click", (e) => {
    const target = e.target as Element;
    if (!target.closest(".drop-btn")) closeDrops();
    if (!target.closest(".ch-more")) toggleChapterMenu(false);
  });
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    closeDrops();
    if ($("chapter-menu").hidden) return;
    toggleChapterMenu(false);
    document.querySelector<HTMLElement>(".ch-more")?.focus();
  });
  $("chapter-list").addEventListener("scroll", () => toggleChapterMenu(false));
  $("btn-undo").onclick = () => runAction("undo");
  $("btn-redo").onclick = () => runAction("redo");
  $("btn-add").onclick = addChapter;
  $("btn-add-part").onclick = addPart;
  $("btn-up").onclick = () => moveChapter(-1);
  $("btn-down").onclick = () => moveChapter(1);
  $("btn-delete").onclick = deleteChapter;
  $("btn-merge").onclick = mergeWithNext;
  $("btn-split").onclick = splitChapter;

  // Barre d'outils de l'éditeur : on garde le focus dans le texte.
  document.querySelectorAll<HTMLButtonElement>("[data-cmd]").forEach((btn) => {
    btn.addEventListener("mousedown", (e) => e.preventDefault());
    btn.addEventListener("click", () => editor?.run(btn.dataset.cmd as CommandName));
  });

  $("chapter-list").addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const li = target.closest("li");
    if (target.closest(".ch-more")) toggleChapterMenu($("chapter-menu").hidden);
    else if (li) selectChapter(Number(li.dataset.index));
  });
  $("chapter-list").addEventListener("keydown", (e) => {
    const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    selectChapter(state.selected + step);
  });

  // Propriétés de la section. Les titres s'étendent sur plusieurs lignes, mais sans retour à la ligne.
  const oneLine = (field: HTMLTextAreaElement) => {
    if (field.value.includes("\n")) field.value = field.value.replace(/\s*\n\s*/g, " ");
    fitTitles();
    return field.value;
  };
  $("ch-title").addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    $("ch-subtitle").focus();
  });
  $("ch-subtitle").addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    editor?.focus();
  });
  $("ch-title").addEventListener("input", (e) => {
    const title = oneLine(e.target as HTMLTextAreaElement) || null;
    change(`title:${current().id}`, () => updateChapter(state.selected, { title }));
    scheduleListRender();
  });
  $("ch-title").addEventListener("change", () => void dropRepeatedNumber());
  $("ch-subtitle").addEventListener("input", (e) => {
    const subtitle = oneLine(e.target as HTMLTextAreaElement) || null;
    change(`subtitle:${current().id}`, () => updateChapter(state.selected, { subtitle }));
  });
  const kindSelect = $("ch-kind") as HTMLSelectElement;
  kindSelect.addEventListener("change", () => {
    change(null, () => updateChapter(state.selected, { kind: kindSelect.value as ChapterKind }));
    renderList();
    renderChapterProps();
  });
  $("ch-numbered").addEventListener("change", (e) => {
    const numbered = (e.target as HTMLInputElement).checked;
    change(null, () => updateChapter(state.selected, { numbered }));
    renderList();
  });

  // Métadonnées.
  document.querySelectorAll<HTMLInputElement>("[data-meta]").forEach((el) => {
    el.addEventListener("input", () => {
      const key = el.dataset.meta!;
      change(`meta:${key}`, () => {
        const m = state.book!.metadata as unknown as Record<string, unknown>;
        const v = el.value.trim();
        if (key === "year") m[key] = v ? Number(v) : null;
        else if (key === "title" || key === "author" || key === "language") m[key] = el.value;
        else m[key] = v ? el.value : null;
      });
    });
  });

  // Réglages.
  const s = () => state.book!.settings;
  $("set-theme").addEventListener("change", (e) => {
    change(null, () => (s().theme = (e.target as HTMLSelectElement).value));
    renderInspector();
  });
  $("set-font").addEventListener("change", (e) => {
    const font = (e.target as HTMLSelectElement).value;
    if (font === CHOOSE_FONT) return void chooseFont();
    change(null, () => {
      if (font) s().font = font;
      else delete s().font;
    });
  });
  $("set-trim").addEventListener("change", (e) => {
    change(null, () => (s().trim = (e.target as HTMLSelectElement).value));
    renderExports();
  });
  $("set-size").addEventListener("change", (e) => {
    const v = Number((e.target as HTMLInputElement).value);
    if (v >= 8 && v <= 16) change(null, () => (s().font_size_pt = v));
  });
  $("set-smart").addEventListener("change", (e) => {
    change(null, () => (s().typography.smart_quotes = (e.target as HTMLInputElement).checked));
  });
  $("set-french").addEventListener("change", (e) => {
    const v = (e.target as HTMLSelectElement).value;
    change(null, () => (s().typography.french_spacing = v === "auto" ? null : v === "yes"));
  });
  $("set-dropcap").addEventListener("change", (e) => {
    const v = (e.target as HTMLSelectElement).value as Settings["drop_cap"];
    change(null, () => (s().drop_cap = v));
  });
  $("set-scene").addEventListener("change", (e) => {
    const v = (e.target as HTMLSelectElement).value as SceneBreakStyle;
    change(null, () => (s().scene_break = v));
    $("scene-note").hidden = v !== "blank";
  });
  document.querySelectorAll<HTMLInputElement>("[data-page]").forEach((el) => {
    el.addEventListener("change", () => {
      change(null, () => ((s().pages as unknown as Record<string, boolean>)[el.dataset.page!] = el.checked));
    });
  });

  // Aperçus et réglages de la mise en page.
  document.querySelectorAll<HTMLElement>("[data-part]").forEach((b) => {
    b.onclick = () => showLayout(b.dataset.part as "inside" | "cover");
  });

  // Couverture.
  $("cv-choose").onclick = () => void chooseCoverImage();
  $("cv-remove").onclick = () => {
    change(null, () => (cover().front_image = null));
    renderCover();
  };
  $("cv-printer").addEventListener("change", (e) => {
    const printer = (e.target as HTMLSelectElement).value as Printer;
    change(null, () => {
      cover().printer = printer;
      // L'épaisseur donnée par un imprimeur ne vaut pas chez un autre.
      delete cover().spine;
    });
    renderCover();
    renderLarge();
    renderExports();
  });
  for (const [id, key] of [["cv-gsm", "gsm"], ["cv-bulk", "bulk"], ["cv-bleed", "bleed_mm"]] as const) {
    $(id).addEventListener("change", (e) => {
      const input = e.target as HTMLInputElement;
      if (!input.value || !input.reportValidity()) return;
      change(null, () => (cover().stock = { ...DEFAULT_STOCK, ...cover().stock, [key]: input.valueAsNumber }));
    });
  }
  $("cv-spine-mm").addEventListener("change", (e) => {
    if (!(e.target as HTMLInputElement).reportValidity()) return;
    const spine = readSpine("cv-spine-mm", state.coverPages);
    change(null, () => {
      if (spine) cover().spine = spine;
      else delete cover().spine;
    });
  });
  $("cv-paper").addEventListener("change", (e) => {
    change(null, () => (cover().paper = (e.target as HTMLSelectElement).value as Paper));
  });
  $("cv-color").addEventListener("input", (e) => {
    change("cover:color", () => (cover().back_color = (e.target as HTMLInputElement).value));
  });
  $("cv-spine").addEventListener("change", (e) => {
    change(null, () => (cover().spine_text = (e.target as HTMLInputElement).checked));
  });
  $("cv-back").addEventListener("input", (e) => {
    const v = (e.target as HTMLTextAreaElement).value;
    change("cover:back", () => (cover().back_text = v.trim() ? v : null));
  });
  const setCoverMode = (template: boolean) => {
    state.coverTemplate = template;
    renderCover();
    schedulePreview(0);
  };
  $("cv-mode-cover").onclick = () => setCoverMode(false);
  $("cv-mode-template").onclick = () => setCoverMode(true);

  // Rechercher / remplacer.
  $("btn-find").onclick = () => (find.open ? closeFind() : openFind());
  $("fd-query").addEventListener("input", () => refreshFind(null));
  for (const id of ["fd-case", "fd-accents", "fd-word"]) $(id).addEventListener("change", () => refreshFind(null));
  $("fd-next").onclick = () => stepFind(1);
  $("fd-prev").onclick = () => stepFind(-1);
  $("fd-one").onclick = replaceOne;
  $("fd-all").onclick = () => void replaceAll();
  $("fd-close").onclick = closeFind;
  $("find-bar").addEventListener("keydown", (e) => {
    const id = (e.target as HTMLElement).id;
    if (e.key === "Escape") {
      e.preventDefault();
      closeFind();
    } else if (e.key === "Enter" && id === "fd-query") {
      e.preventDefault();
      stepFind(e.shiftKey ? -1 : 1);
    } else if (e.key === "Enter" && id === "fd-replace") {
      e.preventDefault();
      replaceOne();
    }
  });

  // Images du texte.
  $("btn-image").addEventListener("mousedown", (e) => e.preventDefault());
  $("btn-image").onclick = () => void pictureButton();
  $("im-ok").onclick = applyPictureDialog;
  $("im-delete").onclick = () => {
    ($("image-dialog") as HTMLDialogElement).close();
    history.breakGroup();
    editor?.removePicture();
    setStatus(t("Image supprimée. « Annuler » la remet."));
  };
  $("im-cancel").onclick = () => ($("image-dialog") as HTMLDialogElement).close();
  $("im-close").onclick = () => ($("image-dialog") as HTMLDialogElement).close();
  $("im-width").addEventListener("input", renderPictureDialog);
  $("im-full").addEventListener("change", renderPictureDialog);
  $("im-replace").onclick = async () => {
    const path = await pickPicture();
    if (!path) return;
    try {
      await loadPicture(path);
      replacement = path;
      renderPictureDialog();
    } catch (e) {
      await showError(e);
    }
  };

  // Liens.
  $("btn-link").addEventListener("mousedown", (e) => e.preventDefault());
  $("btn-link").onclick = () => openLinkDialog();
  $("lk-ok").onclick = applyLinkDialog;
  $("lk-cancel").onclick = () => ($("link-dialog") as HTMLDialogElement).close();
  $("lk-close").onclick = () => ($("link-dialog") as HTMLDialogElement).close();
  $("lk-remove").onclick = () => {
    ($("link-dialog") as HTMLDialogElement).close();
    editor?.setLink(null);
    setStatus(t("Lien retiré."));
  };
  $("lk-url").addEventListener("input", () => {
    (document.querySelector('input[name="lk-kind"][value="url"]') as HTMLInputElement).checked = true;
  });
  $("lk-url").addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      applyLinkDialog();
    }
  });
  $("lk-store").addEventListener("change", () => {
    (document.querySelector('input[name="lk-kind"][value="store"]') as HTMLInputElement).checked = true;
  });
  $("lk-manage").onclick = openStoresDialog;
  $("btn-stores").onclick = openStoresDialog;
  $("st-add").onclick = addStoreLink;
  $("st-close").onclick = () => ($("stores-dialog") as HTMLDialogElement).close();
  $("stores-dialog").addEventListener("close", () => {
    const current = ($("lk-store") as HTMLSelectElement).value;
    renderStoreSelect(current || storeLinks()[storeLinks().length - 1]?.id);
    renderStoresCount();
    // Lien boutique tout juste créé depuis la fenêtre « Lien » : on le propose.
    if (storeLinks().length && !($("lk-url") as HTMLInputElement).value.trim()) {
      (document.querySelector('input[name="lk-kind"][value="store"]') as HTMLInputElement).checked = true;
    }
  });
  $("st-list").addEventListener("input", (e) => {
    const input = e.target as HTMLInputElement;
    const card = input.closest<HTMLElement>(".store-link");
    const field = input.dataset.f;
    if (!card || !field) return;
    const index = Number(card.dataset.i);
    const link = storeLinks()[index];
    if (!link) return;
    const value = input.value;
    change(`store-link:${link.id}:${field}`, () => {
      const l = storeLinks()[index];
      if (field === "name") l.name = value;
      else if (field === "default") l.default = value.trim();
      else if (value.trim()) l.urls[field as StoreId] = value.trim();
      else delete l.urls[field as StoreId];
    });
  });
  $("st-list").addEventListener("click", (e) => {
    const del = (e.target as HTMLElement).closest<HTMLButtonElement>("[data-del]");
    if (del) void deleteStoreLink(Number(del.dataset.del));
  });
  $("ex-ok").onclick = () => void exportEpubs();
  $("ex-cancel").onclick = () => ($("export-dialog") as HTMLDialogElement).close();
  $("ex-close").onclick = () => ($("export-dialog") as HTMLDialogElement).close();

  // Versions.
  $("btn-versions").onclick = () => runAction("versions");
  $("vs-close").onclick = () => ($("versions-dialog") as HTMLDialogElement).close();
  $("vs-new").onclick = async () => {
    await autosave();
    const latest = versionList[0]?.id;
    const created = await snapshot_("manual");
    await showVersions();
    if (created) {
      setStatus(created.id === latest ? t("Rien n’a changé depuis la dernière version.") : t("Version créée."));
    }
  };
  $("vs-list").addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const restore = target.closest<HTMLButtonElement>("[data-restore]");
    if (restore) return void restoreVersion(restore.dataset.restore!);
    const copy = target.closest<HTMLButtonElement>("[data-copy]");
    if (copy) void copyVersion(copy.dataset.copy!);
  });

  // Vérifier.
  $("ck-run").onclick = () => void runCheck();
  $("ck-list").addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const fix = target.closest<HTMLButtonElement>("[data-fix]");
    if (fix) {
      void applyFix(fix.dataset.fix!);
      return;
    }
    const item = target.closest<HTMLElement>("[data-issue]");
    if (item) goToIssue(Number(item.dataset.issue));
  });

  // Aperçu.
  for (const mode of ["print", "large", "ebook"] as const) $(`pv-${mode}`).onclick = () => showLayout("inside", mode);
  const screens = new DevicePreview($("pv-screen"), $("pv-frame") as HTMLIFrameElement, (page, pages) => {
    if (!state.book) return;
    const section = truncate(chapterLabel(state.selected), 36);
    $("pv-page").textContent = t("{section} · {page} sur {pages}", { section, page, pages });
    ($("pv-page-prev") as HTMLButtonElement).disabled = page <= 1 && state.selected === 0;
    ($("pv-page-next") as HTMLButtonElement).disabled = page >= pages && state.selected >= state.book.chapters.length - 1;
    ($("pv-smaller") as HTMLButtonElement).disabled = !screens.canShrink;
    ($("pv-bigger") as HTMLButtonElement).disabled = !screens.canGrow;
  });
  devicePreview = screens;
  $("pv-device").addEventListener("change", (e) => screens.setDevice((e.target as HTMLSelectElement).value));
  $("pv-smaller").onclick = () => screens.resizeText(-1);
  $("pv-bigger").onclick = () => screens.resizeText(1);
  $("pv-page-prev").onclick = () => turnScreen(-1);
  $("pv-page-next").onclick = () => turnScreen(1);
  // Comme sur une liseuse : toucher le bord gauche revient en arrière, le reste avance.
  $("pv-turn").onclick = (e) => turnScreen(e.offsetX < $("pv-turn").clientWidth / 3 ? -1 : 1);

  // Édition en gros caractères.
  for (const id of ["lp-size", "lp-trim", "lp-isbn", "lp-mention", "lp-spine-mm"]) $(id).addEventListener("change", applyLarge);

  // Coffret.
  $("bx-close").onclick = () => ($("box-dialog") as HTMLDialogElement).close();
  $("bx-title").addEventListener("input", (e) => changeBoxSet({ title: (e.target as HTMLInputElement).value }, "box:title"));
  $("bx-isbn").addEventListener("input", (e) =>
    changeBoxSet({ isbn: (e.target as HTMLInputElement).value.trim() || undefined }, "box:isbn"),
  );
  $("bx-covers").addEventListener("change", (e) => changeBoxSet({ show_covers: (e.target as HTMLInputElement).checked }));
  $("bx-add").onclick = () => void addVolumes();
  $("bx-cover").onclick = async () => {
    const path = await open({ filters: [{ name: t("Image (JPEG ou PNG)"), extensions: ["jpg", "jpeg", "png"] }] });
    if (typeof path === "string") changeBoxSet({ cover_image: path });
  };
  $("bx-cover-remove").onclick = () => changeBoxSet({ cover_image: undefined });
  $("bx-export").onclick = () => void exportBoxSet();
  // Pages imprimées.
  $("pv-prev").onclick = () => turnPages(-1);
  $("pv-next").onclick = () => turnPages(1);
  $("pv-pages").addEventListener("click", openPlace);
  $("pv-pages").addEventListener("mousemove", (e) => {
    const hit = pageUnder(e);
    document.querySelectorAll<HTMLElement>("#pv-pages .page").forEach((page) => showBand(page, hit?.[1] ?? -1));
  });
  $("pv-pages").addEventListener("mouseleave", () => {
    document.querySelectorAll<HTMLElement>("#pv-pages .page").forEach((page) => showBand(page, -1));
  });
  // À l'image suivante : ajuster tout de suite relancerait l'observation en boucle.
  const refit = new ResizeObserver(() =>
    requestAnimationFrame(() => {
      fitStage($("pv-pages"), paper.ratio);
      fitStage($("cv-preview"), coverRatio);
    }),
  );
  for (const id of ["pv-pages", "cv-preview"]) refit.observe($(id).parentElement!);
  // Les flèches tournent les pages, sauf dans un champ.
  window.addEventListener("keydown", (e) => {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step || state.space !== "layout" || state.part !== "inside" || e.metaKey || e.ctrlKey || e.altKey) return;
    if ((e.target as HTMLElement).closest("input, select, textarea, dialog")) return;
    e.preventDefault();
    if (state.previewMode === "ebook") turnScreen(step);
    else turnPages(step);
  });

  // Raccourcis clavier (aussi présents dans les menus ; runAction évite les doublons).
  window.addEventListener("keydown", (e) => {
    if (e.defaultPrevented || !(e.metaKey || e.ctrlKey)) return;
    const key = e.key.toLowerCase();
    // ⌘R / Ctrl+R : réimporter (et surtout ne jamais recharger la page, ce qui perdrait le travail en cours).
    const shortcuts: Record<string, string> = e.altKey
      ? { f: "replace" }
      : e.shiftKey
        ? { z: "redo", g: "find-prev", l: "side-panel" }
        : { z: "undo", y: "redo", s: "save", r: "reimport", f: "find", g: "find-next" };
    // Les chiffres selon la touche : sur un clavier français, ils demandent Maj.
    const digit = e.altKey ? "" : (/^Digit([123])$/.exec(e.code)?.[1] ?? "");
    // « + » demande Maj sur certains claviers, « 0 » sur d'autres.
    const zoom = e.altKey
      ? null
      : key === "+" || key === "="
        ? "zoom-in"
        : key === "-"
          ? "zoom-out"
          : e.code === "Digit0" || key === "0"
            ? "zoom-reset"
            : null;
    const action = zoom ?? shortcuts[key] ?? (digit ? `space-${SPACES[Number(digit) - 1]}` : null) ?? (e.altKey && e.code === "KeyF" ? "replace" : null);
    if (action) {
      e.preventDefault();
      runAction(action);
    }
  });
}

async function init() {
  // Une erreur inattendue ne doit jamais passer inaperçue.
  window.addEventListener("unhandledrejection", (e) => setStatus(t("Erreur inattendue : {error}", { error: String(e.reason) })));
  window.addEventListener("error", (e) => setStatus(t("Erreur inattendue : {error}", { error: e.message })));
  // La langue d'abord : les textes de la page sont traduits avant tout le reste.
  setLang(initialLang());
  translatePage();
  wire();
  applyDynamicTitles();
  fillSelects();
  try {
    await api.setUiLanguage(getLang());
    renderRecents();
    await listen<string>("menu", (event) => runAction(event.payload));
    // Fichier ouvert depuis le Finder alors que Manuce tourne déjà.
    await listen<string>("open-file", (event) => void openPath(event.payload));
    // Glisser-déposer d'un fichier sur la fenêtre.
    await getCurrentWebview().onDragDropEvent((event) => {
      const p = event.payload;
      document.body.classList.toggle("dragging", p.type === "enter" || p.type === "over");
      if (p.type !== "drop" || !p.paths.length) return;
      const path = p.paths[0];
      if (!/\.(png|jpe?g)$/i.test(path)) void openPath(path);
      else if (editor && state.book && !document.querySelector("dialog[open]")) void insertPicture(path);
    });
    // Fermer la fenêtre : on enregistre, ou on demande pour un import jamais enregistré.
    await getCurrentWindow().onCloseRequested(async (event) => {
      if (!(await confirmDiscard())) event.preventDefault();
    });
    // Quitter la fenêtre des yeux est un bon moment pour enregistrer.
    window.addEventListener("blur", () => {
      if (state.dirty) void autosave();
    });
    state.catalog = await api.catalog();
    fillSelects();
    const file = await api.startupFile();
    if (file) await openPath(file, false);
    else await offerRecovery();
  } catch (e) {
    await showError(e);
  }
}

void init();
