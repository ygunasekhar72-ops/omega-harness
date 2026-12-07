//! SKILL.md-compatible skill packages with progressive disclosure.
//!
//! Skills carry procedural knowledge only. A skill never grants a permission:
//! any tool it mentions must still pass the trusted authorization gateway.

use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

const MAX_NAME_LENGTH: usize = 64;
const MAX_DESCRIPTION_LENGTH: usize = 1024;
const MAX_BODY_LINES: usize = 500;

/// Metadata loaded at discovery time (Stage A, ~100 tokens per skill).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillMetadata {
    /// Lowercase hyphenated skill name; must match its directory name.
    pub name: String,
    /// Description covering what the skill does and when to use it.
    pub description: String,
    /// Version from the optional `metadata.version` field.
    pub version: Option<String>,
    /// Optional license declaration.
    pub license: Option<String>,
    /// Optional environment compatibility declaration.
    pub compatibility: Option<String>,
    /// Experimental pre-approved tool names; still subject to policy.
    pub allowed_tools: Vec<String>,
    /// Directory containing the skill package.
    pub root: PathBuf,
}

/// A fully loaded skill body (Stage D) with bounded resource references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillPackage {
    /// Skill metadata.
    pub metadata: SkillMetadata,
    /// Markdown instructions from SKILL.md.
    pub instructions: String,
    /// Supporting resource paths, one level deep.
    pub resources: Vec<PathBuf>,
}

fn invalid(reason: &'static str) -> OmegaError {
    OmegaError::new(
        "skill.invalid",
        ErrorCategory::Validation,
        Retryability::AfterUserAction,
        "skill package is invalid",
    )
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

fn unquote(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Parses a SKILL.md file into metadata and body.
pub fn parse_skill(root: &Path, content: &str) -> Result<SkillPackage> {
    let content = content.strip_prefix("\u{feff}").unwrap_or(content);
    if !content.starts_with("---\n") && !content.starts_with("---\r\n") {
        return Err(invalid("missing YAML frontmatter"));
    }
    let remainder = content
        .strip_prefix("---\n")
        .unwrap_or_else(|| content.strip_prefix("---\r\n").expect("checked above"));
    let end = remainder
        .find("\n---")
        .ok_or_else(|| invalid("unterminated frontmatter"))?;
    let frontmatter = &remainder[..end];
    let body = remainder[end + 4..]
        .strip_prefix('\n')
        .or_else(|| remainder[end + 4..].strip_prefix("\r\n"))
        .unwrap_or(&remainder[end + 4..]);

    let mut name = String::new();
    let mut description = String::new();
    let mut version = None;
    let mut license = None;
    let mut compatibility = None;
    let mut allowed_tools = Vec::new();
    let mut in_metadata = false;

    for line in frontmatter.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "metadata:" {
            in_metadata = true;
            continue;
        }
        let (key, value) = line
            .split_once(':')
            .ok_or_else(|| invalid("malformed frontmatter line"))?;
        let key = key.trim();
        let raw = unquote(value);
        if in_metadata && line.starts_with(' ') {
            if key == "version" {
                version = Some(raw);
            }
            continue;
        }
        match key {
            "name" => name = raw,
            "description" => description = raw,
            "license" => license = Some(raw),
            "compatibility" => compatibility = Some(raw),
            "allowed-tools" => {
                allowed_tools = raw.split_whitespace().map(str::to_owned).collect();
            }
            "metadata" => in_metadata = true,
            _ => {}
        }
    }

    validate_name(&name)?;
    let directory = root
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if directory != name {
        return Err(invalid("name must match the parent directory"));
    }
    if description.is_empty() || description.len() > MAX_DESCRIPTION_LENGTH {
        return Err(invalid("description must be 1-1024 characters"));
    }
    if body.lines().count() > MAX_BODY_LINES {
        return Err(invalid("SKILL.md body exceeds 500 lines"));
    }

    let mut resources = Vec::new();
    for folder in ["scripts", "references", "assets"] {
        let directory = root.join(folder);
        if let Ok(entries) = std::fs::read_dir(&directory) {
            for entry in entries.flatten() {
                resources.push(entry.path());
            }
        }
    }
    resources.sort();

    Ok(SkillPackage {
        metadata: SkillMetadata {
            name,
            description,
            version,
            license,
            compatibility,
            allowed_tools,
            root: root.to_path_buf(),
        },
        instructions: body.to_owned(),
        resources,
    })
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > MAX_NAME_LENGTH
        || name.starts_with('-')
        || name.ends_with('-')
        || name.contains("--")
        || !name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
    {
        return Err(invalid("invalid skill name"));
    }
    Ok(())
}

/// Registry of discovered skill metadata. Bodies load only on demand.
#[derive(Debug, Default)]
pub struct SkillRegistry {
    skills: HashMap<String, SkillPackage>,
}

impl SkillRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Discovers skills in a directory whose children contain SKILL.md files.
    pub fn discover(&mut self, root: &Path) -> Result<usize> {
        let entries = std::fs::read_dir(root).map_err(|_| invalid("skill root is not readable"))?;
        let mut discovered = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let manifest = path.join("SKILL.md");
            let Ok(content) = std::fs::read_to_string(&manifest) else {
                continue;
            };
            let package = parse_skill(&path, &content)?;
            self.skills.insert(package.metadata.name.clone(), package);
            discovered += 1;
        }
        Ok(discovered)
    }

    /// Returns lightweight metadata for all discovered skills.
    pub fn metadata(&self) -> Vec<SkillMetadata> {
        let mut values: Vec<SkillMetadata> = self
            .skills
            .values()
            .map(|package| package.metadata.clone())
            .collect();
        values.sort_by(|left, right| left.name.cmp(&right.name));
        values
    }

    /// Loads the full body and resource references for one skill.
    pub fn load(&self, name: &str) -> Result<SkillPackage> {
        self.skills.get(name).cloned().ok_or_else(|| {
            OmegaError::new(
                "skill.not_found",
                ErrorCategory::NotFound,
                Retryability::Never,
                "skill is not registered",
            )
        })
    }

    /// Returns the number of discovered skills.
    pub fn len(&self) -> usize {
        self.skills.len()
    }

    /// Returns true when no skills are registered.
    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(label: &str, name: &str) -> PathBuf {
        // Counter first: a clock reading is not unique across threads on macOS.
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "omega-skill-{label}-{}-{seq}-{nonce}",
            std::process::id()
        ));
        let skill = path.join(name);
        std::fs::create_dir_all(skill.join("references")).expect("create");
        path
    }

    #[test]
    fn parses_valid_skill_and_lists_resources() {
        let root = dir("valid", "code-review");
        std::fs::write(
            root.join("code-review/SKILL.md"),
            "---\nname: code-review\ndescription: Review code for correctness and security. Use when reviewing changes.\nlicense: Apache-2.0\ncompatibility: OMEGA\nmetadata:\n  version: \"1.0\"\nallowed-tools: omega.read omega.search\n---\n# Procedure\n1. Read the diff.\n",
        )
        .expect("write");
        std::fs::write(root.join("code-review/references/GUIDE.md"), b"guide").expect("write");
        let mut registry = SkillRegistry::new();
        assert_eq!(registry.discover(&root).expect("discover"), 1);
        let package = registry.load("code-review").expect("load");
        assert_eq!(package.metadata.version.as_deref(), Some("1.0"));
        assert_eq!(package.metadata.allowed_tools.len(), 2);
        assert_eq!(package.resources.len(), 1);
        assert!(package.instructions.contains("Read the diff"));
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn rejects_invalid_names_and_long_bodies() {
        let root = dir("invalid", "Bad_Name");
        let content = "---\nname: Bad_Name\ndescription: test description\n---\nbody\n";
        assert!(parse_skill(&root.join("Bad_Name"), content).is_err());

        let long = format!(
            "---\nname: code-review\ndescription: test description\n---\n{}\n",
            "line\n".repeat(501)
        );
        let valid_root = dir("long", "code-review");
        assert!(parse_skill(&valid_root.join("code-review"), &long).is_err());
        std::fs::remove_dir_all(&root).expect("cleanup");
        std::fs::remove_dir_all(&valid_root).expect("cleanup");
    }

    #[test]
    fn load_missing_skill_is_typed() {
        let registry = SkillRegistry::new();
        assert_eq!(
            registry.load("missing").expect_err("missing").code(),
            "skill.not_found"
        );
    }
}
