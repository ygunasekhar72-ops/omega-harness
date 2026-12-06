//! Fragment-tolerant server-sent event decoder.

/// Accumulates partial UTF-8/SSE chunks and emits complete `data:` payloads.
#[derive(Debug, Default)]
pub struct SseDecoder {
    buffer: String,
}

impl SseDecoder {
    /// Creates an empty decoder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds a chunk and returns complete data payloads in order.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer.push_str(&String::from_utf8_lossy(chunk));
        self.drain_complete()
    }

    /// Flushes a final unterminated data line at end of stream.
    pub fn finish(&mut self) -> Vec<String> {
        if self.buffer.trim().is_empty() {
            self.buffer.clear();
            return Vec::new();
        }
        let remaining = std::mem::take(&mut self.buffer);
        Self::extract_lines(&remaining)
    }

    fn drain_complete(&mut self) -> Vec<String> {
        let mut events = Vec::new();
        while let Some(position) = self.buffer.find('\n') {
            let line: String = self.buffer.drain(..=position).collect();
            let trimmed = line.trim_end_matches(['\n', '\r']);
            if let Some(payload) = trimmed.strip_prefix("data:") {
                events.push(payload.strip_prefix(' ').unwrap_or(payload).to_owned());
            }
            // `event:`, `id:`, `retry:` and comments are intentionally ignored.
        }
        events
    }

    fn extract_lines(text: &str) -> Vec<String> {
        text.lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|payload| payload.strip_prefix(' ').unwrap_or(payload).to_owned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_fragmented_data_lines() {
        let mut decoder = SseDecoder::new();
        let mut events = Vec::new();
        events.extend(decoder.push(b"data: {\"a\":"));
        events.extend(decoder.push(b"1}\r\n\r\n"));
        events.extend(decoder.push(b"data: [DONE]\n\n"));
        assert_eq!(events, vec!["{\"a\":1}".to_owned(), "[DONE]".to_owned()]);
    }

    #[test]
    fn ignores_comments_and_non_data_fields() {
        let mut decoder = SseDecoder::new();
        let events = decoder.push(b": keepalive\n\nevent: message\ndata: hello\n\n");
        assert_eq!(events, vec!["hello".to_owned()]);
    }

    #[test]
    fn finish_flushes_unterminated_line() {
        let mut decoder = SseDecoder::new();
        assert!(decoder.push(b"data: partial").is_empty());
        assert_eq!(decoder.finish(), vec!["partial".to_owned()]);
        assert!(decoder.finish().is_empty());
    }
}
