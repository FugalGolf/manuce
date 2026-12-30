//! Export PDF pour l'impression, avec le moteur de composition Typst.
//!
//! Typst est embarqué comme bibliothèque : aucun outil externe n'est
//! nécessaire. Il apporte une justification de qualité (algorithme de
//! Knuth-Plass), la césure dans des dizaines de langues, la gestion des
//! veuves et orphelines et le débordement optique de la ponctuation.
//!
//! Les données du livre sont transmises au thème sous forme de JSON, ce qui
//! évite tout problème d'échappement : le texte de l'auteur n'est jamais
//! interprété comme du code.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use chrono::Datelike;
use serde::Serialize;
use typst::diag::{FileError, FileResult, SourceDiagnostic, Warned};
use typst::foundations::{Bytes, Datetime, Duration, Label, Selector, Smart, Value};
use typst::introspection::{Introspector, MetadataElem};
use typst::layout::Abs;
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::{LazyHash, PicoStr};
use typst::{Library, LibraryExt, World, WorldExt};
use typst_layout::PagedDocument;

use super::prepare::{RenderChapter, RenderData, Target, kdp_min_inner_mm, prepare};
use crate::Error;
use crate::model::{Block, Book, Printer};
use crate::themes::{self, BASE_TYP, Theme};

/// Résultat d'une mise en page imprimée.
#[derive(Debug, Clone, Serialize)]
pub struct PrintReport {
    pub pages: usize,
    pub width_mm: f32,
    pub height_mm: f32,
    /// Marge intérieure finalement utilisée (après ajustement KDP).
    pub inner_margin_mm: f32,
    /// Avertissements à montrer à l'auteur.
    pub warnings: Vec<String>,
    /// Ceux de la police personnelle, aussi présents dans `warnings`.
    pub font_warnings: Vec<String>,
    /// Pourquoi la police personnelle n'a pas pu servir.
    pub missing_font: Option<String>,
    /// Ceux de la composition elle-même (Typst), aussi présents dans `warnings`.
    pub layout_warnings: Vec<String>,
}

pub struct PrintOutput {
    pub pdf: Vec<u8>,
    pub report: PrintReport,
}

// ---------------------------------------------------------------------------
// Le « monde » Typst : fichiers virtuels, polices et bibliothèque standard.
// ---------------------------------------------------------------------------

struct FontStore {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

/// Polices embarquées (chargées une seule fois).
static FONTS: LazyLock<Arc<FontStore>> = LazyLock::new(|| {
    let fonts: Vec<Font> = typst_assets::fonts()
        .chain(themes::FONTS.iter().flat_map(|f| f.files.iter().copied()))
        .chain(themes::TITLE_FONTS.iter().copied())
        .flat_map(|data| Font::iter(Bytes::new(data)))
        .collect();
    Arc::new(FontStore::new(fonts))
});

impl FontStore {
    fn new(fonts: Vec<Font>) -> FontStore {
        FontStore { book: LazyHash::new(FontBook::from_fonts(&fonts)), fonts }
    }

    /// Les polices embarquées, avec celle de l'auteur. Si l'une d'elles porte le
    /// même nom (une autre version d'EB Garamond…), celle de l'auteur la remplace.
    fn with(own: &[Font]) -> Arc<FontStore> {
        if own.is_empty() {
            return FONTS.clone();
        }
        let same = |font: &Font| own.iter().any(|o| o.info().family.eq_ignore_ascii_case(&font.info().family));
        let others = FONTS.fonts.iter().filter(|font| !same(font));
        Arc::new(FontStore::new(own.iter().chain(others).cloned().collect()))
    }
}

static LIBRARY: LazyLock<LazyHash<Library>> = LazyLock::new(|| LazyHash::new(Library::default()));

fn file_id(path: &str) -> FileId {
    FileId::new(RootedPath::new(VirtualRoot::Project, VirtualPath::new(path).expect("chemin virtuel valide")))
}

struct BookWorld {
    main: FileId,
    sources: HashMap<FileId, Source>,
    files: HashMap<FileId, Bytes>,
    fonts: Arc<FontStore>,
}

const MAIN_TYP: &str = "#import \"/theme.typ\": render\n#render(json(\"/book.json\"))\n";

impl BookWorld {
    /// `sources` : fichiers Typst (le premier est le document principal) ;
    /// `files` : données (JSON, images).
    fn new(sources: &[(&str, &str)], files: Vec<(&str, Vec<u8>)>, own_fonts: &[Font]) -> BookWorld {
        let main = file_id(sources[0].0);
        let sources = sources
            .iter()
            .map(|(path, text)| {
                let id = file_id(path);
                (id, Source::new(id, text.to_string()))
            })
            .collect();
        let files = files.into_iter().map(|(path, data)| (file_id(path), Bytes::new(data))).collect();
        BookWorld { main, sources, files, fonts: FontStore::with(own_fonts) }
    }
}

impl World for BookWorld {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.fonts.book
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        self.sources.get(&id).cloned().ok_or_else(|| FileError::NotFound(id.get().vpath().get_with_slash().into()))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if let Some(source) = self.sources.get(&id) {
            return Ok(Bytes::from_string(source.clone()));
        }
        self.files.get(&id).cloned().ok_or_else(|| FileError::NotFound(id.get().vpath().get_with_slash().into()))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        let now = chrono::Local::now();
        Datetime::from_ymd(now.year(), now.month() as u8, now.day() as u8)
    }
}

fn describe(world: &BookWorld, diags: &[SourceDiagnostic]) -> String {
    diags
        .iter()
        .map(|d| {
            let location = d.span.id().and_then(|id| {
                let source = world.source(id).ok()?;
                let range = world.range(d.span)?;
                let line = source.lines().byte_to_line(range.start)? + 1;
                Some(format!("{}:{line} : ", id.get().vpath().get_with_slash()))
            });
            let mut s = format!("{}{}", location.unwrap_or_default(), d.message);
            for hint in &d.hints {
                s.push_str(&format!("\n  {}", crate::tr!("piste : {hint}", hint = hint.v)));
            }
            s
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compose un document Typst à partir de sources et de fichiers virtuels.
pub(crate) fn compile_typst(
    sources: &[(&str, &str)],
    files: Vec<(&str, Vec<u8>)>,
    own_fonts: &[Font],
) -> Result<(PagedDocument, Vec<String>), Error> {
    let world = BookWorld::new(sources, files, own_fonts);
    let Warned { output, warnings } = typst::compile::<PagedDocument>(&world);
    let document = output.map_err(|errors| Error::Typst(describe(&world, &errors)))?;
    let warnings = warnings
        .iter()
        .map(|w| crate::tr!("Mise en page : {message}", message = describe(&world, std::slice::from_ref(w))))
        .collect();
    Ok((document, warnings))
}

/// Compose le livre une fois avec les données préparées.
fn typeset(data: &RenderData, theme: &Theme) -> Result<(PagedDocument, Vec<String>), Error> {
    let mut files = vec![("/book.json".to_string(), serde_json::to_vec(data)?)];
    files.extend(data.images.iter().map(|i| (format!("/{}", i.name), i.data.clone())));
    compile_typst(
        &[("/main.typ", MAIN_TYP), ("/theme.typ", theme.print_typ), ("/base.typ", BASE_TYP)],
        files.iter_mut().map(|(name, bytes)| (name.as_str(), std::mem::take(bytes))).collect(),
        &data.own_fonts,
    )
}

/// Produit le PDF d'un document composé.
pub(crate) fn pdf_bytes(document: &PagedDocument, identifier: &str) -> Result<Vec<u8>, Error> {
    let options = typst_pdf::PdfOptions {
        ident: Smart::Custom(identifier.to_string()),
        creator: Smart::Custom(Some(format!("Manuce {}", env!("CARGO_PKG_VERSION")))),
        ..Default::default()
    };
    typst_pdf::pdf(document, &options)
        .map_err(|errors| Error::Typst(errors.iter().map(|e| e.message.to_string()).collect::<Vec<_>>().join("\n")))
}

/// Compose l'intérieur sans produire de fichier : nombre de pages, marges, avertissements.
pub fn print_report(book: &Book) -> Result<PrintReport, Error> {
    Ok(compose(book, false, false)?.1)
}

/// Compose le livre en ajustant la marge intérieure au nombre de pages
/// (règles d'Amazon KDP, qui conviennent aussi aux autres imprimeurs).
///
/// `strict` : une image ou une police illisible est une erreur (export), et non un simple
/// avertissement (aperçu, contrôle). `trace` : pose les repères de l'aperçu.
fn compose(book: &Book, strict: bool, trace: bool) -> Result<(PagedDocument, PrintReport, RenderData), Error> {
    let theme = themes::get(&book.settings.theme)?;
    let mut data = prepare(book, Target::Print)?;
    data.trace = trace;
    if strict {
        data.require_images()?;
        data.require_font()?;
    }
    let (mut document, mut typst_warnings) = typeset(&data, theme)?;

    let required = kdp_min_inner_mm(document.pages().len());
    if data.layout.inner_mm < required {
        data.layout.inner_mm = required;
        (document, typst_warnings) = typeset(&data, theme)?;
    }

    let pages = document.pages().len();
    let mut warnings = Vec::new();
    let kdp = book.cover.printer == Printer::Kdp;
    if kdp && pages < 24 {
        warnings.push(crate::tr!(
            "Le livre fait {pages} pages : Amazon KDP en exige au moins 24 pour un livre broché.",
            pages = pages
        ));
    }
    if kdp && pages > 828 {
        warnings.push(crate::tr!(
            "Le livre fait {pages} pages : c'est plus que le maximum d'Amazon KDP (828).",
            pages = pages
        ));
    }
    warnings.extend(
        data.missing_images.iter().map(|reason| crate::tr!("Image laissée de côté : {reason}", reason = reason)),
    );
    let mut font_warnings = Vec::new();
    if let Some(reason) = &data.missing_font {
        warnings.push(crate::tr!("Police remplacée par celle du thème : {reason}", reason = reason));
    } else if let Some(family) = data.font.as_deref().filter(|_| !data.own_fonts.is_empty()) {
        let text = serde_json::to_string(&(&data.lead, &data.chapters))?;
        font_warnings = crate::fonts::warnings(family, &data.own_fonts, &text);
        warnings.extend(font_warnings.iter().cloned());
    }
    warnings.extend(typst_warnings.iter().cloned());

    let report = PrintReport {
        pages,
        width_mm: data.layout.width_mm,
        height_mm: data.layout.height_mm,
        inner_margin_mm: data.layout.inner_mm,
        warnings,
        font_warnings,
        missing_font: data.missing_font.clone(),
        layout_warnings: typst_warnings,
    };
    Ok((document, report, data))
}

/// Produit le PDF imprimable.
pub fn export_pdf(book: &Book) -> Result<PrintOutput, Error> {
    let (document, report, _) = compose(book, true, false)?;
    let pdf = pdf_bytes(&document, &book.metadata.identifier)?;
    Ok(PrintOutput { pdf, report })
}

/// Endroit de la page où commence une section ou un bloc de texte.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    /// Identifiant de la section.
    pub section: String,
    /// Indice du bloc dans la section. `None` : le début de la section ; le
    /// nombre de blocs : sa fin.
    pub block: Option<usize>,
    /// Page, à partir de 1.
    pub page: usize,
    /// Hauteur dans la page, de 0 (en haut) à 1.
    pub y: f64,
}

/// Livre composé pour l'aperçu : on y feuillette sans tout recomposer.
pub struct PrintPreview {
    document: PagedDocument,
    pub report: PrintReport,
    /// Dans l'ordre du livre.
    pub places: Vec<Place>,
}

impl PrintPreview {
    /// Pages en SVG (`first` : à partir de 0).
    pub fn pages(&self, first: usize, count: usize) -> Vec<String> {
        let options = typst_svg::SvgOptions::default();
        self.document.pages().iter().skip(first).take(count).map(|p| typst_svg::svg(p, &options)).collect()
    }

    /// Page (à partir de 1) où commence ce bloc ou, à défaut, sa section.
    pub fn page_of(&self, section: &str, block: Option<usize>) -> Option<usize> {
        // `None` est plus petit que tout indice : le début de la section convient toujours.
        self.places.iter().rfind(|p| p.section == section && p.block <= block).map(|p| p.page)
    }
}

/// Compose le livre pour l'aperçu.
pub fn preview(book: &Book) -> Result<PrintPreview, Error> {
    let (document, report, data) = compose(book, false, true)?;
    let places = places(&document, &data);
    Ok(PrintPreview { document, report, places })
}

/// Relève les repères posés par `base.typ` : `(section: id)` puis `(block: indice)`.
fn places(document: &PagedDocument, data: &RenderData) -> Vec<Place> {
    let introspector = document.introspector();
    let label = Label::new(PicoStr::intern("manuce-place")).expect("repère non vide");
    let mut chapter: Option<&RenderChapter> = None;
    let mut places = Vec::new();
    for mark in introspector.query(&Selector::Label(label)) {
        let (Some(location), Some(metadata)) = (mark.location(), mark.to_packed::<MetadataElem>()) else { continue };
        let block = match &metadata.value {
            Value::Str(id) => {
                chapter = data.lead.iter().chain(&data.chapters).find(|c| c.id == id.as_str());
                None
            }
            // Fin de la section.
            Value::Int(-1) => chapter.and_then(|c| data.lengths.get(&c.id)).copied(),
            Value::Int(i) => chapter.and_then(|c| c.places.get(*i as usize)).copied(),
            _ => continue,
        };
        let (Some(chapter), Some(position)) = (chapter, introspector.position(location)) else { continue };
        let page = position.page.get();
        // Dans une ligne de texte, le repère est posé sur la ligne de base : on remonte en haut des lettres.
        let rendered = block.and_then(|b| chapter.places.iter().position(|p| *p == b));
        let opening = chapter.blocks.iter().position(|b| !matches!(b, Block::Image(_)));
        let on_baseline = rendered.is_some_and(|i| {
            !matches!(chapter.blocks[i], Block::Image(_)) && !(chapter.drop_cap && Some(i) == opening)
        });
        let em = f64::from(data.layout.font_size_pt);
        // La fin d'une section se place sous les lettres de la dernière ligne.
        let end = block == data.lengths.get(&chapter.id).copied();
        let shift = Abs::pt(if on_baseline {
            -0.9 * em
        } else if end {
            0.3 * em
        } else {
            0.0
        });
        let height = document.pages()[page - 1].frame.height();
        places.push(Place {
            section: chapter.id.clone(),
            block,
            page,
            y: ((position.point.y + shift) / height).max(0.0),
        });
    }
    places
}

/// Aperçu : les premières pages en SVG.
pub fn preview_svg(book: &Book, first_page: usize, count: usize) -> Result<(Vec<String>, PrintReport), Error> {
    let preview = preview(book)?;
    Ok((preview.pages(first_page, count), preview.report))
}

/// Les pages telles qu'exportées, sans les repères de l'aperçu.
#[cfg(test)]
pub(crate) fn plain_pages(book: &Book) -> Vec<String> {
    let (document, ..) = compose(book, true, false).unwrap();
    document.pages().iter().map(|p| typst_svg::svg(p, &typst_svg::SvgOptions::default())).collect()
}
