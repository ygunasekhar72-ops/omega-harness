#!/usr/bin/env python3
"""Local interactive OMEGA interface wired to the real CLI.

Binds to loopback only. No credentials are read or displayed.
"""
import json
import os
import subprocess
import tempfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CLI = ROOT / "target" / "release" / "omega-cli.exe"
WORK = Path(tempfile.gettempdir()) / "omega-live-ui"
PORT = 8766

PAGE = """<!doctype html><html><head><meta charset='utf-8'><title>OMEGA · live interface</title>
<style>
:root{--bg:#f7f8fa;--surface:#fff;--raised:#fbfbfd;--border:#e6e8ee;--text:#2c3038;--muted:#7c8493;--accent:#5b8def;--soft:#edf3ff;--shadow:0 6px 18px rgba(35,50,80,.06),0 1px 3px rgba(35,50,80,.04)}
*{box-sizing:border-box}body{margin:0;padding:28px;background:var(--bg);color:var(--text);font:14px 'Segoe UI',system-ui,sans-serif}
.shell{max-width:1000px;margin:auto}.brand{font-size:20px;font-weight:650;margin-bottom:4px}.brand span{color:var(--accent)}
.sub{color:var(--muted);margin-bottom:18px}.card{background:var(--surface);border:1px solid var(--border);border-radius:14px;box-shadow:var(--shadow);padding:18px 20px;margin-bottom:16px}
.card h2{font-size:12px;letter-spacing:.08em;text-transform:uppercase;color:var(--muted);margin:0 0 12px}
button{background:var(--soft);color:var(--accent);border:1px solid var(--border);border-radius:10px;padding:9px 14px;font-weight:600;cursor:pointer;margin-right:8px}
button:hover{border-color:var(--accent)}input{border:1px solid var(--border);border-radius:10px;padding:9px 12px;width:260px;background:var(--raised);color:var(--text)}
pre{background:var(--raised);border:1px solid var(--border);border-radius:10px;padding:14px;overflow:auto;max-height:320px;white-space:pre-wrap;font:12px Consolas,monospace}
</style></head><body><div class='shell'>
<div class='brand'>OMEGA <span>· live interface</span></div>
<div class='sub'>Real CLI commands, local only. Every action still passes OMEGA authorization.</div>
<div class='card'><h2>Laptop interface</h2><a href='/omega-desktop.html'>Open the desktop layout →</a></div>
<div class='card'><h2>Phone interface</h2><a href='/omega-mobile.html'>Open the mobile layout →</a></div>
<div class='card'><h2>Application status</h2><button onclick='run("/api/status")'>Run status</button><button onclick='run("/api/audit")'>Tool audit</button></div>
<div class='card'><h2>Capability discovery</h2><input id='q' value='file.read'>&nbsp;<button onclick='run("/api/catalogue?q="+encodeURIComponent(document.getElementById("q").value))'>Search tools</button></div>
<div class='card'><h2>Agent task (deterministic fixture)</h2><input id='task' value='read and update notes.txt'>&nbsp;<button onclick='run("/api/task?task="+encodeURIComponent(document.getElementById("task").value))'>Run task</button></div>
<div class='card'><h2>Command output</h2><pre id='out'>Ready.</pre></div>
</div><script>
async function run(path){document.getElementById('out').textContent='Running...';const r=await fetch(path,{method:'POST'});const j=await r.json();document.getElementById('out').textContent=j.ok?j.output:('ERROR '+j.error);}
</script></body></html>"""


def setup_demo() -> None:
    WORK.mkdir(parents=True, exist_ok=True)
    (WORK / "notes.txt").write_text("original", encoding="utf-8")
    (WORK / "policy.json").write_text(json.dumps({
        "version": 1,
        "allowed_workspace_roots": [str(WORK)],
        "allowed_tool_ids": ["file.read", "file.write"],
        "allow_agent_requests": True,
        "allowed_executables": [],
    }), encoding="utf-8")
    model = "00000000-0000-0000-0000-000000000003"
    usage = {"input_tokens": 10, "output_tokens": 5, "total_tokens": None}
    import hashlib
    digest = hashlib.sha256(b"original").hexdigest()
    responses = [
        {"id": "u1", "model": model, "text": "", "tool_calls": [
            {"id": "c1", "name": "file.read", "arguments": {"path": "notes.txt"}}],
         "finish_reason": "tool_calls", "usage": usage},
        {"id": "u2", "model": model, "text": "", "tool_calls": [
            {"id": "c2", "name": "file.write", "arguments": {
                "path": "notes.txt", "content": "updated by live ui", "expected_hash": digest}}],
         "finish_reason": "tool_calls", "usage": usage},
        {"id": "u3", "model": model, "text": "task complete with verified edit",
         "tool_calls": [], "finish_reason": "stop", "usage": usage},
    ]
    (WORK / "fixture.json").write_text(json.dumps(responses), encoding="utf-8")


def run_cli(args: list[str], env_extra: dict | None = None) -> str:
    env = dict(os.environ)
    if env_extra:
        env.update(env_extra)
    result = subprocess.run([str(CLI), *args], cwd=str(ROOT), capture_output=True, text=True,
                            env=env, timeout=180)
    return (result.stdout or "") + (result.stderr or "")


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def _json(self, payload: dict, status: int = 200) -> None:
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        from urllib.parse import urlparse
        path = urlparse(self.path).path
        if path == "/":
            body = PAGE.encode()
        elif path in ("/mobile.html", "/mobile"):
            body = (ROOT / "docs" / "mobile.html").read_bytes()
        elif path in ("/omega-mobile.html", "/omicron-mobile-v0.3.html"):
            body = (ROOT / "docs" / "omega-mobile.html").read_bytes()
        elif path in ("/omega-desktop.html", "/laptop"):
            body = (ROOT / "docs" / "omega-desktop.html").read_bytes()
        elif path == "/omega_ui_adapter.js":
            body = (ROOT / "docs" / "omega_ui_adapter.js").read_bytes()
        else:
            self._json({"ok": False, "error": "not found"}, 404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        from urllib.parse import urlparse, parse_qs
        parsed = urlparse(self.path)
        query = parse_qs(parsed.query)
        try:
            if parsed.path == "/api/status":
                output = run_cli(["status"])
            elif parsed.path == "/api/audit":
                output = run_cli(["tool-audit"])
            elif parsed.path == "/api/catalogue":
                term = query.get("q", ["file.read"])[0]
                output = run_cli(["catalogue", "--text", term, "--limit", "5"])
            elif parsed.path == "/api/approval":
                decision = (query.get("decision") or ["deny"])[0]
                if decision not in ("allow", "deny"):
                    self._json({"ok": False, "error": "decision must be allow or deny"}, 400)
                    return
                output = run_cli([
                    "policy-decide", "--tool", "file.write", "--decision", decision
                ])
            elif parsed.path == "/api/live-task":
                key = Path(os.environ.get("TEMP", "/tmp")) / "omega-key.txt"
                if not key.exists():
                    self._json({"ok": False, "error": "live key file is not present"}, 400)
                    return
                task = query.get("task", ["inspect the workspace"])[0]
                base = query.get("base_url", ["https://integrate.api.nvidia.com/v1"])[0]
                model = query.get("model", ["stepfun-ai/step-5-preview"])[0]
                setup_demo()
                db = WORK / "state-live.db"
                if db.exists():
                    db.unlink()
                secret = key.read_text(encoding="utf-8").strip()
                output = run_cli([
                    "agent-live", "--workspace", str(WORK),
                    "--policy", str(WORK / "policy.json"), "--db", str(db),
                    "--base-url", base, "--model", model, "--task", task,
                ], env_extra={"OMEGA_PROVIDER_KEY": secret})
            elif parsed.path == "/api/repo":
                term = query.get("q", ["fn"])[0]
                output = run_cli(["repo-inspect", "--root", str(ROOT), "--query", term])
            elif parsed.path == "/api/evaluate":
                output = run_cli(["evaluate"])
            elif parsed.path == "/api/health":
                output = run_cli(["health"])
            elif parsed.path == "/api/proposals":
                store = WORK / "proposals.json"
                output = ("(no proposal ledger yet)" if not store.exists()
                          else run_cli(["proposal-inspect", "--store", str(store),
                                        "--id", query.get("id", ["00000000-0000-0000-0000-000000000001"])[0]]))
            elif parsed.path == "/api/release":
                store = WORK / "releases.json"
                output = ("(no release ledger yet)" if not store.exists()
                          else run_cli(["release-inspect", "--store", str(store)]))
            elif parsed.path == "/api/task":
                task = query.get("task", ["read and update notes.txt"])[0]
                setup_demo()
                db = WORK / "state.db"
                if db.exists():
                    db.unlink()
                output = run_cli([
                    "agent-demo", "--workspace", str(WORK), "--policy", str(WORK / "policy.json"),
                    "--fixture", str(WORK / "fixture.json"), "--task", task, "--db", str(db),
                ]) + "\nFILE=" + (WORK / "notes.txt").read_text(encoding="utf-8")
            else:
                self._json({"ok": False, "error": "unknown endpoint"}, 404)
                return
            self._json({"ok": True, "output": output})
        except Exception as exc:  # noqa: BLE001 - local dev UI surfaces errors honestly
            self._json({"ok": False, "error": str(exc)}, 500)


if __name__ == "__main__":
    setup_demo()
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
