//! Le modèle de livre de Manuce.
//!
//! Un projet Manuce est un simple fichier JSON (extension `.manuce`) qui
//! contient ce modèle. Le format est volontairement lisible et documenté
//! (voir `docs/FORMAT.md`) : un auteur ne doit jamais être prisonnier de
//! l'outil.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Error;

/// Version du format de fichier `.manuce`.
pub const FORMAT_VERSION: u32 = 1;

fn is_false(b: &bool) -> bool {
    !*b
}

fn yes() -> bool {
    true
}

/// Un livre complet : métadonnées, réglages de mise en page et contenu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Book {
    pub format_version: u32,
    pub metadata: Metadata,
    #[serde(default)]
    pub settings: Settings,
    pub chapters: Vec<Chapter>,
    /// Couverture : image, papier, quatrième.
    #[serde(default)]
    pub cover: Cover,
    /// Le manuscrit importé, pour pouvoir le réimporter après modification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    /// Liens dont l'adresse dépend de la boutique (voir [`StoreLink`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub store_links: Vec<StoreLink>,
    /// Réglages de l'édition en gros caractères (voir [`crate::large_print`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_print: Option<LargePrint>,
    /// Coffret dont ce livre fait partie (voir [`crate::box_set`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_set: Option<BoxSet>,
}

/// Un coffret : plusieurs tomes dans un seul ebook.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BoxSet {
    pub title: String,
    /// Projets `.manuce` des tomes, dans l'ordre. Un chemin vide désigne le
    /// livre qui porte le coffret.
    pub volumes: Vec<String>,
    /// Couverture du coffret (JPEG ou PNG).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_image: Option<String>,
    /// ISBN propre au coffret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isbn: Option<String>,
    /// Montre la couverture de chaque tome sur sa page d'ouverture.
    pub show_covers: bool,
}

impl Default for BoxSet {
    fn default() -> Self {
        Self { title: String::new(), volumes: vec![String::new()], cover_image: None, isbn: None, show_covers: true }
    }
}

/// Édition en gros caractères : ce qui la distingue du livre courant.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LargePrint {
    /// Taille du texte, en points (16 au moins).
    pub font_size_pt: f32,
    pub trim: TrimSize,
    /// ISBN propre à cette édition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isbn: Option<String>,
    /// Bandeau « Gros caractères » en haut de la première de couverture.
    pub cover_mention: bool,
    /// Dos indiqué par l'imprimeur pour cette édition, plus épaisse.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spine: Option<PrinterSpine>,
}

impl LargePrint {
    /// Seuil des « gros caractères » pour Amazon KDP.
    pub const MIN_SIZE_PT: f32 = 16.0;
    pub const MAX_SIZE_PT: f32 = 24.0;
}

impl Default for LargePrint {
    fn default() -> Self {
        Self { font_size_pt: Self::MIN_SIZE_PT, trim: TrimSize::In6x9, isbn: None, cover_mention: true, spine: None }
    }
}

/// Revendeurs d'ebooks pour lesquels Manuce peut produire un EPUB dédié.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Store {
    Amazon,
    Apple,
    Kobo,
    Google,
    BarnesNoble,
}

impl Store {
    pub const ALL: [Store; 5] = [Store::Amazon, Store::Apple, Store::Kobo, Store::Google, Store::BarnesNoble];

    pub fn id(self) -> &'static str {
        match self {
            Store::Amazon => "amazon",
            Store::Apple => "apple",
            Store::Kobo => "kobo",
            Store::Google => "google",
            Store::BarnesNoble => "barnes_noble",
        }
    }

    pub fn from_id(id: &str) -> Option<Store> {
        Store::ALL.into_iter().find(|s| s.id() == id || s.id().replace('_', "-") == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Store::Amazon => crate::tr_noop!("Amazon Kindle"),
            Store::Apple => crate::tr_noop!("Apple Books"),
            Store::Kobo => crate::tr_noop!("Kobo"),
            Store::Google => crate::tr_noop!("Google Play Livres"),
            Store::BarnesNoble => crate::tr_noop!("Barnes & Noble"),
        }
    }
}

/// Un lien « boutique » : une adresse par revendeur (la page du livre suivant
/// chez Amazon, chez Kobo…), et une adresse par défaut pour les autres.
/// Le même projet produit ainsi un EPUB par boutique, chacun avec ses liens.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct StoreLink {
    pub id: String,
    /// Nom pour s'y retrouver (« Tome 2 »), jamais imprimé.
    pub name: String,
    /// Adresse pour les boutiques qui n'en ont pas de propre (site de
    /// l'auteur, page universelle…). Vide : pas de lien dans ces EPUB-là.
    #[serde(rename = "default")]
    pub default_url: String,
    pub urls: std::collections::BTreeMap<Store, String>,
}

impl StoreLink {
    /// L'adresse pour une boutique (`None` : EPUB générique).
    pub fn url_for(&self, store: Option<Store>) -> Option<&str> {
        store
            .and_then(|s| self.urls.get(&s))
            .map(String::as_str)
            .filter(|u| !u.trim().is_empty())
            .or_else(|| Some(self.default_url.as_str()).filter(|u| !u.trim().is_empty()))
    }
}

/// Cible d'un lien.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Link {
    /// Adresse web (`https://…`) ou `mailto:`.
    Url(String),
    /// Lien boutique, par son identifiant dans [`Book::store_links`].
    Store { store: String },
}

/// Couverture du livre.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Cover {
    /// Image de la première de couverture (JPEG ou PNG). Sert aussi pour l'ebook.
    pub front_image: Option<String>,
    /// Papier de l'impression : il détermine l'épaisseur du dos.
    pub paper: Paper,
    /// Couleur de fond du dos et de la quatrième (`#rrggbb`).
    pub back_color: String,
    /// Texte de quatrième de couverture (à défaut : la description du livre).
    pub back_text: Option<String>,
    /// Titre et auteur sur le dos (seulement à partir de 80 pages).
    pub spine_text: bool,
    #[serde(skip_serializing_if = "Printer::is_default")]
    pub printer: Printer,
    /// Épaisseur du dos indiquée par l'imprimeur (sauf Amazon, qui publie la sienne).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spine: Option<PrinterSpine>,
    /// Papier et fond perdu d'un autre imprimeur.
    #[serde(skip_serializing_if = "Stock::is_default")]
    pub stock: Stock,
}

impl Default for Cover {
    fn default() -> Self {
        Self {
            front_image: None,
            paper: Paper::Cream,
            back_color: "#1f2a3a".into(),
            back_text: None,
            spine_text: true,
            printer: Printer::Kdp,
            spine: None,
            stock: Stock::default(),
        }
    }
}

/// L'imprimeur du livre : ses règles décident des dimensions de la couverture.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Printer {
    #[default]
    Kdp,
    IngramSpark,
    /// Tout autre imprimeur, notamment européen.
    Other,
}

impl Printer {
    fn is_default(&self) -> bool {
        *self == Printer::Kdp
    }

    pub fn name(self) -> &'static str {
        match self {
            Printer::Kdp => "Amazon KDP",
            Printer::IngramSpark => "IngramSpark",
            Printer::Other => crate::tr_noop!("Autre imprimeur"),
        }
    }
}

/// Épaisseur du dos donnée par un imprimeur, et le nombre de pages auquel
/// elle correspond : elle n'est plus juste si le livre change.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct PrinterSpine {
    pub mm: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<usize>,
}

/// Papier d'un imprimeur qui ne publie pas ses épaisseurs.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Stock {
    /// Grammage, en g/m².
    pub gsm: f32,
    /// « Main » : épaisseur en microns d'un papier de 1 g/m² (1,3 environ
    /// pour un offset, 1,8 à 2 pour un bouffant).
    pub bulk: f32,
    pub bleed_mm: f32,
}

impl Stock {
    fn is_default(&self) -> bool {
        *self == Stock::default()
    }
}

impl Default for Stock {
    fn default() -> Self {
        Self { gsm: 80.0, bulk: 1.3, bleed_mm: 5.0 }
    }
}

/// Papiers proposés par Amazon KDP.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Paper {
    White,
    #[default]
    Cream,
    StandardColor,
    PremiumColor,
}

impl Paper {
    /// Épaisseur d'une page, en pouces (chiffres publiés par Amazon KDP).
    pub fn thickness_in(self) -> f32 {
        match self {
            Paper::White | Paper::StandardColor => 0.002252,
            Paper::Cream => 0.0025,
            Paper::PremiumColor => 0.002347,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Paper::White => crate::tr_noop!("blanc"),
            Paper::Cream => crate::tr_noop!("crème"),
            Paper::StandardColor => crate::tr_noop!("couleur standard"),
            Paper::PremiumColor => crate::tr_noop!("couleur premium"),
        }
    }
}

/// Le manuscrit d'origine d'un projet.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Source {
    /// Chemin du fichier .docx ou .md.
    pub path: String,
    /// Date de modification du fichier lors du dernier import (millisecondes depuis 1970).
    #[serde(default)]
    pub modified_ms: Option<i64>,
}

/// Ce qui permet de reconnaître une section importée dans une nouvelle
/// version du manuscrit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Signature {
    /// Titre tel qu'importé.
    #[serde(default)]
    pub title: Option<String>,
    /// Début du texte tel qu'importé (60 caractères).
    #[serde(default)]
    pub start: String,
}

/// Origine d'une section, tenue à jour par Manuce pour le réimport.
/// Une section créée dans Manuce (bouton +) n'a pas d'origine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Origin {
    pub signature: Signature,
    /// Empreinte du texte tel qu'importé : si le texte actuel diffère, il a
    /// été corrigé dans Manuce.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// Section obtenue en coupant une section importée.
    #[serde(default, skip_serializing_if = "is_false")]
    pub split: bool,
    /// Sections importées qui ont été fusionnées dans celle-ci.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub absorbed: Vec<Signature>,
}

/// Informations bibliographiques.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Metadata {
    pub title: String,
    pub subtitle: Option<String>,
    pub author: String,
    /// Code de langue BCP 47 : `fr`, `fr-CH`, `en`, `en-GB`, `de`…
    pub language: String,
    pub publisher: Option<String>,
    pub year: Option<i32>,
    pub isbn_ebook: Option<String>,
    pub isbn_print: Option<String>,
    pub description: Option<String>,
    /// Texte de copyright personnalisé (remplace le texte généré).
    pub copyright_notice: Option<String>,
    /// Identifiant unique et stable du livre (utilisé dans l'EPUB).
    pub identifier: String,
}

impl Default for Metadata {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: None,
            author: String::new(),
            language: "fr".into(),
            publisher: None,
            year: None,
            isbn_ebook: None,
            isbn_print: None,
            description: None,
            copyright_notice: None,
            identifier: format!("urn:uuid:{}", uuid::Uuid::new_v4()),
        }
    }
}

/// Réglages de mise en page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Identifiant du thème (voir [`crate::themes`]).
    pub theme: String,
    /// Police du texte (voir [`crate::themes::FONTS`]). `None` : celle du thème.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Police personnelle, utilisée quand `font` vaut [`crate::themes::CUSTOM_FONT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_font: Option<CustomFont>,
    /// Format du livre imprimé.
    pub trim: TrimSize,
    /// Taille du texte courant, en points.
    pub font_size_pt: f32,
    pub typography: TypographySettings,
    pub pages: GeneratedPages,
    /// Lettrine au début des chapitres.
    pub drop_cap: DropCap,
    /// Ornement des changements de scène.
    pub scene_break: SceneBreakStyle,
    /// Livre dérivé en gros caractères (jamais enregistré dans un projet).
    #[serde(skip)]
    pub large_print: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "classique".into(),
            font: None,
            custom_font: None,
            trim: TrimSize::default(),
            font_size_pt: 11.0,
            typography: TypographySettings::default(),
            pages: GeneratedPages::default(),
            drop_cap: DropCap::default(),
            scene_break: SceneBreakStyle::default(),
            large_print: false,
        }
    }
}

/// Police choisie par l'auteur sur son ordinateur (voir [`crate::fonts`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomFont {
    pub family: String,
    /// Fichiers de la police : normal, italique, gras… (chemins complets).
    pub files: Vec<String>,
}

/// Lettrine : grande initiale au début de chaque chapitre.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DropCap {
    #[default]
    None,
    TwoLines,
    ThreeLines,
}

impl DropCap {
    /// Hauteur de la lettrine, en lignes (0 : pas de lettrine).
    pub fn lines(self) -> u8 {
        match self {
            DropCap::None => 0,
            DropCap::TwoLines => 2,
            DropCap::ThreeLines => 3,
        }
    }
}

/// Ornement des changements de scène.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SceneBreakStyle {
    /// Celui du thème.
    #[default]
    Theme,
    Asterisks,
    Asterism,
    Fleuron,
    Dots,
    Diamond,
    /// Un filet court.
    Line,
    /// Une ligne blanche (peut passer inaperçue en bas de page).
    Blank,
}

impl SceneBreakStyle {
    /// Le texte de l'ornement, ou `None` pour le filet et la ligne blanche.
    /// (Glyphes présents dans Libertinus Serif et dans les polices des liseuses.)
    pub fn glyphs(self) -> Option<&'static str> {
        match self {
            SceneBreakStyle::Theme | SceneBreakStyle::Line | SceneBreakStyle::Blank => None,
            SceneBreakStyle::Asterisks => Some("*\u{2003}*\u{2003}*"),
            SceneBreakStyle::Asterism => Some("\u{2042}"),
            SceneBreakStyle::Fleuron => Some("\u{2767}"),
            SceneBreakStyle::Dots => Some("\u{2022}\u{2003}\u{2022}\u{2003}\u{2022}"),
            SceneBreakStyle::Diamond => Some("\u{25C6}"),
        }
    }
}

/// Formats d'impression courants (Amazon KDP, IngramSpark, imprimeurs européens).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TrimSize {
    #[serde(rename = "5x8")]
    In5x8,
    #[serde(rename = "5.25x8")]
    In525x8,
    #[default]
    #[serde(rename = "5.5x8.5")]
    In55x85,
    #[serde(rename = "6x9")]
    In6x9,
    /// 13 × 20 cm, le format « roman » le plus courant en francophonie.
    #[serde(rename = "13x20cm")]
    Cm13x20,
    #[serde(rename = "a5")]
    A5,
    /// Grand format, pour l'édition en gros caractères ou les livres illustrés.
    #[serde(rename = "7x10")]
    In7x10,
    /// Poche.
    #[serde(rename = "11x18cm")]
    Cm11x18,
    /// Roman, courant en Allemagne.
    #[serde(rename = "12x19cm")]
    Cm12x19,
    /// Grand format des imprimeurs européens.
    #[serde(rename = "16x24cm")]
    Cm16x24,
}

impl TrimSize {
    pub const ALL: [TrimSize; 10] = [
        TrimSize::In5x8,
        TrimSize::In525x8,
        TrimSize::In55x85,
        TrimSize::In6x9,
        TrimSize::Cm13x20,
        TrimSize::A5,
        TrimSize::In7x10,
        TrimSize::Cm11x18,
        TrimSize::Cm12x19,
        TrimSize::Cm16x24,
    ];

    /// Largeur et hauteur en millimètres.
    pub fn size_mm(self) -> (f32, f32) {
        const IN: f32 = 25.4;
        match self {
            TrimSize::In5x8 => (5.0 * IN, 8.0 * IN),
            TrimSize::In525x8 => (5.25 * IN, 8.0 * IN),
            TrimSize::In55x85 => (5.5 * IN, 8.5 * IN),
            TrimSize::In6x9 => (6.0 * IN, 9.0 * IN),
            TrimSize::Cm13x20 => (130.0, 200.0),
            TrimSize::A5 => (148.0, 210.0),
            TrimSize::In7x10 => (7.0 * IN, 10.0 * IN),
            TrimSize::Cm11x18 => (110.0, 180.0),
            TrimSize::Cm12x19 => (120.0, 190.0),
            TrimSize::Cm16x24 => (160.0, 240.0),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            TrimSize::In5x8 => "5x8",
            TrimSize::In525x8 => "5.25x8",
            TrimSize::In55x85 => "5.5x8.5",
            TrimSize::In6x9 => "6x9",
            TrimSize::Cm13x20 => "13x20cm",
            TrimSize::A5 => "a5",
            TrimSize::In7x10 => "7x10",
            TrimSize::Cm11x18 => "11x18cm",
            TrimSize::Cm12x19 => "12x19cm",
            TrimSize::Cm16x24 => "16x24cm",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TrimSize::In5x8 => crate::tr_noop!("5 × 8 po (12,7 × 20,3 cm)"),
            TrimSize::In525x8 => crate::tr_noop!("5,25 × 8 po (13,3 × 20,3 cm)"),
            TrimSize::In55x85 => crate::tr_noop!("5,5 × 8,5 po (14 × 21,6 cm)"),
            TrimSize::In6x9 => crate::tr_noop!("6 × 9 po (15,2 × 22,9 cm)"),
            TrimSize::Cm13x20 => crate::tr_noop!("13 × 20 cm"),
            TrimSize::A5 => crate::tr_noop!("A5 (14,8 × 21 cm)"),
            TrimSize::In7x10 => crate::tr_noop!("7 × 10 po (17,8 × 25,4 cm)"),
            TrimSize::Cm11x18 => crate::tr_noop!("11 × 18 cm (poche)"),
            TrimSize::Cm12x19 => crate::tr_noop!("12 × 19 cm"),
            TrimSize::Cm16x24 => crate::tr_noop!("16 × 24 cm"),
        }
    }

    pub fn from_id(id: &str) -> Option<TrimSize> {
        TrimSize::ALL.into_iter().find(|t| t.id() == id)
    }
}

/// Options de typographie automatique.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TypographySettings {
    /// Guillemets typographiques, apostrophes courbes, tirets et points de suspension.
    pub smart_quotes: bool,
    /// Espaces insécables de la typographie française (avant ; : ! ? et dans « »).
    /// `None` = automatique selon la langue du livre.
    pub french_spacing: Option<bool>,
}

impl Default for TypographySettings {
    fn default() -> Self {
        Self { smart_quotes: true, french_spacing: None }
    }
}

/// Pages générées automatiquement à partir des métadonnées.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GeneratedPages {
    pub title_page: bool,
    pub copyright_page: bool,
    /// Table des matières visible dans l'ebook.
    pub toc_ebook: bool,
    /// Table des matières dans le livre imprimé.
    pub toc_print: bool,
    /// Mention « Mise en page réalisée avec Manuce » sur la page de copyright.
    pub credit: bool,
}

impl Default for GeneratedPages {
    fn default() -> Self {
        Self { title_page: true, copyright_page: true, toc_ebook: true, toc_print: false, credit: true }
    }
}

/// Une section du livre : chapitre, dédicace, remerciements…
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Chapter {
    pub id: String,
    #[serde(default)]
    pub kind: ChapterKind,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    /// Les chapitres numérotés reçoivent « Chapitre N ». Un prologue ne l'est pas.
    #[serde(default = "yes")]
    pub numbered: bool,
    pub blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl Chapter {
    /// Section sans titre faite d'images seules : une carte, un frontispice.
    pub fn is_plate(&self) -> bool {
        self.title.as_deref().is_none_or(|t| t.trim().is_empty())
            && !(self.numbered && self.kind.can_be_numbered())
            && !self.blocks.is_empty()
            && self.blocks.iter().all(|b| matches!(b, Block::Image(_)))
    }
}

/// Rôle d'une section dans le livre. Le thème l'utilise pour choisir la mise en page.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChapterKind {
    #[default]
    Chapter,
    /// Page qui ouvre une partie du livre (« Première partie ») : les
    /// chapitres qui suivent lui appartiennent.
    Part,
    Dedication,
    Epigraph,
    Foreword,
    Preface,
    Afterword,
    Acknowledgments,
    AboutAuthor,
    AlsoBy,
    /// Page qui ouvre un tome dans un coffret (voir [`crate::box_set`]). Elle
    /// n'est pas proposée dans l'éditeur, ni dans [`ChapterKind::ALL`].
    Volume,
}

impl ChapterKind {
    pub const ALL: [ChapterKind; 10] = [
        ChapterKind::Chapter,
        ChapterKind::Part,
        ChapterKind::Dedication,
        ChapterKind::Epigraph,
        ChapterKind::Foreword,
        ChapterKind::Preface,
        ChapterKind::Afterword,
        ChapterKind::Acknowledgments,
        ChapterKind::AboutAuthor,
        ChapterKind::AlsoBy,
    ];

    /// Sections sans titre visible, centrées sur leur page.
    pub fn is_ornamental(self) -> bool {
        matches!(self, ChapterKind::Dedication | ChapterKind::Epigraph)
    }

    /// Sections qui peuvent recevoir un numéro (de chapitre ou de partie).
    pub fn can_be_numbered(self) -> bool {
        matches!(self, ChapterKind::Chapter | ChapterKind::Part | ChapterKind::Volume)
    }

    /// Sections de fin de livre : elles n'appartiennent pas à la dernière partie.
    pub fn closes_part(self) -> bool {
        matches!(
            self,
            ChapterKind::Afterword | ChapterKind::Acknowledgments | ChapterKind::AboutAuthor | ChapterKind::AlsoBy
        )
    }
}

/// Numéro de chaque section (`None` si elle n'est pas numérotée). Les parties
/// ont leur propre numérotation, et celle des chapitres se poursuit d'une
/// partie à l'autre. Dans un coffret, elles repartent à un à chaque tome.
pub fn section_numbers(chapters: &[Chapter]) -> Vec<Option<u32>> {
    let (mut chapter, mut part, mut volume) = (0, 0, 0);
    chapters
        .iter()
        .map(|ch| {
            if ch.kind == ChapterKind::Volume {
                (chapter, part) = (0, 0);
                volume += 1;
                return ch.numbered.then_some(volume);
            }
            if !(ch.numbered && ch.kind.can_be_numbered()) {
                return None;
            }
            let counter = if ch.kind == ChapterKind::Part { &mut part } else { &mut chapter };
            *counter += 1;
            Some(*counter)
        })
        .collect()
}

/// Un bloc de contenu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Paragraph {
        inlines: Vec<Inline>,
        #[serde(default, skip_serializing_if = "Align::is_default")]
        align: Align,
    },
    /// Intertitre à l'intérieur d'un chapitre (niveau 2 ou plus).
    Heading { level: u8, inlines: Vec<Inline> },
    /// Changement de scène (« * * * »).
    SceneBreak,
    /// Citation en retrait.
    Quote { inlines: Vec<Inline> },
    /// Image : illustration, carte, schéma…
    Image(Picture),
}

fn full_width() -> u8 {
    100
}

fn is_full_width(w: &u8) -> bool {
    *w == 100
}

/// Une image placée dans le texte.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Picture {
    /// Fichier JPEG ou PNG. Une image qui vient d'être importée est encore
    /// dans son document Word (`manuscrit.docx#word/media/image1.png`) ; elle
    /// est rangée à côté du projet à l'enregistrement (voir [`crate::images::gather`]).
    pub path: String,
    /// Description pour les lecteurs qui ne voient pas l'image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    /// Légende affichée sous l'image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// Largeur, en pourcentage de celle du texte (10 à 100).
    #[serde(default = "full_width", skip_serializing_if = "is_full_width")]
    pub width: u8,
    /// Occupe une page entière du livre imprimé (carte, planche).
    #[serde(default, skip_serializing_if = "is_false")]
    pub full_page: bool,
    /// Empreinte du fichier importé : le réimport reconnaît ainsi une image
    /// changée dans le manuscrit, même si elle garde le même nom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

impl Picture {
    pub fn new(path: impl Into<String>) -> Picture {
        Picture { path: path.into(), alt: None, caption: None, width: 100, full_page: false, digest: None }
    }
}

impl Block {
    pub fn paragraph(text: impl Into<String>) -> Block {
        Block::Paragraph { inlines: vec![Inline::text(text)], align: Align::Justify }
    }

    pub fn inlines(&self) -> Option<&[Inline]> {
        match self {
            Block::Paragraph { inlines, .. } | Block::Heading { inlines, .. } | Block::Quote { inlines } => {
                Some(inlines)
            }
            Block::SceneBreak | Block::Image(_) => None,
        }
    }

    pub fn inlines_mut(&mut self) -> Option<&mut Vec<Inline>> {
        match self {
            Block::Paragraph { inlines, .. } | Block::Heading { inlines, .. } | Block::Quote { inlines } => {
                Some(inlines)
            }
            Block::SceneBreak | Block::Image(_) => None,
        }
    }

    pub fn plain_text(&self) -> String {
        self.inlines().map(plain_text).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Justify,
    Left,
    Center,
    Right,
}

impl Align {
    fn is_default(&self) -> bool {
        *self == Align::Justify
    }
}

/// Un fragment de texte avec sa mise en forme.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Inline {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "is_false")]
        italic: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        bold: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        small_caps: bool,
        /// Indication de présentation générée à l'export (premier mot d'un
        /// chapitre). N'a pas besoin d'être enregistrée dans le projet.
        #[serde(default, skip_serializing_if = "is_false")]
        lead: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<Link>,
    },
    /// Retour à la ligne forcé, sans changer de paragraphe.
    Break,
    /// Note de bas de page, à l'endroit de son appel. Son texte peut avoir
    /// des italiques, des liens et des retours à la ligne (pas de note dans une note).
    Note { inlines: Vec<Inline> },
}

/// Caractère qui tient la place d'un appel de note dans le texte brut
/// (une position, comme dans l'éditeur).
pub const NOTE_MARK: char = '\u{FFFC}';

impl Inline {
    pub fn text(text: impl Into<String>) -> Inline {
        Inline::Text { text: text.into(), italic: false, bold: false, small_caps: false, lead: false, link: None }
    }

    pub fn italic(text: impl Into<String>) -> Inline {
        Inline::Text { text: text.into(), italic: true, bold: false, small_caps: false, lead: false, link: None }
    }

    pub fn styled(text: impl Into<String>, italic: bool, bold: bool, small_caps: bool) -> Inline {
        Inline::Text { text: text.into(), italic, bold, small_caps, lead: false, link: None }
    }

    fn same_style(&self, other: &Inline) -> bool {
        match (self, other) {
            (
                Inline::Text { italic: a, bold: b, small_caps: c, lead: d, link: l1, .. },
                Inline::Text { italic: e, bold: f, small_caps: g, lead: h, link: l2, .. },
            ) => a == e && b == f && c == g && d == h && l1 == l2,
            _ => false,
        }
    }
}

/// Dossier (absolu) d'un fichier de projet.
fn project_dir(project: &Path) -> Option<std::path::PathBuf> {
    std::path::absolute(project).ok()?.parent().map(Path::to_path_buf)
}

/// Chemin relatif (séparateurs « / ») d'un fichier situé dans `dir`.
fn relative_to(dir: &Path, path: &str) -> Option<String> {
    let rel = Path::new(path).strip_prefix(dir).ok()?;
    let parts: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Texte brut d'une suite de fragments.
pub fn plain_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => out.push_str(text),
            Inline::Break => out.push('\n'),
            Inline::Note { .. } => out.push(NOTE_MARK),
        }
    }
    out
}

/// Fusionne les fragments voisins de même style et retire les fragments vides.
pub fn normalize_inlines(inlines: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::with_capacity(inlines.len());
    for inline in inlines {
        if let Inline::Text { text, .. } = &inline
            && text.is_empty()
        {
            continue;
        }
        if let (Some(last), Inline::Text { text: next, .. }) = (out.last_mut(), &inline)
            && last.same_style(&inline)
            && let Inline::Text { text, .. } = last
        {
            text.push_str(next);
            continue;
        }
        out.push(inline);
    }
    out
}

impl Book {
    pub fn new(title: impl Into<String>, author: impl Into<String>) -> Book {
        Book {
            format_version: FORMAT_VERSION,
            metadata: Metadata { title: title.into(), author: author.into(), ..Metadata::default() },
            settings: Settings::default(),
            chapters: Vec::new(),
            cover: Cover::default(),
            source: None,
            store_links: Vec::new(),
            large_print: None,
            box_set: None,
        }
    }

    pub fn from_json(json: &str) -> Result<Book, Error> {
        let book: Book = serde_json::from_str(json)?;
        if book.format_version > FORMAT_VERSION {
            return Err(Error::Format(crate::tr!(
                "ce projet a été créé avec une version plus récente de Manuce (format {version})",
                version = book.format_version
            )));
        }
        Ok(book)
    }

    pub fn to_json(&self) -> Result<String, Error> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Les images placées dans le texte.
    pub fn pictures_mut(&mut self) -> impl Iterator<Item = &mut Picture> {
        self.chapters.iter_mut().flat_map(|c| c.blocks.iter_mut()).filter_map(|b| match b {
            Block::Image(p) => Some(p),
            _ => None,
        })
    }

    /// Ouvre un projet. Les chemins enregistrés relativement au projet
    /// (image de couverture, manuscrit) redeviennent absolus.
    pub fn load(path: impl AsRef<Path>) -> Result<Book, Error> {
        let path = path.as_ref();
        let mut book = Book::from_json(&std::fs::read_to_string(path)?)?;
        if let Some(dir) = project_dir(path) {
            // `has_root` plutôt que `is_absolute` : sous Windows, « /dossier » n'est pas
            // relatif au projet. Le chemin relatif est noté avec des « / » : on le
            // recompose avec le séparateur du système.
            let resolve = |p: &mut String| {
                if !p.is_empty() && !Path::new(p.as_str()).has_root() {
                    let mut full = dir.clone();
                    full.extend(p.split('/').filter(|s| !s.is_empty()));
                    *p = full.to_string_lossy().into_owned();
                }
            };
            if let Some(image) = book.cover.front_image.as_mut() {
                resolve(image);
            }
            if let Some(source) = book.source.as_mut() {
                resolve(&mut source.path);
            }
            if let Some(set) = book.box_set.as_mut() {
                set.volumes.iter_mut().chain(set.cover_image.as_mut()).for_each(resolve);
            }
            book.pictures_mut().for_each(|p| resolve(&mut p.path));
        }
        Ok(book)
    }

    /// Enregistre le projet. Les fichiers rangés dans le dossier du projet
    /// (ou un sous-dossier) y sont notés par un chemin relatif : on peut
    /// ainsi déplacer ou partager le dossier entier sans rien casser.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        let path = path.as_ref();
        let mut book = self.clone();
        if let Some(dir) = project_dir(path) {
            let relativize = |p: &mut String| {
                if let Some(rel) = relative_to(&dir, p) {
                    *p = rel;
                }
            };
            if let Some(image) = book.cover.front_image.as_mut() {
                relativize(image);
            }
            if let Some(source) = book.source.as_mut() {
                relativize(&mut source.path);
            }
            if let Some(set) = book.box_set.as_mut() {
                set.volumes.iter_mut().chain(set.cover_image.as_mut()).for_each(relativize);
            }
            book.pictures_mut().for_each(|p| relativize(&mut p.path));
        }
        std::fs::write(path, book.to_json()?)?;
        Ok(())
    }

    /// Nombre de mots du livre (approximation : séparation sur les espaces).
    pub fn word_count(&self) -> usize {
        self.chapters.iter().flat_map(|c| c.blocks.iter()).map(|b| b.plain_text().split_whitespace().count()).sum()
    }

    /// Renumérote les identifiants de chapitres (`ch-001`, `ch-002`…).
    pub fn renumber_ids(&mut self) {
        for (i, ch) in self.chapters.iter_mut().enumerate() {
            ch.id = format!("ch-{:03}", i + 1);
        }
    }

    /// Langue principale (`fr` pour `fr-CH`).
    pub fn primary_language(&self) -> String {
        primary_language(&self.metadata.language)
    }
}

pub fn primary_language(tag: &str) -> String {
    tag.split(['-', '_']).next().unwrap_or("fr").to_ascii_lowercase()
}

/// Région éventuelle d'un code de langue (`CH` pour `fr-CH`).
pub fn region(tag: &str) -> Option<String> {
    tag.split(['-', '_']).nth(1).filter(|r| r.len() == 2).map(|r| r.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let mut book = Book::new("Le Titre", "Une Autrice");
        book.chapters.push(Chapter {
            id: "ch-001".into(),
            kind: ChapterKind::Chapter,
            title: Some("Départ".into()),
            subtitle: None,
            numbered: true,
            blocks: vec![
                Block::paragraph("Bonjour."),
                Block::SceneBreak,
                Block::Paragraph { inlines: vec![Inline::italic("Fin")], align: Align::Center },
            ],
            origin: None,
        });
        let json = book.to_json().unwrap();
        assert!(json.contains("\"scene_break\""));
        assert_eq!(Book::from_json(&json).unwrap(), book);
    }

    #[test]
    fn normalize_merges_same_style() {
        let merged =
            normalize_inlines(vec![Inline::text("a"), Inline::text(""), Inline::text("b"), Inline::italic("c")]);
        assert_eq!(merged, vec![Inline::text("ab"), Inline::italic("c")]);
    }

    #[test]
    fn trim_ids_roundtrip() {
        for t in TrimSize::ALL {
            assert_eq!(TrimSize::from_id(t.id()), Some(t));
        }
    }

    #[test]
    fn files_next_to_the_project_are_saved_relative() {
        let dir = std::env::temp_dir().join(format!("manuce-rel-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("images")).unwrap();
        let project = dir.join("livre.manuce");
        let mut book = Book::new("T", "A");
        book.cover.front_image = Some(dir.join("images").join("couv.jpg").to_string_lossy().into_owned());
        book.source = Some(Source { path: "/ailleurs/manuscrit.docx".into(), modified_ms: None });
        book.save(&project).unwrap();
        let json = std::fs::read_to_string(&project).unwrap();
        assert!(json.contains("\"front_image\": \"images/couv.jpg\""), "{json}");
        assert!(json.contains("/ailleurs/manuscrit.docx"));
        let loaded = Book::load(&project).unwrap();
        assert_eq!(loaded.cover.front_image, book.cover.front_image);
        assert_eq!(loaded.source.unwrap().path, "/ailleurs/manuscrit.docx");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
