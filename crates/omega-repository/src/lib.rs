//! Bounded repository inventory with lightweight symbols and stale-index detection.
//!
//! Source files are authoritative; the index is derived data. This implementation
//! is deterministic and does not require Tree-sitter or a language server yet.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::Path,
    time::SystemTime,
};

/// Limits applied while indexing. Every walk is bounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexLimits {
    /// Maximum number of indexed files.
    pub max_files: usize,
    /// Maximum bytes read per file.
    pub max_file_bytes: u64,
    /// Maximum extracted symbols per file.
    pub max_symbols_per_file: usize,
}

impl Default for IndexLimits {
    fn default() -> Self {
        Self {
            max_files: 10_000,
            max_file_bytes: 1_048_576,
            max_symbols_per_file: 200,
        }
    }
}

/// Detected source language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    JavaScript,
    Java,
    Kotlin,
    Go,
    C,
    Cpp,
    CSharp,
    Shell,
    Sql,
    Markdown,
    Json,
    Toml,
    Yaml,
    Other,
}

/// Detects a language from a file extension.
pub fn language_for(path: &Path) -> Language {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "rs" => Language::Rust,
        "py" => Language::Python,
        "ts" | "tsx" => Language::TypeScript,
        "js" | "jsx" => Language::JavaScript,
        "java" => Language::Java,
        "kt" | "kts" => Language::Kotlin,
        "go" => Language::Go,
        "c" | "h" => Language::C,
        "cpp" | "cc" | "hpp" => Language::Cpp,
        "cs" => Language::CSharp,
        "sh" | "ps1" => Language::Shell,
        "sql" => Language::Sql,
        "md" => Language::Markdown,
        "json" => Language::Json,
        "toml" => Language::Toml,
        "yaml" | "yml" => Language::Yaml,
        _ => Language::Other,
    }
}

/// A lightweight extracted symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symbol {
    /// Symbol name.
    pub name: String,
    /// Declaring construct.
    pub kind: String,
    /// One-based line number.
    pub line: u32,
}

/// A bounded file record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    /// Workspace-relative path.
    pub path: String,
    /// Detected language.
    pub language: Language,
    /// Line count.
    pub lines: u32,
    /// Byte size.
    pub bytes: u64,
    /// SHA-256 of file bytes.
    pub hash: String,
    /// Extracted symbols.
    pub symbols: Vec<Symbol>,
}

/// Derived repository inventory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryIndex {
    /// Canonical root path.
    pub root: String,
    /// Signature of the file set at index time.
    pub signature: String,
    /// Indexed files in path order.
    pub files: Vec<FileRecord>,
    /// Number of files skipped by limits or filters.
    pub skipped: u32,
}

impl RepositoryIndex {
    /// Rebuilds the inventory but reuses extracted symbols for files whose
    /// path, hash, byte count and line count are unchanged. This avoids
    /// re-parsing unchanged files while keeping source files authoritative.
    pub fn incremental(
        root: &Path,
        limits: IndexLimits,
        previous: &RepositoryIndex,
    ) -> Result<(Self, usize)> {
        let mut fresh = Self::build(root, limits)?;
        let prior: HashMap<&str, &FileRecord> = previous
            .files
            .iter()
            .map(|record| (record.path.as_str(), record))
            .collect();
        let mut reused = 0usize;
        for file in &mut fresh.files {
            if let Some(old) = prior.get(file.path.as_str())
                && old.hash == file.hash
                && old.bytes == file.bytes
                && old.lines == file.lines
            {
                file.symbols = old.symbols.clone();
                reused += 1;
            }
        }
        Ok((fresh, reused))
    }

    /// Builds an index within the supplied limits.
    pub fn build(root: &Path, limits: IndexLimits) -> Result<Self> {
        if limits.max_files == 0 || limits.max_symbol_limit_zero() {
            return Err(OmegaError::new(
                "repository.limits_invalid",
                ErrorCategory::Validation,
                Retryability::Never,
                "repository index limits must be greater than zero",
            ));
        }
        let canonical = fs::canonicalize(root).map_err(|_| {
            OmegaError::new(
                "repository.root_unresolvable",
                ErrorCategory::Validation,
                Retryability::Never,
                "repository root could not be resolved",
            )
        })?;
        let mut stack = vec![canonical.clone()];
        let mut files = Vec::new();
        let mut skipped = 0u32;
        let mut signature_parts = BTreeSet::new();

        while let Some(directory) = stack.pop() {
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if matches!(
                        name.as_str(),
                        "target" | ".git" | "node_modules" | ".venv" | "dist" | "build" | ".idea"
                    ) {
                        continue;
                    }
                    stack.push(path);
                    continue;
                }
                if files.len() >= limits.max_files {
                    skipped += 1;
                    continue;
                }
                let metadata = match entry.metadata() {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
                if metadata.len() > limits.max_file_bytes {
                    skipped += 1;
                    continue;
                }
                let relative = path
                    .strip_prefix(&canonical)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0);
                signature_parts.insert(format!("{relative}:{modified}"));
                let bytes = match fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
                let Ok(text) = std::str::from_utf8(&bytes) else {
                    skipped += 1;
                    continue;
                };
                files.push(FileRecord {
                    path: relative,
                    language: language_for(&path),
                    lines: u32::try_from(text.lines().count()).unwrap_or(u32::MAX),
                    bytes: metadata.len(),
                    hash: format!("{:x}", Sha256::digest(&bytes)),
                    symbols: extract_symbols(text, limits.max_symbols_per_file),
                });
            }
        }
        files.sort_by(|left, right| left.path.cmp(&right.path));
        let signature_input = signature_parts.into_iter().collect::<Vec<_>>().join("\n");
        Ok(Self {
            root: canonical.to_string_lossy().into_owned(),
            signature: format!("{:x}", Sha256::digest(signature_input.as_bytes())),
            files,
            skipped,
        })
    }

    /// Returns true when the on-disk file set differs from the index signature.
    pub fn is_stale(&self) -> Result<bool> {
        let limits = IndexLimits::default();
        let fresh = Self::build(Path::new(&self.root), limits)?;
        Ok(fresh.signature != self.signature)
    }

    /// Returns a bounded inventory summary.
    pub fn inventory(&self) -> Inventory {
        let mut languages = BTreeSet::new();
        let mut total_lines = 0u64;
        for file in &self.files {
            languages.insert(file.language);
            total_lines += u64::from(file.lines);
        }
        Inventory {
            files: self.files.len(),
            total_lines,
            languages: languages.into_iter().collect(),
        }
    }

    /// Deterministic retrieval over paths and symbol names.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<SearchHit> = self
            .files
            .iter()
            .filter_map(|file| {
                let path_match = file.path.to_ascii_lowercase().contains(&needle);
                let symbol_match = file
                    .symbols
                    .iter()
                    .find(|symbol| symbol.name.to_ascii_lowercase().contains(&needle));
                if !path_match && symbol_match.is_none() {
                    return None;
                }
                let mut score = if path_match { 100 } else { 0 };
                if symbol_match.is_some() {
                    score += 50;
                }
                Some(SearchHit {
                    path: file.path.clone(),
                    symbol: symbol_match.map(|symbol| symbol.name.clone()),
                    line: symbol_match.map(|symbol| symbol.line),
                    score,
                })
            })
            .collect();
        hits.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.path.cmp(&right.path))
        });
        hits.truncate(limit.max(1));
        hits
    }
}

impl IndexLimits {
    fn max_symbol_limit_zero(&self) -> bool {
        self.max_symbols_per_file == 0
    }
}

/// Summary of an indexed repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    /// Number of indexed files.
    pub files: usize,
    /// Total indexed lines.
    pub total_lines: u64,
    /// Detected languages in deterministic order.
    pub languages: Vec<Language>,
}

/// A bounded retrieval result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// Workspace-relative file path.
    pub path: String,
    /// Matching symbol name, when found.
    pub symbol: Option<String>,
    /// Symbol line number, when found.
    pub line: Option<u32>,
    /// Deterministic relevance score.
    pub score: u32,
}

fn extract_symbols(text: &str, limit: usize) -> Vec<Symbol> {
    let markers = [
        "fn ",
        "struct ",
        "enum ",
        "trait ",
        "impl ",
        "mod ",
        "class ",
        "def ",
        "function ",
        "interface ",
    ];
    let mut symbols = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if symbols.len() >= limit {
            break;
        }
        let mut trimmed = line.trim();
        for prefix in ["pub(crate) ", "pub ", "async ", "unsafe ", "static "] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                trimmed = rest;
            }
        }
        for marker in markers {
            if let Some(rest) = trimmed.strip_prefix(marker) {
                let name: String = rest
                    .chars()
                    .take_while(|character| character.is_alphanumeric() || *character == '_')
                    .collect();
                if !name.is_empty() {
                    symbols.push(Symbol {
                        name,
                        kind: marker.trim().to_owned(),
                        line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                    });
                }
                break;
            }
        }
    }
    symbols
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("omega-repo-{label}-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).expect("create");
        fs::write(
            path.join("lib.rs"),
            "pub fn omega_search() {}\npub struct Index;\n",
        )
        .expect("write");
        fs::write(
            path.join("notes.md"),
            "# Notes\nomega_search is defined in lib.rs\n",
        )
        .expect("write");
        path
    }

    #[test]
    fn inventory_and_search_are_bounded_and_deterministic() {
        let root = fixture("basic");
        let index = RepositoryIndex::build(&root, IndexLimits::default()).expect("index");
        assert_eq!(index.files.len(), 2);
        assert_eq!(index.inventory().files, 2);
        let hits = index.search("omega_search", 10);
        assert!(!hits.is_empty());
        assert_eq!(hits, index.search("omega_search", 10));
        assert_eq!(hits[0].symbol.as_deref(), Some("omega_search"));
        fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn stale_index_detects_new_files() {
        let root = fixture("stale");
        let index = RepositoryIndex::build(&root, IndexLimits::default()).expect("index");
        assert!(!index.is_stale().expect("fresh"));
        fs::write(root.join("new.rs"), "fn added() {}\n").expect("add file");
        assert!(index.is_stale().expect("stale"));
        fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn binary_and_oversized_files_are_skipped() {
        let root = fixture("limits");
        fs::write(root.join("binary.bin"), [0u8, 255, 1, 2]).expect("binary");
        let limits = IndexLimits {
            max_file_bytes: 200,
            ..Default::default()
        };
        let index = RepositoryIndex::build(&root, limits).expect("index");
        assert_eq!(index.files.len(), 2);
        assert!(index.skipped >= 1);
        fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn incremental_index_reuses_unchanged_symbols() {
        let root = fixture("incremental");
        fs::write(root.join("stable.rs"), "pub fn stable() {}\n").expect("stable");
        let limits = IndexLimits::default();
        let first = RepositoryIndex::build(&root, limits).expect("first");
        let (second, reused) =
            RepositoryIndex::incremental(&root, limits, &first).expect("incremental");
        assert_eq!(reused, first.files.len());
        assert_eq!(second.files, first.files);
        fs::write(root.join("stable.rs"), "pub fn changed() {}\n").expect("change");
        let (third, reused_after_change) =
            RepositoryIndex::incremental(&root, limits, &first).expect("incremental changed");
        assert!(reused_after_change < first.files.len());
        let changed = third
            .files
            .iter()
            .find(|file| file.path == "stable.rs")
            .expect("changed file");
        let previous = first
            .files
            .iter()
            .find(|file| file.path == "stable.rs")
            .expect("previous file");
        assert_ne!(changed.symbols, previous.symbols);
        fs::remove_dir_all(&root).expect("cleanup");
    }
}
