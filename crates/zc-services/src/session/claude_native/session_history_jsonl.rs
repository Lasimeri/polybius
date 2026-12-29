//! Port of `packages/services/src/session/claude-native/sessionHistoryJsonl.ts` (53 lines): the
//! records of a session file of another command line, one JSON text to a line. It reads a user's
//! files and writes nothing.
//!
//! THE TWO READERS PART, as the original's do, and both are kept as they are:
//! - [`read_json_lines_file`] ends a line at a line feed alone, with or without a carriage return
//!   before it. The number in its errors counts the lines BEHIND the blank ones that it left out.
//! - [`read_json_lines_file_head`] also ends a line at a lone carriage return and at a raw U+2028 or
//!   U+2029, as node's readline does. A session whose text holds one of the two raw is read whole by
//!   the first and breaks the second. Its number counts every line of the file. It reads no further
//!   than the last record that was asked for, so a broken line behind it is never met.
//!
//! A record is a [`Value`] and not the map `JsonLineRecord`: the original casts without a look, so a
//! line that is a number, a list or null comes back as it is, and its readers judge it.
//!
//! Cancel: both functions ask the token before each line, and the second also before each block that
//! it reads.
//!
//! RECORDED DEVIATIONS:
//! - The original's error ends in the engine's reason, which quotes a piece of the line. A line is a
//!   part of a conversation: the error here names the file and the line's number and NOTHING OF THE
//!   LINE.
//! - What `js_json_parse` holds in another way (its header): half a surrogate pair reads U+FFFD, a
//!   number beyond a double is the largest finite one (the original: Infinity), and a line nested
//!   deeper than 1,000 levels is refused.
//!
//! No type of its own that is public, and none has a Debug.
//!
//! Proven by the 57 `lines` rows of lanes/t26/import_usage_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::fs::File;
use std::io::{self, Read};

use serde_json::Value;
use zc_json::js_parse::js_json_parse;
use zc_json::number::is_js_whitespace;
use zc_libs::fsx::{io_error_code, io_error_description};
use zc_rt::CancelToken;
use zc_shared::errors::SharedError;

/// How much the reader of a head asks for at once, the block of node's file streams.
const BLOCK: usize = 64 * 1024;

/// Node's words for a file error, up to the name of the system call.
fn file_error(error: &io::Error) -> String {
    let code = io_error_code(error).unwrap_or("UNKNOWN");
    format!("{code}: {}", io_error_description(code))
}

fn open(path: &str) -> Result<File, SharedError> {
    File::open(path)
        .map_err(|error| SharedError::message(format!("{}, open '{path}'", file_error(&error))))
}

fn read_error(error: &io::Error) -> SharedError {
    SharedError::message(format!("{}, read", file_error(error)))
}

fn is_blank(line: &str) -> bool {
    line.trim_matches(is_js_whitespace).is_empty()
}

fn parse_json_line(path: &str, line: &str, number: usize) -> Result<Value, SharedError> {
    // The parser's own message quotes the line, so it goes no further than here. The words in front
    // are the original's line 11: reading JSONL failed.
    js_json_parse(line).map_err(|_| {
        SharedError::message(format!(
            "[claude-native] \u{89e3}\u{6790} JSONL \u{5931}\u{8d25} {path}:{number} \
             the line cannot be read as JSON"
        ))
    })
}

/// Every record of the file.
pub fn read_json_lines_file(path: &str, cancel: &CancelToken) -> Result<Vec<Value>, SharedError> {
    cancel.check()?;
    let mut bytes = Vec::new();
    open(path)?
        .read_to_end(&mut bytes)
        .map_err(|error| read_error(&error))?;
    // A carriage return before the line feed stays at the end of its line: to JSON it is a blank.
    parse_lines(path, String::from_utf8_lossy(&bytes).split('\n'), cancel)
}

fn parse_lines<'a>(
    path: &str,
    lines: impl Iterator<Item = &'a str>,
    cancel: &CancelToken,
) -> Result<Vec<Value>, SharedError> {
    let mut records = Vec::new();
    for line in lines {
        cancel.check()?;
        if !is_blank(line) {
            records.push(parse_json_line(path, line, records.len() + 1)?);
        }
    }
    Ok(records)
}

/// The first `max_lines` records of the file, or all when it has fewer. With 0 the file is not
/// opened.
pub fn read_json_lines_file_head(
    path: &str,
    max_lines: usize,
    cancel: &CancelToken,
) -> Result<Vec<Value>, SharedError> {
    if max_lines == 0 {
        return Ok(Vec::new());
    }
    cancel.check()?;
    parse_head(path, open(path)?, max_lines, cancel)
}

fn parse_head(
    path: &str,
    input: impl Read,
    max_lines: usize,
    cancel: &CancelToken,
) -> Result<Vec<Value>, SharedError> {
    let mut lines = BlockLines::new(input);
    let mut records = Vec::new();
    let mut number = 0;
    while records.len() < max_lines {
        cancel.check()?;
        let Some(line) = lines.next_line(cancel)? else {
            break;
        };
        number += 1;
        if !is_blank(&line) {
            records.push(parse_json_line(path, &line, number)?);
        }
    }
    Ok(records)
}

/// The lines of an input that is read block by block, cut where node's readline cuts them.
struct BlockLines<R> {
    input: R,
    bytes: Vec<u8>,
    /// Where the next line begins.
    start: usize,
    /// Up to where no line ends.
    scanned: usize,
    ended: bool,
}

impl<R: Read> BlockLines<R> {
    fn new(input: R) -> Self {
        BlockLines {
            input,
            bytes: Vec::new(),
            start: 0,
            scanned: 0,
            ended: false,
        }
    }

    fn next_line(&mut self, cancel: &CancelToken) -> Result<Option<String>, SharedError> {
        loop {
            if let Some((end, next)) = self.line_end() {
                return Ok(Some(self.take(end, next)));
            }
            if self.ended {
                let end = self.bytes.len();
                return Ok((self.start < end).then(|| self.take(end, end)));
            }
            cancel.check()?;
            self.read_block().map_err(|error| read_error(&error))?;
        }
    }

    fn take(&mut self, end: usize, next: usize) -> String {
        let line = String::from_utf8_lossy(&self.bytes[self.start..end]).into_owned();
        self.start = next;
        self.scanned = next;
        line
    }

    /// Where the line ends and where the next one begins. None when that needs more bytes: an end
    /// can be cut in two by the end of a block.
    fn line_end(&mut self) -> Option<(usize, usize)> {
        for at in self.scanned..self.bytes.len() {
            let behind = &self.bytes[at + 1..];
            let cut = !self.ended;
            let next = match self.bytes[at] {
                b'\n' => at + 1,
                b'\r' if behind.is_empty() && cut => {
                    self.scanned = at;
                    return None;
                }
                b'\r' if behind.starts_with(b"\n") => at + 2,
                b'\r' => at + 1,
                0xe2 if cut && (behind.is_empty() || behind == [0x80]) => {
                    self.scanned = at;
                    return None;
                }
                0xe2 if behind.starts_with(&[0x80, 0xa8]) || behind.starts_with(&[0x80, 0xa9]) => {
                    at + 3
                }
                _ => continue,
            };
            return Some((at, next));
        }
        self.scanned = self.bytes.len();
        None
    }

    fn read_block(&mut self) -> io::Result<()> {
        self.bytes.drain(..self.start);
        self.scanned -= self.start;
        self.start = 0;
        let stood = self.bytes.len();
        self.bytes.resize(stood + BLOCK, 0);
        let read = loop {
            match self.input.read(&mut self.bytes[stood..]) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                other => break other,
            }
        };
        self.bytes.truncate(stood + *read.as_ref().unwrap_or(&0));
        self.ended = read? == 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::path::PathBuf;

    use serde_json::json;
    use zc_rt::CancelReason;

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/import_usage_probe.out");

    /// A directory beside the test executable, gone with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::current_exe()
                .expect("the test executable")
                .with_file_name(format!("session-jsonl-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).expect("made");
            Scratch(path)
        }

        fn path(&self, name: &str) -> String {
            let path = self.0.join(name);
            path.to_str().expect("a path that is a text").to_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn read(
        path: &str,
        max: Option<usize>,
        cancel: &CancelToken,
    ) -> Result<Vec<Value>, SharedError> {
        match max {
            Some(max) => read_json_lines_file_head(path, max, cancel),
            None => read_json_lines_file(path, cancel),
        }
    }

    fn bytes_of(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("two digits"))
            .collect()
    }

    /// A record as JSON.stringify writes it: a minus zero is 0, and a number that the original holds
    /// as Infinity is null.
    fn as_written(value: Value) -> Value {
        match value.as_f64() {
            Some(number) if number == f64::MAX => Value::Null,
            Some(0.0) => json!(0),
            _ => value,
        }
    }

    /// The error of the port for one of the original's: without the engine's reason.
    fn expected_error(original: &str, name: &str) -> String {
        let place = format!("SCRATCH/{name}:");
        let Some((before, behind)) = original.split_once(&place) else {
            return original.to_owned();
        };
        let number: String = behind.chars().take_while(char::is_ascii_digit).collect();
        format!("{before}{place}{number} the line cannot be read as JSON")
    }

    #[test]
    fn both_readers_answer_as_the_originals() {
        let scratch = Scratch::new("rows");
        let mut count = 0;
        let mut wrong = Vec::new();
        for line in RECORD.lines() {
            let row = js_json_parse(line).expect("a row is JSON");
            if row["kind"] != "lines" {
                continue;
            }
            count += 1;
            let name = row["name"].as_str().expect("a name");
            let max = row["max"].as_u64().map(|max| max as usize);
            let path = scratch.path(name);
            if let Some(hex) = row["hex"].as_str() {
                fs::write(&path, bytes_of(hex)).expect("written");
            } else if row["place"] == "directory" {
                fs::create_dir_all(&path).expect("made");
            }
            let (value, error) = match read(&path, max, &CancelToken::new()) {
                Ok(records) => (records.into_iter().map(as_written).collect(), None),
                Err(error) => (Value::Null, Some(error.to_string())),
            };
            let error = error.map(|text| text.replace(&path, &format!("SCRATCH/{name}")));
            let expected = row["error"]
                .as_str()
                .map(|original| expected_error(original, name));
            if value != row["value"] {
                wrong.push(format!("{name} {max:?}: the records"));
            }
            if error != expected {
                wrong.push(format!("{name} {max:?}: the error"));
            }
        }
        assert_eq!(count, 57);
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn no_error_holds_a_piece_of_the_line() {
        let scratch = Scratch::new("marked");
        let path = scratch.path("marked");
        fs::write(&path, "{\"n\":1}\n{\"MARKED\":\"MARKED MARKED").expect("written");
        for max in [None, Some(16)] {
            let error = read(&path, max, &CancelToken::new()).expect_err("the line is broken");
            assert!(!error.to_string().contains("MARKED"), "{max:?}: Display");
            assert!(!format!("{error:?}").contains("MARKED"), "{max:?}: Debug");
        }
    }

    /// An input that gives `piece` bytes at a time, counts its reads and fires a token at one.
    struct Pieces<'a> {
        bytes: &'a [u8],
        piece: usize,
        reads: &'a Cell<usize>,
        cancel_at: Option<(usize, &'a CancelToken)>,
    }

    impl Read for Pieces<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.reads.set(self.reads.get() + 1);
            if let Some((at, cancel)) = self.cancel_at
                && at == self.reads.get()
            {
                cancel.cancel(CancelReason::User);
            }
            let piece = self.piece.min(buffer.len());
            self.bytes.read(&mut buffer[..piece])
        }
    }

    #[test]
    fn a_block_may_end_anywhere() {
        let text = "{\"a\":\"\u{4e2d}\u{20000}\"}\r\n\n{\"n\":2}\r{\"n\":3}\u{2028}{\"n\":4}\u{2029}{\"n\":5}\r";
        let whole: Vec<Value> = vec![
            json!({ "a": "\u{4e2d}\u{20000}" }),
            json!({ "n": 2 }),
            json!({ "n": 3 }),
            json!({ "n": 4 }),
            json!({ "n": 5 }),
        ];
        for piece in 1..=text.len() {
            let reads = Cell::new(0);
            let pieces = Pieces {
                bytes: text.as_bytes(),
                piece,
                reads: &reads,
                cancel_at: None,
            };
            let records = parse_head("a", pieces, 16, &CancelToken::new());
            assert!(records == Ok(whole.clone()), "pieces of {piece} bytes");
        }
        let broken = text.replace("{\"n\":5}", "{");
        for piece in 1..=broken.len() {
            let reads = Cell::new(0);
            let pieces = Pieces {
                bytes: broken.as_bytes(),
                piece,
                reads: &reads,
                cancel_at: None,
            };
            let error = parse_head("a", pieces, 16, &CancelToken::new()).err();
            let named = error.is_some_and(|error| error.to_string().contains(" a:6 "));
            assert!(named, "pieces of {piece} bytes: the number of the line");
        }
    }

    #[test]
    fn a_head_reads_no_further_than_it_must_and_stops_at_a_cancel() {
        let long = "{\"a\":1}\n".repeat(100_000);
        let run = |max: usize, cancel_at: Option<usize>| {
            let reads = Cell::new(0);
            let cancel = CancelToken::new();
            let pieces = Pieces {
                bytes: long.as_bytes(),
                piece: BLOCK,
                reads: &reads,
                cancel_at: cancel_at.map(|at| (at, &cancel)),
            };
            let records = parse_head("a", pieces, max, &cancel);
            (records.map(|records| records.len()), reads.get())
        };
        assert!(run(3, None) == (Ok(3), 1), "three records are in one block");
        assert!(run(100_000, None).0 == Ok(100_000), "every record");
        let cancelled = SharedError::Cancelled(CancelReason::User);
        assert!(
            run(100_000, Some(4)) == (Err(cancelled), 4),
            "nothing is read behind the cancel"
        );
    }

    #[test]
    fn a_whole_file_stops_at_a_cancel_between_two_lines() {
        let cancel = CancelToken::new();
        let taken = Cell::new(0);
        let lines = (0..100_000).map(|_| {
            taken.set(taken.get() + 1);
            if taken.get() == 1_000 {
                cancel.cancel(CancelReason::User);
            }
            "{\"a\":1}"
        });
        let records = parse_lines("a", lines, &cancel);
        assert!(
            records == Err(SharedError::Cancelled(CancelReason::User)),
            "the cancel is the answer"
        );
        assert_eq!(taken.get(), 1_000);
        for max in [None, Some(1)] {
            let answer = read("no file of this name", max, &cancel);
            assert!(
                answer == Err(SharedError::Cancelled(CancelReason::User)),
                "{max:?}: a token that has fired opens no file"
            );
        }
    }
}
