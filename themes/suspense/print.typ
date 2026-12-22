// Manuce — thème « Suspense » (impression).
//
// Texte en Spectral, titres en capitales étroites (Barlow Condensed), grand
// numéro et filet épais : direct et contemporain.

#import "/base.typ": book, chapter-heading, default-style, section-title

// Typst range Barlow Condensed dans la famille « Barlow », en chasse étroite.
#let condensed = (font: ("Barlow", "Libertinus Serif"), stretch: 75%, weight: "semibold")
#let sans(size, body, ..args) = text(..condensed, size: size, ..args, body)
#let bar = line(length: 3.2em, stroke: 2.4pt)

#let style = default-style + (
  font: ("Spectral", "Libertinus Serif"),
  leading: 0.6em,
  indent: 1.2em,
  lead: it => strong(it),
  drop-cap: it => {
    set text(..condensed)
    it
  },
  heading-show: it => {
    set par(justify: false, first-line-indent: 0pt, leading: 0.35em)
    align(left, sans(1.9em, tracking: 0.03em, hyphenate: false, upper(it.body)))
  },
  chapter-head: (ch, data) => {
    v(9%)
    if ch.number != none { sans(5em, str(ch.number)) }
    if ch.title != none or ch.number == none {
      v(1em)
      chapter-heading(ch)
    } else {
      // Chapitre sans titre : le numéro suffit, mais on garde un signet PDF.
      place(hide(section-title(ch, ch.label)))
    }
    if ch.subtitle != none {
      v(0.5em)
      emph(ch.subtitle)
    }
    v(0.7em)
    bar
    v(1.8em)
  },
  part-heading-show: it => {
    set par(justify: false, first-line-indent: 0pt, leading: 0.35em)
    align(left, sans(3.2em, tracking: 0.03em, hyphenate: false, upper(it.body)))
  },
  part-head: (ch, data) => {
    v(28%)
    if ch.label != none and ch.title != none {
      sans(1.3em, tracking: 0.12em, upper(ch.label))
      v(0.8em)
    }
    chapter-heading(ch)
    if ch.subtitle != none {
      v(0.6em)
      emph(ch.subtitle)
    }
    v(1em)
    bar
  },
  part-text: body => pad(right: 24%, align(left, body)),
  part-entry: it => block(above: 1.3em, below: 0.7em, strong(it)),
  subhead: body => block(above: 1.6em, below: 0.8em, sticky: true, sans(1.15em, tracking: 0.04em, upper(body))),
  running-head: (data, verso) => align(
    if verso { left } else { right },
    sans(0.82em, tracking: 0.12em, upper(if verso { data.meta.author } else { data.meta.title })),
  ),
  folio: (number, section-start, verso) => align(if verso { left } else { right }, sans(1em, number)),
  edition-align: left,
  title-page: data => {
    set par(justify: false, first-line-indent: 0pt, leading: 0.35em)
    v(18%)
    sans(3.8em, tracking: 0.02em, hyphenate: false, upper(data.meta.title))
    if data.meta.subtitle != none {
      v(0.8em)
      text(size: 1.2em, style: "italic", data.meta.subtitle)
    }
    v(1.4em)
    bar
    v(1.4em)
    sans(1.4em, tracking: 0.1em, upper(data.meta.author))
    if data.meta.publisher != none {
      place(bottom + left, sans(0.95em, tracking: 0.1em, upper(data.meta.publisher)))
    }
  },
)

#let render(data) = book(data, style)
