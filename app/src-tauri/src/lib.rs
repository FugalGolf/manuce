//! Application de bureau Manuce (Tauri 2).
//!
//! Cette couche est volontairement mince : elle expose le moteur
//! `manuce-core` à l'interface web. Tout le travail lourd (import,
//! composition, export) se fait dans un fil séparé pour ne jamais figer
//! la fenêtre.

use manuce_core::check::{self, Issue};
use manuce_core::cover::{self, CoverReport};
use manuce_core::export::pdf::{Place, PrintPreview};
use manuce_core::export::prepare::section_label;
use manuce_core::export::{self, docx, epub, pdf};
use manuce_core::images;
use manuce_core::import::strip_repeated_number;
use manuce_core::model::{ChapterKind, CustomFont, Store, TrimSize};
use manuce_core::reimport::{self, ReimportReport, SourceStatus};
use manuce_core::versions::{VersionInfo, VersionKind, VersionStore};
use manuce_core::{Book, PrintReport, box_set, sample, themes};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use manuce_core::{i18n, tr};
use serde::Serialize;
use std::path::PathBuf;
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{Emitter, Manager};

#[derive(Serialize)]
struct ThemeInfo {
    id: &'static str,
    name: String,
    description: String,
}

#[derive(Serialize)]
struct TrimInfo {
    id: &'static str,
    label: String,
}

#[derive(Serialize)]
struct StoreInfo {
    id: Store,
    name: String,
}

#[derive(Serialize)]
struct FontInfo {
    id: &'static str,
    name: &'static str,
}

#[derive(Serialize)]
struct Catalog {
    themes: Vec<ThemeInfo>,
    fonts: Vec<FontInfo>,
    trims: Vec<TrimInfo>,
    stores: Vec<StoreInfo>,
}

#[derive(Serialize)]
struct Reimported {
    book: Book,
    report: ReimportReport,
}

#[derive(Serialize)]
struct Preview {
    pages: Vec<String>,
    /// Indice de la première page renvoyée.
    first: usize,
    report: PrintReport,
    /// Où commence chaque paragraphe : relie les pages au texte.
    places: Vec<Place>,
}

/// Dernier livre composé pour l'aperçu, pour le feuilleter sans attendre.
struct PreviewCache(Mutex<Option<(u64, Arc<PrintPreview>)>>);

#[derive(Serialize)]
struct CoverPreview {
    svg: String,
    report: CoverReport,
}

/// Exécute un travail du moteur hors du fil de l'interface.
async fn blocking<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, manuce_core::Error> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Le livre courant, ou son édition en gros caractères.
fn edition(book: Book, large: bool) -> Book {
    if large { manuce_core::large_print::large_print_book(&book) } else { book }
}

#[tauri::command]
fn catalog() -> Catalog {
    Catalog {
        themes: themes::THEMES
            .iter()
            .map(|t| ThemeInfo { id: t.id, name: i18n::translate(t.name), description: i18n::translate(t.description) })
            .collect(),
        fonts: themes::FONTS.iter().map(|f| FontInfo { id: f.id, name: f.family }).collect(),
        trims: TrimSize::ALL.iter().map(|t| TrimInfo { id: t.id(), label: i18n::translate(t.label()) }).collect(),
        stores: Store::ALL.iter().map(|s| StoreInfo { id: *s, name: i18n::translate(s.name()) }).collect(),
    }
}

/// Fichier demandé par le système avant que l'interface soit prête
/// (double-clic sur un .manuce dans le Finder au lancement de l'application).
struct PendingOpen(Mutex<Option<String>>);

/// Fichier à ouvrir au lancement : double-clic dans le Finder (macOS), ou
/// argument de la ligne de commande (Windows, Linux : `manuce-app livre.manuce`).
#[tauri::command]
fn startup_file(pending: tauri::State<'_, PendingOpen>) -> Option<String> {
    if let Some(path) = pending.0.lock().ok().and_then(|mut p| p.take()) {
        return Some(path);
    }
    std::env::args().skip(1).find(|a| !a.starts_with('-') && std::path::Path::new(a).is_file())
}

/// macOS : le Finder demande d'ouvrir un fichier (double-clic, « Ouvrir avec »).
#[cfg(target_os = "macos")]
fn handle_run_event(app: &tauri::AppHandle, event: tauri::RunEvent) {
    use tauri::Manager;
    if let tauri::RunEvent::Opened { urls } = event {
        if let Some(path) = urls.iter().find_map(|u| u.to_file_path().ok()) {
            let path = path.to_string_lossy().into_owned();
            // Si l'interface n'est pas encore prête, elle le récupérera via `startup_file`.
            if let Some(pending) = app.try_state::<PendingOpen>() {
                if let Ok(mut slot) = pending.0.lock() {
                    *slot = Some(path.clone());
                }
            }
            let _ = app.emit("open-file", path);
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn handle_run_event(_app: &tauri::AppHandle, _event: tauri::RunEvent) {}

#[tauri::command]
async fn import_manuscript(path: String) -> Result<Book, String> {
    blocking(move || manuce_core::import_file(&path)).await
}

#[tauri::command]
async fn open_project(path: String) -> Result<Book, String> {
    blocking(move || Book::load(&path)).await
}

#[tauri::command]
async fn save_project(path: String, mut book: Book) -> Result<(), String> {
    blocking(move || {
        images::gather(&mut book, path.as_ref());
        book.save(&path)
    })
    .await
}

/// Image du texte, à afficher dans l'éditeur.
#[tauri::command]
async fn image_data(path: String) -> Result<String, String> {
    blocking(move || {
        let (data, info) = images::read_image(&path).map_err(manuce_core::Error::Picture)?;
        Ok(images::data_url(&data, info.format))
    })
    .await
}

/// Le manuscrit d'origine existe-t-il, et a-t-il changé depuis le dernier import ?
#[tauri::command]
fn source_status(book: Book) -> Option<SourceStatus> {
    reimport::source_status(&book)
}

/// Prépare le réimport (sans rien enregistrer) : l'interface montre le
/// rapport à l'auteur avant d'appliquer.
#[tauri::command]
async fn reimport_manuscript(book: Book, path: String) -> Result<Reimported, String> {
    blocking(move || {
        let (book, report) = reimport::reimport_file(&book, &path)?;
        Ok(Reimported { book, report })
    })
    .await
}

/// EPUB générique (`store` absent) ou destiné à une boutique (liens boutique).
#[tauri::command]
async fn export_epub(path: String, book: Book, store: Option<Store>) -> Result<(), String> {
    blocking(move || {
        std::fs::write(&path, epub::export_epub_for(&book, store)?)?;
        Ok(())
    })
    .await
}

/// Coffret : plusieurs tomes dans un EPUB. Renvoie ce qu'il faut vérifier.
#[tauri::command]
async fn export_box_set(path: String, book: Book, store: Option<Store>) -> Result<Vec<String>, String> {
    blocking(move || {
        let done = box_set::box_set_book(&book)?;
        std::fs::write(&path, epub::export_epub_for(&done.book, store)?)?;
        Ok(done.warnings)
    })
    .await
}

/// Titre et auteur d'un projet, pour la liste des tomes d'un coffret.
#[tauri::command]
async fn volume_info(path: String) -> Result<(String, String), String> {
    blocking(move || {
        let m = Book::load(&path)?.metadata;
        Ok((m.title, m.author))
    })
    .await
}

/// Extrait gratuit : les premiers chapitres, en EPUB ou en PDF selon l'extension de `path`.
#[tauri::command]
async fn export_sample(path: String, book: Book, chapters: usize, url: Option<String>) -> Result<(), String> {
    blocking(move || {
        let book = sample::sample_book(&book, chapters, url.as_deref())?;
        let is_pdf = std::path::Path::new(&path).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        std::fs::write(&path, if is_pdf { pdf::export_pdf(&book)?.pdf } else { epub::export_epub(&book)? })?;
        Ok(())
    })
    .await
}

/// La police personnelle que désigne ce fichier, avec son italique et son gras.
#[tauri::command]
async fn choose_font(path: String) -> Result<CustomFont, String> {
    blocking(move || manuce_core::fonts::choose(&[path.into()])).await
}

/// Document Word ou LibreOffice (selon l'extension) pour un correcteur. Avec `adopt`, le fichier devient le
/// manuscrit de référence et le livre mis à jour (origines, source) est renvoyé.
#[tauri::command]
async fn export_manuscript(path: String, book: Book, adopt: bool) -> Result<Option<Book>, String> {
    blocking(move || {
        let mut book = book;
        std::fs::write(&path, export::export_manuscript(&book, path.as_ref())?)?;
        if !adopt {
            return Ok(None);
        }
        docx::adopt_as_manuscript(&mut book, std::path::Path::new(&path))?;
        Ok(Some(book))
    })
    .await
}

#[tauri::command]
async fn export_pdf(path: String, book: Book, large: bool) -> Result<PrintReport, String> {
    blocking(move || {
        let out = pdf::export_pdf(&edition(book, large))?;
        std::fs::write(&path, &out.pdf)?;
        Ok(out.report)
    })
    .await
}

/// `count` pages composées, à partir de la page `first` (0 : la première) ou,
/// si `section` est donnée, de la double page où se trouve son bloc `block`.
/// `reuse` : le livre n'a pas changé depuis le dernier appel, on ne fait que le feuilleter.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // les arguments de l'appel JavaScript
async fn preview_print(
    cache: tauri::State<'_, PreviewCache>,
    book: Book,
    first: usize,
    section: Option<String>,
    block: Option<usize>,
    count: usize,
    large: bool,
    reuse: bool,
) -> Result<Preview, String> {
    let mut hasher = std::hash::DefaultHasher::new();
    (serde_json::to_string(&book).map_err(|e| e.to_string())?, large).hash(&mut hasher);
    let key = hasher.finish();
    let known = cache.0.lock().unwrap().clone().filter(|(k, _)| reuse && *k == key).map(|(_, p)| p);
    let (preview, result) = blocking(move || {
        let preview = match known {
            Some(preview) => preview,
            None => Arc::new(pdf::preview(&edition(book, large))?),
        };
        // La page 1 est seule, à droite ; ensuite chaque double page commence par une page paire.
        let first = match section.and_then(|s| preview.page_of(&s, block)) {
            Some(page) => (page / 2 * 2).saturating_sub(1),
            None => first,
        };
        let result = Preview {
            pages: preview.pages(first, count),
            first,
            report: preview.report.clone(),
            places: preview.places.clone(),
        };
        Ok((preview, result))
    })
    .await?;
    *cache.0.lock().unwrap() = Some((key, preview));
    Ok(result)
}

/// Ce que Manuce écrit au-dessus du titre d'une section numérotée, dans la langue du livre.
#[derive(Serialize)]
struct SectionNumber {
    label: String,
    /// Le titre répète ce numéro : il reste `rest` une fois le numéro retiré.
    repeated: bool,
    rest: Option<String>,
}

#[tauri::command]
fn section_number(kind: ChapterKind, number: u32, language: String, title: Option<String>) -> SectionNumber {
    let rest = title.and_then(|t| strip_repeated_number(kind, number, &t));
    SectionNumber { label: section_label(kind, number, &language), repeated: rest.is_some(), rest: rest.flatten() }
}

#[tauri::command]
async fn preview_ebook(book: Book, index: usize) -> Result<String, String> {
    blocking(move || epub::preview_chapter_html(&book, index)).await
}

#[tauri::command]
async fn preview_cover(book: Book, template: bool) -> Result<CoverPreview, String> {
    blocking(move || {
        let (svg, report) = cover::preview_cover_svg(&book, template)?;
        Ok(CoverPreview { svg, report })
    })
    .await
}

#[tauri::command]
async fn export_cover(path: String, book: Book, template: bool, large: bool) -> Result<CoverReport, String> {
    blocking(move || {
        let (pdf, report) = cover::export_cover_pdf(&edition(book, large), template)?;
        std::fs::write(&path, pdf)?;
        Ok(report)
    })
    .await
}

/// Contrôle avant publication. `layout` compose aussi l'intérieur (plus long).
#[tauri::command]
async fn check_book(book: Book, layout: bool) -> Result<Vec<Issue>, String> {
    blocking(move || Ok(check::check(&book, layout))).await
}

#[tauri::command]
fn fix_book(book: Book, fix: String) -> Book {
    check::apply_fix(&book, &fix)
}

// --- Enregistrement automatique, récupération et versions ---------------------------

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn data_dir(app: &tauri::AppHandle, sub: &str) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join(sub)).map_err(|e| e.to_string())
}

/// Copie de secours d'un livre importé mais jamais enregistré.
fn recovery_path(app: &tauri::AppHandle, identifier: &str) -> Result<PathBuf, String> {
    let name: String =
        identifier.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    Ok(data_dir(app, "recuperation")?.join(format!("{name}.manuce")))
}

#[derive(Serialize)]
struct Autosaved {
    /// Version créée à cette occasion (au plus une toutes les 10 minutes).
    version: Option<VersionInfo>,
    /// Images rangées à côté du projet : ancien et nouveau chemin.
    moved: Vec<(String, String)>,
}

/// Enregistrement automatique : dans le projet s'il a un fichier, sinon dans
/// une copie de secours. Crée au passage une version si la dernière a plus de
/// 10 minutes.
#[tauri::command]
async fn autosave(app: tauri::AppHandle, path: Option<String>, mut book: Book) -> Result<Autosaved, String> {
    let versions = data_dir(&app, "versions")?;
    let recovery = recovery_path(&app, &book.metadata.identifier)?;
    blocking(move || {
        let mut moved = Vec::new();
        match path {
            Some(path) => {
                moved = images::gather(&mut book, path.as_ref());
                book.save(&path)?;
                let _ = std::fs::remove_file(&recovery);
            }
            None => {
                if let Some(dir) = recovery.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                book.save(&recovery)?;
            }
        }
        let store = VersionStore::for_book(&versions, &book);
        let now = now_ms();
        let version = if store.due(now) { Some(store.save(&book, VersionKind::Auto, now)?) } else { None };
        Ok(Autosaved { version, moved })
    })
    .await
}

#[tauri::command]
async fn save_version(app: tauri::AppHandle, book: Book, kind: VersionKind) -> Result<VersionInfo, String> {
    let root = data_dir(&app, "versions")?;
    blocking(move || VersionStore::for_book(&root, &book).save(&book, kind, now_ms())).await
}

#[tauri::command]
async fn list_versions(app: tauri::AppHandle, identifier: String) -> Result<Vec<VersionInfo>, String> {
    let root = data_dir(&app, "versions")?;
    blocking(move || VersionStore::for_identifier(&root, &identifier).list()).await
}

#[tauri::command]
async fn load_version(app: tauri::AppHandle, identifier: String, id: String) -> Result<Book, String> {
    let root = data_dir(&app, "versions")?;
    blocking(move || VersionStore::for_identifier(&root, &identifier).load(&id)).await
}

#[derive(Serialize)]
struct Recovered {
    book: Book,
    saved_ms: i64,
}

/// Copies de secours laissées par une fermeture inattendue.
#[tauri::command]
async fn list_recoveries(app: tauri::AppHandle) -> Result<Vec<Recovered>, String> {
    let dir = data_dir(&app, "recuperation")?;
    blocking(move || {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "manuce")
                    && let Ok(book) = Book::load(&path)
                {
                    let saved_ms = entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_millis() as i64);
                    out.push(Recovered { book, saved_ms });
                }
            }
        }
        out.sort_by_key(|r| std::cmp::Reverse(r.saved_ms));
        Ok(out)
    })
    .await
}

#[tauri::command]
fn clear_recovery(app: tauri::AppHandle, identifier: String) -> Result<(), String> {
    let path = recovery_path(&app, &identifier)?;
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Menus natifs, dans la langue de l'interface. Chaque entrée envoie son
/// identifiant à l'interface (événement « menu »), qui exécute l'action.
fn build_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    let item = |id: &str, label: String, accelerator: &str| {
        let builder = MenuItemBuilder::with_id(id, label);
        if accelerator.is_empty() { builder.build(app) } else { builder.accelerator(accelerator).build(app) }
    };
    let file = SubmenuBuilder::new(app, tr!("Fichier"))
        .item(&item("open", tr!("Ouvrir…"), "CmdOrCtrl+O")?)
        .item(&item("reimport", tr!("Réimporter le manuscrit modifié…"), "CmdOrCtrl+R")?)
        .item(&item("reimport-other", tr!("Réimporter depuis un autre fichier…"), "CmdOrCtrl+Alt+R")?)
        .separator()
        .item(&item("save", tr!("Enregistrer"), "CmdOrCtrl+S")?)
        .item(&item("save-as", tr!("Enregistrer sous…"), "CmdOrCtrl+Shift+S")?)
        .item(&item("versions", tr!("Versions…"), "")?)
        .separator()
        .item(&item("export-epub", tr!("Exporter l’EPUB…"), "CmdOrCtrl+E")?)
        .item(&item("export-pdf", tr!("Exporter le PDF…"), "CmdOrCtrl+Shift+E")?)
        .item(&item("export-cover", tr!("Exporter la couverture…"), "")?)
        .item(&item("export-sample", tr!("Exporter un extrait gratuit…"), "")?)
        .item(&item("large-print", tr!("Édition en gros caractères…"), "")?)
        .item(&item("box-set", tr!("Coffret (plusieurs tomes)…"), "")?)
        .item(&item("export-manuscript", tr!("Exporter pour un correcteur (Word, LibreOffice)…"), "")?)
        .separator()
        .item(&item("check", tr!("Vérifier avant publication"), "CmdOrCtrl+Shift+K")?)
        .build()?;
    let edit = SubmenuBuilder::new(app, tr!("Édition"))
        .item(&item("undo", tr!("@undo:Annuler"), "CmdOrCtrl+Z")?)
        .item(&item("redo", tr!("Rétablir"), "CmdOrCtrl+Shift+Z")?)
        .separator()
        .cut_with_text(tr!("Couper"))
        .copy_with_text(tr!("Copier"))
        .paste_with_text(tr!("Coller"))
        .select_all_with_text(tr!("Tout sélectionner"))
        .separator()
        .item(&item("find", tr!("Rechercher…"), "CmdOrCtrl+F")?)
        .item(&item("replace", tr!("Rechercher et remplacer…"), "CmdOrCtrl+Alt+F")?)
        .item(&item("find-next", tr!("Occurrence suivante"), "CmdOrCtrl+G")?)
        .item(&item("find-prev", tr!("Occurrence précédente"), "CmdOrCtrl+Shift+G")?)
        .build()?;
    // Langue de l'interface (le nom de chaque langue reste dans sa langue).
    let current = i18n::language();
    let mut languages = SubmenuBuilder::new(app, tr!("Langue de l’interface"));
    for (id, name) in i18n::LANGUAGES {
        languages = languages
            .item(&CheckMenuItemBuilder::with_id(format!("lang-{id}"), *name).checked(current == *id).build(app)?);
    }
    let view = SubmenuBuilder::new(app, tr!("Affichage"))
        .item(&item("space-write", tr!("Écrire"), "CmdOrCtrl+1")?)
        .item(&item("space-layout", tr!("Mettre en page"), "CmdOrCtrl+2")?)
        .item(&item("space-publish", tr!("Publier"), "CmdOrCtrl+3")?)
        .separator()
        .item(&item("side-panel", tr!("Afficher ou masquer le panneau latéral"), "CmdOrCtrl+Shift+L")?)
        .separator()
        .item(&item("zoom-in", tr!("Agrandir le texte"), "CmdOrCtrl+=")?)
        .item(&item("zoom-out", tr!("Réduire le texte"), "CmdOrCtrl+-")?)
        .item(&item("zoom-reset", tr!("Taille normale du texte"), "CmdOrCtrl+0")?)
        .separator()
        .item(&languages.build()?)
        .build()?;

    let mut menu = MenuBuilder::new(app);
    // Sur macOS, le premier menu porte le nom de l'application.
    #[cfg(target_os = "macos")]
    {
        let app_menu = SubmenuBuilder::new(app, "Manuce")
            .about_with_text(tr!("À propos de Manuce"), None)
            .separator()
            .services_with_text(tr!("Services"))
            .separator()
            .hide_with_text(tr!("Masquer Manuce"))
            .hide_others_with_text(tr!("Masquer les autres"))
            .show_all_with_text(tr!("Tout afficher"))
            .separator()
            .quit_with_text(tr!("Quitter Manuce"))
            .build()?;
        menu = menu.item(&app_menu);
    }
    menu = menu.item(&file).item(&edit).item(&view);
    // Réduire et fermer ne sont pas disponibles dans les menus sous Linux.
    #[cfg(not(target_os = "linux"))]
    {
        let window = SubmenuBuilder::new(app, tr!("Fenêtre"))
            .minimize_with_text(tr!("Réduire"))
            .close_window_with_text(tr!("Fermer la fenêtre"))
            .build()?;
        menu = menu.item(&window);
    }
    app.set_menu(menu.build()?)?;
    Ok(())
}

/// Change la langue de l'interface : messages du moteur et menus.
#[tauri::command]
fn set_ui_language(app: tauri::AppHandle, lang: String) -> Result<String, String> {
    i18n::set_language(&lang);
    build_menu(&app).map_err(|e| e.to_string())?;
    Ok(i18n::language())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(PendingOpen(Mutex::new(None)))
        .manage(PreviewCache(Mutex::new(None)))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            build_menu(app.handle())?;
            app.on_menu_event(|app, event| {
                let _ = app.emit("menu", event.id().0.as_str());
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            catalog,
            startup_file,
            import_manuscript,
            source_status,
            reimport_manuscript,
            open_project,
            save_project,
            image_data,
            export_epub,
            export_sample,
            export_box_set,
            volume_info,
            choose_font,
            export_manuscript,
            export_pdf,
            preview_print,
            preview_ebook,
            section_number,
            preview_cover,
            export_cover,
            check_book,
            fix_book,
            set_ui_language,
            autosave,
            save_version,
            list_versions,
            load_version,
            list_recoveries,
            clear_recovery
        ])
        .build(tauri::generate_context!())
        .expect("erreur au lancement de Manuce")
        .run(handle_run_event);
}
