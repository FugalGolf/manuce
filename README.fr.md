<p align="center">
  <img src="app/src-tauri/icons/icon.png" width="112" alt="">
</p>

<h1 align="center">Manuce</h1>

<p align="center">
  <strong>Mise en page de livres, libre et gratuite.</strong><br>
  Un manuscrit Word, LibreOffice ou Markdown devient un ebook EPUB et un PDF prêt pour l'impression.<br>
  macOS, Windows et Linux. Sans compte, sans abonnement, sans connexion.
</p>

<p align="center">
  <a href="../../releases/latest"><strong>Télécharger</strong></a> ·
  <a href="README.md">English</a> ·
  <a href="ROADMAP.md">Feuille de route</a> ·
  <a href="CONTRIBUTING.md">Contribuer</a>
</p>

<p align="center">
  <img src="docs/images/editor-fr.png" alt="Manuce, Écrire : les chapitres à gauche, le texte au centre" width="860">
  <img src="docs/images/layout-fr.png" alt="Manuce, Mettre en page : une double page du livre imprimé, avec les réglages à droite" width="860">
</p>

Manuce est une alternative open source à **Vellum** (199,99 à 249,99 $, Mac
seulement) et **Atticus** (147 $). L'outil se concentre sur ce dont un auteur
autoédité a besoin pour publier sur Amazon KDP, Apple Books, Kobo ou chez un
imprimeur : un import propre du manuscrit, une typographie soignée, des
fichiers acceptés par les boutiques et une couverture papier au bon dos. Vos
fichiers restent sur votre ordinateur.

> Manuce produit déjà des livres complets, mais il est jeune :
> [signalez tout ce qui ne va pas](../../issues). Les nouveautés de chaque version
> sont dans le [journal des versions](CHANGELOG.md) (en anglais).

## Ce que fait Manuce

Trois espaces, un par moment du travail : **Écrire** (les chapitres et le texte),
**Mettre en page** (les pages, les écrans et la couverture, avec leurs réglages)
et **Publier** (la fiche du livre, le contrôle et tous les exports).

**Importer et corriger**
- Importe un `.docx`, un `.odt` ou un `.md` et devine la structure : parties, chapitres
  (styles de titre, ou lignes « Chapitre 3 »), changements de scène, dédicace,
  prologue, remerciements, « À propos de l'auteur », « Du même auteur ».
  Italique, gras, petites capitales, centrage, citations, liens et notes de bas
  de page sont conservés.
- Corrige le texte dans l'application, coupe ou fusionne des chapitres,
  recherche et remplace dans tout le livre. Tout s'annule.
- **Réimporte** le manuscrit modifié sans rien perdre de ce qui a été
  réglé dans Manuce (thème, types de sections, titres renommés, coupes et
  fusions).

**Typographie et mise en page**
- Typographie automatique : guillemets « » avec espaces fines insécables,
  apostrophes courbes, tirets cadratins, points de suspension, espaces avant
  `; : ! ?`. Règles anglaises, allemandes, espagnoles et italiennes aussi.
- PDF imprimable composé par [Typst](https://typst.app) : justification et
  césure de qualité, veuves et orphelines évitées, chapitres sur une page de
  droite, en-têtes courants, marge intérieure ajustée au nombre de pages
  (règles KDP).
- Lettrines sur 2 ou 3 lignes et ornement de changement de scène au choix
  (* * *, ⁂, ❧, • • •, ◆, filet ou ligne blanche).
- Dix formats (5 × 8, 5,25 × 8, 5,5 × 8,5, 6 × 9 et 7 × 10 po ; 11 × 18,
  12 × 19, 13 × 20 et 16 × 24 cm ; A5) et cinq thèmes, avec quatre polices
  de texte (Libertinus, EB Garamond, Alegreya, Spectral) ou **votre propre police** (`.ttf`, `.otf`).
- **Parties** (« Première partie ») avec leur propre page, et leurs chapitres
  placés sous elles dans la table des matières.
- **Pages reliées au texte** : la mise en page s'ouvre là où vous écriviez, et un
  clic sur un paragraphe imprimé vous y ramène.
- **Aperçu par appareil** : chaque section comme sur un Kindle, un Kobo, un
  téléphone ou une tablette.

**Publier**
- EPUB 3 validé par EPUBCheck, avec table des matières, métadonnées
  d'accessibilité et compatibilité Kindle ; les notes s'ouvrent en fenêtre.
- **Images dans le texte** : cartes, dessins et photos, importés de Word ou ajoutés
  dans l'application, avec légende, description, largeur au choix ou pleine page.
- **Liens boutiques** : un même lien « Lisez le tome 2 » pointe vers Amazon
  dans l'EPUB pour Kindle, vers Kobo dans l'EPUB pour Kobo… un EPUB par
  boutique en un seul export.
- **Édition en gros caractères** : le même texte en 16 points ou plus, avec son
  format, son ISBN et sa couverture, à publier comme un livre à part.
- **Coffrets** : plusieurs tomes d'une série dans un seul ebook.
- **Extrait gratuit** : les premiers chapitres en EPUB ou en PDF, avec un lien
  vers le livre complet, pour votre site ou votre lettre d'information.
- **Couverture papier** : dos calculé selon le nombre de pages et le papier,
  fond perdu, zone du code-barres libre ; PDF complet pour KDP, IngramSpark
  ou un autre imprimeur, ou gabarit pour un graphiste.
- **Contrôle avant publication** : ISBN faux, métadonnées manquantes, texte
  provisoire (TODO, lorem ipsum), mots répétés, guillemets non refermés,
  sections vides, définition de la couverture, nombre de pages… Un clic mène au
  passage, et certaines erreurs se corrigent en un clic.
- **Export pour Word ou LibreOffice** à envoyer à un correcteur, avec de vraies notes de bas
  de page, puis réimport de ses corrections (modifications suivies comprises)
  en gardant la mise en page.

**L'esprit tranquille**
- Enregistrement automatique, copie de secours et versions datées (revenir à
  l'état d'hier).
- Un format de projet ouvert (`.manuce`, du JSON documenté) : vous n'êtes
  jamais prisonnier de l'outil.
- Interface en français et en anglais.

<p align="center">
  <img src="docs/images/themes-fr.png" alt="Le même chapitre dans les cinq thèmes : Classique, Moderne, Aldin, Conte et Suspense" width="860">
</p>

<p align="center">
  <img src="docs/images/print-fr.png" alt="Double page du PDF imprimé, avec lettrine et ornement de scène" width="420">
  <img src="docs/images/cover-fr.png" alt="Couverture papier avec quatrième, dos et première" width="420">
</p>

## Installer

Téléchargez l'installateur de votre système dans la
[dernière version](../../releases/latest) :

- **macOS** : `.dmg` (Apple Silicon ou Intel). Manuce n'est pas encore
  notarisé par Apple : au premier lancement, ouvrez-le, puis allez dans
  *Réglages Système › Confidentialité et sécurité* et cliquez sur *Ouvrir
  quand même*.
- **Windows** : `.exe` ou `.msi`. Si SmartScreen prévient d'un éditeur
  inconnu : *Informations complémentaires › Exécuter quand même*.
- **Linux** : `.AppImage`, `.deb` ou `.rpm`.

La ligne de commande `manuce` est dans la même version.

## Ligne de commande

```sh
manuce build manuscrit.docx                    # → manuscrit.epub et manuscrit.pdf
manuce import manuscrit.docx                   # crée manuscrit.manuce (projet modifiable)
manuce info livre.manuce                       # structure détectée, nombre de mots
manuce build livre.manuce --pdf --theme moderne --format 6x9
manuce build livre.manuce --epub --boutique toutes   # un EPUB par boutique
manuce extrait livre.manuce --chapitres 3 --lien https://…   # extrait gratuit
manuce gros-caracteres livre.manuce --couverture   # gros caractères
manuce coffret tome1.manuce tome2.manuce --titre "L'intégrale"   # coffret
manuce couverture livre.manuce --image couverture.jpg --papier creme
manuce couverture livre.manuce --gabarit       # gabarit pour un graphiste
manuce verifier livre.manuce                   # contrôle avant publication
manuce word livre.manuce --reference           # .docx (ou .odt avec -o) pour le correcteur
manuce reimport livre.manuce --simulation      # ce que changerait le manuscrit modifié
manuce apercu livre.manuce --pages 6           # quelques pages en SVG
```

## Compiler soi-même

Il faut [Rust](https://rustup.rs) 1.92 ou plus récent et
[Node.js](https://nodejs.org) 20 ou plus récent ; sous macOS, les outils en
ligne de commande Xcode (`xcode-select --install`) ; sous Linux, les
[prérequis Tauri](https://v2.tauri.app/start/prerequisites/) (WebKitGTK).

```sh
cargo build --release          # moteur et ligne de commande → target/release/manuce
npm install                    # dépendances de l'application
npm run tauri dev              # lance l'application en mode développement
npm run tauri build            # produit l'installateur de votre système
```

La première compilation prend plusieurs minutes (Typst est un gros moteur).

Raccourcis : ⌘1 / ⌘2 / ⌘3 écrire, mettre en page, publier, ⌘+ / ⌘− taille du
texte, ⇧⌘L panneau latéral, ⌘O ouvrir, ⌘S enregistrer, ⇧⌘S enregistrer sous, ⌘Z / ⇧⌘Z annuler
et rétablir, ⌘I italique, ⌘B gras, ⌘K lien, Maj+Entrée retour à la ligne, ⌘R
réimporter le manuscrit, ⌥⌘R réimporter depuis un autre fichier, ⌘E exporter
l'EPUB, ⇧⌘E exporter le PDF, ⌘F rechercher, ⌥⌘F remplacer, ⌘G / ⇧⌘G occurrence
suivante / précédente, ⇧⌘K vérifier avant publication (Ctrl au lieu de ⌘ sous
Windows et Linux).

```
crates/manuce-core   le moteur : import, typographie, EPUB, PDF, couverture, contrôle
crates/manuce-cli    la commande `manuce`
app/                 l'application de bureau (Tauri 2 + TypeScript + ProseMirror)
themes/              les thèmes : impression (Typst) et ebook (CSS)
i18n/                les traductions de l'interface
exemples/            des manuscrits d'exemple
docs/                architecture et format de fichier
```

Pour comprendre le fonctionnement : [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
Pour le format des projets : [docs/FORMAT.md](docs/FORMAT.md).

## Contribuer

Toute aide est bienvenue, en particulier les **thèmes** (un thème, c'est un
fichier Typst et une feuille CSS), les **manuscrits qui s'importent mal**
(envoyez un exemple anonymisé), les **traductions** et les essais sous Windows
et Linux. Voir [CONTRIBUTING.md](CONTRIBUTING.md).

## Pourquoi « Manuce » ?

Alde Manuce était un imprimeur vénitien du XVIᵉ siècle. Il a fait graver le
premier caractère italique et imprimé des livres de petit format, bon marché,
que l'on pouvait emporter partout : l'ancêtre du livre de poche. Rendre les
beaux livres moins chers, c'est l'idée de ce projet.

## Licence

[GPL-3.0-or-later](LICENSE). Manuce restera libre : toute version modifiée et
distribuée doit l'être aussi. Les livres que vous faites avec sont à vous,
sous la licence de votre choix.
