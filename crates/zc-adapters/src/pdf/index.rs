//! Port of `apps/zcode-cli/packages/adapters/src/pdf/index.ts` (290 lines): the Poppler PDF
//! document adapter (`PdfDocumentPort`). The original depends on no PDF library: it runs
//! `pdfinfo` (page count) and `pdftoppm -jpeg -r 100` (page images) through the host's
//! `ExecutionPort`, renders into a fresh temporary directory, reads the `-N.jpg` files back and
//! classifies Poppler's stderr into the port's error codes. Every part ports with std, the
//! contract's `ExecutionPort` and `zc_regex` (the original's regular expressions, same flags);
//! nothing is left unported. Checked by lanes/t20/pdf_probe.ts (scripted execution results).
//!
//! Differences:
//! - `PdfDocumentPortError` of the contract port has no `cause`; the causes the original
//!   attaches (execution error causes, fs errors) are dropped.
//! - The original lets a rejection of `executionPort.run` through unchanged (a plain `Error`).
//!   The port here fails only with `PdfDocumentPortError`: a `PortError::Cancelled` becomes code
//!   `cancelled` with the message of the step ("PDF inspection was cancelled." /
//!   "PDF page extraction was cancelled."), any other `PortError` code `process_failed` with
//!   its message.
//! - `mkdtemp`: the directory `zcode-read-pdf-XXXXXX` (six random letters and digits from
//!   `ring`) is created with `create_dir`, retried on a name clash; the default root is
//!   `std::env::temp_dir()` (node `os.tmpdir()`).
//! - Reading page files honours the cancel token between files (the original passes the
//!   signal to `readFile`); either way a cancellation is code `cancelled`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use zc_contracts::interfaces::execution_port::{
    ExecutionCommand, ExecutionPort, ExecutionRequest, ExecutionResult, ExecutionRunOptions,
    ExecutionStatus,
};
use zc_contracts::interfaces::pdf_document_port::{
    PdfDocumentErrorCode, PdfDocumentPageCountRequest, PdfDocumentPort, PdfDocumentPortError,
    PdfDocumentRenderPagesRequest, PdfDocumentRenderedPage, PdfDocumentRenderedPageMediaType,
};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::tools::read_pdf::{
    READ_PDF_AVAILABILITY_TIMEOUT_MS, READ_PDF_INFO_TIMEOUT_MS, READ_PDF_MAX_PAGES_PER_REQUEST,
    READ_PDF_RENDER_TIMEOUT_MS,
};
use zc_regex::JsRegex;
use zc_rt::CancelToken;

const INSPECTION_CANCELLED: &str = "PDF inspection was cancelled.";
const EXTRACTION_CANCELLED: &str = "PDF page extraction was cancelled.";
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `PopplerPdfDocumentAdapterOptions`.
#[derive(Clone)]
pub struct PopplerPdfDocumentAdapterOptions {
    /// Runs `pdfinfo` and `pdftoppm`.
    pub execution_port: std::sync::Arc<dyn ExecutionPort>,
    /// Where the page images are rendered; `None` is `std::env::temp_dir()`.
    pub temp_root: Option<PathBuf>,
}

/// `createPopplerPdfDocumentAdapter(options)`.
pub fn create_poppler_pdf_document_adapter(
    options: PopplerPdfDocumentAdapterOptions,
) -> PopplerPdfDocumentAdapter {
    PopplerPdfDocumentAdapter {
        options,
        availability_confirmed: AtomicBool::new(false),
    }
}

/// `PopplerPdfDocumentAdapter`.
pub struct PopplerPdfDocumentAdapter {
    options: PopplerPdfDocumentAdapterOptions,
    availability_confirmed: AtomicBool,
}

fn error(code: PdfDocumentErrorCode, message: impl Into<String>) -> PdfDocumentPortError {
    PdfDocumentPortError::new(code, message)
}

fn regex(cell: &'static OnceLock<JsRegex>, pattern: &str, flags: &str) -> &'static JsRegex {
    cell.get_or_init(|| JsRegex::new(pattern, flags).expect("the pattern of the original is valid"))
}

/// `Number(digits)` followed by `Number.isSafeInteger(n) && n >= min`.
fn safe_integer(digits: Option<&str>, min: f64) -> Option<i64> {
    let value: f64 = digits?.parse().ok()?;
    (value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER && value >= min)
        .then_some(value as i64)
}

/// JavaScript's `String.prototype.trim` (White_Space plus the BOM).
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn port_failure(failure: PortError, cancelled_message: &str) -> PdfDocumentPortError {
    match failure {
        PortError::Cancelled(_) => error(PdfDocumentErrorCode::Cancelled, cancelled_message),
        other => error(PdfDocumentErrorCode::ProcessFailed, other.to_string()),
    }
}

impl PopplerPdfDocumentAdapter {
    fn run(
        &self,
        file: &str,
        args: Vec<String>,
        timeout_ms: u64,
        trace: &zc_contracts::tracing::tracer::TraceContext,
        cancel: &CancelToken,
        cancelled_message: &str,
    ) -> Result<ExecutionResult, PdfDocumentPortError> {
        let mut request = ExecutionRequest::new(ExecutionCommand::Argv {
            file: file.to_string(),
            args: Some(args),
        });
        request.timeout_ms = Some(i64::try_from(timeout_ms).unwrap_or(i64::MAX));
        request.trace = Some(trace.clone());
        self.options
            .execution_port
            .run(&request, &ExecutionRunOptions::default(), cancel)
            .map_err(|failure| port_failure(failure, cancelled_message))
    }

    /// `ensureAvailable`.
    fn ensure_available(
        &self,
        trace: &zc_contracts::tracing::tracer::TraceContext,
        cancel: &CancelToken,
    ) -> Result<(), PdfDocumentPortError> {
        if self.availability_confirmed.load(Ordering::SeqCst) {
            return Ok(());
        }
        let result = self.run(
            "pdftoppm",
            vec!["-v".into()],
            READ_PDF_AVAILABILITY_TIMEOUT_MS,
            trace,
            cancel,
            EXTRACTION_CANCELLED,
        )?;
        if result.cancelled || cancel.is_cancelled() {
            return Err(error(PdfDocumentErrorCode::Cancelled, EXTRACTION_CANCELLED));
        }
        if result.timed_out || result.status == ExecutionStatus::TimedOut {
            return Err(error(
                PdfDocumentErrorCode::Timeout,
                format!(
                    "PDF page extraction availability check timed out after \
                     {READ_PDF_AVAILABILITY_TIMEOUT_MS}ms."
                ),
            ));
        }
        if !is_available_probe_result(&result) {
            return Err(error(
                PdfDocumentErrorCode::Unavailable,
                "pdftoppm is not installed. Install poppler-utils (e.g. `brew install poppler` or \
                 `apt-get install poppler-utils`) to enable PDF page rendering.",
            ));
        }
        // A failure is never cached: installing Poppler takes effect in the same process.
        self.availability_confirmed.store(true, Ordering::SeqCst);
        Ok(())
    }
}

impl PdfDocumentPort for PopplerPdfDocumentAdapter {
    fn get_page_count(
        &self,
        request: &PdfDocumentPageCountRequest,
        cancel: &CancelToken,
    ) -> Result<Option<i64>, PdfDocumentPortError> {
        let result = self.run(
            "pdfinfo",
            vec![request.file_path.clone()],
            READ_PDF_INFO_TIMEOUT_MS,
            &request.trace,
            cancel,
            INSPECTION_CANCELLED,
        )?;
        if result.cancelled || cancel.is_cancelled() {
            return Err(error(PdfDocumentErrorCode::Cancelled, INSPECTION_CANCELLED));
        }
        if result.status != ExecutionStatus::Completed || result.exit_code != Some(0) {
            return Ok(None);
        }
        static PAGES: OnceLock<JsRegex> = OnceLock::new();
        let captures = regex(&PAGES, r"^Pages:\s+(\d+)\s*$", "imu").captures(&result.stdout.text);
        let digits = captures.as_ref().and_then(|c| c.get(1)).map(|m| m.as_str());
        Ok(safe_integer(digits, 0.0))
    }

    fn render_pages(
        &self,
        request: &PdfDocumentRenderPagesRequest,
        cancel: &CancelToken,
    ) -> Result<Vec<PdfDocumentRenderedPage>, PdfDocumentPortError> {
        self.ensure_available(&request.trace, cancel)?;
        let root = self
            .options
            .temp_root
            .clone()
            .unwrap_or_else(std::env::temp_dir);
        let directory = make_temp_dir(&root, "zcode-read-pdf-").map_err(|_| {
            pdf_io_error(
                cancel,
                "Unable to create a temporary directory for PDF page extraction.",
            )
        })?;
        let output_prefix = directory.join("page");
        let outcome = (|| {
            let result = self.run(
                "pdftoppm",
                vec![
                    "-jpeg".into(),
                    "-r".into(),
                    "100".into(),
                    "-f".into(),
                    request.first_page.to_string(),
                    "-l".into(),
                    request.last_page.to_string(),
                    request.file_path.clone(),
                    output_prefix.to_string_lossy().into_owned(),
                ],
                READ_PDF_RENDER_TIMEOUT_MS,
                &request.trace,
                cancel,
                EXTRACTION_CANCELLED,
            )?;
            assert_render_succeeded(&result, request)?;
            read_rendered_pages(&directory, cancel)
        })();
        let removed = match fs::remove_dir_all(&directory) {
            Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        };
        // A cleanup failure must not hide the classified failure of the main path; it is
        // reported only when the main path succeeded.
        match (outcome, removed) {
            (Ok(_), Err(_)) => Err(pdf_io_error(
                cancel,
                "Unable to remove temporary PDF page images.",
            )),
            (outcome, _) => outcome,
        }
    }
}

/// `mkdtemp(join(root, prefix))`.
fn make_temp_dir(root: &Path, prefix: &str) -> std::io::Result<PathBuf> {
    use ring::rand::{SecureRandom, SystemRandom};
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let random = SystemRandom::new();
    loop {
        let mut bytes = [0u8; 6];
        random
            .fill(&mut bytes)
            .map_err(|_| std::io::Error::other("no random bytes"))?;
        let suffix: String = bytes
            .iter()
            .map(|b| char::from(ALPHABET[usize::from(*b) % ALPHABET.len()]))
            .collect();
        let path = root.join(format!("{prefix}{suffix}"));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
}

/// `assertRenderSucceeded`.
fn assert_render_succeeded(
    result: &ExecutionResult,
    request: &PdfDocumentRenderPagesRequest,
) -> Result<(), PdfDocumentPortError> {
    if result.cancelled {
        return Err(error(PdfDocumentErrorCode::Cancelled, EXTRACTION_CANCELLED));
    }
    if result.timed_out || result.status == ExecutionStatus::TimedOut {
        return Err(error(
            PdfDocumentErrorCode::Timeout,
            format!("PDF page extraction timed out after {READ_PDF_RENDER_TIMEOUT_MS}ms."),
        ));
    }
    if result.status == ExecutionStatus::Completed && result.exit_code == Some(0) {
        return Ok(());
    }
    let stderr = result.stderr.text.as_str();
    let parts: Vec<&str> = [
        Some(stderr),
        Some(result.stdout.text.as_str()),
        result.error.as_ref().map(|e| e.message.as_str()),
    ]
    .into_iter()
    .flatten()
    .filter(|value| !js_trim(value).is_empty())
    .collect();
    let joined = parts.join("\n");
    let detail = js_trim(&joined);

    static PASSWORD: OnceLock<JsRegex> = OnceLock::new();
    if regex(&PASSWORD, "password", "iu").is_match(stderr) {
        return Err(error(
            PdfDocumentErrorCode::PasswordProtected,
            "PDF is password-protected. Please provide an unprotected version.",
        ));
    }
    static RANGE: OnceLock<JsRegex> = OnceLock::new();
    let range = regex(
        &RANGE,
        r"Wrong page range given[\s\S]*last page \((\d+)\)",
        "iu",
    );
    if let Some(captures) = range.captures(stderr) {
        let digits = captures.get(1).map(|m| m.as_str());
        if digits.and_then(|d| d.parse::<f64>().ok()) == Some(0.0) {
            return Err(error(
                PdfDocumentErrorCode::Corrupted,
                "PDF reports 0 pages (empty page tree). The PDF may be invalid.",
            ));
        }
        if let Some(count) = safe_integer(digits, 1.0) {
            let requested = if request.first_page == request.last_page {
                format!("page {}", request.first_page)
            } else {
                format!("pages {}-{}", request.first_page, request.last_page)
            };
            let example_end = count.min(READ_PDF_MAX_PAGES_PER_REQUEST);
            let plural = if count == 1 { "" } else { "s" };
            return Err(error(
                PdfDocumentErrorCode::PageOutOfRange,
                format!(
                    "Requested {requested} is outside the document (PDF has {count} \
                     page{plural}). Use a range within 1-{count}, maximum \
                     {READ_PDF_MAX_PAGES_PER_REQUEST} pages per request (e.g. pages: \
                     \"1-{example_end}\")."
                ),
            ));
        }
    }
    static DIAGNOSTIC: OnceLock<JsRegex> = OnceLock::new();
    let diagnostic = regex(
        &DIAGNOSTIC,
        r"^(?:Command Line Error|Internal Error)(?: \(\d+\))?: ",
        "u",
    );
    let lines: Vec<&str> = stderr.split('\n').collect();
    let first = lines.first().copied().unwrap_or("");
    let has_command_or_internal_error = lines.iter().any(|line| diagnostic.is_match(line));
    let is_input_io_error =
        first.starts_with("I/O Error: ") && first.contains(&format!("'{}'", request.file_path));
    let is_input_permission_error = first.starts_with("Permission Error: ");
    if (is_input_io_error || is_input_permission_error) && !has_command_or_internal_error {
        return Err(error(
            if is_input_permission_error {
                PdfDocumentErrorCode::PermissionDenied
            } else {
                PdfDocumentErrorCode::IoError
            },
            format!("Could not render PDF: {first}"),
        ));
    }
    // Only Poppler's known stderr is classified; everything else stays process_failed.
    static CORRUPT: OnceLock<JsRegex> = OnceLock::new();
    static BROKEN: OnceLock<JsRegex> = OnceLock::new();
    if regex(&CORRUPT, "damaged|corrupt|invalid", "iu").is_match(stderr)
        || regex(
            &BROKEN,
            r"Syntax Error(?: \(\d+\))?: Couldn't (?:find trailer dictionary|read xref table)",
            "iu",
        )
        .is_match(stderr)
    {
        return Err(error(
            PdfDocumentErrorCode::Corrupted,
            "PDF file is corrupted or invalid.",
        ));
    }
    Err(error(
        PdfDocumentErrorCode::ProcessFailed,
        if detail.is_empty() {
            "pdftoppm failed.".to_string()
        } else {
            format!("pdftoppm failed: {detail}")
        },
    ))
}

/// `readRenderedPages`.
fn read_rendered_pages(
    directory: &Path,
    cancel: &CancelToken,
) -> Result<Vec<PdfDocumentRenderedPage>, PdfDocumentPortError> {
    let entries = fs::read_dir(directory)
        .map_err(|_| pdf_io_error(cancel, "Unable to list rendered PDF page images."))?;
    let mut files = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|_| pdf_io_error(cancel, "Unable to list rendered PDF page images."))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(page_number) = rendered_page_number(&name) {
            files.push((name, page_number));
        }
    }
    // Node lists a directory sorted by the bytes of the names; files of one page keep that order.
    files.sort();
    files.sort_by_key(|(_, page_number)| *page_number);
    if files.is_empty() {
        return Err(error(
            PdfDocumentErrorCode::Corrupted,
            "pdftoppm produced no output pages. The PDF may be invalid.",
        ));
    }
    files
        .into_iter()
        .map(|(name, page_number)| {
            if cancel.is_cancelled() {
                return Err(error(PdfDocumentErrorCode::Cancelled, EXTRACTION_CANCELLED));
            }
            let data = fs::read(directory.join(&name)).map_err(|_| {
                if cancel.is_cancelled() {
                    error(PdfDocumentErrorCode::Cancelled, EXTRACTION_CANCELLED)
                } else {
                    error(
                        PdfDocumentErrorCode::IoError,
                        "Unable to read rendered PDF page images.",
                    )
                }
            })?;
            Ok(PdfDocumentRenderedPage {
                data,
                media_type: PdfDocumentRenderedPageMediaType::ImageJpeg,
                page_number,
            })
        })
        .collect()
}

/// `isAvailableProbeResult`.
fn is_available_probe_result(result: &ExecutionResult) -> bool {
    if result.status != ExecutionStatus::Completed && result.status != ExecutionStatus::Failed {
        return false;
    }
    result.exit_code == Some(0)
        || (result.exit_code.is_some_and(|code| code != 127) && !result.stderr.text.is_empty())
}

/// `throwPdfIoError`.
fn pdf_io_error(cancel: &CancelToken, message: &str) -> PdfDocumentPortError {
    if cancel.is_cancelled() {
        return error(PdfDocumentErrorCode::Cancelled, EXTRACTION_CANCELLED);
    }
    error(PdfDocumentErrorCode::IoError, message)
}

/// `renderedPageNumber`.
fn rendered_page_number(name: &str) -> Option<i64> {
    static PAGE: OnceLock<JsRegex> = OnceLock::new();
    let captures = regex(&PAGE, r"-(\d+)\.jpg$", "iu").captures(name)?;
    safe_integer(captures.get(1).map(|m| m.as_str()), 1.0)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use zc_contracts::interfaces::execution_port::{
        ExecutionFailure, ExecutionFailureType, ExecutionStreamResult,
    };
    use zc_contracts::tracing::tracer::TraceContext;

    use super::*;

    const PROBE: &str = include_str!("../../../../lanes/t20/pdf_probe.out");
    const FILE: &str = "/docs/a b.pdf";

    /// One scripted answer (the probe's `Res`).
    #[derive(Clone, Default)]
    struct Res {
        status: Option<ExecutionStatus>,
        exit_code: Option<i64>,
        stdout: &'static str,
        stderr: &'static str,
        timed_out: bool,
        cancelled: bool,
        error: Option<&'static str>,
        write: &'static [&'static str],
    }

    fn done(exit_code: i64, stdout: &'static str) -> Res {
        Res {
            exit_code: Some(exit_code),
            stdout,
            ..Res::default()
        }
    }

    fn failed(exit_code: i64, stderr: &'static str) -> Res {
        Res {
            status: Some(ExecutionStatus::Failed),
            exit_code: Some(exit_code),
            stderr,
            ..Res::default()
        }
    }

    fn status(status: ExecutionStatus) -> Res {
        Res {
            cancelled: status == ExecutionStatus::Cancelled,
            timed_out: status == ExecutionStatus::TimedOut,
            status: Some(status),
            ..Res::default()
        }
    }

    fn ok() -> Res {
        Res {
            exit_code: Some(0),
            stderr: "pdftoppm version 24.02.0\n",
            ..Res::default()
        }
    }

    fn pages(write: &'static [&'static str]) -> Res {
        Res {
            exit_code: Some(0),
            write,
            ..Res::default()
        }
    }

    fn stream(text: &str) -> ExecutionStreamResult {
        ExecutionStreamResult {
            text: text.to_string(),
            bytes: 0,
            truncated: false,
            artifact_path: None,
            artifact_bytes: None,
            artifact_truncated: None,
        }
    }

    struct Fake {
        script: Mutex<VecDeque<Res>>,
        calls: Mutex<Vec<String>>,
    }

    impl ExecutionPort for Fake {
        fn run(
            &self,
            request: &ExecutionRequest,
            _options: &ExecutionRunOptions,
            _cancel: &CancelToken,
        ) -> Result<ExecutionResult, PortError> {
            let r = self
                .script
                .lock()
                .unwrap()
                .pop_front()
                .expect("script exhausted");
            let ExecutionCommand::Argv { file, args } = &request.command else {
                panic!("argv only")
            };
            let args = args.clone().unwrap_or_default();
            let mut dir = String::new();
            if file == "pdftoppm" && args.len() > 1 {
                dir = Path::new(args.last().unwrap())
                    .parent()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
            }
            let joined = args.join(" ");
            let joined = if dir.is_empty() {
                joined
            } else {
                joined.replace(&dir, "DIR")
            };
            self.calls
                .lock()
                .unwrap()
                .push(format!("{file}\t{joined}\t{}", request.timeout_ms.unwrap()));
            for name in r.write {
                fs::write(Path::new(&dir).join(name), format!("data:{name}")).unwrap();
            }
            Ok(ExecutionResult {
                status: r.status.unwrap_or(ExecutionStatus::Completed),
                exit_code: r.exit_code,
                signal: None,
                stdout: stream(r.stdout),
                stderr: stream(r.stderr),
                duration_ms: 1,
                timed_out: r.timed_out,
                cancelled: r.cancelled,
                started_at: 0,
                completed_at: 0,
                pid: None,
                error: r.error.map(|message| ExecutionFailure {
                    type_: ExecutionFailureType::Unknown,
                    message: message.to_string(),
                    cause: None,
                }),
                resolved_cwd: None,
            })
        }
    }

    fn scratch() -> PathBuf {
        let dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("pdf-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn adapter(script: Vec<Res>, temp_root: PathBuf) -> (PopplerPdfDocumentAdapter, Arc<Fake>) {
        let fake = Arc::new(Fake {
            script: Mutex::new(script.into()),
            calls: Mutex::new(Vec::new()),
        });
        let adapter = create_poppler_pdf_document_adapter(PopplerPdfDocumentAdapterOptions {
            execution_port: fake.clone(),
            temp_root: Some(temp_root),
        });
        (adapter, fake)
    }

    fn err_row(e: PdfDocumentPortError) -> String {
        format!(
            "err\t{}\t{}",
            serde_json::to_value(e.code).unwrap().as_str().unwrap(),
            e.message.replace('\n', "\\n")
        )
    }

    /// The probe's `call` and `left` rows of one case.
    fn trailer(name: &str, fake: &Fake, root: &Path, out: &mut Vec<String>) {
        for (i, call) in fake.calls.lock().unwrap().iter().enumerate() {
            out.push(format!("call\t{name}\t{i}\t{call}"));
        }
        let left: Vec<String> = fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        out.push(format!(
            "left\t{name}\t{}",
            if left.is_empty() {
                "-".into()
            } else {
                left.join(",")
            }
        ));
    }

    fn trace() -> TraceContext {
        TraceContext::new("trace")
    }

    #[test]
    fn every_probe_row_is_equal() {
        let root = scratch().join("temp");
        fs::create_dir_all(&root).unwrap();
        let mut out = Vec::new();

        use ExecutionStatus as S;
        let counts: Vec<(&str, Res, bool)> = vec![
            (
                "plain",
                done(0, "Title: x\nPages:          12\nEncrypted: no\n"),
                false,
            ),
            ("zero", done(0, "Pages: 0\n"), false),
            ("crlf", done(0, "Pages:\t7\r\nX: y\r\n"), false),
            ("lower", done(0, "pages: 3\n"), false),
            ("no-space", done(0, "Pages:3\n"), false),
            ("trailing", done(0, "Pages: 3 x\n"), false),
            ("newline-gap", done(0, "Pages:\n\n9\n"), false),
            ("huge", done(0, "Pages: 99999999999999999999\n"), false),
            ("missing", done(0, "Title: x\n"), false),
            ("exit1", done(1, "Pages: 3\n"), false),
            (
                "failed",
                Res {
                    status: Some(S::Failed),
                    ..done(0, "Pages: 3\n")
                },
                false,
            ),
            ("cancelled", status(S::Cancelled), false),
            ("aborted", done(0, "Pages: 3\n"), true),
        ];
        for (name, res, abort) in counts {
            let (adapter, fake) = adapter(vec![res], root.clone());
            let cancel = CancelToken::new();
            if abort {
                cancel.cancel(zc_rt::CancelReason::User);
            }
            let request = PdfDocumentPageCountRequest {
                file_path: FILE.into(),
                trace: trace(),
            };
            let row = match adapter.get_page_count(&request, &cancel) {
                Ok(n) => format!("ok\t{}", n.map_or("-".into(), |n| n.to_string())),
                Err(e) => err_row(e),
            };
            out.push(format!("count\t{name}\t{row}"));
            trailer(name, &fake, &root, &mut out);
        }

        let file_io = "I/O Error: Couldn't open file '/docs/a b.pdf': No such file or directory.\n";
        type RenderCase = (&'static str, Vec<Res>, i64, i64, Option<PathBuf>);
        let renders: Vec<RenderCase> = vec![
            ("avail-cancelled", vec![status(S::Cancelled)], 1, 1, None),
            ("avail-timeout", vec![status(S::TimedOut)], 1, 1, None),
            (
                "avail-127",
                vec![Res {
                    error: Some("spawn failed"),
                    ..failed(127, "not found")
                }],
                1,
                1,
                None,
            ),
            (
                "avail-spawn",
                vec![Res {
                    error: Some("ENOENT"),
                    ..status(S::SpawnError)
                }],
                1,
                1,
                None,
            ),
            (
                "avail-exit1-stderr",
                vec![failed(1, "usage"), pages(&["page-1.jpg"])],
                1,
                1,
                None,
            ),
            ("avail-exit1-silent", vec![failed(1, "")], 1, 1, None),
            (
                "pages",
                vec![
                    ok(),
                    pages(&[
                        "page-10.jpg",
                        "page-02.jpg",
                        "page-1.jpg",
                        "other.txt",
                        "page-0.jpg",
                        "page-3.JPG",
                        "x-4.jpeg",
                    ]),
                ],
                1,
                10,
                None,
            ),
            ("no-pages", vec![ok(), pages(&["readme.txt"])], 1, 1, None),
            (
                "password",
                vec![ok(), failed(1, "Command Line Error: Incorrect password\n")],
                1,
                1,
                None,
            ),
            (
                "range-zero",
                vec![
                    ok(),
                    failed(
                        99,
                        "Wrong page range given: the first page (1) can not be after the last \
                         page (0).\n",
                    ),
                ],
                1,
                1,
                None,
            ),
            (
                "range-one",
                vec![
                    ok(),
                    failed(
                        99,
                        "Wrong page range given: the first page (4) can not be after the last \
                         page (1).\n",
                    ),
                ],
                4,
                4,
                None,
            ),
            (
                "range-many",
                vec![
                    ok(),
                    failed(
                        99,
                        "Wrong page range given: the first page (40) can not be after the last \
                         page (35).\n",
                    ),
                ],
                40,
                45,
                None,
            ),
            (
                "range-small",
                vec![
                    ok(),
                    failed(
                        99,
                        "Wrong page range given: the first page (9) can not be after the last \
                         page (5).\n",
                    ),
                ],
                9,
                12,
                None,
            ),
            ("io-input", vec![ok(), failed(1, file_io)], 1, 1, None),
            (
                "io-other",
                vec![
                    ok(),
                    failed(1, "I/O Error: Couldn't open file 'other.pdf'.\n"),
                ],
                1,
                1,
                None,
            ),
            (
                "permission",
                vec![ok(), failed(1, "Permission Error: Couldn't open file\n")],
                1,
                1,
                None,
            ),
            (
                "io-with-internal",
                vec![
                    ok(),
                    failed(
                        1,
                        "I/O Error: Couldn't open file '/docs/a b.pdf'\nInternal Error (3): boom\n",
                    ),
                ],
                1,
                1,
                None,
            ),
            (
                "damaged",
                vec![ok(), failed(1, "Syntax Warning: object is DAMAGED\n")],
                1,
                1,
                None,
            ),
            (
                "trailer",
                vec![
                    ok(),
                    failed(1, "Syntax Error (12): Couldn't find trailer dictionary\n"),
                ],
                1,
                1,
                None,
            ),
            (
                "xref",
                vec![ok(), failed(1, "Syntax Error: Couldn't read xref table\n")],
                1,
                1,
                None,
            ),
            (
                "generic",
                vec![
                    ok(),
                    Res {
                        stdout: "out",
                        error: Some("exit 3"),
                        ..failed(3, "  weird  \n")
                    },
                ],
                1,
                1,
                None,
            ),
            ("generic-empty", vec![ok(), failed(3, "   ")], 1, 1, None),
            (
                "render-cancelled",
                vec![
                    ok(),
                    Res {
                        stderr: "password",
                        ..status(S::Cancelled)
                    },
                ],
                1,
                1,
                None,
            ),
            (
                "render-timeout",
                vec![ok(), status(S::TimedOut)],
                1,
                1,
                None,
            ),
            (
                "render-timedout-flag",
                vec![
                    ok(),
                    Res {
                        timed_out: true,
                        ..done(0, "")
                    },
                ],
                1,
                1,
                None,
            ),
            (
                "bad-temp-root",
                vec![ok()],
                1,
                1,
                Some(scratch().join("pdftmp-missing").join("x")),
            ),
        ];
        for (name, script, first, last, temp_root) in renders {
            let (adapter, fake) = adapter(script, temp_root.unwrap_or_else(|| root.clone()));
            let request = PdfDocumentRenderPagesRequest {
                file_path: FILE.into(),
                trace: trace(),
                first_page: first,
                last_page: last,
            };
            let row = match adapter.render_pages(&request, &CancelToken::new()) {
                Ok(pages) => format!(
                    "ok\t{}",
                    pages
                        .iter()
                        .map(|p| format!(
                            "{}:image/jpeg:{}",
                            p.page_number,
                            String::from_utf8_lossy(&p.data)
                        ))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                Err(e) => err_row(e),
            };
            out.push(format!("render\t{name}\t{first}\t{last}\t{row}"));
            trailer(name, &fake, &root, &mut out);
        }

        let (cached, fake) = adapter(
            vec![
                Res {
                    status: Some(S::Failed),
                    exit_code: Some(127),
                    ..Res::default()
                },
                ok(),
                pages(&["page-1.jpg"]),
                pages(&["page-2.jpg"]),
            ],
            root.clone(),
        );
        for i in 0..3 {
            let request = PdfDocumentRenderPagesRequest {
                file_path: FILE.into(),
                trace: trace(),
                first_page: 1,
                last_page: 2,
            };
            let row = match cached.render_pages(&request, &CancelToken::new()) {
                Ok(pages) => format!(
                    "ok\t{}",
                    pages
                        .iter()
                        .map(|p| p.page_number.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                Err(e) => err_row(e),
            };
            out.push(format!("render\tcache-{i}\t1\t2\t{row}"));
        }
        trailer("cache", &fake, &root, &mut out);

        let expected: Vec<&str> = PROBE.lines().collect();
        assert_eq!(expected.len(), 145);
        for (i, (got, want)) in out.iter().zip(&expected).enumerate() {
            assert_eq!(got, want, "row {i}");
        }
        assert_eq!(out.len(), expected.len());
    }

    /// The row of site `pdf` in lanes/t23/locale_compare_probe.out: several files of one page come
    /// in the order of node's listing, by their bytes.
    #[test]
    fn the_order_of_pages_equals_the_original() {
        let root = scratch().with_file_name(format!("pdf-order-{}", std::process::id()));
        fs::create_dir_all(&root).expect("mkdir");
        let record = include_str!("../../../../lanes/t23/locale_compare_probe.out");
        let row: serde_json::Value = record
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("a row"))
            .find(|row| row["site"] == "pdf")
            .expect("the row");
        let names = row["names"].as_array().expect("names");
        assert_eq!(names.len(), 6);
        for name in names.iter().filter_map(serde_json::Value::as_str) {
            fs::write(root.join(name), name).expect("write");
        }
        let pages = read_rendered_pages(&root, &CancelToken::new());
        fs::remove_dir_all(&root).expect("remove the scratch directory");
        let answer: Vec<serde_json::Value> = pages
            .unwrap_or_else(|error| panic!("{}", err_row(error)))
            .into_iter()
            .map(|page| serde_json::json!([page.page_number, String::from_utf8_lossy(&page.data)]))
            .collect();
        let expected = row["out"].as_array().expect("out");
        assert_eq!(answer.len(), expected.len());
        let wrong = (0..answer.len()).find(|at| answer[*at] != expected[*at]);
        assert_eq!(wrong, None, "the first place that differs");
    }

    #[test]
    fn page_file_names() {
        assert_eq!(rendered_page_number("page-01.jpg"), Some(1));
        assert_eq!(rendered_page_number("page-0.jpg"), None);
        assert_eq!(rendered_page_number("page-7.JPG"), Some(7));
        assert_eq!(rendered_page_number("page-7.jpeg"), None);
    }
}
