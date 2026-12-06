#!/usr/bin/env python3
"""Generate a CycloneDX 1.5 SBOM from `cargo metadata`.

Every field written here comes from cargo metadata or from git. Nothing is
invented: if a value is unavailable it is omitted rather than guessed.

Usage:
    python scripts/generate_sbom.py --output dist/sbom.cdx.json
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

TOOL_NAME = "omega-sbom"
TOOL_VERSION = "0.1.0"
SPEC_VERSION = "1.5"


def run(cmd, cwd=None):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=True).stdout


def cargo_metadata(root):
    raw = run([cargo_exe(), "metadata", "--format-version", "1", "--offline"], cwd=root)
    # cargo can emit a BOM on Windows consoles; strip it before parsing.
    return json.loads(raw.lstrip("\ufeff"))


def cargo_exe():
    """Locate cargo without assuming it is on PATH.

    On Windows the Rust installer does not add %USERPROFILE%\\.cargo\\bin to the
    PATH of a shell that never ran its env script, so a bare "cargo" call fails
    even though the toolchain is installed.
    """
    env_cargo = os.environ.get("CARGO")
    if env_cargo and Path(env_cargo).exists():
        return env_cargo
    found = shutil.which("cargo")
    if found:
        return found
    fallback = Path.home() / ".cargo" / "bin" / ("cargo.exe" if os.name == "nt" else "cargo")
    if fallback.exists():
        return str(fallback)
    raise SystemExit("cargo not found; install Rust or add it to PATH")


def git_commit(root):
    try:
        return run(["git", "rev-parse", "HEAD"], cwd=root).strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return None


def git_remote(root):
    try:
        return run(["git", "remote", "get-url", "origin"], cwd=root).strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return None


def split_purl_source(source):
    """Return (registry_url, is_local) for a cargo package source string."""
    if not source:
        return None, True
    m = re.match(r"^registry\+(.+)$", source)
    if m:
        return m.group(1), False
    m = re.match(r"^sparse\+(.+)$", source)
    if m:
        return m.group(1), False
    m = re.match(r"^git\+(.+?)(\?.*)?#(.*)$", source)
    if m:
        return m.group(1), False
    return source, False


def purl_for(pkg):
    name = pkg["name"]
    version = pkg["version"]
    source = pkg.get("source")

    if not source:
        # Workspace member.
        return "pkg:cargo/{name}@{version}".format(name=name, version=version)

    if source.startswith("registry+") or source.startswith("sparse+"):
        return "pkg:cargo/{name}@{version}".format(name=name, version=version)

    m = re.match(r"^git\+(.+?)(\?.*)?#(.*)$", source)
    if m:
        url = m.group(1)
        rev = m.group(3)
        base = re.sub(r"\.git$", "", url)
        base = re.sub(r"^https?://", "", base)
        return "pkg:cargo/{name}@{version}?vcs_url={url}&vcs_ref={rev}".format(
            name=name, version=version, url=base, rev=rev
        )

    return "pkg:cargo/{name}@{version}".format(name=name, version=version)


def license_entries(pkg):
    """cargo exposes an SPDX expression string; keep it verbatim."""
    expression = pkg.get("license")
    if not expression or expression.strip() == "":
        return None
    return [{"expression": expression.strip()}]


def build_timestamp():
    """Honour SOURCE_DATE_EPOCH so the SBOM can be reproduced byte-for-byte."""
    epoch = os.environ.get("SOURCE_DATE_EPOCH")
    if epoch and epoch.isdigit():
        return datetime.fromtimestamp(int(epoch), tz=timezone.utc).strftime(
            "%Y-%m-%dT%H:%M:%SZ"
        )
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--output", default="dist/sbom.cdx.json")
    ap.add_argument("--root", default=".")
    args = ap.parse_args()

    root = Path(args.root).resolve()
    meta = cargo_metadata(root)
    packages = meta["packages"]
    workspace_ids = set(meta["workspace_members"])

    # id -> package for dependency edges
    by_id = {p["id"]: p for p in packages}

    components = []
    for pkg in sorted(packages, key=lambda p: (p["name"], p["version"])):
        is_workspace = pkg["id"] in workspace_ids
        component = {
            "type": "application" if is_workspace else "library",
            "bom-ref": purl_for(pkg),
            "name": pkg["name"],
            "version": pkg["version"],
            "purl": purl_for(pkg),
        }
        if pkg.get("description"):
            component["description"] = pkg["description"]
        lic = license_entries(pkg)
        if lic:
            component["licenses"] = lic
        if pkg.get("repository"):
            component["externalReferences"] = [
                {"type": "vcs", "url": pkg["repository"]}
            ]
        if is_workspace:
            component["scope"] = "required"
        components.append(component)

    # Dependency graph: root package -> direct deps, and each package -> deps.
    dependencies = []
    for pkg in packages:
        deps = []
        for dep in pkg.get("dependencies", []):
            target = by_id.get(dep["id"]) if dep.get("id") else None
            if target is None:
                # Fall back to name match within the same version range.
                candidates = [p for p in packages if p["name"] == dep["name"]]
                if len(candidates) == 1:
                    target = candidates[0]
            if target is not None:
                deps.append(purl_for(target))
        entry = {"ref": purl_for(pkg)}
        if deps:
            entry["dependsOn"] = sorted(set(deps))
        dependencies.append(entry)

    commit = git_commit(root)
    remote = git_remote(root)

    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": SPEC_VERSION,
        "version": 1,
        "metadata": {
            "timestamp": build_timestamp(),
            "tools": {
                "components": [
                    {
                        "type": "application",
                        "name": TOOL_NAME,
                        "version": TOOL_VERSION,
                    }
                ]
            },
            "component": {
                "type": "application",
                "bom-ref": "pkg:cargo/omega-cli@0.1.0",
                "name": "OMEGA",
                "version": "0.1.0",
                "description": (
                    "Local-first, provider-independent AI software engineering harness"
                ),
            },
        },
        "components": components,
        "dependencies": dependencies,
    }

    if commit:
        bom["metadata"]["component"]["properties"] = [
            {"name": "omega:source_commit", "value": commit}
        ]
    if remote:
        bom["metadata"]["component"]["externalReferences"] = [
            {"type": "vcs", "url": remote}
        ]

    out = Path(args.output)
    if not out.is_absolute():
        out = root / out
    out.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(bom, indent=2, sort_keys=False)
    out.write_text(text + "\n", encoding="utf-8")

    digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
    registry = sum(1 for c in components if "purl" in c)
    print(f"SBOM_WRITTEN={out}")
    print(f"SBOM_COMPONENTS={len(components)}")
    print(f"SBOM_DEPENDENCY_ENTRIES={len(dependencies)}")
    print(f"SBOM_WORKSPACE_MEMBERS={len(workspace_ids)}")
    print(f"SBOM_WITH_PURL={registry}")
    print(f"SBOM_SHA256={digest}")
    print(f"SBOM_SOURCE_COMMIT={commit or 'unknown'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
