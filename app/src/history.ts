// Historique d'annulation de l'application.
//
// Un seul historique pour tout : texte, sections, métadonnées, réglages.
// Chaque instantané partage les chapitres qui n'ont pas changé (on ne
// modifie jamais un chapitre sur place, on le remplace), ce qui permet de
// garder des centaines d'étapes même pour un long roman.
//
// Les modifications rapprochées d'un même champ (une frappe continue dans
// le même chapitre, par exemple) sont regroupées en une seule étape.

import type { Book } from "./types";

export interface Snapshot {
  book: Book;
  selected: number;
}

const GROUP_DELAY_MS = 1500;

function copy(s: Snapshot): Snapshot {
  return {
    book: {
      ...s.book,
      metadata: structuredClone(s.book.metadata),
      settings: structuredClone(s.book.settings),
      cover: s.book.cover ? structuredClone(s.book.cover) : s.book.cover,
      store_links: s.book.store_links ? structuredClone(s.book.store_links) : s.book.store_links,
      chapters: s.book.chapters.slice(),
    },
    selected: s.selected,
  };
}

export class History {
  private past: Snapshot[] = [];
  private future: Snapshot[] = [];
  private lastKey: string | null = null;
  private lastTime = 0;

  constructor(private limit = 300) {}

  /**
   * À appeler juste AVANT une modification, avec l'état courant.
   * `key` identifie le champ modifié pour regrouper les frappes successives ;
   * `null` crée toujours une nouvelle étape.
   */
  record(current: Snapshot, key: string | null = null) {
    const now = Date.now();
    if (key !== null && key === this.lastKey && now - this.lastTime < GROUP_DELAY_MS) {
      this.lastTime = now;
      return;
    }
    this.past.push(copy(current));
    if (this.past.length > this.limit) this.past.shift();
    this.future = [];
    this.lastKey = key;
    this.lastTime = now;
  }

  undo(current: Snapshot): Snapshot | null {
    const previous = this.past.pop();
    if (!previous) return null;
    this.future.push(copy(current));
    this.lastKey = null;
    return copy(previous);
  }

  redo(current: Snapshot): Snapshot | null {
    const next = this.future.pop();
    if (!next) return null;
    this.past.push(copy(current));
    this.lastKey = null;
    return copy(next);
  }

  /** Termine le regroupement en cours (changement de chapitre, par exemple). */
  breakGroup() {
    this.lastKey = null;
  }

  clear() {
    this.past = [];
    this.future = [];
    this.lastKey = null;
  }

  get canUndo() {
    return this.past.length > 0;
  }

  get canRedo() {
    return this.future.length > 0;
  }
}
