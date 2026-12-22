// Manuce — couverture du livre imprimé.
//
// Reçoit les données préparées par manuce-core (src/cover.rs). Toutes les
// dimensions sont en millimètres. De gauche à droite : quatrième de
// couverture, dos, première de couverture, avec le fond perdu tout autour.
//
// En mode gabarit (`template`), on dessine seulement les repères sur fond
// blanc, pour un graphiste.

#let mm(x) = x * 1mm

// Texte de quatrième : on réduit la taille jusqu'à ce qu'il tienne dans sa zone.
#let back-text(paragraphs, width, height) = context {
  let body(size) = block(width: width, {
    set text(size: size)
    for p in paragraphs { par(p) }
  })
  let sizes = (11pt, 10.5pt, 10pt, 9.5pt, 9pt, 8.5pt, 8pt)
  let chosen = sizes.find(s => measure(body(s)).height <= height)
  if chosen == none { chosen = 8pt }
  block(width: width, height: height, clip: true, body(chosen))
}

#let spine-text(d, length) = context {
  let size = d.spine.size_pt * 1pt
  let content(s) = {
    set text(size: s, hyphenate: false)
    if d.spine.author_first {
      smallcaps(d.author)
      h(2em)
      d.title
    } else {
      d.title
      h(2em)
      smallcaps(d.author)
    }
  }
  let natural = measure(content(size)).width
  let k = if natural > length { length / natural } else { 1 }
  box(width: length, align(center, content(size * k)))
}

#let guides(d) = {
  let L = d.layout
  let b = L.bleed_mm
  let spine-x = b + L.trim_w_mm
  let front-x = spine-x + L.spine_mm
  let t = d.text_margin_mm
  let red = rgb(220, 40, 40, 70)
  let safe = (paint: rgb("#1a8f3a"), thickness: 0.7pt, dash: "dashed")
  let fold = (paint: black, thickness: 0.5pt, dash: "dashed")
  let note(body) = text(size: 7pt, fill: rgb("#444444"), tracking: 0.06em, body)

  // Fond perdu
  place(top + left, rect(width: 100%, height: mm(b), fill: red))
  place(bottom + left, rect(width: 100%, height: mm(b), fill: red))
  place(top + left, rect(width: mm(b), height: 100%, fill: red))
  place(top + right, rect(width: mm(b), height: 100%, fill: red))
  // Coupe
  place(top + left, dx: mm(b), dy: mm(b), rect(
    width: mm(L.total_w_mm - 2 * b),
    height: mm(L.trim_h_mm),
    stroke: 0.6pt + black,
  ))
  // Dos et plis
  place(top + left, dx: mm(spine-x), rect(
    width: mm(L.spine_mm),
    height: 100%,
    fill: rgb(0, 0, 0, 18),
    stroke: (left: fold, right: fold),
  ))
  // Zones sûres pour le texte
  place(top + left, dx: mm(b + t), dy: mm(b + t), rect(
    width: mm(L.trim_w_mm - 2 * t),
    height: mm(L.trim_h_mm - 2 * t),
    stroke: safe,
  ))
  place(top + left, dx: mm(front-x + t), dy: mm(b + t), rect(
    width: mm(L.trim_w_mm - 2 * t),
    height: mm(L.trim_h_mm - 2 * t),
    stroke: safe,
  ))
  if L.spine_mm > 2 * d.spine_margin_mm {
    place(top + left, dx: mm(spine-x + d.spine_margin_mm), dy: mm(b + t), rect(
      width: mm(L.spine_mm - 2 * d.spine_margin_mm),
      height: mm(L.trim_h_mm - 2 * t),
      stroke: safe,
    ))
  }
  // Code-barres
  let bc = d.barcode
  place(top + left, dx: mm(spine-x - bc.margin_mm - bc.w_mm), dy: mm(b + L.trim_h_mm - bc.margin_mm - bc.h_mm), rect(
    width: mm(bc.w_mm),
    height: mm(bc.h_mm),
    fill: rgb(255, 214, 0, 110),
    stroke: 0.5pt + rgb("#8a6d00"),
    align(center + horizon, note[#d.labels.barcode.at(0) \ #d.labels.barcode.at(1) \ #d.labels.barcode.at(2)]),
  ))
  // Étiquettes
  place(top + left, dx: mm(b + t + 3), dy: mm(b + t + 3), note(d.labels.back))
  place(top + left, dx: mm(front-x + t + 3), dy: mm(b + t + 3), note(d.labels.front))
  place(top + left, dx: mm(spine-x), dy: mm(b + t + 3), box(width: mm(L.spine_mm), align(center, note(d.labels.spine))))
  place(horizon + left, dx: mm(b + t + 8), box(width: mm(L.trim_w_mm - 2 * t - 16), {
    set par(justify: false, leading: 0.7em)
    set align(center)
    note(d.summary)
    v(0.8em)
    note[#d.labels.legend.at(0) \ #d.labels.legend.at(1)]
  }))
}

#let render(d) = {
  let L = d.layout
  let b = L.bleed_mm
  let spine-x = b + L.trim_w_mm
  let front-x = spine-x + L.spine_mm
  let front-w = L.trim_w_mm + b
  let H = L.total_h_mm
  let ink = rgb(d.text_color)

  set document(title: d.title, author: d.author)
  set page(
    width: mm(L.total_w_mm),
    height: mm(H),
    margin: 0pt,
    fill: if d.template { white } else { rgb(d.back_color) },
  )
  set text(font: ("Libertinus Serif",), lang: d.lang, fill: ink, hyphenate: true)
  set par(justify: true, leading: 0.6em, spacing: 0.85em, first-line-indent: 0pt)

  if d.template {
    guides(d)
  } else {

  // Première de couverture : l'image, ou une couverture typographique.
  if d.front != none {
    place(top + left, dx: mm(front-x), image(d.front, width: mm(front-w), height: mm(H), fit: "cover"))
  } else {
    place(top + left, dx: mm(front-x), box(width: mm(front-w), height: mm(H), inset: (
      left: 12mm,
      right: mm(b + 12),
      top: mm(b + 34),
      bottom: mm(b + 22),
    ), {
      set par(justify: false)
      align(center, {
        text(size: 28pt, hyphenate: false, d.title)
        if d.subtitle != none {
          v(5mm)
          text(size: 14pt, style: "italic", d.subtitle)
        }
      })
      place(bottom + center, text(size: 14pt, tracking: 0.12em, smallcaps(d.author)))
    }))
  }

  // Bandeau « Gros caractères » : l'acheteur doit le voir sur la vignette.
  if d.mention != none {
    place(top + left, dx: mm(front-x), box(
      width: mm(front-w),
      height: mm(b + 13),
      fill: rgb(d.back_color),
      inset: (top: mm(b), right: mm(b)),
      align(center + horizon, text(size: 15pt, tracking: 0.14em, hyphenate: false, upper(d.mention))),
    ))
  }

  // Quatrième de couverture : le texte reste au-dessus de la zone du code-barres.
  let m = d.back_margin_mm
  let bc = d.barcode
  let text-h = L.trim_h_mm - 2 * m - bc.h_mm - bc.margin_mm
  place(top + left, dx: mm(b + m), dy: mm(b + m), back-text(d.back_text, mm(L.trim_w_mm - 2 * m), mm(text-h)))
  if d.publisher != none {
    place(bottom + left, dx: mm(b + m), dy: -mm(b + bc.margin_mm + 2), text(
      size: 8.5pt,
      tracking: 0.08em,
      smallcaps(d.publisher),
    ))
  }

  // Dos
  if d.spine.show {
    let length = mm(L.trim_h_mm - 2 * m)
    place(top + left, dx: mm(spine-x), box(width: mm(L.spine_mm), height: mm(H), align(
      center + horizon,
      rotate(d.spine.angle * 1deg, reflow: true, spine-text(d, length)),
    )))
  }
  }
}
