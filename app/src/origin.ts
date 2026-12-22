// Origine des sections, pour le réimport du manuscrit.
//
// Ces deux fonctions doivent donner exactement le même résultat que
// `fingerprint` et `start_of` dans crates/manuce-core/src/reimport.rs.
// Valeur de référence partagée : voir les tests `fingerprint_reference_value` et suivants.

import type { Block, Chapter, Inline, Origin } from "./types";

function fnv1a32(bytes: Uint8Array): string {
  let h = 0x811c9dc5;
  for (const b of bytes) {
    h ^= b;
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h.toString(16).padStart(8, "0");
}

function pushInlines(parts: string[], inlines: Inline[]) {
  let flags = 0;
  for (const i of inlines) {
    if (i.type === "break") {
      parts.push("\n");
      continue;
    }
    if (i.type === "note") {
      parts.push("\u0005");
      pushInlines(parts, i.inlines);
      parts.push("\u0006");
      continue;
    }
    if (!i.text) continue;
    const f = (i.italic ? 1 : 0) | (i.bold ? 2 : 0) | (i.small_caps ? 4 : 0);
    if (f !== flags) {
      parts.push("\u0001" + String(f));
      flags = f;
    }
    parts.push(i.text);
  }
}

/** Empreinte du texte et de sa mise en forme. */
export function fingerprint(blocks: Block[]): string {
  const parts: string[] = [];
  blocks.forEach((b, index) => {
    if (index > 0) parts.push("\n\n");
    switch (b.type) {
      case "scene_break":
        parts.push("* * *");
        break;
      case "paragraph":
        if (b.align && b.align !== "justify") parts.push("\u0002" + b.align);
        pushInlines(parts, b.inlines);
        break;
      case "heading":
        parts.push("\u0003" + String(b.level));
        pushInlines(parts, b.inlines);
        break;
      case "quote":
        parts.push("\u0004");
        pushInlines(parts, b.inlines);
        break;
      case "image":
        parts.push("\u0007" + (b.digest ?? "") + "|" + (b.caption ?? ""));
        break;
    }
  });
  return fnv1a32(new TextEncoder().encode(parts.join("")));
}

/** Les 60 premiers caractères du texte, espaces normalisées. */
export function startOf(blocks: Block[]): string {
  for (const b of blocks) {
    if (!("inlines" in b)) continue;
    const text = b.inlines
      .map((i) => (i.type === "break" ? "\n" : i.type === "note" ? "\ufffc" : i.text))
      .join("")
      .split(/\s+/)
      .filter(Boolean)
      .join(" ");
    if (text) return Array.from(text).slice(0, 60).join("");
  }
  return "";
}

/** Origines des deux morceaux d'une section coupée. */
export function splitOrigins(
  origin: Origin | null | undefined,
  before: Block[],
  after: Block[],
): [Origin | null, Origin | null] {
  if (!origin) return [null, null];
  return [
    { ...origin, fingerprint: fingerprint(before) },
    { signature: { title: null, start: startOf(after) }, fingerprint: fingerprint(after), split: true, absorbed: [] },
  ];
}

/** Origine d'une section obtenue en fusionnant `a` et `b`. */
export function mergedOrigin(a: Chapter, b: Chapter, blocks: Block[]): Origin | null {
  if (!a.origin) return null;
  const absorbed = [...(a.origin.absorbed ?? [])];
  if (b.origin && !b.origin.split) absorbed.push(b.origin.signature, ...(b.origin.absorbed ?? []));
  return { ...a.origin, absorbed, fingerprint: fingerprint(blocks) };
}
