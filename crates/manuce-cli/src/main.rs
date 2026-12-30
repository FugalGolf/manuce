//! `manuce` — la ligne de commande de Manuce.
//!
//! ```text
//! manuce import manuscrit.docx              # crée manuscrit.manuce
//! manuce build manuscrit.manuce              # produit manuscrit.epub et manuscrit.pdf
//! manuce build manuscrit.docx --pdf --theme moderne --format 6x9
//! manuce info manuscrit.manuce
//! manuce reimport manuscrit.manuce           # après avoir modifié le .docx
//! manuce extrait manuscrit.manuce --chapitres 3 --lien https://…   # extrait gratuit
//! manuce gros-caracteres manuscrit.manuce --couverture   # édition pour malvoyants
//! manuce word manuscrit.manuce --reference    # .docx pour le correcteur, à réimporter ensuite
//! ```

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use manuce_core::check::Severity;
use manuce_core::model::{
    BoxSet, ChapterKind, LargePrint, Paper, Printer, PrinterSpine, Store, TrimSize, section_numbers,
};
use manuce_core::{Book, themes};

#[derive(Parser)]
#[command(name = "manuce", version, about = "Mise en page de livres : manuscrit → EPUB + PDF imprimable")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Importe un manuscrit (.docx, .odt, .md, .txt) et crée un projet .manuce
    Import {
        manuscrit: PathBuf,
        /// Fichier de projet à créer (par défaut : à côté du manuscrit)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Produit l'EPUB et/ou le PDF à partir d'un projet .manuce ou directement d'un manuscrit
    Build {
        entree: PathBuf,
        /// Produire l'EPUB
        #[arg(long)]
        epub: bool,
        /// Produire le PDF imprimable
        #[arg(long)]
        pdf: bool,
        /// Dossier de sortie (par défaut : celui du fichier d'entrée)
        #[arg(short = 'o', long)]
        out_dir: Option<PathBuf>,
        /// Thème : classique, moderne, aldin, conte, suspense
        #[arg(long)]
        theme: Option<String>,
        /// Police du texte : libertinus, eb-garamond, alegreya, spectral, ou un
        /// fichier .ttf ou .otf (par défaut : celle du thème)
        #[arg(long)]
        police: Option<String>,
        /// Format d'impression : 5x8, 5.25x8, 5.5x8.5, 6x9, 7x10, a5, 11x18cm, 12x19cm, 13x20cm, 16x24cm
        #[arg(long)]
        format: Option<String>,
        /// Taille du texte en points
        #[arg(long)]
        taille: Option<f32>,
        #[arg(long)]
        titre: Option<String>,
        #[arg(long)]
        auteur: Option<String>,
        /// Langue (fr, fr-CH, en, de…)
        #[arg(long)]
        langue: Option<String>,
        /// EPUB pour une boutique (liens boutique) : amazon, apple, kobo, google, barnes-noble,
        /// ou « toutes » pour un EPUB par boutique en plus de l'EPUB générique
        #[arg(long)]
        boutique: Option<String>,
    },
    /// Produit un extrait gratuit : les premiers chapitres et une page « À suivre »
    Extrait {
        entree: PathBuf,
        /// Nombre de chapitres (prologue compris)
        #[arg(long, default_value_t = 3)]
        chapitres: usize,
        /// Adresse où trouver la suite du livre
        #[arg(long)]
        lien: Option<String>,
        /// Produire un PDF au lieu d'un EPUB
        #[arg(long)]
        pdf: bool,
        /// Fichier à créer (par défaut : <entrée>-extrait.epub ou .pdf)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Réunit plusieurs tomes dans un seul ebook (EPUB)
    Coffret {
        /// Les tomes dans l'ordre, ou un seul projet qui contient déjà un coffret.
        /// Le premier donne son thème et ses réglages.
        #[arg(required = true)]
        tomes: Vec<PathBuf>,
        /// Titre du coffret
        #[arg(long)]
        titre: Option<String>,
        /// Image de couverture du coffret (JPEG ou PNG)
        #[arg(long)]
        couverture: Option<PathBuf>,
        /// ISBN du coffret
        #[arg(long)]
        isbn: Option<String>,
        /// Ne pas montrer la couverture de chaque tome
        #[arg(long)]
        sans_couvertures: bool,
        /// EPUB pour une boutique : amazon, apple, kobo, google, barnes-noble
        #[arg(long)]
        boutique: Option<String>,
        /// Fichier à créer (par défaut : <titre>.epub à côté du premier tome)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Produit l'édition en gros caractères (PDF), à publier comme un livre à part
    GrosCaracteres {
        entree: PathBuf,
        /// Taille du texte en points, de 16 à 24
        #[arg(long)]
        taille: Option<f32>,
        /// Format d'impression : 6x9, 7x10, a5…
        #[arg(long)]
        format: Option<String>,
        /// ISBN de cette édition
        #[arg(long)]
        isbn: Option<String>,
        /// Produire aussi la couverture
        #[arg(long)]
        couverture: bool,
        /// Dossier de sortie (par défaut : celui du fichier d'entrée)
        #[arg(short = 'o', long)]
        out_dir: Option<PathBuf>,
    },
    /// Exporte le texte en document Word ou LibreOffice pour un correcteur ou un éditeur
    Word {
        projet: PathBuf,
        /// Fichier à créer (par défaut : <projet>-relecture.docx) ; en .odt, il
        /// est au format LibreOffice
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Fait de ce fichier le manuscrit du projet : `manuce reimport` appliquera
        /// ensuite les corrections qui y seront faites
        #[arg(long)]
        reference: bool,
    },
    /// Réimporte le manuscrit modifié dans un projet, en gardant les réglages
    Reimport {
        projet: PathBuf,
        /// Manuscrit à utiliser (par défaut : celui du dernier import)
        #[arg(long)]
        manuscrit: Option<PathBuf>,
        /// Montre ce qui changerait, sans rien enregistrer
        #[arg(long)]
        simulation: bool,
    },
    /// Produit la couverture imprimable (PDF), ou le gabarit pour un graphiste
    Couverture {
        entree: PathBuf,
        /// Fichier PDF à créer (par défaut : <entrée>-couverture.pdf)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Gabarit avec les repères (fond perdu, dos, zones sûres, code-barres)
        #[arg(long)]
        gabarit: bool,
        /// Image de la première de couverture (JPEG ou PNG)
        #[arg(long)]
        image: Option<PathBuf>,
        /// Papier : blanc, creme, couleur, couleur-premium
        #[arg(long)]
        papier: Option<String>,
        /// Couleur du dos et de la quatrième (#rrggbb)
        #[arg(long)]
        couleur: Option<String>,
        /// Imprimeur : amazon, ingramspark, autre
        #[arg(long)]
        imprimeur: Option<String>,
        /// Épaisseur du dos donnée par l'imprimeur, en mm (sauf Amazon)
        #[arg(long)]
        dos: Option<f32>,
        /// Fond perdu, en mm (imprimeur « autre » ; 5 par défaut)
        #[arg(long)]
        fond_perdu: Option<f32>,
        /// Grammage du papier, en g/m² (imprimeur « autre » ; 80 par défaut)
        #[arg(long)]
        grammage: Option<f32>,
        /// Main du papier (imprimeur « autre » ; 1,3 par défaut, 1,8 à 2 pour un bouffant)
        #[arg(long)]
        main: Option<f32>,
    },
    /// Contrôle avant publication
    Verifier {
        entree: PathBuf,
        /// Ne pas composer l'intérieur (plus rapide, sans les règles d'impression)
        #[arg(long)]
        rapide: bool,
    },
    /// Affiche la structure d'un projet ou d'un manuscrit
    Info { entree: PathBuf },
    /// Exporte quelques pages en SVG (pour vérifier un thème)
    Apercu {
        entree: PathBuf,
        #[arg(long, default_value_t = 1)]
        depuis: usize,
        #[arg(long, default_value_t = 8)]
        pages: usize,
        #[arg(short = 'o', long, default_value = "apercu")]
        out_dir: PathBuf,
    },
}

fn load(path: &Path) -> Result<Book> {
    let is_project = path.extension().is_some_and(|e| e == "manuce" || e == "recto" || e == "json");
    let book = if is_project { Book::load(path) } else { manuce_core::import_file(path) };
    book.with_context(|| format!("impossible d'ouvrir {}", path.display()))
}

fn parse_store(id: &str) -> Result<Store> {
    Store::from_id(id)
        .with_context(|| format!("boutique inconnue « {id} » (amazon, apple, kobo, google, barnes-noble)"))
}

fn parse_trim(id: &str) -> Result<TrimSize> {
    TrimSize::from_id(id).with_context(|| {
        let ids: Vec<_> = TrimSize::ALL.iter().map(|t| t.id()).collect();
        format!("format inconnu « {id} » (formats : {})", ids.join(", "))
    })
}

fn kind_label(kind: ChapterKind) -> &'static str {
    match kind {
        ChapterKind::Chapter => "chapitre",
        ChapterKind::Part => "partie",
        ChapterKind::Dedication => "dédicace",
        ChapterKind::Epigraph => "épigraphe",
        ChapterKind::Foreword => "avant-propos",
        ChapterKind::Preface => "préface",
        ChapterKind::Afterword => "postface",
        ChapterKind::Acknowledgments => "remerciements",
        ChapterKind::AboutAuthor => "à propos de l'auteur",
        ChapterKind::AlsoBy => "du même auteur",
        ChapterKind::Volume => "tome",
    }
}

fn print_info(book: &Book) {
    let m = &book.metadata;
    println!("Titre   : {}", m.title);
    if let Some(s) = &m.subtitle {
        println!("Sous-titre : {s}");
    }
    println!("Auteur  : {}", if m.author.is_empty() { "(non renseigné)" } else { &m.author });
    println!("Langue  : {}", m.language);
    println!("Mots    : {}", book.word_count());
    println!("Sections ({}) :", book.chapters.len());
    for (ch, n) in book.chapters.iter().zip(section_numbers(&book.chapters)) {
        let num = n.map_or("     ".into(), |n| format!("{n:>3}. "));
        let words: usize = ch.blocks.iter().map(|b| b.plain_text().split_whitespace().count()).sum();
        println!("  {num}{:<40} [{}] {words} mots", ch.title.as_deref().unwrap_or("(sans titre)"), kind_label(ch.kind));
    }
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Import { manuscrit, output } => {
            let mut book = load(&manuscrit)?;
            let out = output.unwrap_or_else(|| manuscrit.with_extension("manuce"));
            manuce_core::images::gather(&mut book, &out);
            book.save(&out)?;
            print_info(&book);
            println!("\nProjet enregistré : {}", out.display());
        }
        Command::Info { entree } => print_info(&load(&entree)?),
        Command::Couverture {
            entree,
            output,
            gabarit,
            image,
            papier,
            couleur,
            imprimeur,
            dos,
            fond_perdu,
            grammage,
            main,
        } => {
            let mut book = load(&entree)?;
            if let Some(img) = image {
                book.cover.front_image = Some(std::path::absolute(&img)?.to_string_lossy().into_owned());
            }
            if let Some(p) = papier {
                book.cover.paper = match p.as_str() {
                    "blanc" => Paper::White,
                    "creme" | "crème" => Paper::Cream,
                    "couleur" => Paper::StandardColor,
                    "couleur-premium" => Paper::PremiumColor,
                    other => bail!("papier inconnu « {other} » (blanc, creme, couleur, couleur-premium)"),
                };
            }
            if let Some(c) = couleur {
                book.cover.back_color = c;
            }
            if let Some(name) = imprimeur {
                book.cover.printer = match name.to_lowercase().as_str() {
                    "amazon" | "kdp" => Printer::Kdp,
                    "ingramspark" | "ingram" => Printer::IngramSpark,
                    "autre" => Printer::Other,
                    _ => bail!("imprimeur inconnu « {name} » (amazon, ingramspark, autre)"),
                };
            }
            if book.cover.printer == Printer::Kdp && dos.is_some() {
                bail!("--dos : Amazon calcule l'épaisseur du dos ; ajoutez --imprimeur ingramspark ou autre");
            }
            if book.cover.printer != Printer::Other && (fond_perdu.or(grammage).or(main)).is_some() {
                bail!("--fond-perdu, --grammage et --main demandent --imprimeur autre");
            }
            if let Some(mm) = dos {
                book.cover.spine = Some(PrinterSpine { mm, pages: None });
            }
            let stock = &mut book.cover.stock;
            stock.bleed_mm = fond_perdu.unwrap_or(stock.bleed_mm);
            stock.gsm = grammage.unwrap_or(stock.gsm);
            stock.bulk = main.unwrap_or(stock.bulk);
            let suffix = if gabarit { "gabarit" } else { "couverture" };
            let out = output.unwrap_or_else(|| {
                let stem = entree.file_stem().and_then(|s| s.to_str()).unwrap_or("livre");
                entree.with_file_name(format!("{stem}-{suffix}.pdf"))
            });
            let (pdf, report) = manuce_core::cover::export_cover_pdf(&book, gabarit)?;
            std::fs::write(&out, pdf)?;
            println!("{} : {}", if gabarit { "Gabarit" } else { "Couverture" }, out.display());
            println!("{}", report.summary);
            if let Some(dpi) = report.front_dpi {
                println!("Image de couverture : {} ppp", dpi.round());
            }
            for w in &report.warnings {
                println!("  ⚠ {w}");
            }
        }
        Command::Verifier { entree, rapide } => {
            let book = load(&entree)?;
            let issues = manuce_core::check::check(&book, !rapide);
            if issues.is_empty() {
                println!("Aucun problème détecté.");
            }
            for issue in &issues {
                let mark = match issue.severity {
                    Severity::Error => "⛔",
                    Severity::Warning => "⚠ ",
                    Severity::Info => "ℹ ",
                };
                let place = issue
                    .chapter
                    .map(|c| {
                        let ch = &book.chapters[c];
                        format!(" [{}]", ch.title.as_deref().unwrap_or(&ch.id))
                    })
                    .unwrap_or_default();
                println!("{mark} {}{place}", issue.message);
                if let Some(e) = &issue.excerpt {
                    println!("     {e}");
                }
                if issue.fix.is_some() {
                    println!("     (l'application Manuce peut le corriger en un clic)");
                }
            }
            let errors = issues.iter().filter(|i| i.severity == Severity::Error).count();
            if errors > 0 {
                bail!("{errors} problème{s} bloquant{s}", s = if errors > 1 { "s" } else { "" });
            }
        }
        Command::Extrait { entree, chapitres, lien, pdf, output } => {
            let sample = manuce_core::sample::sample_book(&load(&entree)?, chapitres, lien.as_deref())?;
            let ext = if pdf { "pdf" } else { "epub" };
            let out = output.unwrap_or_else(|| {
                let stem = entree.file_stem().and_then(|s| s.to_str()).unwrap_or("livre");
                entree.with_file_name(format!("{stem}-extrait.{ext}"))
            });
            let bytes = if pdf { manuce_core::export_pdf(&sample)?.pdf } else { manuce_core::export_epub(&sample)? };
            std::fs::write(&out, bytes)?;
            println!("Extrait : {}", out.display());
        }
        Command::Coffret { tomes, titre, couverture, isbn, sans_couvertures, boutique, output } => {
            let store = boutique.as_deref().map(parse_store).transpose()?;
            let volumes = tomes.iter().map(|p| load(p)).collect::<Result<Vec<_>>>()?;
            let mut base = volumes[0].clone();
            let saved = base.box_set.take();
            if volumes.len() == 1 && saved.is_none() {
                bail!("donnez au moins deux tomes");
            }
            // Les réglages enregistrés dans l'application servent si on ne donne que ce projet.
            let mut set = if volumes.len() == 1 { saved.unwrap_or_default() } else { BoxSet::default() };
            set.title = titre.unwrap_or(set.title);
            set.isbn = isbn.or(set.isbn);
            set.show_covers &= !sans_couvertures;
            if let Some(img) = couverture {
                set.cover_image = Some(std::path::absolute(&img)?.to_string_lossy().into_owned());
            }
            let done = if volumes.len() == 1 {
                base.box_set = Some(set);
                manuce_core::box_set::box_set_book(&base)?
            } else {
                manuce_core::box_set::assemble(&base, &set, &volumes)?
            };
            let out = output.unwrap_or_else(|| {
                let name = done.book.metadata.title.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "");
                tomes[0].with_file_name(format!("{}.epub", name.trim()))
            });
            std::fs::write(&out, manuce_core::export::epub::export_epub_for(&done.book, store)?)?;
            println!("Coffret : {} ({} tomes, {} mots)", out.display(), done.volumes, done.book.word_count());
            for w in &done.warnings {
                println!("  ⚠ {w}");
            }
        }
        Command::GrosCaracteres { entree, taille, format, isbn, couverture, out_dir } => {
            let mut book = load(&entree)?;
            let edition = book.large_print.get_or_insert_default();
            if let Some(t) = taille {
                if !(LargePrint::MIN_SIZE_PT..=LargePrint::MAX_SIZE_PT).contains(&t) {
                    bail!("--taille : de {} à {} points", LargePrint::MIN_SIZE_PT, LargePrint::MAX_SIZE_PT);
                }
                edition.font_size_pt = t;
            }
            if let Some(f) = format {
                edition.trim = parse_trim(&f)?;
            }
            if isbn.is_some() {
                edition.isbn = isbn;
            }
            let large = manuce_core::large_print::large_print_book(&book);
            let stem = entree.file_stem().and_then(|s| s.to_str()).unwrap_or("livre");
            let dir = out_dir.unwrap_or_else(|| entree.parent().map(Path::to_path_buf).unwrap_or_default());
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(&dir)?;
            }
            let path = dir.join(format!("{stem}-gros-caracteres.pdf"));
            let out = manuce_core::export_pdf(&large)?;
            std::fs::write(&path, &out.pdf)?;
            println!("PDF : {} ({} pages, {} pt)", path.display(), out.report.pages, large.settings.font_size_pt);
            for w in &out.report.warnings {
                println!("  ⚠ {w}");
            }
            if couverture {
                let path = dir.join(format!("{stem}-gros-caracteres-couverture.pdf"));
                let (pdf, report) = manuce_core::cover::export_cover_pdf(&large, false)?;
                std::fs::write(&path, pdf)?;
                println!("Couverture : {}\n{}", path.display(), report.summary);
                for w in &report.warnings {
                    println!("  ⚠ {w}");
                }
            }
        }
        Command::Word { projet, output, reference } => {
            let mut book = load(&projet)?;
            let path = output.unwrap_or_else(|| {
                let stem = projet.file_stem().and_then(|s| s.to_str()).unwrap_or("livre");
                projet.with_file_name(format!("{stem}-relecture.docx"))
            });
            if reference && !projet.extension().is_some_and(|e| e == "manuce" || e == "recto" || e == "json") {
                bail!("--reference demande un projet .manuce");
            }
            let same = |a: &Path, b: &Path| a.canonicalize().ok().is_some_and(|a| Some(a) == b.canonicalize().ok());
            if same(&path, &projet) || book.source.as_ref().is_some_and(|s| same(&path, Path::new(&s.path))) {
                bail!("{} est le fichier d'origine : choisissez un autre nom avec -o", path.display());
            }
            std::fs::write(&path, manuce_core::export::export_manuscript(&book, &path)?)?;
            println!("Manuscrit : {}", path.display());
            if reference {
                manuce_core::export::docx::adopt_as_manuscript(&mut book, &path)?;
                manuce_core::images::gather(&mut book, &projet);
                book.save(&projet)?;
                println!(
                    "C'est désormais le manuscrit du projet : `manuce reimport {}` appliquera les corrections.",
                    projet.display()
                );
            }
        }
        Command::Reimport { projet, manuscrit, simulation } => {
            let old = Book::load(&projet).with_context(|| format!("impossible d'ouvrir {}", projet.display()))?;
            let path = match manuscrit {
                Some(p) => p,
                None => PathBuf::from(
                    &old.source.as_ref().context("ce projet ne connaît pas son manuscrit : précisez --manuscrit")?.path,
                ),
            };
            let (mut book, report) = manuce_core::reimport::reimport_file(&old, &path)?;
            let list = |title: &str, items: &[String]| {
                if !items.is_empty() {
                    println!("{title} ({}) : {}", items.len(), items.join(", "));
                }
            };
            println!("Depuis {} :", path.display());
            list("  Modifiées", &report.updated);
            list("  Nouvelles", &report.added);
            list("  Retirées", &report.removed);
            println!("  Inchangées : {}", report.unchanged);
            list("  Titres renommés dans Manuce, conservés", &report.kept_titles);
            list("  ⚠ Corrections faites dans Manuce remplacées", &report.manuce_edits_lost);
            list("  ⚠ Coupes faites dans Manuce non retrouvées", &report.splits_lost);
            if simulation {
                println!("\nSimulation : rien n'a été enregistré.");
            } else {
                manuce_core::images::gather(&mut book, &projet);
                book.save(&projet)?;
                println!("\nProjet mis à jour : {}", projet.display());
            }
        }
        Command::Build {
            entree,
            epub,
            pdf,
            out_dir,
            theme,
            police,
            format,
            taille,
            titre,
            auteur,
            langue,
            boutique,
        } => {
            let mut book = load(&entree)?;
            if let Some(t) = theme {
                themes::get(&t)?;
                book.settings.theme = t;
            }
            if let Some(p) = police {
                if let Some(font) = themes::font(&p) {
                    book.settings.font = Some(font.id.into());
                } else if Path::new(&p).is_file() {
                    book.settings.custom_font = Some(manuce_core::fonts::choose(&[PathBuf::from(&p)])?);
                    book.settings.font = Some(themes::CUSTOM_FONT.into());
                } else {
                    let ids: Vec<_> = themes::FONTS.iter().map(|f| f.id).collect();
                    bail!("police inconnue « {p} » (polices : {}, ou un fichier .ttf ou .otf)", ids.join(", "));
                }
            }
            if let Some(f) = format {
                book.settings.trim = parse_trim(&f)?;
            }
            if let Some(s) = taille {
                book.settings.font_size_pt = s;
            }
            if let Some(t) = titre {
                book.metadata.title = t;
            }
            if let Some(a) = auteur {
                book.metadata.author = a;
            }
            if let Some(l) = langue {
                book.metadata.language = l;
            }
            let (epub, pdf) = if !epub && !pdf { (true, true) } else { (epub, pdf) };
            let dir = out_dir.unwrap_or_else(|| entree.parent().map(Path::to_path_buf).unwrap_or_default());
            std::fs::create_dir_all(&dir)?;
            let stem = entree.file_stem().and_then(|s| s.to_str()).unwrap_or("livre").to_string();

            if epub {
                let stores: Vec<Option<Store>> = match boutique.as_deref() {
                    None => vec![None],
                    Some("toutes") | Some("all") => std::iter::once(None).chain(Store::ALL.map(Some)).collect(),
                    Some(id) => vec![Some(Store::from_id(id).with_context(|| {
                        format!("boutique inconnue « {id} » (amazon, apple, kobo, google, barnes-noble, toutes)")
                    })?)],
                };
                for store in stores {
                    let suffix = store.map(|s| format!("-{}", s.id().replace('_', "-"))).unwrap_or_default();
                    let path = dir.join(format!("{stem}{suffix}.epub"));
                    std::fs::write(&path, manuce_core::export::epub::export_epub_for(&book, store)?)?;
                    println!("EPUB : {}", path.display());
                }
            }
            if pdf {
                let path = dir.join(format!("{stem}.pdf"));
                let out = manuce_core::export_pdf(&book)?;
                std::fs::write(&path, &out.pdf)?;
                println!(
                    "PDF  : {} ({} pages, {:.0} × {:.0} mm, marge intérieure {:.1} mm)",
                    path.display(),
                    out.report.pages,
                    out.report.width_mm,
                    out.report.height_mm,
                    out.report.inner_margin_mm
                );
                for w in &out.report.warnings {
                    println!("  ⚠ {w}");
                }
            }
        }
        Command::Apercu { entree, depuis, pages, out_dir } => {
            if depuis == 0 {
                bail!("les pages sont numérotées à partir de 1");
            }
            let book = load(&entree)?;
            let (svgs, report) = manuce_core::export::pdf::preview_svg(&book, depuis - 1, pages)?;
            std::fs::create_dir_all(&out_dir)?;
            for (i, svg) in svgs.iter().enumerate() {
                std::fs::write(out_dir.join(format!("page-{:03}.svg", depuis + i)), svg)?;
            }
            println!("{} pages exportées sur {} dans {}", svgs.len(), report.pages, out_dir.display());
        }
    }
    Ok(())
}
