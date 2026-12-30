# Feuille de route

Les priorités viennent de ce que les auteurs reprochent le plus à Vellum
(prix, Mac seulement, pas de travail à plusieurs, peu pratique pour corriger
le texte) et à Atticus (connexion obligatoire, bogues de l'éditeur, export
Word sans mise en forme, peu de contrôle sur les pages spéciales).

## 0.1 — fondations ✅

- [x] Import .docx et .md, détection des chapitres, scènes et pages spéciales
- [x] Typographie automatique (fr, en, de, es, it)
- [x] EPUB 3 valide (EPUBCheck), métadonnées d'accessibilité
- [x] PDF imprimable composé par Typst, marge intérieure ajustée au nombre de pages
- [x] 2 thèmes, 6 formats
- [x] Ligne de commande
- [x] Application : import, métadonnées, réglages, ordre des sections, aperçu imprimé et liseuse, export

## 0.2 — corriger sans quitter Manuce ✅

- [x] Éditeur de texte (italique, gras, petites capitales, intertitres, citations, centrage, changements de scène, collage depuis Word)
- [x] Couper un chapitre au curseur, fusionner deux sections sans perdre de texte, ajouter une section
- [x] Annuler / rétablir pour tout (texte, sections, réglages), menus natifs et raccourcis
- [x] Confirmation avant de fermer avec des modifications non enregistrées

## 0.2.x — prochaines petites étapes

- [x] Réimport d'un manuscrit modifié en gardant les réglages (coupes, fusions, titres renommés et sections ajoutées dans Manuce compris), avec résumé avant d'appliquer et bandeau quand le fichier a changé
- [x] Export .docx propre pour les correcteurs et éditeurs (notes de bas de page et liens compris), dont les corrections se réimportent
- [x] Rechercher / remplacer dans tout le livre
- [x] Enregistrement automatique, copie de secours et versions datées (revenir à l'état d'hier)

## 0.3 — ce qui fait la différence avec Vellum

- [x] Couverture : image de couverture dans l'EPUB, couverture papier complète et gabarit (dos calculé selon le nombre de pages et le papier, fond perdu, zone du code-barres)
- [x] Contrôle avant publication : ISBN, métadonnées, couverture, texte provisoire, mots répétés, ponctuation, sections, règles d'impression ; clic vers le passage, corrections en un clic
- [ ] Couverture : formats d'autres imprimeurs (IngramSpark, imprimeurs européens), couverture rigide
- [x] Lettrines (initiale sur 2 ou 3 lignes)
- [x] Ornements de scène au choix
- [x] Manuscrits LibreOffice (.odt) : import, réimport et export pour le correcteur
- [x] Images dans le texte (import Word et Markdown, légende, description, pleine page)
- [x] Liens propres à chaque revendeur (Amazon, Kobo, Apple…) dans un même projet, un EPUB par boutique
- [x] Notes de bas de page (import Word et Markdown, PDF en bas de page, EPUB en fenêtre)
- [ ] Option « notes en fin de chapitre / de livre » pour l'imprimé
- [x] Parties (« Première partie ») au-dessus des chapitres
- [x] Polices libres embarquées (EB Garamond, Alegreya, Spectral)
- [x] Police personnelle, à partir de son fichier
- [ ] Liste des polices installées sur l'ordinateur
- [x] Trois nouveaux thèmes : Aldin, Conte, Suspense
- [ ] Encore plus de thèmes (contributions bienvenues)

## 0.4 — confort et diffusion

- [x] Aperçu par appareil (Kindle, Kobo, téléphone, tablette)
- [x] Interface en trois espaces (Écrire, Mettre en page, Publier), panneaux repliables, pages reliées au texte (0.10)
- [ ] Vue d'ensemble de toutes les pages du livre
- [ ] Aperçu côte à côte : écran et imprimé
- [x] Extrait gratuit (premiers chapitres, avec une page « À suivre »)
- [x] Coffrets (plusieurs tomes dans un ebook)
- [x] Couvertures pour IngramSpark et les autres imprimeurs
- [ ] PDF en CMJN (PDF/X) pour les imprimeurs qui l'exigent
- [x] Gros caractères (édition « large print »)
- [x] Interface en anglais (catalogue partagé `i18n/*.json`)
- [ ] Autres langues d'interface (contributions bienvenues)
- [x] Installateurs pour macOS (Apple Silicon et Intel), Windows et Linux, construits automatiquement à chaque version (0.5)
- [x] Page de présentation (GitHub Pages) et premier lancement public (0.5)
- [ ] Installateurs signés et notarisés pour macOS et Windows, mises à jour automatiques
- [ ] Politique de sécurité (CSP) stricte pour la fenêtre de l'application

## Plus tard

- [ ] Collaboration (relecture à plusieurs via Git ou fichier partagé, sans serveur obligatoire)
- [ ] Mode Markdown « auteur » avec synchronisation de dossier (Obsidian, Scrivener)
- [ ] Livres illustrés et albums
