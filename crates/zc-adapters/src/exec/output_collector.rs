//! Port of `apps/zcode-cli/packages/adapters/src/exec/output-collector.ts`: the collector of one
//! piped output stream of a generic (non-Bash) execution: the inline part up to its limit, a
//! tail for progress events, and an artifact file once the output is persisted.
//!
//! Difference from the TypeScript: the artifact is written synchronously with `std::fs::File`
//! (the original's write stream and its back-pressure pause of the source have no counterpart:
//! a write here returns once the bytes are written). A write error marks the artifact truncated,
//! as the stream's `error` event does.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use zc_contracts::interfaces::execution_port::{ExecutionPersistOutput, ExecutionStreamResult};

use super::output_encoding::decode_execution_output_buffer;

/// A persisted-output budget shared by the stdout and stderr collectors of one execution.
#[derive(Debug, Default)]
pub struct AggregatePersistedOutputBudget {
    /// Bytes written so far.
    pub bytes: i64,
    /// The limit.
    pub max_bytes: i64,
}

/// The options of a collector.
pub struct OutputCollectorOptions {
    /// The inline limit.
    pub max_inline_bytes: i64,
    /// The artifact limit.
    pub max_persisted_bytes: i64,
    /// The legacy output encoding.
    pub legacy_output_encoding: Option<String>,
    /// The size of the progress tail.
    pub max_tail_bytes: i64,
    /// Called once when the artifact limit is reached.
    pub on_persisted_limit: Option<Box<dyn FnOnce() + Send>>,
    /// The artifact file.
    pub output_path: Option<String>,
    /// When the output is persisted.
    pub persist_output: ExecutionPersistOutput,
    /// The shared budget.
    pub aggregate_persisted_budget: Option<Arc<Mutex<AggregatePersistedOutputBudget>>>,
}

/// One output stream's collector.
pub struct OutputCollector {
    chunks: Vec<u8>,
    max_persisted_bytes: i64,
    max_inline_bytes: i64,
    max_tail_bytes: i64,
    legacy_output_encoding: Option<String>,
    on_persisted_limit: Option<Box<dyn FnOnce() + Send>>,
    output_path: Option<String>,
    persist_output: ExecutionPersistOutput,
    aggregate_persisted_budget: Option<Arc<Mutex<AggregatePersistedOutputBudget>>>,
    stream: Option<File>,
    /// The artifact was opened and has been closed (the original keeps its closed stream).
    stream_closed: bool,
    artifact_bytes: i64,
    artifact_truncated: bool,
    inline_bytes: i64,
    persistence_active: bool,
    tail: Vec<u8>,
    total_bytes: i64,
    truncated: bool,
}

impl OutputCollector {
    /// A collector with the given limits.
    pub fn new(options: OutputCollectorOptions) -> OutputCollector {
        OutputCollector {
            chunks: Vec::new(),
            max_persisted_bytes: options.max_persisted_bytes.max(0),
            max_inline_bytes: options.max_inline_bytes.max(0),
            max_tail_bytes: options.max_tail_bytes.max(0),
            legacy_output_encoding: options.legacy_output_encoding,
            on_persisted_limit: options.on_persisted_limit,
            output_path: options.output_path,
            persist_output: options.persist_output,
            aggregate_persisted_budget: options.aggregate_persisted_budget,
            stream: None,
            stream_closed: false,
            artifact_bytes: 0,
            artifact_truncated: false,
            inline_bytes: 0,
            persistence_active: false,
            tail: Vec::new(),
            total_bytes: 0,
            truncated: false,
        }
    }

    /// Takes a chunk of the stream.
    pub fn append(&mut self, chunk: &[u8]) {
        let length = chunk.len() as i64;
        let should_start_persisting = self.persist_output == ExecutionPersistOutput::Always
            || (self.persist_output == ExecutionPersistOutput::OnTruncate
                && self.inline_bytes + length > self.max_inline_bytes);
        if should_start_persisting {
            self.activate_persistence();
        }

        self.total_bytes += length;
        self.append_tail(chunk);

        if self.inline_bytes >= self.max_inline_bytes {
            self.truncated = self.truncated || length > 0;
            if self.persistence_active {
                self.write_persisted(chunk);
            }
            return;
        }

        let remaining = self.max_inline_bytes - self.inline_bytes;
        let take = remaining.min(length) as usize;
        if take > 0 {
            self.chunks.extend_from_slice(&chunk[..take]);
            self.inline_bytes += take as i64;
        }
        if (take as i64) < length {
            self.truncated = true;
        }
        if self.persistence_active {
            self.write_persisted(chunk);
        }
    }

    /// Flushes and closes the artifact.
    pub fn close(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            let _ = stream.flush();
            self.stream_closed = true;
        }
    }

    /// The collected result.
    pub fn result(&self) -> ExecutionStreamResult {
        let has_artifact = self.stream.is_some() || self.stream_closed;
        ExecutionStreamResult {
            text: decode_execution_output_buffer(
                &self.chunks,
                self.legacy_output_encoding.as_deref(),
            ),
            bytes: self.total_bytes,
            truncated: self.truncated,
            artifact_path: if has_artifact {
                self.output_path.clone()
            } else {
                None
            },
            artifact_bytes: has_artifact.then_some(self.artifact_bytes),
            artifact_truncated: has_artifact.then_some(self.artifact_truncated),
        }
    }

    /// All bytes seen.
    pub fn bytes(&self) -> i64 {
        self.total_bytes
    }

    /// The decoded tail, `None` while empty.
    pub fn tail_text(&self) -> Option<String> {
        if self.tail.is_empty() {
            return None;
        }
        Some(decode_execution_output_buffer(
            &self.tail,
            self.legacy_output_encoding.as_deref(),
        ))
    }

    fn append_tail(&mut self, chunk: &[u8]) {
        if self.max_tail_bytes <= 0 || chunk.is_empty() {
            return;
        }
        self.tail.extend_from_slice(chunk);
        let max = self.max_tail_bytes as usize;
        if self.tail.len() > max {
            self.tail.drain(..self.tail.len() - max);
        }
    }

    fn ensure_persisted_stream(&mut self) {
        if self.stream.is_some() || self.stream_closed || self.max_persisted_bytes <= 0 {
            return;
        }
        let Some(path) = self.output_path.as_deref() else {
            return;
        };
        if let Some(parent) = Path::new(path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match File::create(path) {
            Ok(file) => self.stream = Some(file),
            Err(_) => {
                // The original's stream reports the open failure as an error event later; the
                // artifact is then marked truncated.
                self.artifact_truncated = true;
            }
        }
    }

    fn activate_persistence(&mut self) {
        if self.persistence_active {
            return;
        }
        self.ensure_persisted_stream();
        if self.stream.is_none() {
            return;
        }
        self.persistence_active = true;
        let earlier = std::mem::take(&mut self.chunks);
        self.write_persisted(&earlier);
        self.chunks = earlier;
    }

    fn write_persisted(&mut self, chunk: &[u8]) {
        if self.stream.is_none() || chunk.is_empty() || self.artifact_truncated {
            return;
        }
        // Generic pipe executions bound each stream and the shared budget before writing; the
        // Bash file's soft limit does not come through here.
        let stream_remaining = self.max_persisted_bytes - self.artifact_bytes;
        let aggregate_remaining = match &self.aggregate_persisted_budget {
            Some(budget) => {
                let budget = budget.lock().unwrap_or_else(|p| p.into_inner());
                budget.max_bytes - budget.bytes
            }
            None => stream_remaining,
        };
        let remaining = stream_remaining.min(aggregate_remaining);
        if remaining <= 0 {
            self.artifact_truncated = true;
            self.notify_persisted_limit();
            return;
        }
        let take = remaining.min(chunk.len() as i64) as usize;
        let persisted = &chunk[..take];
        self.artifact_bytes += take as i64;
        if let Some(budget) = &self.aggregate_persisted_budget {
            budget.lock().unwrap_or_else(|p| p.into_inner()).bytes += take as i64;
        }
        if take < chunk.len() {
            self.artifact_truncated = true;
            self.notify_persisted_limit();
        }
        if let Some(stream) = self.stream.as_mut()
            && stream.write_all(persisted).is_err()
        {
            self.artifact_truncated = true;
        }
    }

    fn notify_persisted_limit(&mut self) {
        if let Some(callback) = self.on_persisted_limit.take() {
            callback();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collector(
        max_inline: i64,
        persist: ExecutionPersistOutput,
        path: Option<String>,
    ) -> OutputCollector {
        OutputCollector::new(OutputCollectorOptions {
            max_inline_bytes: max_inline,
            max_persisted_bytes: 8,
            legacy_output_encoding: None,
            max_tail_bytes: 4,
            on_persisted_limit: None,
            output_path: path,
            persist_output: persist,
            aggregate_persisted_budget: None,
        })
    }

    #[test]
    fn inline_tail_and_artifact() {
        let mut plain = collector(5, ExecutionPersistOutput::None, None);
        plain.append(b"hello world");
        let result = plain.result();
        assert_eq!(
            (result.text.as_str(), result.bytes, result.truncated),
            ("hello", 11, true)
        );
        assert_eq!(result.artifact_path, None);
        assert_eq!(plain.tail_text().as_deref(), Some("orld"));

        let path = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("output-collector-{}", std::process::id()))
            .join("o.log")
            .to_string_lossy()
            .into_owned();
        let mut persisted = collector(3, ExecutionPersistOutput::OnTruncate, Some(path.clone()));
        persisted.append(b"ab");
        persisted.append(b"cdefghij");
        persisted.close();
        let result = persisted.result();
        assert_eq!(result.text, "abc");
        assert_eq!(result.artifact_path.as_deref(), Some(path.as_str()));
        assert_eq!(
            (result.artifact_bytes, result.artifact_truncated),
            (Some(8), Some(true))
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"abcdefgh");
    }
}
