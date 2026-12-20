//! Versions d'un projet : des instantanés datés et compressés, pour pouvoir
//! revenir à l'état d'hier, de la semaine dernière, ou d'avant un réimport.
//!
//! Chaque livre a son dossier de versions (l'application le range dans son
//! dossier de données, sous l'identifiant du livre). Une version est un fichier
//! `<horodatage>.json.gz` qui contient le livre complet ; `index.json` résume
//! la liste pour l'afficher sans tout décompresser (il est reconstruit s'il
//! manque ou s'il est abîmé).
//!
//! Pour que le dossier ne grossisse pas sans fin, les versions anciennes sont
//! éclaircies : sur les dernières 24 heures, une version par tranche de
//! 10 minutes (et toutes les versions « avant… ») ; jusqu'à 30 jours, une par
//! jour ; au-delà, une par semaine.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};

use crate::Error;
use crate::model::Book;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Délai minimal entre deux versions automatiques.
pub const AUTO_INTERVAL_MS: i64 = 10 * MINUTE;

/// Pourquoi la version a été créée.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VersionKind {
    /// À l'ouverture du projet : l'état avant la séance de travail.
    Open,
    /// Pendant le travail, au plus une toutes les 10 minutes.
    Auto,
    /// Demandée par l'auteur.
    Manual,
    BeforeReimport,
    BeforeReplace,
    BeforeFix,
    BeforeRestore,
}

impl VersionKind {
    /// Les versions « avant une opération » sont gardées plus longtemps.
    pub fn is_milestone(self) -> bool {
        !matches!(self, VersionKind::Open | VersionKind::Auto)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VersionInfo {
    /// Identifiant : l'horodatage en millisecondes.
    pub id: String,
    pub time_ms: i64,
    pub kind: VersionKind,
    pub title: String,
    pub words: usize,
    pub chapters: usize,
    /// Empreinte du contenu, pour ne pas enregistrer deux fois le même état.
    pub hash: String,
}

#[derive(Serialize, Deserialize)]
struct VersionFile {
    info: VersionInfo,
    book: Book,
}

pub struct VersionStore {
    dir: PathBuf,
}

/// FNV-1a 64 bits : stable d'une version de Rust à l'autre.
fn hash(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

impl VersionStore {
    pub fn new(dir: impl Into<PathBuf>) -> VersionStore {
        VersionStore { dir: dir.into() }
    }

    /// Dossier des versions d'un livre, sous `root`.
    pub fn for_book(root: &Path, book: &Book) -> VersionStore {
        VersionStore::for_identifier(root, &book.metadata.identifier)
    }

    /// Dossier des versions du livre d'identifiant `identifier`, sous `root`.
    pub fn for_identifier(root: &Path, identifier: &str) -> VersionStore {
        let id: String = identifier
            .trim_start_matches("urn:uuid:")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
            .collect();
        VersionStore::new(root.join(if id.is_empty() { "sans-identifiant".into() } else { id }))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn index_path(&self) -> PathBuf {
        self.dir.join("index.json")
    }

    fn file_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json.gz"))
    }

    /// Les versions, de la plus récente à la plus ancienne.
    pub fn list(&self) -> Result<Vec<VersionInfo>, Error> {
        if !self.dir.exists() {
            return Ok(Vec::new());
        }
        let mut list = match std::fs::read_to_string(self.index_path()) {
            Ok(json) => serde_json::from_str::<Vec<VersionInfo>>(&json).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        // L'index doit correspondre aux fichiers présents ; sinon on le refait.
        let files = self.files()?;
        let consistent = list.len() == files.len() && list.iter().all(|v| files.contains(&v.id));
        if !consistent {
            list = files.iter().filter_map(|id| self.read(id).ok().map(|f| f.info)).collect();
            self.write_index(&mut list)?;
        }
        list.sort_by_key(|v| std::cmp::Reverse(v.time_ms));
        Ok(list)
    }

    fn files(&self) -> Result<Vec<String>, Error> {
        let mut ids = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if let Some(id) = name.strip_suffix(".json.gz")
                && id.chars().all(|c| c.is_ascii_digit())
            {
                ids.push(id.to_string());
            }
        }
        Ok(ids)
    }

    fn write_index(&self, list: &mut [VersionInfo]) -> Result<(), Error> {
        list.sort_by_key(|v| std::cmp::Reverse(v.time_ms));
        let tmp = self.dir.join("index.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(list)?)?;
        std::fs::rename(tmp, self.index_path())?;
        Ok(())
    }

    fn read(&self, id: &str) -> Result<VersionFile, Error> {
        let mut json = String::new();
        GzDecoder::new(std::fs::File::open(self.file_path(id))?).read_to_string(&mut json)?;
        Ok(serde_json::from_str(&json)?)
    }

    /// Le livre tel qu'il était dans cette version.
    pub fn load(&self, id: &str) -> Result<Book, Error> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return Err(Error::Format(crate::tr!("version inconnue : {id}", id = id)));
        }
        Ok(self.read(id)?.book)
    }

    /// Enregistre une version, sauf si le livre n'a pas changé depuis la
    /// dernière : on renvoie alors celle-ci. Éclaircit ensuite les anciennes.
    pub fn save(&self, book: &Book, kind: VersionKind, now_ms: i64) -> Result<VersionInfo, Error> {
        std::fs::create_dir_all(&self.dir)?;
        let content = serde_json::to_vec(&(&book.metadata, &book.settings, &book.cover, &book.chapters))?;
        let digest = hash(&content);
        let mut list = self.list()?;
        if let Some(last) = list.first()
            && last.hash == digest
        {
            return Ok(last.clone());
        }
        // Deux versions dans la même milliseconde : on décale.
        let time_ms = list.first().map_or(now_ms, |last| now_ms.max(last.time_ms + 1));
        let info = VersionInfo {
            id: time_ms.to_string(),
            time_ms,
            kind,
            title: book.metadata.title.clone(),
            words: book.word_count(),
            chapters: book.chapters.len(),
            hash: digest,
        };
        let file = VersionFile { info: info.clone(), book: book.clone() };
        let tmp = self.dir.join(format!("{}.tmp", info.id));
        let mut gz = GzEncoder::new(std::fs::File::create(&tmp)?, Compression::default());
        gz.write_all(&serde_json::to_vec(&file)?)?;
        gz.finish()?;
        std::fs::rename(&tmp, self.file_path(&info.id))?;
        list.insert(0, info.clone());
        let (keep, drop) = prune(list, now_ms);
        for v in &drop {
            let _ = std::fs::remove_file(self.file_path(&v.id));
        }
        let mut keep = keep;
        self.write_index(&mut keep)?;
        Ok(info)
    }

    /// Faut-il une nouvelle version automatique (la dernière a plus de 10 minutes) ?
    pub fn due(&self, now_ms: i64) -> bool {
        self.list().ok().and_then(|l| l.first().map(|v| now_ms - v.time_ms >= AUTO_INTERVAL_MS)).unwrap_or(true)
    }
}

/// Sépare les versions à garder de celles à supprimer (liste triée, plus récente d'abord).
fn prune(list: Vec<VersionInfo>, now_ms: i64) -> (Vec<VersionInfo>, Vec<VersionInfo>) {
    let mut keep: Vec<VersionInfo> = Vec::new();
    let mut drop = Vec::new();
    let mut seen: std::collections::HashSet<(u8, i64)> = std::collections::HashSet::new();
    for (i, v) in list.into_iter().enumerate() {
        let age = now_ms - v.time_ms;
        let bucket = if age < DAY {
            if v.kind.is_milestone() { None } else { Some((0, v.time_ms / AUTO_INTERVAL_MS)) }
        } else if age < 30 * DAY {
            Some((1, v.time_ms / DAY))
        } else {
            Some((2, v.time_ms / (7 * DAY)))
        };
        // La plus récente de chaque tranche est gardée (la liste est triée).
        let kept = i == 0 || bucket.is_none_or(|b| seen.insert(b));
        if kept { keep.push(v) } else { drop.push(v) }
    }
    (keep, drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Chapter, ChapterKind};

    fn book(text: &str) -> Book {
        let mut b = Book::new("Titre", "Autrice");
        b.metadata.identifier = "urn:uuid:essai".into();
        b.chapters = vec![Chapter {
            id: "ch-001".into(),
            kind: ChapterKind::Chapter,
            title: Some("Un".into()),
            subtitle: None,
            numbered: true,
            blocks: vec![Block::paragraph(text)],
            origin: None,
        }];
        b
    }

    fn temp_store(name: &str) -> VersionStore {
        let dir = std::env::temp_dir().join(format!("manuce-versions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        VersionStore::new(dir)
    }

    #[test]
    fn save_list_load_and_dedupe() {
        let store = temp_store("base");
        let t0 = 1_800_000_000_000;
        let a = store.save(&book("Il était une fois."), VersionKind::Open, t0).unwrap();
        // Même contenu : pas de nouvelle version.
        let again = store.save(&book("Il était une fois."), VersionKind::Auto, t0 + 20 * MINUTE).unwrap();
        assert_eq!(a, again);
        let b = store.save(&book("Il était deux fois."), VersionKind::Auto, t0 + 20 * MINUTE).unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.iter().map(|v| v.id.clone()).collect::<Vec<_>>(), vec![b.id.clone(), a.id.clone()]);
        assert_eq!(list[0].words, 4);
        assert_eq!(store.load(&a.id).unwrap().chapters[0].blocks[0].plain_text(), "Il était une fois.");
        // Index effacé : il est reconstruit à partir des fichiers.
        std::fs::remove_file(store.dir().join("index.json")).unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
        assert!(store.load("../secret").is_err());
        std::fs::remove_dir_all(store.dir()).unwrap();
    }

    #[test]
    fn old_versions_are_thinned_out() {
        let store = temp_store("prune");
        let t0 = 1_800_000_000_000;
        // Trois jours de travail, une version toutes les 4 minutes pendant 2 heures chaque jour.
        let mut n = 0;
        for day in 0..3 {
            for k in 0..30 {
                let t = t0 + day * DAY + k * 4 * MINUTE;
                store.save(&book(&format!("Version {n}")), VersionKind::Auto, t).unwrap();
                n += 1;
            }
        }
        let now = t0 + 2 * DAY + 29 * 4 * MINUTE;
        let list = store.list().unwrap();
        let today = list.iter().filter(|v| now - v.time_ms < DAY).count();
        let older = list.len() - today;
        assert!((12..=14).contains(&today), "{today} versions aujourd'hui");
        assert_eq!(older, 2, "une par jour pour les jours précédents");
        // L'état d'hier soir est toujours là.
        let yesterday = list.iter().find(|v| now - v.time_ms >= DAY).unwrap();
        assert_eq!(store.load(&yesterday.id).unwrap().chapters[0].blocks[0].plain_text(), "Version 59");
        // Une version « avant… » est gardée même si une autre suit de près.
        let m = store.save(&book("Avant réimport"), VersionKind::BeforeReimport, now + MINUTE).unwrap();
        store.save(&book("Après réimport"), VersionKind::Auto, now + 2 * MINUTE).unwrap();
        assert!(store.list().unwrap().iter().any(|v| v.id == m.id));
        assert_eq!(std::fs::read_dir(store.dir()).unwrap().count(), store.list().unwrap().len() + 1);
        std::fs::remove_dir_all(store.dir()).unwrap();
    }
}
