# Le format de projet `.manuce`

> Avant la version 0.5, le projet s'appelait Recto et ses fichiers `.recto`. Leur
> contenu est le même : Manuce les ouvre toujours.

Un projet Manuce est un fichier texte JSON (UTF-8). Il est fait pour être
lisible, modifiable à la main et versionnable avec Git. Manuce refuse
d'ouvrir un fichier d'une version de format plus récente que la sienne.

## Exemple

```json
{
  "format_version": 1,
  "metadata": {
    "title": "La Maison aux volets bleus",
    "subtitle": "Roman",
    "author": "Camille Martin",
    "language": "fr",
    "publisher": null,
    "year": 2026,
    "isbn_ebook": null,
    "isbn_print": "978-2-0000-0000-0",
    "description": null,
    "copyright_notice": null,
    "identifier": "urn:uuid:5b0d…"
  },
  "settings": {
    "theme": "classique",
    "trim": "5.5x8.5",
    "font_size_pt": 11.0,
    "typography": { "smart_quotes": true, "french_spacing": null },
    "pages": {
      "title_page": true,
      "copyright_page": true,
      "toc_ebook": true,
      "toc_print": false,
      "credit": true
    },
    "drop_cap": "three_lines",
    "scene_break": "fleuron"
  },
  "cover": {
    "front_image": "images/couverture.jpg",
    "paper": "cream",
    "back_color": "#1f2a3a",
    "back_text": null,
    "spine_text": true
  },
  "chapters": [
    {
      "id": "ch-001",
      "kind": "chapter",
      "title": "L'héritage",
      "subtitle": null,
      "numbered": true,
      "blocks": [
        { "type": "paragraph", "inlines": [
          { "type": "text", "text": "Il " },
          { "type": "text", "text": "pleuvait", "italic": true },
          { "type": "text", "text": "." }
        ] },
        { "type": "scene_break" },
        { "type": "paragraph", "align": "center", "inlines": [{ "type": "text", "text": "Fin" }] }
      ]
    }
  ]
}
```

## Métadonnées

| Champ | Description |
|---|---|
| `language` | Code BCP 47 : `fr`, `fr-CH`, `en`, `en-GB`, `de`… Il pilote la césure, les guillemets et les libellés (« Chapitre », « Table des matières »). |
| `copyright_notice` | Si renseigné, remplace la mention de copyright générée (une ligne par ligne de texte). |
| `identifier` | Identifiant unique et stable, généré à la création. Ne le changez pas d'une édition à l'autre de l'ebook. |

## Réglages

| Champ | Valeurs |
|---|---|
| `theme` | `classique`, `moderne`, `aldin`, `conte`, `suspense` |
| `font` | Police du texte imprimé : `libertinus`, `eb-garamond`, `alegreya`, `spectral`, ou `custom` (voir `custom_font`). Absent : celle du thème. |
| `custom_font` | Police personnelle : `family` (son nom) et `files` (chemins complets des fichiers normal, italique, gras…). Les fichiers ne sont pas copiés avec le projet. Les versions 0.10 et antérieures l'ignorent et prennent la police du thème. |
| `trim` | `5x8`, `5.25x8`, `5.5x8.5`, `6x9`, `13x20cm`, `a5`, `7x10`, `11x18cm`, `12x19cm`, `16x24cm` |
| `font_size_pt` | de 8 à 16 |
| `typography.smart_quotes` | guillemets et apostrophes courbes, tirets, points de suspension |
| `typography.french_spacing` | `null` (selon la langue), `true`, `false` |
| `drop_cap` | `none` (par défaut), `two_lines`, `three_lines`. Pas de lettrine si le chapitre commence par un guillemet, un tiret ou un paragraphe centré. |
| `scene_break` | `theme` (par défaut), `asterisks`, `asterism`, `fleuron`, `dots`, `diamond`, `line`, `blank` |

## Couverture (`cover`)

Facultative : un projet qui n'en a pas reçoit les valeurs par défaut.

| Champ | Description |
|---|---|
| `front_image` | Image de la première de couverture (JPEG ou PNG), ou `null` pour une couverture typographique. Sert aussi de couverture à l'EPUB. |
| `paper` | `white`, `cream` (par défaut), `standard_color` ou `premium_color`. L'épaisseur du dos en dépend (0,002252, 0,0025 ou 0,002347 pouce par page, valeurs d'Amazon KDP). |
| `back_color` | Couleur du dos et de la quatrième, `#rrggbb`. Le texte passe en clair ou en foncé selon le contraste. |
| `back_text` | Texte de la quatrième de couverture. Si `null`, Manuce reprend la description du livre. Un paragraphe par ligne. |
| `spine_text` | Titre et auteur sur le dos. Ignoré sous 80 pages chez Amazon, 48 chez IngramSpark. |
| `printer` | `kdp` (par défaut), `ingram_spark` ou `other`. |
| `spine` | Dos donné par l'imprimeur : `{ "mm": 14.2, "pages": 240 }`. Ignoré chez Amazon, qui publie l'épaisseur de ses papiers. Si le livre n'a plus ce nombre de pages, le dos est ajusté et signalé. Absent : estimation. |
| `stock` | Papier d'un autre imprimeur : `{ "gsm": 80, "bulk": 1.3, "bleed_mm": 5 }` (grammage, main, fond perdu). Dos estimé en mm = pages ÷ 2 × `gsm` × `bulk` ÷ 1000 + 0,3. |

## Édition en gros caractères (`large_print`, facultatif)

```json
"large_print": { "font_size_pt": 18, "trim": "6x9", "isbn": "978-…", "cover_mention": true }
```

Réglages de l'édition pour lecteurs malvoyants, dérivée du livre à l'export :
taille du texte (de 16 à 24 points), format (voir `trim`), ISBN propre à cette
édition, et bandeau « Gros caractères » sur la couverture, et `spine` si l'imprimeur
a donné le dos de cette édition. Tout le reste vient du livre.

## Coffret (`box_set`, facultatif)

```json
"box_set": { "title": "L'intégrale", "volumes": ["", "tome2.manuce"], "cover_image": "coffret.jpg", "isbn": "978-…", "show_covers": true }
```

Plusieurs tomes dans un seul EPUB. `volumes` liste les projets dans l'ordre ; un
chemin vide désigne le livre lui-même. Les tomes sont relus à chaque export, et
prennent le thème et les réglages de ce livre.

## Chemins de fichiers

`cover.front_image`, `source.path`, les fichiers de `box_set` et le `path` des images du texte sont enregistrés **relativement au
projet** quand le fichier se trouve dans le dossier du projet ou un de ses
sous-dossiers (séparateur `/`), et en chemin absolu sinon. Rangez l'image et
le manuscrit à côté du `.manuce` : vous pourrez déplacer ou partager le dossier
entier sans rien casser.

## Sections (`chapters`)

`kind` vaut `chapter`, `part`, `dedication`, `epigraph`, `foreword`, `preface`,
`afterword`, `acknowledgments`, `about_author` ou `also_by`.

- Seuls les `chapter` avec `numbered: true` reçoivent « Chapitre N ».
  Un prologue est un `chapter` avec `numbered: false`.
- Une `part` est la page qui ouvre une partie. Avec `numbered: true`, elle reçoit
  « Première partie », selon une numérotation à part ; celle des chapitres se
  poursuit d'une partie à l'autre. Les sections qui suivent lui appartiennent,
  jusqu'à la partie suivante ou aux pages de fin (`afterword`, `acknowledgments`,
  `about_author`, `also_by`). Ses `blocks`, facultatifs, sont centrés sous le titre.
- Les `dedication` et `epigraph` n'ont pas de titre visible. Placées en tête
  de livre, elles passent avant la table des matières.

## Blocs

| `type` | Champs |
|---|---|
| `paragraph` | `inlines`, `align` facultatif (`justify` par défaut, `left`, `center`, `right`) |
| `heading` | `level` (2 et plus : intertitre dans un chapitre), `inlines` |
| `scene_break` | — |
| `quote` | `inlines` |
| `image` | `path`, et facultativement `alt`, `caption`, `width`, `full_page`, `digest` (voir ci-dessous) |

Une image (`image`, JPEG ou PNG) est un bloc à part entière, centré :

- `alt` : description lue aux lecteurs aveugles ; `caption` : légende, en texte simple ;
- `width` : largeur en % de celle du texte, de 10 à 100 (100 si le champ est
  absent). Une image trop haute pour la page est réduite ;
- `full_page` : dans le livre imprimé, l'image occupe seule la prochaine page
  libre, sans en-tête ni numéro ;
- `digest` : empreinte de l'image dans le manuscrit, qui permet au réimport de
  la reconnaître. Absente si l'image a été ajoutée ou remplacée dans Manuce.

À l'enregistrement, les images prises dans un document Word ou LibreOffice ou ailleurs sur
l'ordinateur sont copiées dans un dossier `<projet>-images`, à côté du projet.
Tant que le projet n'est pas enregistré, `path` peut désigner une image restée
dans le document : `manuscrit.docx#word/media/image1.png`,
`manuscrit.odt#Pictures/image1.png`.

Les versions 0.6 et antérieures de Manuce ne savent pas ouvrir un projet qui
contient une image dans le texte.

## Fragments (`inlines`)

| `type` | Champs |
|---|---|
| `text` | `text`, et facultativement `italic`, `bold`, `small_caps` (booléens) et `link` |
| `break` | retour à la ligne sans changer de paragraphe |
| `note` | note de bas de page, à l'endroit de son appel : `inlines` (texte de la note, sans note imbriquée) |

`link` vaut une adresse (`"https://…"`, `"mailto:…"`) ou un lien boutique
(`{ "store": "sl-ab12cd" }`), défini au niveau du livre :

```json
"store_links": [
  {
    "id": "sl-ab12cd",
    "name": "Tome 2",
    "default": "https://auteur.fr/tome-2",
    "urls": { "amazon": "https://www.amazon.fr/dp/…", "kobo": "https://www.kobo.com/…" }
  }
]
```

Boutiques : `amazon`, `apple`, `kobo`, `google`, `barnes_noble`. L'EPUB d'une
boutique prend son adresse, ou `default` ; sans adresse, le texte n'est pas
cliquable. Le livre imprimé n'a jamais de liens.

Le texte est enregistré **tel que tapé** : la typographie automatique est
appliquée à l'export. Vous pouvez donc la désactiver ou changer de langue à
tout moment.

## Réimport : `source` et `origin`

Ces champs sont gérés par Manuce ; inutile de les modifier à la main.

- `source` (au niveau du livre) : `path`, le chemin du manuscrit importé, et
  `modified_ms`, sa date de modification lors du dernier import (voir
  « Chemins de fichiers » ci-dessus). Si le manuscrit est introuvable, Manuce
  vous demandera où il se trouve.
- `origin` (sur chaque section importée) :
  - `signature` : `title` et `start` (60 premiers caractères du texte) tels
    qu'importés, pour retrouver la section dans une nouvelle version ;
  - `fingerprint` : empreinte du texte importé, pour détecter les corrections
    faites dans Manuce ;
  - `split` : `true` si la section vient d'une coupe faite dans Manuce ;
  - `absorbed` : signatures des sections fusionnées dans celle-ci.

Une section sans `origin` a été créée dans Manuce : un réimport la conserve.

## Données transmises aux thèmes

À l'export, `manuce-core` produit une structure dérivée (`RenderData`, voir
`export/prepare.rs`) que reçoivent les thèmes Typst : `meta`, `labels`,
`layout` (dimensions en millimètres), `pages`, `lead` (dédicaces en tête),
`chapters` (avec `label`, `number`, `toc`, `first_body`, `in_part`), `scene_break`, `font` et `has_parts`. Les
images y portent un nom interne (`images/img-001.jpg`).
Le premier mot de chaque chapitre y est isolé dans un fragment marqué
`lead: true`, que le thème peut composer en petites capitales.
