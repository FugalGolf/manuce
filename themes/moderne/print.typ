// Manuce — thème « Moderne » (impression).
//
// Grand numéro de chapitre, titres alignés à gauche, filet court sous le
// titre, en-têtes et numéros de page vers l'extérieur de la page.

#import "/base.typ": book, chapter-heading, default-style

#let style = default-style + (
  leading: 0.66em,
  indent: 1.2em,
  lead: it => text(weight: "semibold", it),
  heading-show: it => {
    set par(justify: false, first-line-indent: 0pt)
    align(left, text(size: 1.5em, weight: "regular", hyphenate: false, it.body))
  },
  chapter-head: (ch, data) => {
    v(10%)
    if ch.number != none {
      text(size: 3.6em, fill: luma(40%), str(ch.number))
      v(0.2em)
    }
    if ch.title != none {
      chapter-heading(ch)
    } else if ch.number == none {
      chapter-heading(ch)
    } else {
      // Chapitre sans titre : le numéro suffit, mais on garde un signet PDF.
      place(hide(heading(level: 1, outlined: ch.toc, bookmarked: ch.toc, ch.label)))
    }
    if ch.subtitle != none {
      v(0.4em)
      emph(ch.subtitle)
    }
    v(0.6em)
    line(length: 2.5em, stroke: 0.6pt + luma(40%))
    v(2em)
  },
  subhead: body => block(above: 1.6em, below: 0.8em, sticky: true, text(weight: "semibold", body)),
  running-head: (data, verso) => align(
    if verso { left } else { right },
    text(size: 0.72em, tracking: 0.14em, upper(if verso { data.meta.author } else { data.meta.title })),
  ),
  folio: (number, section-start, verso) => align(if verso { left } else { right }, text(size: 0.85em, number)),
)

#let render(data) = book(data, style)
