#!/usr/bin/env python3
"""Parse the OMEGA tools/skills PDF into validated JSON catalogues.

Usage: python scripts/parse_catalogue.py <pdf> <out_dir>
Deterministic: same PDF produces the same JSON (except source path omitted).
"""
import json
import re
import sys
from pathlib import Path

from pypdf import PdfReader

TOOL_SECTION = re.compile(r"^PART 1 / TOOLS\s*/\s*(\d+)$")
SKILL_SECTION = re.compile(r"^PART 2 / SKILLS\s*/\s*(\d+)$")
COUNT_LINE = re.compile(r"^(\d+) entries(?: • (\d+) starred differentiators)?$")
TOOL_NAME = re.compile(r"^[a-z0-9][a-z0-9_]*$")
SKILL_NAME = re.compile(r"^[a-z][a-z0-9-]*$")
STOP = (
    "AI AGENT HARNESS", "Implementation candidates:", "LSP and Tree-sitter",
    "OpenCode already supports", "Anthropic's parallel-agent", "Each language deserves",
    "PART 3", "RESEARCH REFERENCES",
)


def lines_from_pdf(pdf: Path) -> list[str]:
    reader = PdfReader(str(pdf))
    text = "\n\n".join(page.extract_text() or "" for page in reader.pages)
    return [line.strip() for line in text.splitlines()]


def parse_entries(lines: list[str], start: int, name_pattern: re.Pattern, is_skill: bool):
    entries = []
    starred = False
    index = start
    while index < len(lines):
        line = lines[index]
        if not line:
            index += 1
            continue
        if line.startswith("PART ") or line.startswith(STOP):
            break
        if line == "★":
            starred = True
            index += 1
            continue
        if name_pattern.fullmatch(line) and not line.isdigit() and line not in {"tool", "purpose", "skill", "capability", "entries"}:
            name = line
            purpose_parts = []
            index += 1
            while index < len(lines):
                candidate = lines[index]
                if not candidate:
                    index += 1
                    continue
                if candidate.startswith("PART ") or candidate.startswith(STOP) or candidate == "★":
                    break
                if name_pattern.fullmatch(candidate) and not candidate.isdigit() and candidate not in {"tool", "purpose", "skill", "capability"}:
                    break
                purpose_parts.append(candidate)
                index += 1
            purpose = " ".join(part for part in purpose_parts if part)
            entries.append({
                "id": name,
                "purpose": purpose,
                "starred": starred,
            })
            starred = False
            continue
        index += 1
    return entries


def parse_sections(lines: list[str]):
    tools, skills = [], []
    categories = {"tools": [], "skills": []}
    index = 0
    while index < len(lines):
        tool_match = TOOL_SECTION.match(lines[index])
        skill_match = SKILL_SECTION.match(lines[index])
        if not (tool_match or skill_match):
            index += 1
            continue
        is_tool = bool(tool_match)
        section_no = int((tool_match or skill_match).group(1))
        cursor = index + 1
        while cursor < len(lines) and not lines[cursor]:
            cursor += 1
        title_parts = [lines[cursor]] if cursor < len(lines) else []
        cursor += 1
        while cursor < len(lines) and not lines[cursor]:
            cursor += 1
        count_match = COUNT_LINE.match(lines[cursor]) if cursor < len(lines) else None
        # Some headings wrap (e.g. "game development" / "skills"); advance to
        # the declared-count line and fold wrapped text into the category title.
        while count_match is None and cursor + 1 < len(lines):
            title_parts.append(lines[cursor])
            cursor += 1
            while cursor < len(lines) and not lines[cursor]:
                cursor += 1
            count_match = COUNT_LINE.match(lines[cursor]) if cursor < len(lines) else None
        title = " ".join(part for part in title_parts if part)
        declared = int(count_match.group(1)) if count_match else 0
        declared_starred = int(count_match.group(2) or 0) if count_match else 0
        entries = parse_entries(lines, cursor + 1, TOOL_NAME if is_tool else SKILL_NAME, not is_tool)

        # Language section has bare language names; recover them explicitly.
        if section_no == 4 and not is_tool:
            languages = [
                "C", "C++", "Rust", "Go", "Python", "Java", "Kotlin", "Swift",
                "JavaScript", "TypeScript", "C#", "Dart", "Ruby", "PHP", "Lua",
                "Zig", "Assembly", "Julia", "R", "Scala", "Elixir", "Erlang",
                "Haskell", "OCaml", "SQL", "Bash", "PowerShell", "WebAssembly",
                "HTML and CSS", "WGSL / GLSL / HLSL",
            ]
            entries = [{"id": name, "purpose": f"Language-specific engineering skill for {name}.", "starred": False} for name in languages]

        category = {
            "number": section_no,
            "title": title,
            "declared_entries": declared,
            "declared_starred": declared_starred,
            "parsed_entries": len(entries),
        }
        categories["tools" if is_tool else "skills"].append(category)
        target = tools if is_tool else skills
        for entry in entries:
            item = dict(entry)
            item["category"] = section_no
            item["category_title"] = title
            target.append(item)
        index = cursor + 1
    return tools, skills, categories


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: parse_catalogue.py <pdf> <out_dir>", file=sys.stderr)
        return 2
    pdf = Path(sys.argv[1])
    out_dir = Path(sys.argv[2])
    out_dir.mkdir(parents=True, exist_ok=True)
    lines = lines_from_pdf(pdf)
    tools, skills, categories = parse_sections(lines)
    starred_tools = sum(1 for item in tools if item["starred"])
    starred_skills = sum(1 for item in skills if item["starred"])
    document = {
        "source": "AI Agent Harness Complete Tools & Skills Catalogue, 29 Nov 2026",
        "tool_count": len(tools),
        "skill_count": len(skills),
        "starred_tool_count": starred_tools,
        "starred_skill_count": starred_skills,
        "categories": categories,
    }
    (out_dir / "tools.json").write_text(json.dumps({"tools": tools}, indent=2), encoding="utf-8")
    (out_dir / "skills.json").write_text(json.dumps({"skills": skills}, indent=2), encoding="utf-8")
    (out_dir / "catalogue.json").write_text(json.dumps(document, indent=2), encoding="utf-8")
    print(json.dumps({
        "tools": len(tools),
        "skills": len(skills),
        "starred_tools": starred_tools,
        "starred_skills": starred_skills,
        "tool_categories": len(categories["tools"]),
        "skill_categories": len(categories["skills"]),
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
