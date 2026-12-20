// Manuce — thème « Classique » (impression).
//
// Titres centrés, numéro de chapitre en capitales espacées, premier mot en
// petites capitales, en-têtes courants centrés en petites capitales.
// Le style par défaut de base.typ est déjà classique : on n'ajuste que
// quelques détails.

#import "/base.typ": book, default-style

#let style = default-style + (
  font: ("Libertinus Serif",),
  leading: 0.62em,
  indent: 1.4em,
  lead: it => text(tracking: 0.03em, smallcaps(it)),
)

#let render(data) = book(data, style)
