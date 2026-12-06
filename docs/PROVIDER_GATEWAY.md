# Provider gateway (Phase 03)

Status: implemented and verified against local HTTP fixtures. Not verified against a hosted provider.

## 1. Boundary

Core domain types never reference a provider SDK. All protocol-specific JSON lives in `omega-provider/src/adapters`. The agent runtime (not yet implemented) will depend only on canonical types and `ProviderGateway`.

## 2. Canonical model

`CanonicalRequest` carries messages, typed roles, content parts, tool schemas, output limits, structured-output schema, and a stream flag. `CanonicalResponse` carries text, structured tool calls, normalized completion reason, and provider-reported usage. `StreamEvent` normalizes text deltas, tool-call deltas, usage, and completion.

Tool arguments returned by a model are validated as JSON but treated as untrusted data. Malformed JSON is preserved as a JSON string for the caller to reject; it is never executed.

## 3. Capability provenance

`ModelCapabilities` records every assertion with a source: `VendorDocumented`, `UserDeclared`, `Measured`, or `Unknown`. Defaults are conservative (all booleans false, windows 0, provenance Unknown). Nothing parses model names to guess capabilities. `ProviderGateway::check_capabilities` rejects a request *before* any network call when a required capability (streaming, tool calling, structured output, vision, file input) is not declared with evidence.

## 4. Credentials

`CredentialRef` contains only a provider id and a store key. `InMemorySecretStore` (tests) and `EnvSecretStore` (explicit environment reference) implement `SecretStore`. Stores have redacting `Debug` implementations. Secrets are inserted only into HTTP headers and never into errors, logs, canonical types, or model context. OS credential storage remains a pending research item.

## 5. Reliability

- `HttpTransport` sets a request timeout and supports cancellation through a `watch` receiver.
- Retries are bounded by `RetryPolicy::max_attempts` with exponential backoff and capped, caller-supplied jitter.
- Only transient transport errors are retried. A completed inference is never repeated as a side-effecting action, because inference itself is not side-effecting; side effects remain behind the Phase 02 authorization gate.
- SSE decoding tolerates fragmented chunks, ignores non-data fields, and emits `[DONE]` explicitly.

## 6. Adapters

| Adapter | Endpoint | Status |
|---|---|---|
| OpenAI-compatible Chat Completions | `POST {base_url}/chat/completions` | Complete: messages, tools, usage, errors, streaming |
| Anthropic Messages | `POST {base_url}/messages` | Complete: system, messages, `tool_use`/`tool_result`, usage, errors. Streaming returns typed `provider.stream_unsupported` |
| OpenAI Responses API | `/responses` | NOT IMPLEMENTED (research pending) |
| Gemini-compatible | `generateContent` | NOT IMPLEMENTED (research pending) |
| Local model servers | via OpenAI-compatible endpoint | Supported where the server implements Chat Completions; not separately verified |

## 7. Routing

`ProviderGateway::route` accepts an explicit provider id, a configured default, or the sole registered adapter. With multiple adapters and no explicit choice, routing returns `provider.routing_denied`. There is no silent fallback, no privacy/cost-driven switching, and no model-name-based selection.

## 8. Verification evidence

- 22 provider unit tests including capability provenance, SSE fragmentation, retry bounds, credential redaction, body normalization, and routing denial.
- 4 loopback HTTP integration tests: OpenAI complete (real HTTP request plus Authorization header assertion), OpenAI fragmented SSE streaming, Anthropic complete with tool-use normalization, and gateway capability gate blocking before HTTP.
- CLI `provider-check` verified a declared capability (exit 0) and rejected an undeclared one (`capability.unsupported`, exit 1).
- No hosted-provider test was run. Fixture evidence must not be described as live integration.

## 9. Limitations

- No Responses/Gemini adapters, no OS credential store, no provider-specific error taxonomy beyond status/code/message, no usage cost accounting, no prompt-caching integration, no streaming for Anthropic.
- Usage is reported as provider-reported only; the context engine's estimated usage remains separate.
- TLS is via rustls; certificate-store behaviour on each target platform is not yet verified.
