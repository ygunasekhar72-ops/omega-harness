# Plugin and MCP integration (Phase 09)

Status: implemented and verified on Windows x86_64. No native library is loaded into the privileged core.

## 1. Plugin manifests

`PluginManifest` declares identity, numeric semver version, API compatibility, entry point, requested permissions, provided capability ids, supported platforms, resource limits and an integrity digest. Validation rejects malformed names, non-semver versions, unsupported API versions, empty entry points, missing integrity and zero runtime limits.

A manifest is a **request**, not a grant. `PluginRegistry::register` stores it as `Discovered`; `activate` requires an explicit subset of `requested_permissions` and rejects any grant the manifest did not request. Revoked or quarantined plugins cannot be reactivated. Only active plugins expose their capability ids.

## 2. MCP client

`omega-mcp` implements JSON-RPC 2.0 capability negotiation (`initialize` with protocol version 2025-06-18), `tools/list`, and `tools/call` behind an async `McpTransport` trait. Server tool descriptions and input schemas are explicitly untrusted data; they are never treated as instructions.

Every `tools/call` requires a `ToolPermit` bound to the exact tool name under a dedicated `McpToolCall` scope, issued by `omega-policy` from a user-authored allow-list. Provider credentials are never passed to MCP servers by this crate.

Servers default to disabled. `McpRegistry` supports explicit enable, disable and final revoke; enablement is per-server and observable.

## 3. Capability integration

Plugin-provided capability ids are returned by the registry for integration into `omega-capabilities` discovery. MCP tools are subject to the same permit-based authorization as built-in tools. Discovery never grants execution.

## 4. Verification evidence

- 3 `omega-plugins` tests: manifest validation, unrequested-permission rejection, explicit subset grants and revoke finality.
- 3 `omega-mcp` tests: negotiation/listing with a hostile description treated as data, permit-bound tool call plus mismatched-permit rejection, server default-disabled and revoke finality.
- CLI `plugin-validate` printed `plugin=sample-plugin version=1.0.0 api=1 requested_permissions=1` (exit 0).
- CLI `mcp-servers --enable filesystem` printed `filesystem: enabled`, `git: disabled` (exit 0).
- All workspace gates passed (112 tests, clippy clean).

## 5. Limits

No WASM component runtime, WASI sandbox, subprocess plugin host, real MCP stdio/HTTP transport, resource enforcement inside plugins, or signature verification of plugin packages yet. Those require the pending Wasmtime and platform-isolation research.
