# Complete tools & skills catalogue (Phase 17)

Status: parsed, validated and integrated on Windows x86_64. The source PDF is the reference edition dated 29 Nov 2026.

## 1. Source of truth

`scripts/parse_catalogue.py` extracts the PDF with `pypdf` and produces:

- `config/catalogue/tools.json` — 468 tool descriptors
- `config/catalogue/skills.json` — 347 skill descriptors
- `config/catalogue/catalogue.json` — validated totals and per-category counts

The parser is deterministic and validates declared-vs-parsed counts per category. A wrapped heading ("game development / skills") required folding continuation lines into the category title; that is handled explicitly.

## 2. Verification of the source totals

| Field | Catalogue | Reference |
|---|---:|---:|
| Tools | 468 | 468 |
| Skills | 347 | 347 |
| Starred tools | 111 | 171 total starred |
| Starred skills | 60 | 171 total starred |
| Tool categories | 24 | 24 |
| Skill categories | 17 | 17 |
| Tool-skill pairings | 12 | 12 |

## 3. Rust registry

`omega-catalogue` loads the JSON, enforces the totals, rejects duplicate ids and mismatched category counts, and exposes:

- `ToolEntry` with id, purpose, category, starred marker, `ImplementationStatus`, required permissions, and a canonical input schema derived from the source category.
- `SkillEntry` with id, purpose, category and starred marker.
- Deterministic `discover_tools` / `discover_skills` with exact-id, id-substring, purpose and starred scoring.
- `status_counts` reporting implemented, aliased and descriptor-only entries.
- `validate_skill_packages` that parses generated packages with `omega-skills`.
- The twelve documented tool-skill pairings as typed constants.

## 4. Honest implementation status

The reference explicitly states identifiers are proposed interfaces and skill package names, not claims that every implementation exists. OMEGA follows that rule:

- `Alias` — equivalent behavior already exists under a different local capability id (83 entries).
- `Planned` — descriptor only, with schema and provenance, no execution claim in the catalogue layer (385 entries).

The separate `omega-toolkit` layer now gives **174** catalogue ids real local execution paths regardless of their catalogue status marker; `omega tool-audit` reports the exact count. The catalogue marker remains a statement about the original registry; the toolkit audit is live execution evidence.

No descriptor grants permission. Every actual invocation still goes through `omega-policy`.

## 5. Generated skill packages

`scripts/generate_skill_packages.py` produced **347** SKILL.md packages under `skills/`, one per catalogue entry:

- names are slugified to the Agent Skills convention and match their directory names (347 unique);
- frontmatter contains description, version, source, original catalogue name, category and starred marker;
- bodies use one of 17 category-specific four-step procedures plus explicit constraints that skills grant no permissions and tool output is untrusted;
- all 347 packages were parsed successfully by `omega-skills::SkillRegistry` in a test.

## 6. Verification evidence

```
python scripts/parse_catalogue.py <pdf> config/catalogue
→ {"tools": 468, "skills": 347, "starred_tools": 111,
   "starred_skills": 60, "tool_categories": 24, "skill_categories": 17}

python scripts/generate_skill_packages.py config/catalogue/skills.json skills
→ {"generated": 347, "unique_names": 347}

cargo test -p omega-catalogue
→ 4 passed; 0 failed

omega catalogue --text read_file
→ tools=468 skills=347 implemented=0 aliases=83 descriptor_only=385
→ read_file [1. Filesystem tools] Read complete or partial files.
```

Full workspace gates passed after integration.
