//! Couverture du livre imprimé : calcul des dimensions selon les règles de
//! l'imprimeur, couverture complète (quatrième, dos, première) et gabarit
//! avec les repères pour un graphiste.
//!
//! Amazon KDP publie l'épaisseur de ses papiers : le dos est exact. Les autres
//! la donnent livre par livre (calculateur, gabarit, devis) : l'auteur la
//! recopie dans son projet, et Manuce n'affiche en attendant qu'une estimation,
//! signalée comme telle. Un dos faux fait refuser ou mal plier la couverture.
//!
//! Règles d'Amazon (aide KDP « Create a Paperback Cover ») :
//! - dos = nombre de pages × épaisseur du papier (voir [`Paper::thickness_in`]) ;
//! - fond perdu de 0,125 po (3,2 mm) en haut, en bas et sur les bords extérieurs ;
//! - texte à au moins 0,125 po à l'intérieur de la coupe, et à 0,0625 po des
//!   plis du dos ;
//! - texte sur le dos seulement au-delà de 79 pages (on retient 80) ;
//! - zone du code-barres : 2 × 1,2 po, à 0,25 po du dos et de la coupe, en bas
//!   de la quatrième ; rien ne doit s'y trouver.

use serde::Serialize;

use crate::export::pdf::{compile_typst, pdf_bytes, print_report};
use crate::images::{ImageInfo, load_image};
use crate::large_print::mentions;
use crate::model::{Book, Paper, Printer, primary_language};
use crate::typography::{self, THIN_NBSP, TypoOptions};
use crate::{Error, tr};

const INCH_MM: f32 = 25.4;
/// Fond perdu d'Amazon KDP et d'IngramSpark.
pub const BLEED_MM: f32 = 0.125 * INCH_MM;
pub const TEXT_MARGIN_MM: f32 = 0.125 * INCH_MM;
pub const SPINE_MARGIN_MM: f32 = 0.0625 * INCH_MM;
/// Couverture elle-même, qui s'ajoute à l'épaisseur des feuilles (estimation).
const COVER_THICKNESS_MM: f32 = 0.3;
pub const BARCODE_W_MM: f32 = 2.0 * INCH_MM;
pub const BARCODE_H_MM: f32 = 1.2 * INCH_MM;
pub const BARCODE_MARGIN_MM: f32 = 0.25 * INCH_MM;
/// Résolution minimale exigée pour l'impression.
pub const MIN_DPI: f32 = 300.0;

/// Marge de mise en page du texte de quatrième (au-delà du minimum KDP).
const BACK_MARGIN_MM: f32 = 14.0;

const COVER_TYP: &str = include_str!("../../../themes/cover.typ");
const COVER_MAIN: &str = "#import \"/cover.typ\": render\n#render(json(\"/cover.json\"))\n";

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct CoverLayout {
    pub pages: usize,
    pub paper: Paper,
    pub trim_w_mm: f32,
    pub trim_h_mm: f32,
    pub bleed_mm: f32,
    pub spine_mm: f32,
    pub spine_source: SpineSource,
    pub total_w_mm: f32,
    pub total_h_mm: f32,
    /// L'imprimeur accepte du texte sur le dos.
    pub spine_text_allowed: bool,
}

/// D'où vient l'épaisseur du dos.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpineSource {
    /// Calculée ou donnée par l'imprimeur pour ce nombre de pages.
    Exact,
    /// Donnée par l'imprimeur pour un autre nombre de pages, puis ajustée.
    Adjusted,
    /// Estimée d'après le papier.
    Estimated,
}

/// Nombre de pages à partir duquel l'imprimeur accepte du texte sur le dos.
/// (Les autres n'ont pas de seuil commun : seule la largeur compte.)
pub fn spine_text_min_pages(printer: Printer) -> usize {
    match printer {
        Printer::Kdp => 80,
        Printer::IngramSpark => 48,
        Printer::Other => 0,
    }
}

/// Fond perdu demandé par l'imprimeur du livre.
pub fn bleed_mm(book: &Book) -> f32 {
    match book.cover.printer {
        Printer::Kdp | Printer::IngramSpark => BLEED_MM,
        Printer::Other => book.cover.stock.bleed_mm.clamp(0.0, 20.0),
    }
}

/// Distance entre le texte et la coupe.
fn text_margin_mm(printer: Printer) -> f32 {
    match printer {
        Printer::Kdp => TEXT_MARGIN_MM,
        // Par prudence : une coupe se décale facilement de deux ou trois millimètres.
        Printer::IngramSpark => 0.25 * INCH_MM,
        Printer::Other => 5.0,
    }
}

fn spine(book: &Book, pages: usize) -> (f32, SpineSource) {
    let cover = &book.cover;
    let by_paper = pages as f32 * cover.paper.thickness_in() * INCH_MM;
    if cover.printer == Printer::Kdp {
        return (by_paper, SpineSource::Exact);
    }
    match cover.spine.filter(|s| s.mm > 0.0 && s.mm.is_finite()) {
        Some(s) => match s.pages {
            Some(known) if known != pages && known > 0 => (s.mm * pages as f32 / known as f32, SpineSource::Adjusted),
            _ => (s.mm, SpineSource::Exact),
        },
        // Des papiers proches de ceux d'Amazon.
        None if cover.printer == Printer::IngramSpark => (by_paper, SpineSource::Estimated),
        None => {
            let leaves = pages.div_ceil(2) as f32;
            let sheets = leaves * cover.stock.gsm.max(0.0) * cover.stock.bulk.max(0.0) / 1000.0;
            (sheets + COVER_THICKNESS_MM, SpineSource::Estimated)
        }
    }
}

/// Avertissement si le dos n'est pas celui de l'imprimeur pour ce livre.
pub fn spine_warning(book: &Book, layout: &CoverLayout) -> Option<String> {
    let mm = fr(layout.spine_mm, 1);
    match layout.spine_source {
        SpineSource::Exact => None,
        SpineSource::Adjusted => Some(tr!(
            "Dos ajusté à {mm} mm : l'imprimeur avait donné {given} mm pour {known} pages, et le livre en fait {pages}. Demandez-lui la nouvelle épaisseur.",
            mm = mm,
            given = fr(book.cover.spine.map_or(0.0, |s| s.mm), 1),
            known = book.cover.spine.and_then(|s| s.pages).unwrap_or(0),
            pages = layout.pages
        )),
        SpineSource::Estimated => Some(tr!(
            "Dos estimé à {mm} mm. Avant d'imprimer, demandez à l'imprimeur l'épaisseur exacte pour {pages} pages et indiquez-la.",
            mm = mm,
            pages = layout.pages
        )),
    }
}

/// Dimensions de la couverture pour un intérieur de `pages` pages.
pub fn layout(book: &Book, pages: usize) -> CoverLayout {
    let (trim_w_mm, trim_h_mm) = book.settings.trim.size_mm();
    let paper = book.cover.paper;
    let (spine_mm, spine_source) = spine(book, pages);
    let bleed_mm = bleed_mm(book);
    CoverLayout {
        pages,
        paper,
        trim_w_mm,
        trim_h_mm,
        bleed_mm,
        spine_mm,
        spine_source,
        total_w_mm: 2.0 * bleed_mm + 2.0 * trim_w_mm + spine_mm,
        total_h_mm: 2.0 * bleed_mm + trim_h_mm,
        spine_text_allowed: pages >= spine_text_min_pages(book.cover.printer),
    }
}

/// Taille de la zone de première de couverture (fond perdu compris), en mm.
pub fn front_panel_mm(book: &Book) -> (f32, f32) {
    let (w, h) = book.settings.trim.size_mm();
    let bleed = bleed_mm(book);
    (w + bleed, h + 2.0 * bleed)
}

/// Résolution effective de l'image de couverture (elle couvre toute la première).
pub fn front_dpi(book: &Book, info: &ImageInfo) -> f32 {
    let (w, h) = front_panel_mm(book);
    (info.width as f32 / (w / INCH_MM)).min(info.height as f32 / (h / INCH_MM))
}

/// Pixels nécessaires pour la première de couverture à 300 ppp.
pub fn front_pixels_needed(book: &Book) -> (u32, u32) {
    let (w, h) = front_panel_mm(book);
    ((w / INCH_MM * MIN_DPI).ceil() as u32, (h / INCH_MM * MIN_DPI).ceil() as u32)
}

/// Écart relatif entre les proportions de l'image et celles de la première.
pub fn front_ratio_gap(book: &Book, info: &ImageInfo) -> f32 {
    let (w, h) = front_panel_mm(book);
    let panel = w / h;
    let image = info.width as f32 / info.height.max(1) as f32;
    (image - panel).abs() / panel
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverReport {
    pub layout: CoverLayout,
    /// Résolution de l'image de couverture, si elle existe.
    pub front_dpi: Option<f32>,
    pub warnings: Vec<String>,
    /// Résumé des dimensions, en clair.
    pub summary: String,
}

fn fr(x: f32, decimals: usize) -> String {
    crate::i18n::number(x, decimals)
}

/// Couleur du texte lisible sur un fond donné (`#rrggbb`).
fn ink_for(background: &str) -> &'static str {
    let hex = background.trim_start_matches('#');
    let channel = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f32 / 255.0;
    let luminance = 0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4);
    if luminance < 0.5 { "#ffffff" } else { "#1d1b16" }
}

fn valid_color(c: &str) -> String {
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    if ok { c.to_string() } else { "#1f2a3a".into() }
}

#[derive(Serialize)]
struct Spine {
    show: bool,
    size_pt: f32,
    angle: f32,
    author_first: bool,
}

#[derive(Serialize)]
struct Barcode {
    w_mm: f32,
    h_mm: f32,
    margin_mm: f32,
}

#[derive(Serialize)]
struct CoverData {
    layout: CoverLayout,
    template: bool,
    front: Option<String>,
    /// Bandeau de la première (« Gros caractères »).
    mention: Option<&'static str>,
    title: String,
    subtitle: Option<String>,
    author: String,
    publisher: Option<String>,
    back_text: Vec<String>,
    back_color: String,
    text_color: String,
    lang: String,
    spine: Spine,
    barcode: Barcode,
    text_margin_mm: f32,
    spine_margin_mm: f32,
    back_margin_mm: f32,
    summary: String,
    labels: GuideLabels,
}

/// Textes du gabarit, dans la langue de l'interface.
#[derive(Serialize)]
struct GuideLabels {
    back: String,
    front: String,
    spine: String,
    barcode: [String; 3],
    legend: [String; 2],
}

impl GuideLabels {
    fn new() -> GuideLabels {
        GuideLabels {
            back: tr!("QUATRIÈME DE COUVERTURE"),
            front: tr!("PREMIÈRE DE COUVERTURE"),
            spine: tr!("DOS"),
            barcode: [
                tr!("CODE-BARRES"),
                tr!("{w} × {h} mm", w = fr(BARCODE_W_MM, 1), h = fr(BARCODE_H_MM, 1)),
                tr!("(laisser vide)"),
            ],
            legend: [
                tr!("Rouge : fond perdu (sera coupé). Vert pointillé : zone sûre pour le texte."),
                tr!("Pointillé noir : plis du dos."),
            ],
        }
    }
}

/// Prépare les données et compose la couverture.
fn build(book: &Book, template: bool) -> Result<(typst_layout::PagedDocument, CoverReport), Error> {
    let pages = print_report(book)?.pages;
    let layout = layout(book, pages);
    let printer = book.cover.printer;
    let mut warnings: Vec<String> = spine_warning(book, &layout).into_iter().collect();
    let typo = TypoOptions::for_language(&book.metadata.language, &book.settings.typography, THIN_NBSP);
    let text = |s: &str| typography::apply_str(s.trim(), &typo);

    // Image de première de couverture.
    let mut files: Vec<(&str, Vec<u8>)> = Vec::new();
    let mut front = None;
    let mut dpi = None;
    if let Some(path) = book.cover.front_image.as_deref().filter(|p| !p.is_empty()) {
        match load_image(path) {
            Ok((data, info)) => {
                let d = front_dpi(book, &info);
                dpi = Some(d);
                if d < MIN_DPI {
                    let (w, h) = front_pixels_needed(book);
                    warnings.push(tr!(
                        "Image de couverture en {dpi} ppp : il en faut {min} pour l'impression ({w} × {h} pixels au minimum).",
                        dpi = d.round(),
                        min = MIN_DPI,
                        w = w,
                        h = h
                    ));
                }
                if front_ratio_gap(book, &info) > 0.03 {
                    warnings.push(tr!(
                        "L'image n'a pas les proportions de la première de couverture : elle sera recadrée."
                    ));
                }
                let name = if info.format.extension() == "png" { "/front.png" } else { "/front.jpg" };
                front = Some(name.to_string());
                files.push((name, data));
            }
            Err(e) => warnings.push(e.to_string()),
        }
    }

    // Dos : taille du texte selon la largeur disponible.
    let usable = layout.spine_mm - 2.0 * SPINE_MARGIN_MM;
    let size_pt = (usable * 72.0 / INCH_MM * 0.62).min(14.0);
    let mut spine_show = book.cover.spine_text && !template;
    if book.cover.spine_text && !layout.spine_text_allowed {
        warnings.push(tr!(
            "Le livre fait {pages} pages : {printer} n'imprime pas de texte sur le dos sous {min} pages.",
            pages = pages,
            printer = crate::i18n::translate(printer.name()),
            min = spine_text_min_pages(printer)
        ));
        spine_show = false;
    } else if spine_show && size_pt < 6.0 {
        warnings.push(tr!(
            "Le dos ne mesure que {mm} mm : trop étroit pour un texte lisible.",
            mm = fr(layout.spine_mm, 1)
        ));
        spine_show = false;
    }

    let m = &book.metadata;
    let back_source = book.cover.back_text.as_deref().filter(|t| !t.trim().is_empty()).or(m.description.as_deref());
    let back_text: Vec<String> =
        back_source.unwrap_or("").split('\n').map(str::trim).filter(|p| !p.is_empty()).map(text).collect();
    if back_text.is_empty() && !template {
        warnings.push(tr!("Pas de texte de quatrième de couverture (ni description du livre)."));
    }

    let lang = primary_language(&m.language);
    let back_color = valid_color(&book.cover.back_color);
    let summary = tr!(
        "Couverture complète : {w} × {h} mm ({wi} × {hi} po) · dos : {spine} mm · {pages} pages, papier {paper} · fond perdu : {bleed} mm",
        w = fr(layout.total_w_mm, 1),
        h = fr(layout.total_h_mm, 1),
        wi = fr(layout.total_w_mm / INCH_MM, 3),
        hi = fr(layout.total_h_mm / INCH_MM, 3),
        spine = fr(layout.spine_mm, 1),
        pages = pages,
        paper = if printer == Printer::Other {
            format!("{} g/m²", fr(book.cover.stock.gsm, 0))
        } else {
            crate::i18n::translate(layout.paper.label())
        },
        bleed = fr(layout.bleed_mm, 1)
    );
    let data = CoverData {
        layout,
        template,
        front,
        mention: book
            .large_print
            .as_ref()
            .filter(|edition| book.settings.large_print && edition.cover_mention)
            .map(|_| mentions(&m.language).0),
        title: text(&m.title),
        subtitle: m.subtitle.as_deref().filter(|s| !s.trim().is_empty()).map(text),
        author: m.author.trim().to_string(),
        publisher: m.publisher.as_deref().filter(|s| !s.trim().is_empty()).map(text),
        back_text,
        text_color: ink_for(&back_color).into(),
        back_color,
        // En anglais, le dos se lit de haut en bas ; ailleurs en Europe, de bas en haut.
        spine: Spine {
            show: spine_show,
            size_pt,
            angle: if lang == "en" { 90.0 } else { -90.0 },
            author_first: lang != "en",
        },
        lang,
        barcode: Barcode { w_mm: BARCODE_W_MM, h_mm: BARCODE_H_MM, margin_mm: BARCODE_MARGIN_MM },
        text_margin_mm: text_margin_mm(printer),
        spine_margin_mm: SPINE_MARGIN_MM,
        back_margin_mm: BACK_MARGIN_MM,
        summary: summary.clone(),
        labels: GuideLabels::new(),
    };
    files.push(("/cover.json", serde_json::to_vec(&data)?));
    let (document, typst_warnings) =
        compile_typst(&[("/main.typ", COVER_MAIN), ("/cover.typ", COVER_TYP)], files, &[])?;
    warnings.extend(typst_warnings);
    Ok((document, CoverReport { layout, front_dpi: dpi, warnings, summary }))
}

/// PDF de la couverture complète (ou du gabarit avec ses repères).
pub fn export_cover_pdf(book: &Book, template: bool) -> Result<(Vec<u8>, CoverReport), Error> {
    let (document, report) = build(book, template)?;
    Ok((pdf_bytes(&document, &book.metadata.identifier)?, report))
}

/// Aperçu de la couverture en SVG.
pub fn preview_cover_svg(book: &Book, template: bool) -> Result<(String, CoverReport), Error> {
    let (document, report) = build(book, template)?;
    let page = document.pages().first().ok_or_else(|| Error::Typst(tr!("couverture vide")))?;
    Ok((typst_svg::svg(page, &typst_svg::SvgOptions::default()), report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PrinterSpine, Stock, TrimSize};

    #[test]
    fn kdp_example_6x9_300_pages_cream() {
        // Exemple de l'aide KDP : 6 × 9 po, 300 pages crème → dos 0,75 po, 13 × 9,25 po.
        let mut book = Book::new("T", "A");
        book.settings.trim = TrimSize::In6x9;
        book.cover.paper = Paper::Cream;
        let l = layout(&book, 300);
        assert!((l.spine_mm - 19.05).abs() < 0.01);
        assert!((l.total_w_mm / INCH_MM - 13.0).abs() < 0.001);
        assert!((l.total_h_mm / INCH_MM - 9.25).abs() < 0.001);
        assert!(l.spine_text_allowed);
        assert!(!layout(&book, 79).spine_text_allowed);
    }

    #[test]
    fn other_printers() {
        let mut book = Book::new("T", "A");
        book.settings.trim = TrimSize::A5;
        book.cover.printer = Printer::Other;
        book.cover.stock = Stock { gsm: 90.0, bulk: 1.2, bleed_mm: 5.0 };
        // 50 feuilles × 90 g × 1,2 = 5,4 mm, plus la couverture.
        let l = layout(&book, 100);
        assert!((l.spine_mm - 5.7).abs() < 0.01);
        assert_eq!(l.spine_source, SpineSource::Estimated);
        assert!((l.total_h_mm - 220.0).abs() < 0.01 && (l.total_w_mm - 311.7).abs() < 0.01);
        assert!(spine_warning(&book, &l).is_some());

        // L'épaisseur de l'imprimeur l'emporte, tant que le livre ne change pas.
        book.cover.spine = Some(PrinterSpine { mm: 6.2, pages: Some(100) });
        let l = layout(&book, 100);
        assert_eq!((l.spine_mm, l.spine_source), (6.2, SpineSource::Exact));
        assert_eq!(spine_warning(&book, &l), None);
        let l = layout(&book, 200);
        assert_eq!((l.spine_mm, l.spine_source), (12.4, SpineSource::Adjusted));

        // Amazon calcule la sienne, et l'édition en gros caractères n'en hérite pas.
        assert_eq!(crate::large_print::large_print_book(&book).cover.spine, None);
        book.cover.printer = Printer::Kdp;
        assert!((layout(&book, 100).spine_mm - 6.35).abs() < 0.01);
        assert_eq!(layout(&book, 100).bleed_mm, BLEED_MM);

        book.cover.printer = Printer::IngramSpark;
        book.cover.spine = None;
        assert_eq!(layout(&book, 100).spine_source, SpineSource::Estimated);
        assert!(layout(&book, 48).spine_text_allowed && !layout(&book, 47).spine_text_allowed);
    }

    #[test]
    fn white_paper_spine() {
        let mut book = Book::new("T", "A");
        book.cover.paper = Paper::White;
        assert!((layout(&book, 300).spine_mm / INCH_MM - 0.6756).abs() < 0.001);
    }

    #[test]
    fn text_colour_follows_background() {
        assert_eq!(ink_for("#1f2a3a"), "#ffffff");
        assert_eq!(ink_for("#f4efe6"), "#1d1b16");
    }

    #[test]
    fn dpi_of_front_image() {
        let mut book = Book::new("T", "A");
        book.settings.trim = TrimSize::In6x9;
        let (w, h) = front_pixels_needed(&book);
        assert_eq!((w, h), (1838, 2775)); // 6,125 × 9,25 po à 300 ppp
        let info = ImageInfo { format: crate::images::ImageFormat::Jpeg, width: 919, height: 1388 };
        assert!((front_dpi(&book, &info) - 150.0).abs() < 0.5);
    }
}
