# Architecture

```
                 ┌──────────────────────── manuce-core ────────────────────────┐
 manuscrit.docx ─┤ import::docx ─┐                                            │
 manuscrit.odt ──┤ import::odt  ─┤                                            │
 manuscrit.md  ──┤ import::markdown ┴► structure ─► Book ──► export::prepare ─┬─► export::epub ─► .epub
                 │                               (.manuce)    (typographie,    │
                 │                                  │         numérotation,   └─► export::pdf ──► .pdf
                 │                                  │         marges, libellés)     (Typst embarqué)
                 │                                  └──────────────────────────► export::docx, odt
                 └────────────────────────────────────────────────────────────┘   (relecture)
                          ▲                      ▲
                     manuce-cli               app (Tauri)
```

## Principes

1. **Un seul moteur.** La ligne de commande et l'application appellent la même
   bibliothèque `manuce-core`. Tout ce qui touche au livre se teste sans
   interface graphique (`cargo test`).
2. **Le modèle est la source de vérité.** Un `Book` (voir `model.rs`) est
   enregistré tel quel en JSON. L'interface ne fait que le modifier.
3. **On sépare le contenu de la présentation.** Le `Book` ne contient aucune
   information de mise en page ; la typographie automatique, la numérotation
   des chapitres et les pages générées sont calculées à l'export
   (`export/prepare.rs`). Changer de thème ou de format ne touche jamais au
   texte.
4. **Hors ligne, local, sans compte.** Aucune dépendance réseau à l'exécution.

## Les modules de `manuce-core`

| Module | Rôle |
|---|---|
| `model` | Le livre : métadonnées, réglages, chapitres, blocs, fragments de texte. |
| `import::docx` | Lit le XML de Word : styles (avec héritage), titres, italique/gras/petites capitales, alignement, modifications suivies. |
| `import::odt` | Lit le XML de LibreOffice (OpenDocument), avec les mêmes règles que Word. |
| `import::markdown` | Lit le Markdown (CommonMark) et l'en-tête YAML. |
| `import::structure` | Commun à tous : nettoyage des espaces, détection des chapitres, des scènes et des pages spéciales. |
| `typography` | Guillemets, apostrophes, tirets, espaces insécables selon la langue. Travaille sur tout un paragraphe pour gérer les frontières d'italique. |
| `export::prepare` | Produit la structure « prête à composer » partagée par l'EPUB et le PDF. |
| `export::epub` | Écrit l'EPUB 3 (avec `toc.ncx` pour les vieilles liseuses), générique ou pour une boutique (`export_epub_for`) : `prepare_for` résout alors les liens boutiques. |
| `export::docx` | Écrit un `.docx` de relecture (styles Titre 1/2, Citation, vraies notes de bas de page, liens), conçu pour revenir : réimporté, il redonne les mêmes sections et les mêmes blocs (test `round_trip`). `adopt_as_manuscript` en fait le manuscrit du livre, pour que le réimport applique les corrections du correcteur. Le texte est exporté tel que tapé, sans typographie automatique. |
| `export::odt` | Le même document de relecture au format LibreOffice. `export::export_manuscript` choisit entre les deux selon l'extension. |
| `export::pdf` | Fournit à Typst un « monde » virtuel (thème, données JSON, polices) et compose le PDF. Ajuste la marge intérieure au nombre de pages. |
| `cover` | Couverture papier : dimensions selon l'imprimeur (dos calculé chez Amazon, donné par l'imprimeur ou estimé ailleurs ; fond perdu), composition de la couverture complète ou du gabarit par Typst (`themes/cover.typ`). |
| `fonts` | La police personnelle : retrouve l'italique et le gras à partir d'un seul fichier, la charge pour Typst et signale ce qui lui manque (style, caractères, droit d'intégration). |
| `images` | Lit la taille et le type des images JPEG et PNG, sans les décoder ; range les images du texte à côté du projet. |
| `check` | Contrôle avant publication : chaque problème indique sa gravité, sa section, son bloc et son passage (en unités UTF-16, comme l'éditeur), et éventuellement une correction automatique (`apply_fix`). |
| `i18n` | Langue des messages : `tr!("…")` traduit un texte écrit en français grâce à `i18n/<langue>.json`, catalogue partagé avec l'application (`app/src/i18n.ts`). |
| `versions` | Versions datées d'un livre : instantanés compressés (`.json.gz`) avec un index, éclaircis avec le temps (10 minutes, puis un par jour, puis un par semaine). L'application les range dans son dossier de données, sous l'identifiant du livre. |
| `reimport` | Intègre une nouvelle version du manuscrit : retrouve chaque section (titre et début de texte tels qu'importés), garde les réglages faits dans Manuce, refait les coupes et fusions, et produit un rapport avant d'appliquer. |
| `sample` | L'extrait gratuit : un `Book` réduit aux premiers chapitres, avec une page « À suivre » ; il s'exporte comme n'importe quel livre. Son identifiant est dérivé de celui du livre. |
| `box_set` | Le coffret : un `Book` qui réunit plusieurs tomes, chacun ouvert par une section `volume`, avec des identifiants et des liens boutique propres à chaque tome. |
| `large_print` | L'édition en gros caractères : un `Book` dérivé, avec sa taille, son format, son ISBN et son identifiant ; les thèmes l'espacent et l'alignent à gauche (`layout.large_print`). |
| `themes` | Le registre des thèmes et des polices embarquées (`themes/fonts`, licence OFL). |

## Le réimport

Le manuscrit reste la référence pour le **texte**, Manuce pour **tout le reste**.
Chaque section importée garde une `origin` : son titre et le début de son texte
tels qu'importés (pour la retrouver dans la nouvelle version), et une empreinte
du texte (pour savoir s'il a été corrigé dans Manuce). Au réimport :

1. les sections sont appariées dans l'ordre (plus longue sous-suite commune sur
   le titre ou le début du texte), puis, entre deux sections retrouvées, les
   sections restantes sont appariées par position ;
2. une section retrouvée garde son identifiant, son type, sa numérotation, son
   sous-titre et son titre s'il a été renommé dans Manuce ;
3. les fusions faites dans Manuce sont refaites (la section garde la liste des
   sections qu'elle a absorbées), les coupes aussi (la seconde partie garde le
   début de son premier paragraphe) ;
4. les sections créées dans Manuce (sans origine) sont replacées après leur
   voisine d'avant ;
5. le rapport liste les sections modifiées, nouvelles, retirées, et surtout les
   corrections faites dans Manuce qui vont être remplacées.

L'opération s'annule d'un ⌘Z dans l'application.

## La couverture

La couverture dépend de l'intérieur : son dos mesure le nombre de pages
multiplié par l'épaisseur d'une feuille. `cover::build` compose donc d'abord
l'intérieur (pour connaître le nombre de pages), puis passe à
`themes/cover.typ` les dimensions en millimètres, les textes et l'image.
Règles appliquées (celles d'Amazon KDP, les plus répandues en autoédition) :

- fond perdu de 3,2 mm (0,125 po) en haut, en bas et sur les bords extérieurs ;
- texte à au moins 3,2 mm des bords coupés et 1,6 mm des plis du dos ;
- pas de texte sur le dos sous 80 pages ;
- zone du code-barres de 50,8 × 30,5 mm en bas de la quatrième, côté dos,
  laissée vide (le revendeur y imprime le code-barres de l'ISBN) ;
- image de couverture à 300 ppp au moins.

Le dos se lit de haut en bas en anglais (convention anglo-saxonne), de bas en
haut dans les autres langues (convention française et européenne).

## Les lettrines

Typst ne fait pas couler le texte autour d'un objet. `dropcap-par`
(`themes/base.typ`) place donc la lettrine dans une grille, à côté des
premiers mots du paragraphe : autant qu'il en tient sur la hauteur de la
lettrine (trouvés par dichotomie avec `measure`), la dernière ligne justifiée ;
la suite du paragraphe vient en dessous, sans retrait. La lettre va du haut
des capitales de la première ligne à la ligne de base de la dernière. Dans
l'EPUB, c'est une lettre flottante (`span.dropcap`), comme le recommandent
Amazon et Apple.

## Les notes

Une note est un fragment `note` placé à l'endroit de son appel ; dans le texte
brut (recherche, contrôle, empreinte du réimport), elle compte pour un seul
caractère (`U+FFFC`), comme dans l'éditeur. Typst la compose avec
`footnote()` (numérotation reprise à chaque chapitre) ; l'EPUB place un appel
`epub:type="noteref"` et regroupe les notes en fin de section dans des
`aside epub:type="footnote"`, que Kindle, Apple Books et Kobo affichent en
fenêtre. Dans l'éditeur, la note est un nœud atomique dont le contenu se
modifie dans une bulle (d'après l'exemple « footnotes » de ProseMirror).

## Le contrôle avant publication

`check::check` relève trois niveaux de problèmes : **bloquant** (le livre
risque d'être refusé : ISBN faux, auteur manquant, texte provisoire oublié,
plus de 828 pages…), **à corriger** (mot répété, section vide, titre en double,
image trop peu définie…) et **à vérifier** (guillemets non appariés dans une
section, qui peuvent être normaux pour une citation sur plusieurs paragraphes,
manuscrit modifié depuis l'import…). Sans l'option `layout`, il ne compose pas
l'intérieur : c'est la version rapide lancée avant chaque export, qui ne
prévient que des problèmes bloquants. Au-delà de 25 problèmes du même genre,
la liste est résumée.

## Pourquoi Typst ?

Le PDF imprimé est la partie la plus difficile d'un outil de mise en page :
c'est là que Vellum se distingue. Typst apporte, sous forme de bibliothèque
Rust embarquable et sous licence Apache 2.0 :

- l'algorithme de justification de Knuth-Plass (celui de TeX) ;
- la césure dans des dizaines de langues ;
- la gestion des veuves et orphelines ;
- le débordement optique de la ponctuation dans les marges ;
- un langage de mise en page lisible, idéal pour écrire des thèmes ;
- une compilation rapide (quelques dixièmes de seconde pour un roman), ce qui
  permet l'aperçu en direct.

Les données du livre sont passées au thème en **JSON**. Le texte de l'auteur
n'est donc jamais interprété comme du code Typst : pas de problème
d'échappement, même avec des `#`, `*` ou `$` dans le texte.

## L'application

| Fichier | Rôle |
|---|---|
| `app/src/main.ts` | État, trois espaces, actions (sections, fichiers, aperçu). |
| `app/src/editor.ts` | Éditeur ProseMirror dont le schéma reproduit exactement les blocs du modèle : ce qu'on colle depuis Word est ramené à ce que le livre sait composer. |
| `app/src/origin.ts` | Empreinte et début de texte des sections, mis à jour lors des coupes et fusions. Doit rester identique à `reimport.rs` (valeur de référence testée des deux côtés). |
| `app/src/search.ts` | Rechercher / remplacer sur le modèle (toutes les sections, titres compris), avec repli des majuscules et des accents caractère pour caractère pour que les positions restent valables. |
| `app/src/history.ts` | Historique d'annulation unique. Les instantanés partagent les chapitres inchangés : on ne modifie jamais un chapitre sur place, on le remplace. Les frappes rapprochées dans un même champ forment une seule étape. |
| `app/src-tauri/src/lib.rs` | Commandes qui appellent `manuce-core` hors du fil de l'interface, menus natifs. |

Enregistrement : 1,5 seconde après la dernière modification (et quand la
fenêtre perd le focus), le projet est enregistré dans son fichier ; un
manuscrit importé qui n'a pas encore de fichier est enregistré dans une copie
de secours (dossier de données de l'application, `recuperation/`), proposée au
prochain lancement si Manuce s'est fermé sans qu'on l'enregistre. Chaque
enregistrement crée une version si la dernière a plus de 10 minutes.

L'interface a trois espaces, un par moment du travail (`showSpace`) :

- **Écrire** : la liste des chapitres (repliable) et le texte ;
- **Mettre en page** : l'intérieur (pages imprimées, gros caractères, écrans)
  ou la couverture, en grand, avec les réglages correspondants à côté
  (repliables). `data-for` dit pour quel aperçu un élément s'affiche ;
- **Publier** : la fiche du livre, le contrôle avant publication (un clic sur
  un problème y mène) et tous les exports.

Le texte et les pages sont reliés : pour l'aperçu, `base.typ` pose dans la page
un repère invisible par section et par bloc (`data.trace`), que `pdf::preview`
relève (`places`). L'aperçu s'ouvre donc à la page du paragraphe où se trouve le
curseur, et un clic sur une page ramène au paragraphe. Un test vérifie que ces
repères ne changent rien aux pages. Le livre composé est gardé en mémoire
(`PreviewCache`) : tourner les pages ne recompose rien.

## Pourquoi Tauri ?

Tauri produit une application native légère (quelques Mo, contre plus de
100 Mo pour Electron) sur macOS, Windows et Linux, avec une interface web.
Le moteur Rust est appelé directement, sans serveur.

## Les thèmes

Un thème imprimé est un fichier Typst qui importe `themes/base.typ` et
remplace quelques entrées du style par défaut :

```typst
#import "/base.typ": book, default-style

#let style = default-style + (
  leading: 0.66em,
  lead: it => text(weight: "semibold", it),
  heading-show: it => align(left, text(size: 1.5em, it.body)),
)

#let render(data) = book(data, style)
```

`base.typ` gère tout ce qui ne dépend pas du goût : chapitres sur une page de
droite, pages blanches sans en-tête (grâce à des repères posés au début et à
la fin de chaque section), numérotation qui repart à 1, signets PDF, table
des matières. Les entrées du style sont décrites dans `base.typ`.

Côté ebook, chaque thème ajoute une petite feuille CSS à `themes/base.css`.
La police n'est volontairement pas imposée : sur une liseuse, c'est le
lecteur qui choisit.

## Tests

```sh
cargo test                  # tests unitaires du moteur
```

Pour vérifier un EPUB : [EPUBCheck](https://www.w3.org/publishing/epubcheck/)
(`java -jar epubcheck.jar livre.epub`). L'EPUB de l'exemple passe sans
erreur ni avertissement.
