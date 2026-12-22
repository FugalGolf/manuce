// Éditeur de texte d'un chapitre, construit sur ProseMirror.
//
// Le schéma correspond exactement aux blocs du modèle Manuce (voir types.ts) :
// paragraphe (avec alignement), intertitre, citation, saut de scène, image, et les
// marques italique, gras, petites capitales. Ce qu'on colle depuis Word ou
// une page web est ramené à ce schéma : impossible d'introduire une mise en
// forme que le livre ne saurait pas composer.
//
// L'annulation n'est pas gérée ici mais par l'historique global de
// l'application (history.ts), pour qu'un seul Cmd+Z annule aussi bien une
// frappe qu'un déplacement de chapitre.

import { baseKeymap, chainCommands, exitCode, setBlockType, toggleMark } from "prosemirror-commands";
import { gapCursor } from "prosemirror-gapcursor";
import { keymap } from "prosemirror-keymap";
import { type Mark, type MarkType, Node as PMNode, type NodeType, Schema } from "prosemirror-model";
import {
  type Command,
  EditorState,
  NodeSelection,
  Plugin,
  PluginKey,
  Selection,
  TextSelection,
} from "prosemirror-state";
import { StepMap } from "prosemirror-transform";
import { Decoration, DecorationSet, EditorView, type NodeView } from "prosemirror-view";
import { api } from "./api";
import { t } from "./i18n";
import type { Align, Block, Inline, Link, Picture } from "./types";

function alignOf(dom: HTMLElement): Align {
  const a = (dom.getAttribute("align") || dom.style.textAlign || dom.className || "").toLowerCase();
  if (a.includes("center")) return "center";
  if (a.includes("right")) return "right";
  return "justify";
}

export const schema = new Schema({
  nodes: {
    doc: { content: "block+" },
    paragraph: {
      group: "block",
      content: "inline*",
      attrs: { align: { default: "justify" } },
      parseDOM: [{ tag: "p", getAttrs: (dom) => ({ align: alignOf(dom as HTMLElement) }) }],
      toDOM: (node) => ["p", node.attrs.align === "justify" ? {} : { class: node.attrs.align }, 0],
    },
    heading: {
      group: "block",
      content: "inline*",
      defining: true,
      attrs: { level: { default: 2 } },
      parseDOM: [1, 2, 3, 4, 5, 6].map((l) => ({ tag: `h${l}`, attrs: { level: Math.max(2, l) } })),
      toDOM: () => ["h3", { class: "subhead" }, 0],
    },
    quote: {
      group: "block",
      content: "inline*",
      defining: true,
      parseDOM: [{ tag: "blockquote" }],
      toDOM: () => ["blockquote", 0],
    },
    scene_break: {
      group: "block",
      atom: true,
      selectable: true,
      parseDOM: [{ tag: "hr" }],
      toDOM: () => ["hr", { class: "scene" }],
    },
    // Image du texte (voir PictureView). Une image collée depuis une page web
    // est ignorée : seules celles de Manuce, copiées ou déplacées, sont reprises.
    image: {
      group: "block",
      atom: true,
      selectable: true,
      draggable: true,
      attrs: { picture: {} },
      parseDOM: [
        {
          tag: "figure[data-picture]",
          getAttrs: (dom) => {
            try {
              const picture = JSON.parse((dom as HTMLElement).dataset.picture!) as Picture;
              return typeof picture?.path === "string" && { picture };
            } catch {
              return false;
            }
          },
        },
      ],
      toDOM: (node) => ["figure", { "data-picture": JSON.stringify(node.attrs.picture) }],
    },
    text: { group: "inline" },
    hard_break: {
      inline: true,
      group: "inline",
      selectable: false,
      parseDOM: [{ tag: "br" }],
      toDOM: () => ["br"],
    },
    // Note de bas de page : un appel numéroté dans le texte ; son contenu se
    // modifie dans une bulle (voir FootnoteView). Pas de note dans une note.
    footnote: {
      group: "inline",
      content: "(text | hard_break)*",
      inline: true,
      atom: true,
      parseDOM: [{ tag: "manuce-note" }],
      toDOM: () => ["manuce-note", 0],
    },
  },
  marks: {
    italic: {
      parseDOM: [{ tag: "i" }, { tag: "em" }, { style: "font-style=italic" }],
      toDOM: () => ["em", 0],
    },
    bold: {
      parseDOM: [
        { tag: "strong" },
        // Google Docs enveloppe tout dans <b style="font-weight:normal">.
        { tag: "b", getAttrs: (dom) => (dom as HTMLElement).style.fontWeight !== "normal" && null },
        { style: "font-weight", getAttrs: (v) => /^(bold(er)?|[5-9]\d{2,})$/.test(v as string) && null },
      ],
      toDOM: () => ["strong", 0],
    },
    small_caps: {
      parseDOM: [{ tag: "span.sc" }, { style: "font-variant=small-caps" }],
      toDOM: () => ["span", { class: "sc" }, 0],
    },
    // Lien : adresse web, courriel, ou « store:<id> » pour un lien boutique.
    // Affiché sans href pour qu'un clic dans l'éditeur n'ouvre rien.
    link: {
      attrs: { href: {} },
      inclusive: false,
      parseDOM: [
        { tag: "a[data-href]", getAttrs: (dom) => ({ href: (dom as HTMLElement).dataset.href }) },
        {
          tag: "a[href]",
          getAttrs: (dom) => {
            const href = (dom as HTMLElement).getAttribute("href") ?? "";
            return /^(https?:|mailto:)/i.test(href) ? { href } : false;
          },
        },
      ],
      toDOM: (mark) => {
        const href = mark.attrs.href as string;
        return ["a", { "data-href": href, class: href.startsWith("store:") ? "link store" : "link", title: href }, 0];
      },
    },
  },
});

/** Valeur de la marque `link` pour un lien du modèle, et inversement. */
export function linkToHref(link: Link): string {
  return typeof link === "string" ? link : `store:${link.store}`;
}

export function hrefToLink(href: string): Link {
  return href.startsWith("store:") ? { store: href.slice(6) } : href;
}

const N = schema.nodes;
const M = schema.marks;

// --- Conversion modèle Manuce ⇄ document ProseMirror ---------------------------

function inlinesToNodes(inlines: Inline[]): PMNode[] {
  const out: PMNode[] = [];
  for (const i of inlines) {
    if (i.type === "break") {
      out.push(N.hard_break.create());
      continue;
    }
    if (i.type === "note") {
      out.push(N.footnote.create(null, inlinesToNodes(i.inlines.filter((n) => n.type !== "note"))));
      continue;
    }
    if (!i.text) continue;
    const marks: Mark[] = [];
    if (i.italic) marks.push(M.italic.create());
    if (i.bold) marks.push(M.bold.create());
    if (i.small_caps) marks.push(M.small_caps.create());
    if (i.link) marks.push(M.link.create({ href: linkToHref(i.link) }));
    out.push(schema.text(i.text, marks));
  }
  return out;
}

export function blocksToDoc(blocks: Block[]): PMNode {
  const nodes = blocks.map((b) => {
    switch (b.type) {
      case "paragraph":
        return N.paragraph.create({ align: b.align ?? "justify" }, inlinesToNodes(b.inlines));
      case "heading":
        return N.heading.create({ level: b.level }, inlinesToNodes(b.inlines));
      case "quote":
        return N.quote.create(null, inlinesToNodes(b.inlines));
      case "scene_break":
        return N.scene_break.create();
      case "image": {
        const { type: _, ...picture } = b;
        return N.image.create({ picture });
      }
    }
  });
  if (nodes.length === 0) nodes.push(N.paragraph.create());
  return N.doc.create(null, nodes);
}

function nodeInlines(node: PMNode): Inline[] {
  const out: Inline[] = [];
  node.forEach((child) => {
    if (child.type === N.hard_break) {
      out.push({ type: "break" });
      return;
    }
    if (child.type === N.footnote) {
      out.push({ type: "note", inlines: nodeInlines(child) });
      return;
    }
    if (!child.isText || !child.text) return;
    const has = (t: MarkType) => child.marks.some((m) => m.type === t);
    const inline: Inline = { type: "text", text: child.text };
    if (has(M.italic)) inline.italic = true;
    if (has(M.bold)) inline.bold = true;
    if (has(M.small_caps)) inline.small_caps = true;
    const linkMark = child.marks.find((m) => m.type === M.link);
    if (linkMark) inline.link = hrefToLink(linkMark.attrs.href as string);
    const last = out[out.length - 1];
    if (
      last &&
      last.type === "text" &&
      !!last.italic === !!inline.italic &&
      !!last.bold === !!inline.bold &&
      !!last.small_caps === !!inline.small_caps &&
      JSON.stringify(last.link ?? null) === JSON.stringify(inline.link ?? null)
    ) {
      last.text += inline.text;
    } else {
      out.push(inline);
    }
  });
  return out;
}

export function docToBlocks(doc: PMNode): Block[] {
  const blocks: Block[] = [];
  doc.forEach((node) => {
    if (node.type === N.paragraph) {
      const align = node.attrs.align as Align;
      blocks.push(
        align === "justify"
          ? { type: "paragraph", inlines: nodeInlines(node) }
          : { type: "paragraph", inlines: nodeInlines(node), align },
      );
    } else if (node.type === N.heading) {
      blocks.push({ type: "heading", level: node.attrs.level as number, inlines: nodeInlines(node) });
    } else if (node.type === N.quote) {
      blocks.push({ type: "quote", inlines: nodeInlines(node) });
    } else if (node.type === N.scene_break) {
      blocks.push({ type: "scene_break" });
    } else if (node.type === N.image) {
      blocks.push({ type: "image", ...(node.attrs.picture as Picture) });
    }
  });
  return blocks;
}

// --- Commandes ----------------------------------------------------------------------

const insertBreak: Command = chainCommands(exitCode, (state, dispatch) => {
  dispatch?.(state.tr.replaceSelectionWith(N.hard_break.create()).scrollIntoView());
  return true;
});

function toggleBlock(type: NodeType): Command {
  return (state, dispatch, view) => {
    const { $from } = state.selection;
    if ($from.parent.type === type) return setBlockType(N.paragraph)(state, dispatch, view);
    return setBlockType(type)(state, dispatch, view);
  };
}

const toggleCenter: Command = (state, dispatch) => {
  const { from, to, $from } = state.selection;
  const target = $from.parent.type === N.paragraph && $from.parent.attrs.align === "center" ? "justify" : "center";
  let tr = state.tr;
  let changed = false;
  state.doc.nodesBetween(from, to, (node, pos) => {
    if (node.type === N.paragraph) {
      tr = tr.setNodeMarkup(pos, undefined, { ...node.attrs, align: target });
      changed = true;
    }
  });
  if (changed) dispatch?.(tr);
  return changed;
};

const insertSceneBreak: Command = (state, dispatch) => {
  dispatch?.(state.tr.replaceSelectionWith(N.scene_break.create()).scrollIntoView());
  return true;
};

/**
 * Insère une note au curseur ou, si du texte est sélectionné, juste après la
 * sélection (comme Word) : le texte sélectionné reste en place. La bulle de
 * la note s'ouvre pour la rédiger.
 */
const insertNote: Command = (state, dispatch) => {
  const { $to, to } = state.selection;
  if (!$to.parent.inlineContent) return false;
  if (dispatch) {
    const tr = state.tr.insert(to, N.footnote.create());
    dispatch(tr.setSelection(NodeSelection.create(tr.doc, to)));
  }
  return true;
};

export const commands = {
  italic: toggleMark(M.italic),
  bold: toggleMark(M.bold),
  smallCaps: toggleMark(M.small_caps),
  heading: toggleBlock(N.heading),
  quote: toggleBlock(N.quote),
  center: toggleCenter,
  sceneBreak: insertSceneBreak,
  note: insertNote,
};

export type CommandName = keyof typeof commands;

/** État des boutons de la barre d'outils. */
export function activeState(state: EditorState): Record<CommandName, boolean> {
  const { from, $from, to, empty } = state.selection;
  const markActive = (t: MarkType) =>
    empty ? !!t.isInSet(state.storedMarks || $from.marks()) : state.doc.rangeHasMark(from, to, t);
  return {
    italic: markActive(M.italic),
    bold: markActive(M.bold),
    smallCaps: markActive(M.small_caps),
    heading: $from.parent.type === N.heading,
    quote: $from.parent.type === N.quote,
    center: $from.parent.type === N.paragraph && $from.parent.attrs.align === "center",
    sceneBreak: false,
    note: false,
  };
}

// --- Liens ----------------------------------------------------------------------------

/** Étendue du lien qui contient la position `pos` (dans son paragraphe), ou `null`. */
function linkRange(state: EditorState, pos: number): { from: number; to: number; href: string } | null {
  const $pos = state.doc.resolve(pos);
  const parent = $pos.parent;
  if (!parent.isTextblock) return null;
  const start = $pos.start();
  // Les morceaux du paragraphe, avec leur position.
  const pieces: { from: number; to: number; href: string | null }[] = [];
  parent.forEach((child, offset) => {
    const mark = child.marks.find((m) => m.type === M.link);
    pieces.push({ from: start + offset, to: start + offset + child.nodeSize, href: mark ? (mark.attrs.href as string) : null });
  });
  const hit = pieces.findIndex((p) => p.href && p.from <= pos && pos <= p.to);
  if (hit < 0) return null;
  const href = pieces[hit].href!;
  let a = hit;
  let b = hit;
  while (a > 0 && pieces[a - 1].href === href) a--;
  while (b < pieces.length - 1 && pieces[b + 1].href === href) b++;
  return { from: pieces[a].from, to: pieces[b].to, href };
}

// --- Surlignage (rechercher) ----------------------------------------------------------

const highlightKey = new PluginKey<DecorationSet>("manuce-highlights");

const highlightPlugin = new Plugin<DecorationSet>({
  key: highlightKey,
  state: {
    init: () => DecorationSet.empty,
    apply(tr, set) {
      const next = tr.getMeta(highlightKey) as DecorationSet | undefined;
      return next ?? set.map(tr.mapping, tr.doc);
    },
  },
  props: {
    decorations: (state) => highlightKey.getState(state),
  },
});

/**
 * Position ProseMirror d'un décalage dans le texte brut d'un bloc (un retour à
 * la ligne, ou tout autre nœud en ligne, compte pour un caractère).
 */
function offsetToPos(node: PMNode, start: number, offset: number): number {
  let pos = start;
  let rest = offset;
  for (let i = 0; i < node.childCount; i++) {
    const child = node.child(i);
    const plain = child.isText ? child.text!.length : 1;
    if (child.isText && rest <= plain) return pos + rest;
    if (rest < plain) return pos;
    rest -= plain;
    pos += child.nodeSize;
  }
  return pos;
}

/** Positions de début de chaque bloc du document. */
function blockStart(doc: PMNode, index: number): number {
  let pos = 0;
  for (let i = 0; i < index; i++) pos += doc.child(i).nodeSize;
  return pos;
}

export interface Highlight {
  block: number;
  start: number;
  length: number;
  current?: boolean;
}

// --- Vue ----------------------------------------------------------------------------

export interface EditorHooks {
  /** Le texte a changé : nouveaux blocs du chapitre. */
  onChange(blocks: Block[]): void;
  /** La sélection a bougé (pour la barre d'outils). */
  onSelection(state: EditorState): void;
  undo(): void;
  redo(): void;
  /** ⌘K : créer ou modifier un lien. */
  link?(): void;
  /** Double-clic sur une image : ses réglages. */
  picture?(): void;
}

// --- Images ---------------------------------------------------------------------------

/** Images déjà lues : l'éditeur est reconstruit à chaque changement de chapitre. */
const loaded = new Map<string, Promise<string>>();

export function loadPicture(path: string): Promise<string> {
  let data = loaded.get(path);
  if (!data) {
    if (loaded.size >= 40) loaded.delete(loaded.keys().next().value!);
    data = api.imageData(path);
    loaded.set(path, data);
    // Un fichier absent peut revenir (disque externe) : on réessaiera.
    data.catch(() => loaded.delete(path));
  }
  return data;
}

class PictureView implements NodeView {
  dom: HTMLElement;
  private path = "";

  constructor(private node: PMNode) {
    this.dom = document.createElement("figure");
    this.render();
  }

  private render() {
    const p = this.node.attrs.picture as Picture;
    this.dom.title = t("Double-cliquez pour régler ou supprimer l’image");
    this.dom.classList.toggle("full-page", !!p.full_page);
    this.dom.style.setProperty("--w", `${p.full_page ? 100 : (p.width ?? 100)}%`);
    const img = this.dom.querySelector("img") ?? this.dom.appendChild(document.createElement("img"));
    img.alt = p.alt ?? "";
    img.draggable = false;
    if (p.path !== this.path) {
      this.path = p.path;
      this.dom.querySelector(".missing")?.remove();
      loadPicture(p.path).then(
        (src) => {
          if (this.path === p.path) img.src = src;
        },
        (error) => {
          if (this.path !== p.path) return;
          img.removeAttribute("src");
          const note = document.createElement("span");
          note.className = "missing";
          note.textContent = String(error);
          img.after(note);
        },
      );
    }
    let caption = this.dom.querySelector("figcaption");
    if (p.caption) {
      caption ??= this.dom.appendChild(document.createElement("figcaption"));
      caption.textContent = p.caption;
    } else caption?.remove();
  }

  update(node: PMNode) {
    if (node.type !== N.image) return false;
    this.node = node;
    this.render();
    return true;
  }

  ignoreMutation() {
    return true;
  }
}

// --- Notes ----------------------------------------------------------------------------
//
// D'après l'exemple « footnotes » de ProseMirror : l'appel de note est un nœud
// atomique ; quand il est sélectionné, une bulle s'ouvre avec un petit éditeur
// dont les modifications sont reportées dans le document principal.

class FootnoteView implements NodeView {
  dom: HTMLElement;
  private inner: EditorView | null = null;

  constructor(
    private node: PMNode,
    private outer: EditorView,
    private getPos: () => number | undefined,
    private hooks: EditorHooks,
  ) {
    this.dom = document.createElement("manuce-note");
    this.dom.title = node.textContent;
  }

  selectNode() {
    this.dom.classList.add("ProseMirror-selectednode");
    if (!this.inner) this.open();
  }

  deselectNode() {
    this.dom.classList.remove("ProseMirror-selectednode");
    if (this.inner) this.close();
  }

  private open() {
    // La bulle remplace l'infobulle qui montre le texte de la note au survol.
    this.dom.removeAttribute("title");
    const bubble = this.dom.appendChild(document.createElement("div"));
    bubble.className = "note-bubble";
    const undo: Command = () => {
      this.hooks.undo();
      return true;
    };
    const redo: Command = () => {
      this.hooks.redo();
      return true;
    };
    // Échap ou Entrée : retour au texte, juste après l'appel de note.
    const leave: Command = () => {
      const pos = this.getPos();
      if (pos === undefined) return false;
      const state = this.outer.state;
      this.outer.dispatch(state.tr.setSelection(TextSelection.create(state.doc, pos + this.node.nodeSize)));
      this.outer.focus();
      return true;
    };
    this.inner = new EditorView(bubble, {
      state: EditorState.create({
        doc: this.node,
        plugins: [
          keymap({
            "Mod-z": undo,
            "Mod-Shift-z": redo,
            "Mod-y": redo,
            "Mod-i": toggleMark(M.italic),
            "Mod-b": toggleMark(M.bold),
            "Shift-Enter": insertBreak,
            Enter: leave,
            Escape: leave,
          }),
          keymap(baseKeymap),
        ],
      }),
      dispatchTransaction: (tr) => this.dispatchInner(tr),
      attributes: { spellcheck: "true", class: "note-editor" },
      handleDOMEvents: {
        mousedown: () => {
          // Un clic dans la bulle quand le texte principal a le focus : on le donne à la bulle.
          if (this.outer.hasFocus()) this.inner?.focus();
          return false;
        },
      },
    });
    // La bulle reste dans la page du manuscrit.
    const page = this.outer.dom.getBoundingClientRect();
    const box = bubble.getBoundingClientRect();
    if (box.right > page.right - 8) bubble.style.left = `${-40 - (box.right - page.right + 8)}px`;
    if (box.left < page.left + 8) bubble.style.left = `${-40 + (page.left + 8 - box.left)}px`;
    // Après le clic (le texte principal reprend le focus au relâchement du bouton).
    window.setTimeout(() => {
      if (!this.inner) return;
      this.inner.focus();
      const end = this.inner.state.doc.content.size;
      this.inner.dispatch(this.inner.state.tr.setSelection(TextSelection.create(this.inner.state.doc, end)));
    }, 60);
  }

  private close() {
    this.inner?.destroy();
    this.inner = null;
    this.dom.textContent = "";
    this.dom.title = this.node.textContent;
  }

  private dispatchInner(tr: import("prosemirror-state").Transaction) {
    if (!this.inner) return;
    const { state, transactions } = this.inner.state.applyTransaction(tr);
    this.inner.updateState(state);
    if (!tr.getMeta("fromOutside")) {
      const pos = this.getPos();
      if (pos === undefined) return;
      const outerTr = this.outer.state.tr;
      const offset = StepMap.offset(pos + 1);
      for (const t of transactions) for (const step of t.steps) outerTr.step(step.map(offset)!);
      if (outerTr.docChanged) this.outer.dispatch(outerTr);
    }
  }

  update(node: PMNode) {
    if (!node.sameMarkup(this.node)) return false;
    this.node = node;
    this.dom.title = node.textContent;
    if (this.inner) {
      const state = this.inner.state;
      const start = node.content.findDiffStart(state.doc.content);
      if (start != null) {
        let { a: endA, b: endB } = node.content.findDiffEnd(state.doc.content)!;
        const overlap = start - Math.min(endA, endB);
        if (overlap > 0) {
          endA += overlap;
          endB += overlap;
        }
        this.inner.dispatch(state.tr.replace(start, endB, node.slice(start, endA)).setMeta("fromOutside", true));
      }
    }
    return true;
  }

  destroy() {
    if (this.inner) this.close();
  }

  stopEvent(event: Event) {
    return !!this.inner && this.inner.dom.contains(event.target as Node);
  }

  ignoreMutation() {
    return true;
  }
}

export class ChapterEditor {
  readonly view: EditorView;

  constructor(mount: HTMLElement, blocks: Block[], private hooks: EditorHooks) {
    this.view = new EditorView(mount, {
      state: this.makeState(blocks),
      dispatchTransaction: (tr) => {
        const state = this.view.state.apply(tr);
        this.view.updateState(state);
        if (tr.docChanged) this.hooks.onChange(docToBlocks(state.doc));
        this.hooks.onSelection(state);
      },
      attributes: { spellcheck: "true", class: "manuscript" },
      nodeViews: {
        footnote: (node, view, getPos) => new FootnoteView(node, view, getPos, this.hooks),
        image: (node) => new PictureView(node),
      },
      // Un double-clic sur un lien ou une image l'ouvre en modification.
      handleDoubleClickOn: (_view, _pos, node, _nodePos, event) => {
        if (node.type === N.image) {
          this.hooks.picture?.();
          return true;
        }
        if ((event.target as HTMLElement).closest("a.link")) {
          this.hooks.link?.();
          return true;
        }
        return false;
      },
    });
  }

  private makeState(blocks: Block[]): EditorState {
    const undo: Command = () => {
      this.hooks.undo();
      return true;
    };
    const redo: Command = () => {
      this.hooks.redo();
      return true;
    };
    return EditorState.create({
      doc: blocksToDoc(blocks),
      plugins: [
        keymap({
          "Mod-z": undo,
          "Mod-Shift-z": redo,
          "Mod-y": redo,
          "Mod-i": commands.italic,
          "Mod-b": commands.bold,
          "Mod-k": () => {
            this.hooks.link?.();
            return true;
          },
          "Shift-Enter": insertBreak,
        }),
        keymap(baseKeymap),
        gapCursor(),
        highlightPlugin,
      ],
    });
  }

  /** Remplace le contenu (changement de chapitre, annulation). */
  setBlocks(blocks: Block[], keepSelection = false) {
    const previous = this.view.state.selection.from;
    let state = this.makeState(blocks);
    if (keepSelection) {
      const pos = Math.min(previous, state.doc.content.size);
      state = state.apply(state.tr.setSelection(TextSelection.near(state.doc.resolve(pos))));
    }
    this.view.updateState(state);
    this.hooks.onSelection(state);
  }

  run(name: CommandName) {
    commands[name](this.view.state, this.view.dispatch, this.view);
    this.view.focus();
  }

  /**
   * Le lien sous la sélection (ou le curseur), et le texte qu'il couvrirait.
   * `null` si la sélection est vide hors d'un lien, ou s'étend sur plusieurs paragraphes.
   */
  linkTarget(): { href: string | null; text: string } | null {
    const state = this.view.state;
    const { from, to, empty, $from, $to } = state.selection;
    if (!$from.parent.isTextblock || !$from.sameParent($to)) return null;
    const existing = linkRange(state, from);
    if (empty) {
      if (!existing) return null;
      return { href: existing.href, text: state.doc.textBetween(existing.from, existing.to) };
    }
    const href = existing && existing.to >= to ? existing.href : null;
    return { href, text: state.doc.textBetween(from, to) };
  }

  /** Pose (ou, avec `null`, retire) un lien sur la sélection ou sur le lien sous le curseur. */
  setLink(href: string | null) {
    const state = this.view.state;
    let { from, to } = state.selection;
    const existing = linkRange(state, from);
    if (state.selection.empty || (existing && existing.from <= from && existing.to >= to)) {
      if (existing) ({ from, to } = existing);
    }
    if (from === to) return;
    let tr = state.tr.removeMark(from, to, M.link);
    if (href) tr = tr.addMark(from, to, M.link.create({ href }));
    this.view.dispatch(tr);
    this.view.focus();
  }

  /** L'image sélectionnée, s'il y en a une. */
  selectedPicture(): Picture | null {
    const selection = this.view.state.selection;
    return selection instanceof NodeSelection && selection.node.type === N.image
      ? (selection.node.attrs.picture as Picture)
      : null;
  }

  /** Remplace les réglages de l'image sélectionnée. */
  setPicture(picture: Picture) {
    if (!this.selectedPicture()) return;
    const { state } = this.view;
    const tr = state.tr.setNodeMarkup(state.selection.from, undefined, { picture });
    this.view.dispatch(tr.setSelection(NodeSelection.create(tr.doc, state.selection.from)));
  }

  /** Supprime l'image sélectionnée (une section garde toujours au moins un paragraphe). */
  removePicture() {
    if (!this.selectedPicture()) return;
    const { state } = this.view;
    const { from, to } = state.selection;
    const tr = state.doc.childCount === 1 ? state.tr.replaceWith(from, to, N.paragraph.create()) : state.tr.delete(from, to);
    this.view.dispatch(tr.setSelection(Selection.near(tr.doc.resolve(from))));
    this.view.focus();
  }

  /** Insère une image après le paragraphe du curseur (sans le couper), et la sélectionne. */
  insertPicture(picture: Picture) {
    const { state } = this.view;
    const index = Math.min(this.currentBlockIndex(), state.doc.childCount - 1);
    const block = state.doc.child(index);
    const start = blockStart(state.doc, index);
    const end = start + block.nodeSize;
    const empty = block.isTextblock && block.content.size === 0;
    const nodes = [N.image.create({ picture })];
    // De quoi continuer à écrire après une image posée en fin de section.
    if (end === state.doc.content.size) nodes.push(N.paragraph.create());
    const at = empty ? start : end;
    const tr = state.tr.replaceWith(at, end, nodes);
    this.view.dispatch(tr.setSelection(NodeSelection.create(tr.doc, at)).scrollIntoView());
  }

  /**
   * Met à jour les images sans que ce soit une modification du livre : leur
   * fichier a été rangé à côté du projet, par exemple.
   */
  syncPictures(change: (picture: Picture) => Picture) {
    const { state } = this.view;
    const tr = state.tr;
    state.doc.forEach((node, pos) => {
      if (node.type === N.image) tr.setNodeAttribute(pos, "picture", change(node.attrs.picture as Picture));
    });
    if (tr.docChanged) this.view.updateState(state.apply(tr));
  }

  /**
   * Surligne des passages (résultats d'une recherche) ; le passage `current`
   * est mis en évidence et amené à l'écran.
   */
  setHighlights(list: Highlight[]) {
    const doc = this.view.state.doc;
    const decorations: Decoration[] = [];
    for (const h of list) {
      if (h.block < 0 || h.block >= doc.childCount) continue;
      const node = doc.child(h.block);
      if (!node.isTextblock) continue;
      const start = blockStart(doc, h.block) + 1;
      const from = offsetToPos(node, start, h.start);
      const to = offsetToPos(node, start, h.start + h.length);
      if (to > from) {
        decorations.push(Decoration.inline(from, to, { class: h.current ? "find-hit current" : "find-hit" }));
      }
    }
    this.view.dispatch(this.view.state.tr.setMeta(highlightKey, DecorationSet.create(doc, decorations)));
    this.view.dom.querySelector(".find-hit.current")?.scrollIntoView({ block: "center" });
  }

  /** Remplace un passage d'un bloc (une étape d'annulation à part). */
  replaceText(index: number, start: number, length: number, text: string) {
    const doc = this.view.state.doc;
    if (index < 0 || index >= doc.childCount) return;
    const node = doc.child(index);
    if (!node.isTextblock) return;
    const s = blockStart(doc, index) + 1;
    const from = offsetToPos(node, s, start);
    const to = offsetToPos(node, s, start + length);
    const tr = text ? this.view.state.tr.insertText(text, from, to) : this.view.state.tr.delete(from, to);
    this.view.dispatch(tr);
  }

  /** Texte sélectionné (vide si rien n'est sélectionné). */
  selectedText(): string {
    const { from, to } = this.view.state.selection;
    return this.view.state.doc.textBetween(from, to, "\n");
  }

  /** Indice du bloc qui contient le curseur. */
  currentBlockIndex(): number {
    return this.view.state.selection.$from.index(0);
  }

  focus() {
    this.view.focus();
  }

  /**
   * Sélectionne un bloc, ou un passage de ce bloc (début et longueur en
   * unités UTF-16, comme le contrôle avant publication), le fait défiler à
   * l'écran et le signale brièvement.
   */
  selectBlock(index: number, range: [number, number] | null) {
    const doc = this.view.state.doc;
    if (index < 0 || index >= doc.childCount) return;
    const pos = blockStart(doc, index);
    const node = doc.child(index);
    let selection: Selection;
    if (node.isTextblock) {
      const start = pos + 1;
      const end = start + node.content.size;
      const from = range ? offsetToPos(node, start, range[0]) : start;
      const to = range ? offsetToPos(node, start, range[0] + range[1]) : end;
      selection = TextSelection.create(doc, from, to);
    } else {
      selection = NodeSelection.create(doc, pos);
    }
    this.view.dispatch(this.view.state.tr.setSelection(selection).scrollIntoView());
    this.view.focus();
    const dom = this.view.nodeDOM(pos);
    if (dom instanceof HTMLElement) {
      dom.scrollIntoView({ block: "center", behavior: "smooth" });
      dom.classList.remove("flash");
      void dom.offsetWidth; // relance l'animation
      dom.classList.add("flash");
      window.setTimeout(() => dom.classList.remove("flash"), 1600);
    }
  }
}
