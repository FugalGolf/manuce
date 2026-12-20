// Langue de l'interface.
//
// Les textes sont écrits en français dans le code et dans index.html. Pour
// chaque autre langue, i18n/<langue>.json (à la racine du dépôt, partagé avec
// le moteur Rust) associe à chaque texte français sa traduction. Paramètres
// entre accolades : t("{n} mots", { n: 12 }). Un texte absent du catalogue
// reste en français ; `node scripts/i18n-check.mjs` liste ceux qui manquent.

import en from "../../i18n/en.json";

export type Lang = "fr" | "en";

export const LANGS: { id: Lang; name: string }[] = [
  { id: "fr", name: "Français" },
  { id: "en", name: "English" },
];

const CATALOGS: Partial<Record<Lang, Record<string, string>>> = { en };
const STORAGE_KEY = "manuce.lang";

let lang: Lang = "fr";

/** Langue enregistrée, sinon celle du système (le français pour un système en français, l'anglais sinon). */
export function initialLang(): Lang {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "fr" || saved === "en") return saved;
  } catch {
    // Stockage indisponible : on suit le système.
  }
  return navigator.language.toLowerCase().startsWith("fr") ? "fr" : "en";
}

export function setLang(next: Lang, remember = false) {
  lang = next;
  document.documentElement.lang = next;
  if (remember) {
    try {
      localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // Tant pis : la langue ne sera pas mémorisée.
    }
  }
}

export function getLang(): Lang {
  return lang;
}

/** Pour les dates et les nombres. */
export function locale(): string {
  return lang;
}

/** Traduit un texte écrit en français, en remplaçant ses paramètres `{nom}`. */
export function t(fr: string, params?: Record<string, string | number>): string {
  // « @contexte:texte » : un même mot avec deux sens (voir i18n.rs).
  const plain = fr.startsWith("@") && fr.includes(":") ? fr.slice(fr.indexOf(":") + 1) : fr;
  const template = lang === "fr" ? plain : (CATALOGS[lang]?.[fr] ?? plain);
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (all, name: string) => (name in params ? String(params[name]) : all));
}

/**
 * Marque un texte à traduire plus tard (tables de libellés) : renvoie le
 * texte tel quel, `t()` le traduira à l'affichage.
 */
export const tn = (fr: string) => fr;

/** Un nombre selon la langue (12 729 / 12,729). */
export function num(n: number): string {
  return n.toLocaleString(lang);
}

// --- Textes de la page (index.html) ---------------------------------------------------

const ATTRIBUTES = ["title", "placeholder", "aria-label"];
let originals: { node: Text | Element; attr?: string; text: string }[] | null = null;

/** Clé de traduction d'un texte de la page : espaces normalisées. */
function key(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

/**
 * Traduit les textes fixes de la page. Le premier appel mémorise les
 * originaux français ; les appels suivants repartent de ceux-ci.
 */
export function translatePage(root: HTMLElement = document.body) {
  if (!originals) {
    originals = [];
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const text = n as Text;
      if (key(text.data) && !text.parentElement?.closest("[data-no-i18n], script, style")) {
        originals.push({ node: text, text: text.data });
      }
    }
    root.querySelectorAll<Element>("*").forEach((el) => {
      if (el.closest("[data-no-i18n]")) return;
      for (const attr of ATTRIBUTES) {
        const value = el.getAttribute(attr);
        if (value && key(value)) originals!.push({ node: el, attr, text: value });
      }
    });
  }
  for (const o of originals) {
    const k = key(o.text);
    const translated = t(k);
    if (o.attr) {
      (o.node as Element).setAttribute(o.attr, translated);
    } else {
      // On garde les espaces autour du texte (mise en page du HTML).
      const lead = o.text.match(/^\s*/)?.[0] ?? "";
      const trail = o.text.match(/\s*$/)?.[0] ?? "";
      (o.node as Text).data = lead + translated + trail;
    }
  }
}
