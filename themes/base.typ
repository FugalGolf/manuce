// Manuce — mécanique commune des thèmes imprimés.
//
// Un thème importe ce fichier et appelle `book(data, style)`, où `style`
// est `default-style` dont on remplace quelques entrées. Les données
// (`data`) sont préparées par manuce-core : voir docs/FORMAT.md.
//
// Ce fichier s'occupe de ce qui ne dépend pas du goût : pages recto pour
// les débuts de chapitre, pages blanches sans en-tête, numérotation qui
// repart à 1 au premier chapitre, signets PDF, table des matières.

// --- Texte ------------------------------------------------------------------

/// Compose une suite de fragments (texte, italique, gras, retours à la ligne).
#let spans(items, lead: it => smallcaps(it)) = {
  for it in items {
    if it.type == "break" {
      linebreak()
    } else if it.type == "note" {
      footnote(spans(it.inlines))
    } else {
      let body = [#it.text]
      if it.at("small_caps", default: false) { body = smallcaps(body) }
      if it.at("lead", default: false) { body = lead(body) }
      if it.at("bold", default: false) { body = strong(body) }
      if it.at("italic", default: false) { body = emph(body) }
      body
    }
  }
}

// --- Lettrine ---------------------------------------------------------------------
//
// Typst ne fait pas couler le texte autour d'un objet : on place donc la
// lettrine dans une grille à côté des premiers mots du paragraphe (autant
// qu'il en tient sur la hauteur de la lettrine, trouvés par dichotomie), et
// la suite du paragraphe en dessous.

/// Découpe des fragments en mots ; chaque mot garde son style.
#let words-of(items) = {
  let out = ()
  for it in items {
    if it.type == "break" {
      out.push((brk: true, space: false))
    } else if it.type == "note" {
      out.push((brk: false, space: false, item: it))
    } else {
      for (i, part) in it.text.split(" ").enumerate() {
        out.push((brk: false, space: i > 0, item: it + (text: part)))
      }
    }
  }
  out
}

#let render-words(words, style) = {
  for w in words {
    if w.brk {
      linebreak()
    } else {
      if w.space { " " }
      spans((w.item,), lead: style.lead)
    }
  }
}

/// Premier paragraphe d'un chapitre, avec une lettrine sur `data.drop_cap_lines` lignes.
#let dropcap-par(inlines, data, style) = layout(size => {
  let lines = data.drop_cap_lines
  let first = inlines.first()
  let clusters = first.text.clusters()
  let letter = clusters.first()
  let rest-of-word = if clusters.len() > 1 { clusters.slice(1).join() } else { "" }
  let words = words-of((first + (text: rest-of-word),) + inlines.slice(1))

  // La lettrine va du haut des capitales de la première ligne à la ligne de base de la dernière.
  let cap = measure(text(top-edge: "cap-height", bottom-edge: "baseline", "H")).height
  let leading = par.leading.to-absolute()
  let height = cap + (lines - 1) * (leading + cap)
  // Le thème peut composer la lettrine dans une autre police, aux capitales plus ou moins hautes.
  let initial(size, body) = (style.drop-cap)(text(
    size: size,
    top-edge: "cap-height",
    bottom-edge: "baseline",
    hyphenate: false,
    body,
  ))
  let big = initial(text.size * (height / measure(initial(text.size, "H")).height), letter)
  let letter-w = measure(big).width + 0.12 * text.size
  let avail = size.width - letter-w

  let justified = not data.layout.large_print
  let set-par(body) = par(justify: justified, first-line-indent: 0pt, body)
  let fits(k) = measure(block(width: avail, set-par(render-words(words.slice(0, k), style)))).height <= height + 0.5pt
  let n = words.len()
  let k = n
  if not fits(n) {
    let lo = 1
    let hi = n - 1
    while lo < hi {
      let mid = calc.ceil((lo + hi) / 2)
      if fits(mid) { lo = mid } else { hi = mid - 1 }
    }
    k = lo
  }
  let tail = words.slice(k)
  block(below: leading, grid(
    columns: (letter-w, avail),
    box(height: height, big),
    set-par({
      render-words(words.slice(0, k), style)
      if tail.len() > 0 { linebreak(justify: justified) }
    }),
  ))
  if tail.len() > 0 {
    tail.first().space = false
    par(first-line-indent: 0pt, render-words(tail, style))
  }
})

/// Ornement de changement de scène, selon le réglage du livre.
#let scene-symbol(data) = {
  if data.scene_break_style == "line" {
    box(width: 2.6em, height: 0.7em, align(horizon, line(length: 100%, stroke: 0.5pt)))
  } else if data.scene_break_style == "blank" {
    hide("*")
  } else if data.scene_break.clusters().len() == 1 {
    // Un ornement seul (fleuron, astérisme) : un peu plus grand que le texte.
    text(size: 1.35em, data.scene_break)
  } else {
    data.scene_break
  }
}

/// Une image et sa légende. Une image trop haute pour la page est réduite.
#let picture(b, style) = {
  let alt = b.at("alt", default: none)
  let caption = b.at("caption", default: none)
  let full = b.at("full_page", default: false)
  let body = layout(size => {
    let file = image.with("/" + b.path, alt: alt)
    let under = if caption != none { (style.caption)(caption) }
    let width = size.width * (if full { 100% } else { b.at("width", default: 100) * 1% })
    let height = measure(file(width: width)).height
    let room = size.height - if under != none { measure(block(width: size.width, under)).height + 1em.to-absolute() } else { 0pt }
    if height > room { width = width * (room / height) }
    set par(justify: false, first-line-indent: 0pt)
    align(center, {
      block(below: 0pt, file(width: width))
      under
    })
  })
  if full {
    // Page entière : l'image prend la prochaine page libre, et le texte
    // continue avant elle plutôt que de laisser un blanc.
    place(top, float: true, clearance: 0pt, block(width: 100%, height: 100%, {
      [#metadata("plate") <manuce-plate>]
      align(horizon, body)
    }))
  } else {
    block(above: 1.3em, below: 1.3em, width: 100%, breakable: false, body)
  }
}

/// Compose les blocs d'un chapitre (`drop` : lettrine au premier paragraphe,
/// même s'il est précédé d'une image).
#let render-blocks(blocks, data, style, drop: false) = {
  let opening = blocks.position(b => b.type != "image")
  for (i, b) in blocks.enumerate() {
    let mark = if data.trace [#metadata(i) <manuce-place>]
    if b.type == "image" {
      mark
      picture(b, style)
    } else if drop and i == opening and b.type == "paragraph" {
      mark
      dropcap-par(b.inlines, data, style)
    } else if b.type == "paragraph" {
      let body = mark + spans(b.inlines, lead: style.lead)
      let a = b.at("align", default: "justify")
      if a == "center" {
        align(center, par(justify: false, first-line-indent: 0pt, body))
      } else if a == "right" {
        align(right, par(justify: false, first-line-indent: 0pt, body))
      } else if drop and i > 0 and i - 1 == opening and blocks.at(opening).type == "paragraph" {
        // Après la lettrine (composée à part), le paragraphe suivant garde son retrait.
        par(first-line-indent: (amount: style.indent, all: true), body)
      } else {
        par(body)
      }
    } else if b.type == "heading" {
      (style.subhead)(mark + spans(b.inlines))
    } else if b.type == "scene_break" {
      (style.scene-break)(mark + scene-symbol(data))
    } else if b.type == "quote" {
      (style.quote)(mark + spans(b.inlines))
    }
  }
}

// --- Repères de pages ---------------------------------------------------------
//
// Chaque section pose un repère au début et à la fin. Les pages situées
// entre la fin d'une section et le début de la suivante sont les pages
// blanches ajoutées pour commencer sur une page de droite : elles ne
// reçoivent ni en-tête ni numéro.

#let mark-start = [#metadata("start") <manuce-mark>]
#let mark-end = [#metadata("end") <manuce-mark>]

/// Repère d'une section pour l'aperçu, qui relie les pages au texte.
#let mark-section(ch, data) = if data.trace [#metadata(ch.id) <manuce-place>]
#let mark-section-end(data) = if data.trace [#metadata(-1) <manuce-place>]

#let blank-pages() = {
  let blanks = ()
  let last-end = none
  for m in query(<manuce-mark>) {
    if m.value == "end" {
      last-end = m.location().page()
    } else if last-end != none {
      for p in range(last-end + 1, m.location().page()) { blanks.push(p) }
      last-end = none
    }
  }
  blanks
}

#let starts-section(p) = query(<manuce-mark>).any(m => m.value == "start" and m.location().page() == p)

/// Les pages de partie n'ont pas de numéro (les blanches non plus).
#let is-part-page(p) = query(<manuce-part>).any(m => m.location().page() == p)

/// Les images en pleine page n'ont ni en-tête ni numéro.
#let is-plate(p) = query(<manuce-plate>).any(m => m.location().page() == p)

#let body-start() = {
  let found = query(<manuce-body>)
  if found.len() == 0 { none } else { found.first().location().page() }
}

/// Titre de section dans la structure du PDF : un chapitre d'une partie est
/// au niveau 2, sous le titre de la partie.
#let section-title(ch, title) = heading(
  level: ch.depth + 1,
  outlined: ch.toc,
  bookmarked: ch.toc,
  title,
)

/// Le titre de chapitre, sous forme de `heading` pour les signets PDF et la
/// table des matières. Son apparence est réglée par `style.heading-show`.
#let chapter-heading(ch) = {
  let title = if ch.title != none { ch.title } else { ch.label }
  if title != none {
    section-title(ch, title)
  }
}

// --- Style par défaut -----------------------------------------------------------

#let default-style = (
  font: ("Libertinus Serif",),
  // Interligne et espace entre paragraphes (un roman n'a pas d'espace entre paragraphes).
  leading: 0.62em,
  // Retrait de première ligne.
  indent: 1.4em,
  // Premier mot d'un chapitre.
  lead: it => smallcaps(it),
  // Lettrine (la lettre, déjà à la bonne taille).
  drop-cap: it => it,
  // Apparence du titre de chapitre.
  heading-show: it => {
    set par(justify: false, first-line-indent: 0pt)
    align(center, text(size: 1.65em, weight: "regular", hyphenate: false, it.body))
  },
  // Tout ce qui est au-dessus du texte d'un chapitre.
  chapter-head: (ch, data) => {
    v(14%)
    if ch.label != none and ch.title != none {
      align(center, text(size: 0.8em, tracking: 0.22em, upper(ch.label)))
      v(0.9em)
    }
    chapter-heading(ch)
    if ch.subtitle != none {
      v(0.5em)
      align(center, emph(ch.subtitle))
    }
    v(2.4em)
  },
  // Page qui ouvre une partie. Le titre suit `part-heading-show`.
  part-heading-show: it => {
    set par(justify: false, first-line-indent: 0pt)
    align(center, text(size: 2.1em, weight: "regular", hyphenate: false, it.body))
  },
  part-head: (ch, data) => {
    v(30%)
    if ch.label != none and ch.title != none {
      align(center, text(size: 0.95em, tracking: 0.22em, upper(ch.label)))
      v(1.1em)
    }
    chapter-heading(ch)
    if ch.subtitle != none {
      v(0.7em)
      align(center, emph(ch.subtitle))
    }
  },
  // Lignes placées sous le titre d'une partie (épigraphe, lieu, date).
  part-text: body => pad(x: 12%, align(center, body)),
  // Entrée d'une partie dans la table des matières.
  part-entry: it => block(above: 1.3em, below: 0.7em, smallcaps(it)),
  subhead: body => block(above: 1.6em, below: 0.9em, sticky: true, width: 100%, {
    set par(justify: false, first-line-indent: 0pt)
    align(center, emph(body))
  }),
  scene-break: sym => block(above: 1.1em, below: 1.1em, sticky: true, breakable: false, width: 100%, align(center, sym)),
  quote: body => block(above: 0.9em, below: 0.9em, pad(x: 1.5em, {
    set par(first-line-indent: 0pt)
    text(size: 0.94em, body)
  })),
  // Légende d'une image.
  caption: body => block(above: 0.8em, below: 0pt, text(size: 0.84em, style: "italic", hyphenate: false, body)),
  // Dédicace et épigraphe.
  ornamental: (ch, data, style) => {
    v(26%)
    set par(justify: false, first-line-indent: 0pt)
    set text(style: "italic")
    pad(x: 12%, align(center, render-blocks(ch.blocks, data, style)))
  },
  // En-tête courant : auteur à gauche (verso), titre à droite (recto).
  running-head: (data, verso) => align(center, text(
    size: 0.78em,
    tracking: 0.1em,
    smallcaps(if verso { data.meta.author } else { data.meta.title }),
  )),
  // Numéro de page.
  folio: (number, section-start, verso) => align(center, text(size: 0.85em, number)),
  // Côté de la mention « Édition en gros caractères » sur la page de titre.
  edition-align: center,
  title-page: data => {
    set par(justify: false, first-line-indent: 0pt)
    v(20%)
    align(center, {
      text(size: 2.3em, hyphenate: false, data.meta.title)
      if data.meta.subtitle != none {
        v(0.6em)
        text(size: 1.2em, style: "italic", data.meta.subtitle)
      }
      v(3em)
      text(size: 1.15em, tracking: 0.1em, smallcaps(data.meta.author))
    })
    if data.meta.publisher != none {
      place(bottom + center, text(size: 0.9em, tracking: 0.08em, smallcaps(data.meta.publisher)))
    }
  },
  toc: data => {
    v(12%)
    align(center, text(size: 1.35em, data.labels.contents))
    v(2em)
    set par(justify: false, first-line-indent: 0pt)
    if data.has_parts {
      // Les parties se distinguent des chapitres, en retrait dessous.
      show outline.entry.where(level: 1): it => {
        let part = query(selector(<manuce-part>).before(it.element.location())).any(m => (
          m.location().page() == it.element.location().page()
        ))
        if part { (data.part_entry)(it) } else { it }
      }
      outline(title: none, indent: 1.2em, target: heading.where(level: 1).or(heading.where(level: 2)))
    } else {
      outline(title: none, target: heading.where(level: 1))
    }
  },
)

// --- Assemblage -------------------------------------------------------------------

#let copyright-page(data) = page({
  set par(justify: false, first-line-indent: 0pt, spacing: 0.55em, leading: 0.5em)
  set text(size: if data.layout.large_print { 0.9em } else { 0.78em })
  v(1fr)
  for l in data.meta.copyright {
    par(l)
  }
})

#let ornamental-section(ch, data, style) = {
  pagebreak(to: "odd", weak: true)
  mark-start
  mark-section(ch, data)
  (style.ornamental)(ch, data, style)
  mark-section-end(data)
  mark-end
}

#let toc-section(data, style) = {
  pagebreak(to: "odd", weak: true)
  mark-start
  (style.toc)(data + (part_entry: style.part-entry))
  mark-end
}

#let chapter-section(ch, data, style) = {
  pagebreak(to: "odd", weak: true)
  if ch.first_body {
    counter(page).update(1)
    [#metadata("body") <manuce-body>]
  }
  mark-start
  mark-section(ch, data)
  // Les notes sont numérotées par chapitre.
  counter(footnote).update(0)
  // Une section sans titre qui s'ouvre sur une image (carte, frontispice) n'a que l'image.
  let bare = ch.title == none and ch.label == none and ch.blocks.len() > 0 and ch.blocks.first().type == "image"
  if not bare { (style.chapter-head)(ch, data) }
  render-blocks(ch.blocks, data, style, drop: ch.drop_cap and data.drop_cap_lines > 0)
  mark-section-end(data)
  mark-end
}

/// Page de partie : le titre, et éventuellement quelques lignes centrées
/// (une épigraphe, un lieu, une date).
#let part-section(ch, data, style) = {
  pagebreak(to: "odd", weak: true)
  if ch.first_body {
    counter(page).update(1)
    [#metadata("body") <manuce-body>]
  }
  mark-start
  mark-section(ch, data)
  [#metadata("part") <manuce-part>]
  {
    show heading: style.part-heading-show
    (style.part-head)(ch, data)
  }
  if ch.blocks.len() > 0 {
    v(3em)
    set par(justify: false, first-line-indent: 0pt)
    set text(style: "italic")
    (style.part-text)(render-blocks(ch.blocks, data, style))
  }
  mark-section-end(data)
  mark-end
}

/// Point d'entrée : compose tout le livre.
#let book(data, style) = {
  let L = data.layout
  set document(title: data.meta.title, author: data.meta.author)
  set page(
    width: L.width_mm * 1mm,
    height: L.height_mm * 1mm,
    margin: (
      inside: L.inner_mm * 1mm,
      outside: L.outer_mm * 1mm,
      top: L.top_mm * 1mm,
      bottom: L.bottom_mm * 1mm,
    ),
    header: context {
      let p = here().page()
      let start = body-start()
      if start == none or p < start or starts-section(p) or is-plate(p) or p in blank-pages() {
        none
      } else {
        set text(size: 1.1em) if L.large_print
        (style.running-head)(data, calc.even(p))
      }
    },
    footer: context {
      let p = here().page()
      let start = body-start()
      if start == none or p < start or p in blank-pages() or is-part-page(p) or is-plate(p) {
        none
      } else {
        (style.folio)(counter(page).display(), starts-section(p), calc.even(p))
      }
    },
  )
  set text(
    // La police choisie par l'auteur l'emporte sur celle du thème.
    font: if data.font != none { (data.font, "Libertinus Serif") } else { style.font },
    size: L.font_size_pt * 1pt,
    lang: data.meta.lang,
    region: data.meta.region,
    hyphenate: true,
    costs: (widow: 1000%, orphan: 1000%),
  )
  set par(justify: true, leading: style.leading, spacing: style.leading, first-line-indent: style.indent)
  // Gros caractères : lignes plus espacées, alignées à gauche, mots entiers.
  let large = L.large_print
  let leading = style.leading + if large { 0.18em } else { 0em }
  set text(hyphenate: not large)
  set par(justify: not large, leading: leading, spacing: leading)
  set heading(numbering: none)
  show heading.where(level: 1): style.heading-show
  show heading.where(level: 2): style.heading-show
  show heading.where(level: 3): style.heading-show
  // Notes de bas de page : filet court, texte plus petit, sans retrait.
  set footnote.entry(separator: line(length: 22%, stroke: 0.4pt), gap: 0.45em, clearance: 1.1em)
  show footnote.entry: set text(size: if large { 0.88em } else { 0.8em })
  show footnote.entry: set par(first-line-indent: 0pt, leading: 0.5em)

  if data.pages.title_page {
    page({
      (style.title-page)(data)
      if data.meta.edition != none {
        place(bottom + style.edition-align, dy: if data.meta.publisher != none { -2.4em } else { 0em }, emph(data.meta.edition))
      }
    })
  }
  if data.pages.copyright_page { copyright-page(data) }
  for ch in data.lead { ornamental-section(ch, data, style) }
  if data.pages.toc { toc-section(data, style) }
  for ch in data.chapters {
    if ch.kind == "dedication" or ch.kind == "epigraph" {
      ornamental-section(ch, data, style)
    } else if ch.kind == "part" or ch.kind == "volume" {
      part-section(ch, data, style)
    } else {
      chapter-section(ch, data, style)
    }
  }
}
