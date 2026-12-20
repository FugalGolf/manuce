#!/usr/bin/env node
// Vérifie les traductions de l'interface.
//
// Relève tous les textes à traduire — tr!(…) et tr_noop!(…) dans le code Rust,
// t(…) et tn(…) dans l'application, et les textes de app/index.html — puis
// liste ceux qui manquent dans chaque i18n/<langue>.json, et les entrées
// devenues inutiles.
//
//   node scripts/i18n-check.mjs            # vérifie (code de sortie 1 s'il en manque)
//   node scripts/i18n-check.mjs --skeleton # ajoute les textes manquants (valeur vide) à traduire

import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname;

function files(dir, ext) {
  const out = [];
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (name === "node_modules" || name === "target" || name === "gen") continue;
    if (statSync(path).isDirectory()) out.push(...files(path, ext));
    else if (name.endsWith(ext)) out.push(path);
  }
  return out;
}

const unescape = (s) => s.replace(/\\n/g, "\n").replace(/\\"/g, '"').replace(/\\\\/g, "\\");
const keys = new Map(); // texte → premier fichier où il apparaît
const add = (text, where) => {
  if (text && /\p{L}/u.test(text) && !keys.has(text)) keys.set(text, where);
};

// Rust : tr!("…") et tr_noop!("…")
for (const f of [...files(join(root, "crates"), ".rs"), ...files(join(root, "app/src-tauri/src"), ".rs")]) {
  // Sans les commentaires (les exemples de la documentation ne sont pas des textes de l'interface).
  const src = readFileSync(f, "utf8")
    .split("\n")
    .filter((l) => !l.trim().startsWith("//"))
    .join("\n");
  for (const m of src.matchAll(/\btr(?:_noop)?!\(\s*"((?:[^"\\]|\\.)*)"/g)) add(unescape(m[1]), f);
}

// TypeScript : premier argument de t(…) (un texte ou un choix entre deux textes) et tn("…")
for (const f of files(join(root, "app/src"), ".ts")) {
  const src = readFileSync(f, "utf8");
  for (const m of src.matchAll(/\btn\(\s*"((?:[^"\\]|\\.)*)"\s*\)/g)) add(unescape(m[1]), f);
  for (const m of src.matchAll(/(?<![\w.])t\(/g)) {
    // Premier argument : jusqu'à la virgule ou la parenthèse fermante de même niveau.
    let depth = 0;
    let i = m.index + 2;
    let arg = "";
    for (; i < src.length; i++) {
      const c = src[i];
      if (c === '"') {
        const end = src.indexOf('"', i + 1);
        let j = i + 1;
        while (true) {
          const k = src.indexOf('"', j);
          if (src[k - 1] !== "\\") {
            arg += src.slice(i, k + 1);
            i = k;
            break;
          }
          j = k + 1;
        }
        void end;
        continue;
      }
      if (c === "(" || c === "[" || c === "{") depth++;
      if (c === ")" || c === "]" || c === "}") {
        if (depth === 0) break;
        depth--;
      }
      if (c === "," && depth === 0) break;
      arg += c;
    }
    for (const lit of arg.matchAll(/"((?:[^"\\]|\\.)*)"/g)) add(unescape(lit[1]), f);
  }
}

// HTML : textes et attributs title, placeholder, aria-label
{
  const f = join(root, "app/index.html");
  const html = readFileSync(f, "utf8").replace(/<script[\s\S]*?<\/script>/g, "").replace(/<!--[\s\S]*?-->/g, "");
  const norm = (s) => s.replace(/\s+/g, " ").trim();
  const body = html.slice(html.indexOf("<body"));
  for (const m of body.matchAll(/>([^<]+)</g)) add(norm(m[1]).replace(/&amp;/g, "&"), f);
  for (const m of body.matchAll(/\s(?:title|placeholder|aria-label)="([^"]*)"/g)) add(norm(m[1]), f);
}

let missingTotal = 0;
for (const name of readdirSync(join(root, "i18n")).filter((n) => n.endsWith(".json"))) {
  const path = join(root, "i18n", name);
  const catalog = JSON.parse(readFileSync(path, "utf8"));
  const missing = [...keys.keys()].filter((k) => !(k in catalog) || catalog[k] === "");
  const unused = Object.keys(catalog).filter((k) => !keys.has(k));
  missingTotal += missing.length;
  console.log(`${name} : ${keys.size} textes, ${missing.length} à traduire, ${unused.length} inutilisés`);
  for (const k of missing) console.log(`  manque : ${JSON.stringify(k)}  (${keys.get(k).replace(root, "")})`);
  for (const k of unused) console.log(`  inutilisé : ${JSON.stringify(k)}`);
  if (process.argv.includes("--skeleton")) {
    for (const k of missing) catalog[k] = "";
    writeFileSync(path, `${JSON.stringify(catalog, null, 2)}\n`);
  }
}
process.exit(missingTotal ? 1 : 0);
