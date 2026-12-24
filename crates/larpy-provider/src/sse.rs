//! Incremental Server-Sent Events parser.

const MAX_PROBE_CHARS: usize = 4096;

/// Incremental SSE parser that yields `data:` payloads and keeps a bounded
/// probe of pre-data raw lines so non-SSE error bodies can be reported.
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    data_lines: Vec<String>,
    probe: Vec<String>,
    probe_size: usize,
    saw_data: bool,
    first_line: bool,
}

impl SseParser {
    pub fn new() -> Self {
        Self {
            first_line: true,
            ..Self::default()
        }
    }

    /// Feed a chunk of response bytes and return complete `data` payloads.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(chunk);
        let mut payloads = Vec::new();
        let mut start = 0usize;
        let mut index = 0usize;
        while index < self.buffer.len() {
            let byte = self.buffer[index];
            if byte == b'\n' {
                let line = String::from_utf8_lossy(&self.buffer[start..index]).into_owned();
                self.process_line(&line, &mut payloads);
                index += 1;
                start = index;
            } else if byte == b'\r' {
                if index + 1 >= self.buffer.len() {
                    // Could be a split CRLF; wait for the next chunk.
                    break;
                }
                let line = String::from_utf8_lossy(&self.buffer[start..index]).into_owned();
                self.process_line(&line, &mut payloads);
                if self.buffer[index + 1] == b'\n' {
                    index += 2;
                } else {
                    index += 1;
                }
                start = index;
            } else {
                index += 1;
            }
        }
        if start > 0 {
            self.buffer.drain(..start);
        }
        payloads
    }

    /// Flush any remaining buffered line/data at end of stream.
    pub fn finish(&mut self) -> Vec<String> {
        let mut payloads = Vec::new();
        if !self.buffer.is_empty() {
            let line = String::from_utf8_lossy(&self.buffer).into_owned();
            let line = line.trim_end_matches('\r').to_string();
            self.buffer.clear();
            self.process_line(&line, &mut payloads);
        }
        if !self.data_lines.is_empty() {
            payloads.push(self.data_lines.join("\n"));
            self.data_lines.clear();
        }
        payloads
    }

    pub fn probe_lines(&self) -> &[String] {
        &self.probe
    }

    pub fn saw_data(&self) -> bool {
        self.saw_data
    }

    fn process_line(&mut self, raw_line: &str, payloads: &mut Vec<String>) {
        let mut line = raw_line;
        if self.first_line {
            self.first_line = false;
            if let Some(stripped) = line.strip_prefix('\u{feff}') {
                line = stripped;
            }
        }
        if !self.saw_data && self.probe_size < MAX_PROBE_CHARS {
            self.probe.push(line.to_string());
            self.probe_size += line.len() + 1;
        }
        if line.is_empty() {
            if !self.data_lines.is_empty() {
                payloads.push(self.data_lines.join("\n"));
                self.data_lines.clear();
            }
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let Some((field, value)) = line.split_once(':') else {
            return;
        };
        if field != "data" {
            return;
        }
        if !self.saw_data {
            self.saw_data = true;
            self.probe.clear();
            self.probe_size = 0;
        }
        let value = value.strip_prefix(' ').unwrap_or(value);
        self.data_lines.push(value.to_string());
    }
}
