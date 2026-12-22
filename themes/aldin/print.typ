// Manuce — thème « Aldin » (impression).
//
// Hommage à Alde Manuce : Garamond (gravé d'après les romains de l'époque),
// titres en italique, fleuron au-dessus du numéro, en-têtes en italique.

#import "/base.typ": book, chapter-heading, default-style

#let fleuron = text(font: ("EB Garamond", "Libertinus Serif"), size: 1.5em, "\u{2767}")

#let style = default-style + (
  font: ("EB Garamond", "Libertinus Serif"),
  leading: 0.64em,
  indent: 1.3em,
  lead: it => text(tracking: 0.04em, smallcaps(it)),
  heading-show: it => {
    set par(justify: false, first-line-indent: 0pt)
    align(center, text(size: 2em, style: "italic", weight: "regular", hyphenate: false, it.body))
  },
  chapter-head: (ch, data) => {
    v(11%)
    align(center, fleuron)
    v(1em)
    if ch.label != none and ch.title != none {
      align(center, text(size: 1.05em, tracking: 0.12em, smallcaps(lower(ch.label))))
      v(0.7em)
    }
    chapter-heading(ch)
    if ch.subtitle != none {
      v(0.6em)
      align(center, text(tracking: 0.06em, smallcaps(ch.subtitle)))
    }
    v(2.4em)
  },
  part-heading-show: it => {
    set par(justify: false, first-line-indent: 0pt)
    align(center, text(size: 2.6em, style: "italic", weight: "regular", hyphenate: false, it.body))
  },
  part-head: (ch, data) => {
    v(28%)
    if ch.label != none and ch.title != none {
      align(center, text(size: 1.15em, tracking: 0.12em, smallcaps(lower(ch.label))))
      v(0.9em)
    }
    chapter-heading(ch)
    if ch.subtitle != none {
      v(0.7em)
      align(center, text(tracking: 0.06em, smallcaps(ch.subtitle)))
    }
    v(1.6em)
    align(center, fleuron)
  },
  running-head: (data, verso) => align(center, text(
    size: 0.92em,
    style: "italic",
    if verso { data.meta.author } else { data.meta.title },
  )),
  title-page: data => {
    set par(justify: false, first-line-indent: 0pt)
    v(17%)
    align(center, {
      text(size: 1.15em, tracking: 0.12em, smallcaps(data.meta.author))
      v(2.6em)
      text(size: 2.7em, style: "italic", hyphenate: false, data.meta.title)
      if data.meta.subtitle != none {
        v(0.7em)
        text(size: 1.15em, tracking: 0.06em, smallcaps(data.meta.subtitle))
      }
      v(2.4em)
      text(size: 1.3em, fleuron)
    })
    if data.meta.publisher != none {
      place(bottom + center, text(size: 0.95em, tracking: 0.08em, smallcaps(data.meta.publisher)))
    }
  },
)

#let render(data) = book(data, style)
