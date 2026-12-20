// Rechercher / remplacer dans tout le livre.
//
// La recherche porte sur le modèle (les blocs de chaque section et les
// titres), pas seulement sur l'éditeur : elle voit donc tout le livre. Les
// positions sont en unités UTF-16 dans le texte brut d'un bloc, où un retour à
// la ligne compte pour un caractère (comme dans l'éditeur et le moteur).

import type { Block, Book, Chapter, Inline } from "./types";

export interface SearchOptions {
  /** Distinguer majuscules et minuscules. */
  matchCase: boolean;
  /** Distinguer « e » et « é ». */
  matchAccents: boolean;
  /** Ne trouver que des mots entiers. */
  wholeWord: boolean;
}

export type Place = { kind: "block"; block: number } | { kind: "title" } | { kind: "subtitle" };

export interface Match {
  chapter: number;
  place: Place;
  start: number;
  length: number;
}

const LETTER = /[\p{L}\p{N}]/u;

/**
 * Ramène un texte à sa forme de comparaison, caractère pour caractère
 * (la longueur ne change pas, les positions restent valables).
 */
export function fold(text: string, opts: SearchOptions): string {
  let out = "";
  for (const c of text) {
    let f = c;
    if (!opts.matchCase) {
      const lower = f.toLowerCase();
      if (lower.length === f.length) f = lower;
    }
    if (!opts.matchAccents) {
      const base = f.normalize("NFD")[0];
      if (base && base.length === f.length) f = base;
    }
    // Apostrophes et espaces insécables : on les confond avec leur forme simple.
    if (f === "’" || f === "‘" || f === "ʼ") f = "'";
    else if (f === "\u00a0" || f === "\u202f") f = " ";
    out += f;
  }
  return out;
}

/** Texte brut d'un bloc (un retour à la ligne pour chaque saut de ligne). */
export function blockText(block: Block): string {
  if (block.type === "scene_break") return "";
  // Un appel de note compte pour un caractère, comme dans l'éditeur (le texte des notes n'est pas cherché).
  return block.inlines.map((i) => (i.type === "text" ? i.text : i.type === "note" ? "\ufffc" : "\n")).join("");
}

function findIn(text: string, needle: string, opts: SearchOptions): [number, number][] {
  if (!needle) return [];
  const hay = fold(text, opts);
  const out: [number, number][] = [];
  let from = 0;
  for (;;) {
    const i = hay.indexOf(needle, from);
    if (i < 0) break;
    const end = i + needle.length;
    const ok =
      !opts.wholeWord ||
      ((i === 0 || !LETTER.test(text[i - 1])) && (end >= text.length || !LETTER.test(text[end])));
    if (ok) out.push([i, needle.length]);
    from = ok ? end : i + 1;
  }
  return out;
}

/** Toutes les occurrences, dans l'ordre du livre. */
export function findAll(book: Book, query: string, opts: SearchOptions): Match[] {
  const needle = fold(query, opts);
  const out: Match[] = [];
  if (!needle) return out;
  book.chapters.forEach((ch, chapter) => {
    for (const [field, value] of [
      ["title", ch.title],
      ["subtitle", ch.subtitle],
    ] as const) {
      if (value) {
        for (const [start, length] of findIn(value, needle, opts)) {
          out.push({ chapter, place: { kind: field }, start, length });
        }
      }
    }
    ch.blocks.forEach((b, block) => {
      for (const [start, length] of findIn(blockText(b), needle, opts)) {
        out.push({ chapter, place: { kind: "block", block }, start, length });
      }
    });
  });
  return out;
}

/** Remplace un passage d'une suite de fragments ; le nouveau texte prend le style du début du passage. */
export function replaceInInlines(inlines: Inline[], start: number, length: number, replacement: string): Inline[] {
  const out: Inline[] = [];
  let offset = 0;
  let inserted = false;
  const end = start + length;
  for (const inline of inlines) {
    const len = inline.type === "text" ? inline.text.length : 1;
    const a = offset;
    const b = offset + len;
    offset = b;
    if (b <= start || a >= end) {
      // En dehors du passage.
      if (a >= end && !inserted) {
        out.push({ type: "text", text: replacement });
        inserted = true;
      }
      out.push(inline);
      continue;
    }
    if (inline.type !== "text") continue; // retour à la ligne ou appel de note compris dans le passage
    const before = inline.text.slice(0, Math.max(0, start - a));
    const after = inline.text.slice(Math.min(len, end - a));
    if (before) out.push({ ...inline, text: before });
    if (!inserted) {
      out.push({ ...inline, text: replacement });
      inserted = true;
    }
    if (after) out.push({ ...inline, text: after });
  }
  if (!inserted) out.push({ type: "text", text: replacement });
  return normalize(out);
}

function sameStyle(a: Inline, b: Inline): boolean {
  return (
    a.type === "text" &&
    b.type === "text" &&
    !!a.italic === !!b.italic &&
    !!a.bold === !!b.bold &&
    !!a.small_caps === !!b.small_caps &&
    JSON.stringify(a.link ?? null) === JSON.stringify(b.link ?? null)
  );
}

function normalize(inlines: Inline[]): Inline[] {
  const out: Inline[] = [];
  for (const i of inlines) {
    if (i.type === "text" && !i.text) continue;
    const last = out[out.length - 1];
    if (last && last.type === "text" && i.type === "text" && sameStyle(last, i)) {
      out[out.length - 1] = { ...last, text: last.text + i.text };
    } else {
      out.push(i);
    }
  }
  return out;
}

/** Applique des remplacements à un texte simple (titres), de la fin vers le début. */
function replaceInString(text: string, matches: Match[], replacement: string): string {
  let s = text;
  for (const m of [...matches].sort((x, y) => y.start - x.start)) {
    s = s.slice(0, m.start) + replacement + s.slice(m.start + m.length);
  }
  return s;
}

/** Remplace des occurrences dans une section (sans la modifier : renvoie une copie). */
export function replaceInChapter(ch: Chapter, matches: Match[], replacement: string): Chapter {
  const title = matches.filter((m) => m.place.kind === "title");
  const subtitle = matches.filter((m) => m.place.kind === "subtitle");
  const next: Chapter = { ...ch };
  if (title.length && ch.title) next.title = replaceInString(ch.title, title, replacement);
  if (subtitle.length && ch.subtitle) next.subtitle = replaceInString(ch.subtitle, subtitle, replacement);
  const byBlock = new Map<number, Match[]>();
  for (const m of matches) {
    if (m.place.kind === "block") byBlock.set(m.place.block, [...(byBlock.get(m.place.block) ?? []), m]);
  }
  if (byBlock.size) {
    next.blocks = ch.blocks.map((b, i) => {
      const list = byBlock.get(i);
      if (!list || b.type === "scene_break") return b;
      let inlines = b.inlines;
      for (const m of [...list].sort((x, y) => y.start - x.start)) {
        inlines = replaceInInlines(inlines, m.start, m.length, replacement);
      }
      return { ...b, inlines };
    });
  }
  return next;
}
