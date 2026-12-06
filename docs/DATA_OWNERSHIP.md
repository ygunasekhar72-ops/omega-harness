# Data ownership and privacy

Status: Phase 00 policy; enforcement not yet implemented.

## 1. Local-first guarantee

OMEGA runs on the user's device. Local functionality requires no account, no proprietary backend, no hosted orchestration, no cloud database, and no compulsory analytics or telemetry. The core binary must not require a Python interpreter to start.

Remote inference is the only inherent network dependency, and it occurs only when the user explicitly configures a provider and starts a task that needs it.

## 2. Disclosure of transmitted information

The following may be sent to a configured provider when a task runs:

- the system/task instructions and current user request,
- selected repository files and symbol excerpts,
- conversation history within the configured budget,
- tool schemas and tool results included in context,
- retrieved memory and skill instructions included in context.

The following must never be sent:

- provider credentials belonging to a different origin,
- OS credential-store values for any provider (only references are used internally),
- unrelated projects' data,
- audit/signing material.

The UI must present this disclosure before first use of a configured provider. This is a requirement, not a claim of current implementation.

## 3. User-controlled data

The user controls and can export or delete:

- projects and workspace configuration,
- sessions, messages, tasks, plans, and checkpoints,
- provider configuration (not raw credentials in plaintext files),
- installed capabilities (tools, skills, plugins, MCP servers),
- permissions and approval records,
- resource budgets,
- improvement proposals and candidate artifacts,
- releases and backups,
- local history and audit records.

## 4. Credential handling

- Use OS credential storage where available; expose only opaque references to the runtime.
- Never place raw credentials in model context, plugin input, agent-controlled commands, ordinary logs, or error messages.
- No automatic forwarding of credentials across origins.
- Provider endpoints are configured through an explicit protected flow.
- Diagnostic exports must not include credentials or private conversation content by default. Redaction is a supplementary filter, not a guarantee.

## 5. Project isolation

Memory, indexes, and artifacts are scoped to a project. Cross-project retrieval requires explicit authorization and is denied by default. Global user memory contains preferences only, never project source or secrets.

## 6. Retention and deletion

Each persistent record category has a retention policy. Deletion must remove the record and its derived artifacts (or explicitly detach them with user consent). Backups are user-controlled and are not silently created or uploaded.
