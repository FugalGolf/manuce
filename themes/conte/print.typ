// Manuce — thème « Conte » (impression).
//
// Alegreya, une police dessinée pour les longs textes, au rythme vivant.
// Le titre de chapitre est posé entre deux filets doubles.

#import "/base.typ": book, chapter-heading, default-style

#let rule(width) = align(center, block(width: width, {
  line(length: 100%, stroke: 0.9pt)
  v(-0.75em)
  line(length: 100%, stroke: 0.3pt)
}))

#let framed(body, width) = {
  rule(width)
  v(0.75em)
  body
  v(0.95em)
  rule(width)
}

#let style = default-style + (
  font: ("Alegreya", "Libertinus Serif"),
  leading: 0.6em,
  indent: 1.4em,
  heading-show: it => {
    set par(justify: false, first-line-indent: 0pt)
    align(center, text(size: 1.75em, weight: "bold", hyphenate: false, it.body))
  },
  chapter-head: (ch, data) => {
    v(12%)
    if ch.label != none and ch.title != none {
      align(center, text(size: 1.1em, style: "italic", ch.label))
      v(0.8em)
    }
    framed(chapter-heading(ch), 72%)
    if ch.subtitle != none {
      v(0.8em)
      align(center, emph(ch.subtitle))
    }
    v(2.2em)
  },
  part-heading-show: it => {
    set par(justify: false, first-line-indent: 0pt)
    align(center, text(size: 2.3em, weight: "bold", hyphenate: false, it.body))
  },
  part-head: (ch, data) => {
    v(28%)
    if ch.label != none and ch.title != none {
      align(center, text(size: 1.25em, style: "italic", ch.label))
      v(1em)
    }
    framed(chapter-heading(ch), 80%)
    if ch.subtitle != none {
      v(1em)
      align(center, emph(ch.subtitle))
    }
  },
  subhead: body => block(above: 1.6em, below: 0.9em, sticky: true, width: 100%, {
    set par(justify: false, first-line-indent: 0pt)
    align(center, strong(body))
  }),
  folio: (number, section-start, verso) => align(center, text(size: 0.9em)[– #number –]),
)

#let render(data) = book(data, style)
