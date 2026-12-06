# Platform support

Status: Phase 00 targets. **No platform compatibility is claimed as verified except the build host noted below.**

## 1. Priority order (from the directive)

1. Windows x86_64
2. Linux x86_64
3. Linux ARM64
4. macOS ARM64 and x86_64 (subject to verification)
5. Android ARM64 (only through an explicitly designed platform adapter, if required)

## 2. Verified environment

| Item | Evidence |
|---|---|
| Build host | Windows, host triple `x86_64-pc-windows-msvc` (rustup output) |
| Toolchain | rustc/cargo 1.100.1 |
| Linker | Standalone Rust binary compiled and executed successfully on this host; `cl.exe`/`link.exe` were not on PATH |
| Git | 2.56.0.windows.1 |
| Python | 3.14.6 (available but not required by the core harness) |
| Node | v24.18.0 (available but not required by the core harness) |
| Workspace build | `cargo check --workspace --all-targets`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --release` all exited 0 on Windows x86_64 (Phase 01) |
| Bundled SQLite | `rusqlite 0.43.0` with `bundled` compiled `libsqlite3-sys 0.40.0` successfully on this host; 3 storage tests passed |
| Process-group execution | `command-group 5.0.1` created a Windows job object; live test reported `pgid=Some(...)` and exit code 0 (Phase 02) |
| Terminal backend | `portable-pty 0.9.0` native backend created a ConPTY session on Windows; output, bounded scrollback, resize and close were verified (Phase 02) |
| Provider transport | `reqwest 0.13.5` with rustls compiled and served loopback HTTP/1.1 requests on Windows x86_64; four fixture integration tests passed (Phase 03) |
| Agent persistence | SQLite schema version 2 migrated successfully and `agent-demo` reported `checkpoints=1` on Windows x86_64 (Phase 04) |
| Repository/memory | SQLite schema version 3 migrated; 85 files indexed and a memory record round-tripped on Windows x86_64 (Phase 06) |
| Browser | Headless Chrome CDP session succeeded on Windows x86_64: DOM, accessibility, screenshot digest and console events (Phase 08) |

No other platform has been built or tested. Linux/macOS/Android rows are targets only. In particular, `bundled` SQLite behaviour, Unix PTY semantics, Unix process-group termination, Windows canonical path representation, browser backend availability, and rustls certificate-store behaviour must be re-verified on each target before any compatibility claim.

## 3. Platform differences to account for

| Area | Windows | Linux | macOS | Android |
|---|---|---|---|---|
| Terminal | ConPTY | PTY | PTY | not applicable to host harness |
| Process-tree termination | Job Objects (lifecycle only, not a sandbox) | process groups / cgroups | process groups | application sandbox |
| Credential storage | Credential Manager | keyring/secret service | Keychain | Keystore |
| Filesystem | junctions, case-insensitivity, reserved names | symlinks, case sensitivity | case-insensitive default | scoped storage |
| Sandboxing | restricted tokens / AppContainer | namespaces/seccomp (requires capability audit) | sandbox profile | application sandbox |
| Executable installation | PATH/user install dirs | user bin dirs | app bundle | packaging restrictions |

## 4. Verification policy

- A platform moves from "target" to "verified" only after `cargo test --workspace` and the platform-specific integration suite pass on that platform, with the exact command and host recorded in a phase report.
- Do not claim identical security properties across platforms.
- If an isolation guarantee cannot be enforced on a platform, the operation must be rejected there (fail closed), not silently downgraded.
- `proot` is not a hardened sandbox. Process groups and Job Objects alone are not security sandboxes.
