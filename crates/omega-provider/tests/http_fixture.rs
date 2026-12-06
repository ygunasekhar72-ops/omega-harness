//! Deterministic loopback HTTP integration tests.
//!
//! These verify real HTTP requests and parsing against a local fixture server.
//! They are NOT evidence of a live hosted provider integration.

use futures_util::StreamExt;
use omega_provider::{
    ProviderGateway, RegisteredAdapter,
    adapters::anthropic::AnthropicAdapter,
    adapters::openai::OpenAiCompatibleAdapter,
    capabilities::{CapabilityAssertion, CapabilityProfile, CapabilitySource, ModelCapabilities},
    credentials::{CredentialRef, InMemorySecretStore},
    model::{CanonicalRequest, Role, StreamEvent},
    retry::RetryPolicy,
};
use omega_types::{ModelId, ProviderId};
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::watch,
    task::JoinHandle,
};

const SECRET: &str = "fixture-secret-value";

struct Fixture {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|pos| pos + 4)
}

fn content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

async fn fixture(body: String, content_type: &'static str, chunks: Vec<String>) -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept");
        let mut buffer = Vec::new();
        let mut scratch = [0u8; 2048];
        let header_end = loop {
            let read = socket.read(&mut scratch).await.expect("read");
            if read == 0 {
                return;
            }
            buffer.extend_from_slice(&scratch[..read]);
            if let Some(end) = find_header_end(&buffer) {
                break end;
            }
        };
        let required = header_end + content_length(&String::from_utf8_lossy(&buffer[..header_end]));
        while buffer.len() < required {
            let read = socket.read(&mut scratch).await.expect("read body");
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&scratch[..read]);
        }
        captured
            .lock()
            .expect("lock")
            .push(String::from_utf8_lossy(&buffer[..header_end]).into_owned());

        let payloads = if chunks.is_empty() {
            vec![body]
        } else {
            chunks
        };
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nConnection: close\r\n\
             Transfer-Encoding: chunked\r\n\r\n"
        )
        .into_bytes();
        for payload in payloads {
            response.extend_from_slice(format!("{:X}\r\n", payload.len()).as_bytes());
            response.extend_from_slice(payload.as_bytes());
            response.extend_from_slice(b"\r\n");
        }
        response.extend_from_slice(b"0\r\n\r\n");
        socket.write_all(&response).await.expect("write");
    });
    Fixture {
        base_url: format!("http://{address}/v1"),
        requests,
        task,
    }
}

fn store(provider: ProviderId) -> Arc<InMemorySecretStore> {
    Arc::new(InMemorySecretStore::with(provider, "PROVIDER_KEY", SECRET))
}

fn request(model: ModelId) -> CanonicalRequest {
    let mut request = CanonicalRequest::new(model, "inspect the repository");
    request.messages.insert(
        0,
        omega_provider::model::Message::text(Role::System, "be concise"),
    );
    request
}

#[tokio::test]
async fn openai_complete_uses_real_http_and_normalizes_response() {
    let provider = ProviderId::new();
    let model = ModelId::new();
    let body = json!({
        "id": "chatcmpl-fixture",
        "choices": [{
            "index": 0,
            "finish_reason": "stop",
            "message": {"role": "assistant", "content": "repository inspected"}
        }],
        "usage": {"prompt_tokens": 12, "completion_tokens": 3, "total_tokens": 15}
    })
    .to_string();
    let fixture = fixture(body, "application/json", Vec::new()).await;
    let adapter = OpenAiCompatibleAdapter::new(
        &fixture.base_url,
        CredentialRef::new(provider, "PROVIDER_KEY"),
        store(provider),
        Duration::from_secs(2),
        RetryPolicy::default(),
    )
    .expect("adapter");
    let (_cancel_tx, mut cancel) = watch::channel(false);

    let response = adapter
        .complete(&request(model), &mut cancel)
        .await
        .expect("complete");
    assert_eq!(response.id, "chatcmpl-fixture");
    assert_eq!(response.text.as_deref(), Some("repository inspected"));
    assert_eq!(response.usage.expect("usage").total_tokens, Some(15));

    let headers = fixture.requests.lock().expect("lock")[0].clone();
    let lower = headers.to_ascii_lowercase();
    assert!(lower.contains(&format!("authorization: bearer {SECRET}").to_ascii_lowercase()));
    fixture.task.await.expect("fixture task");
}

#[tokio::test]
async fn openai_stream_handles_fragmented_sse_events() {
    let provider = ProviderId::new();
    let model = ModelId::new();
    let first =
        "data: {\"choices\":[{\"delta\":{\"content\":\"repo\"},\"finish_reason\":null}]}\n\n"
            .to_owned();
    let second =
        "data: {\"choices\":[{\"delta\":{\"content\":\"sitory\"},\"finish_reason\":\"stop\"}]}\n\n"
            .to_owned();
    let third =
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2}}\n\n"
            .to_owned();
    let fourth = "data: [DONE]\n\n".to_owned();
    let fixture = fixture(
        String::new(),
        "text/event-stream",
        vec![first, second, third, fourth],
    )
    .await;
    let adapter = OpenAiCompatibleAdapter::new(
        &fixture.base_url,
        CredentialRef::new(provider, "PROVIDER_KEY"),
        store(provider),
        Duration::from_secs(2),
        RetryPolicy::default(),
    )
    .expect("adapter");
    let mut request = request(model);
    request.stream = true;
    let (_cancel_tx, mut cancel) = watch::channel(false);

    let mut events = Vec::new();
    let mut stream = adapter.stream(&request, &mut cancel).await.expect("stream");
    while let Some(event) = stream.next().await {
        events.push(event.expect("event"));
    }
    let text: String = events
        .iter()
        .filter_map(|event| match event {
            StreamEvent::TextDelta(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, "repository");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, StreamEvent::Usage(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, StreamEvent::Done { .. }))
    );
    fixture.task.await.expect("fixture task");
}

#[tokio::test]
async fn anthropic_complete_normalizes_tool_use_blocks() {
    let provider = ProviderId::new();
    let model = ModelId::new();
    let body = json!({
        "id": "msg_fixture",
        "content": [
            {"type": "text", "text": "using tool"},
            {"type": "tool_use", "id": "toolu_1", "name": "search", "input": {"query": "rust"}}
        ],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 20, "output_tokens": 7}
    })
    .to_string();
    let fixture = fixture(body, "application/json", Vec::new()).await;
    let adapter = AnthropicAdapter::new(
        &fixture.base_url,
        CredentialRef::new(provider, "PROVIDER_KEY"),
        store(provider),
        Duration::from_secs(2),
        RetryPolicy::default(),
    )
    .expect("adapter");
    let (_cancel_tx, mut cancel) = watch::channel(false);

    let response = adapter
        .complete(&request(model), &mut cancel)
        .await
        .expect("complete");
    assert_eq!(response.text.as_deref(), Some("using tool"));
    assert_eq!(response.tool_calls[0].name, "search");
    let headers = fixture.requests.lock().expect("lock")[0]
        .clone()
        .to_ascii_lowercase();
    assert!(headers.contains("x-api-key: fixture-secret-value"));
    assert!(headers.contains("anthropic-version: 2023-06-01"));
    fixture.task.await.expect("fixture task");
}

#[tokio::test]
async fn gateway_blocks_undeclared_capabilities_before_http() {
    let provider = ProviderId::new();
    let model = ModelId::new();
    let fixture = fixture(
        json!({"id":"x","choices":[{"finish_reason":"stop","message":{"content":"ok"}}]})
            .to_string(),
        "application/json",
        Vec::new(),
    )
    .await;
    let mut gateway = ProviderGateway::new();
    gateway.register(RegisteredAdapter {
        provider,
        adapter: Box::new(
            OpenAiCompatibleAdapter::new(
                &fixture.base_url,
                CredentialRef::new(provider, "PROVIDER_KEY"),
                store(provider),
                Duration::from_secs(2),
                RetryPolicy::default(),
            )
            .expect("adapter"),
        ),
    });
    // Register conservative capabilities: no provenance for tool calling.
    gateway.register_capabilities(CapabilityProfile {
        provider,
        model,
        capabilities: ModelCapabilities {
            streaming: CapabilityAssertion::new(true, CapabilitySource::VendorDocumented),
            tool_calling: CapabilityAssertion::new(false, CapabilitySource::Unknown),
            ..Default::default()
        },
    });
    let mut request = request(model);
    request.tools.push(omega_provider::model::ToolSpec {
        name: "search".to_owned(),
        description: None,
        input_schema: json!({"type": "object"}),
    });
    let (_cancel_tx, mut cancel) = watch::channel(false);
    let err = gateway
        .complete(None, &request, &mut cancel)
        .await
        .expect_err("undeclared capability must be blocked");
    assert_eq!(err.code(), "capability.unsupported");
}
