//! Port of `apps/zcode-cli/packages/tui/src/app-shiki-highlighter.ts`: the colours of the code
//! lines of a diff.
//!
//! NOT HERE: the tokenizer. The original colours code with the library `shiki`; this workspace has
//! no highlighter. The library is the trait [`ShikiLibrary`], which the host fills. Its default,
//! [`NoShikiLibrary`], cannot create a highlighter: every answer is then the one the original
//! gives when creating it fails, no colours. The library's list of languages is here
//! ([`is_bundled_language`]), because the choice of the language belongs to this file.
//!
//! Differences: the module's three variables (highlighter, loaded languages, cache) are one
//! [`ShikiHighlighting`], shared as an `Arc`; a new one is what `resetShikiHighlighterForTest`
//! leaves. The asynchronous function blocks; the library works on a thread of its own, which is
//! left behind when it needs longer than [`HIGHLIGHT_TIMEOUT`]. For a file named `constructor` the
//! original finds a function of `Object.prototype` where it looks for a language, which no
//! highlighter takes; here such a file has no language.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use zc_rt::CancelToken;
use zc_rt::latch::deferred;

use crate::theme::types::TuiThemeMode;

const SHIKI_DARK_THEME: &str = "github-dark";
const SHIKI_LIGHT_THEME: &str = "github-light";
/// `SHIKI_THEMES`: the themes a highlighter is created with.
pub const SHIKI_THEMES: [&str; 2] = [SHIKI_DARK_THEME, SHIKI_LIGHT_THEME];
/// `HIGHLIGHT_TIMEOUT_MS`.
pub const HIGHLIGHT_TIMEOUT: Duration = Duration::from_millis(2_500);

/// The keys of the library's `bundledLanguages`, sorted.
const BUNDLED_LANGUAGES: &str = "1c 1c-query abap actionscript-3 ada adoc angular-html angular-ts \
    apache apex apl applescript ara asciidoc asm astro awk ballerina bash bat batch be beancount \
    berry bibtex bicep bird bird2 blade bsl c c# c++ c3 cadence cairo cdc cjs clarity clj clojure \
    closure-templates cmake cmd cobol codeowners codeql coffee coffeescript common-lisp console \
    coq cpp cql crystal cs csharp css csv cts cue cypher d dart dax desktop diff docker \
    dockerfile dotenv dream-maker edge elisp elixir elm emacs-lisp erb erl erlang f f# f03 f08 \
    f18 f77 f90 f95 fennel fish fluent for fortran-fixed-form fortran-free-form fs fsharp fsl ftl \
    gd gdresource gdscript gdshader genie gherkin git-commit git-rebase gjs gleam glimmer-js \
    glimmer-ts glsl gn gnuplot go gql graphql groovy gts hack haml handlebars haskell haxe hbs \
    hcl hjson hlsl hs html html-derivative http hurl hxml hy imba ini jade java javascript jinja \
    jison jl js json json5 jsonc jsonl jsonnet jssm jsx julia just kdl kotlin kql kt kts kusto \
    latex lean lean4 less liquid lisp lit llvm log logo lua luau make makefile markdown marko \
    matlab mbt mbti md mdc mdx mediawiki mermaid mips mipsasm mjs mmd mojo moonbit move mts nar \
    narrat nextflow nextflow-groovy nf nginx nim nix nu nushell objc objective-c objective-cpp \
    ocaml odin openscad pascal perl perl6 php pkl plsql po polar postcss pot potx powerquery \
    powershell prisma prolog properties proto protobuf ps ps1 pug puppet purescript py python ql \
    qml qmldir qss r racket raku razor rb reg regex regexp rel riscv ron rosmsg rs rst ruby rust \
    sas sass scad scala scheme scss sdbl sh shader shaderlab shell shellscript shellsession \
    smalltalk solidity soy sparql spl splunk sql ssh-config stata styl stylus surql surrealql \
    svelte swift system-verilog systemd talon talonscript tasl tcl templ terraform tex tf tfvars \
    toml tres ts ts-tags tscn tsp tsv tsx turtle twig typ typescript typespec typst v vala vb \
    verilog vhdl vim viml vimscript vue vue-html vue-vine vy vyper wasm wenyan wgsl wiki wikitext \
    wit wl wolfram xml xsl yaml yml zenscript zig zsh \u{6587}\u{8a00}";

/// `LANGUAGE_BY_FILENAME`.
fn language_by_filename(basename: &str) -> Option<&'static str> {
    match basename {
        "dockerfile" => Some("dockerfile"),
        "makefile" => Some("makefile"),
        _ => None,
    }
}

/// `LANGUAGE_BY_EXTENSION`.
fn language_by_extension(extension: &str) -> Option<&'static str> {
    match extension {
        "cjs" | "mjs" => Some("javascript"),
        "cts" | "mts" => Some("typescript"),
        "h" => Some("c"),
        "hpp" => Some("cpp"),
        "htm" => Some("html"),
        "psm1" => Some("powershell"),
        "tsx" => Some("tsx"),
        "jsx" => Some("jsx"),
        "swift" => Some("swift"),
        _ => None,
    }
}

/// `ShikiHighlightSegment`: a piece of a line in one style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShikiHighlightSegment {
    /// `color`, as `#rrggbb`.
    pub color: Option<String>,
    /// `fontStyle`: bits for italic (1), bold (2), underline (4) and strikethrough (8).
    pub font_style: Option<i32>,
    /// The text.
    pub text: String,
}

/// The pieces of each line.
pub type ShikiHighlightLines = Vec<Vec<ShikiHighlightSegment>>;

/// The function `createHighlighter` of the library.
pub trait ShikiLibrary: Send + Sync {
    /// Creates a highlighter without a language and with these themes (may block).
    fn create_highlighter(&self, themes: &[&str]) -> Result<Arc<dyn ShikiHighlighter>, String>;
}

/// A highlighter of the library.
pub trait ShikiHighlighter: Send + Sync {
    /// `loadLanguage` (may block).
    fn load_language(&self, language: &str) -> Result<(), String>;
    /// `codeToTokens(code, { lang, theme }).tokens`: the pieces of each line.
    fn code_to_tokens(
        &self,
        code: &str,
        language: &str,
        theme: &str,
    ) -> Result<ShikiHighlightLines, String>;
}

/// No library: creating a highlighter fails, so nothing is coloured.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoShikiLibrary;

impl ShikiLibrary for NoShikiLibrary {
    fn create_highlighter(&self, _themes: &[&str]) -> Result<Arc<dyn ShikiHighlighter>, String> {
        Err("no syntax highlighter is available".to_string())
    }
}

/// `inferShikiLanguage`: the language of a file by its name, then by its extension.
pub fn infer_shiki_language(file_path: Option<&str>) -> Option<String> {
    let basename = basename(file_path?).to_lowercase();
    if let Some(language) = language_by_filename(&basename) {
        return Some(language.to_string());
    }
    let extension = extension(&basename);
    if extension.is_empty() {
        return None;
    }
    let mapped = language_by_extension(extension).unwrap_or(extension);
    is_bundled_language(mapped).then(|| mapped.to_string())
}

/// `isBundledLanguage`: whether the library knows the name.
pub fn is_bundled_language(language: &str) -> bool {
    BUNDLED_LANGUAGES.split(' ').any(|one| one == language)
}

/// `path.basename`.
fn basename(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or(path)
}

/// `path.extname` of a name without a slash, without its dot.
fn extension(basename: &str) -> &str {
    match basename.rfind('.') {
        None | Some(0) => "",
        Some(dot) => &basename[dot + 1..],
    }
}

/// What `highlightShikiCodeLines` is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShikiHighlightInput {
    /// `filePath`.
    pub file_path: Option<String>,
    /// `lines`.
    pub lines: Vec<String>,
    /// `mode`.
    pub mode: TuiThemeMode,
}

/// Theme, language, code.
type HighlightCacheKey = (&'static str, String, String);

/// The highlighter, the languages it has loaded and every answer given so far, failures too.
pub struct ShikiHighlighting {
    library: Arc<dyn ShikiLibrary>,
    /// `highlighterPromise`: created once; a failure stays.
    highlighter: OnceLock<Result<Arc<dyn ShikiHighlighter>, String>>,
    loaded_languages: Mutex<HashSet<String>>,
    highlight_cache: Mutex<HashMap<HighlightCacheKey, Option<Arc<ShikiHighlightLines>>>>,
}

impl Default for ShikiHighlighting {
    /// Without the library: no colours.
    fn default() -> ShikiHighlighting {
        ShikiHighlighting::new(Arc::new(NoShikiLibrary))
    }
}

impl ShikiHighlighting {
    /// Nothing is created before the first line is to be coloured.
    pub fn new(library: Arc<dyn ShikiLibrary>) -> ShikiHighlighting {
        ShikiHighlighting {
            library,
            highlighter: OnceLock::new(),
            loaded_languages: Mutex::default(),
            highlight_cache: Mutex::default(),
        }
    }

    /// `highlightShikiCodeLines`: the pieces of each of the lines, as many as there are lines.
    /// `None`: the file has no known language, or the library failed or took too long; the last
    /// two are remembered like an answer. Blocks. (`cancel` ends the wait; nothing is remembered.)
    pub fn highlight_shiki_code_lines(
        self: &Arc<Self>,
        input: &ShikiHighlightInput,
        cancel: &CancelToken,
    ) -> Option<Arc<ShikiHighlightLines>> {
        let language = infer_shiki_language(input.file_path.as_deref())?;
        let theme = shiki_theme_for_mode(input.mode);
        let cache_key = (theme, language, input.lines.join("\n"));
        if let Some(known) = lock(&self.highlight_cache).get(&cache_key) {
            return known.clone();
        }
        let (resolve, answer) = deferred();
        let highlighting = Arc::clone(self);
        let (_, language, code) = cache_key.clone();
        let line_count = input.lines.len();
        let _worker = zc_rt::registry::spawn("zc-tui-highlight", move || {
            resolve.resolve(highlighting.tokenize_lines(&language, &code, line_count, theme));
        });
        let highlighted = match answer.wait_timeout(HIGHLIGHT_TIMEOUT, cancel) {
            Ok(in_time) => in_time.flatten().map(Arc::new),
            Err(_) if cancel.is_cancelled() => return None,
            Err(_) => None,
        };
        lock(&self.highlight_cache).insert(cache_key, highlighted.clone());
        highlighted
    }

    /// `tokenizeLines`.
    fn tokenize_lines(
        &self,
        language: &str,
        code: &str,
        line_count: usize,
        theme: &str,
    ) -> Option<ShikiHighlightLines> {
        let highlighter = self.get_highlighter()?;
        if !lock(&self.loaded_languages).contains(language) {
            highlighter.load_language(language).ok()?;
            lock(&self.loaded_languages).insert(language.to_string());
        }
        let mut lines = highlighter.code_to_tokens(code, language, theme).ok()?;
        // `padTokenLines`.
        lines.resize(line_count, Vec::new());
        Some(lines)
    }

    /// `getHighlighter`.
    fn get_highlighter(&self) -> Option<&Arc<dyn ShikiHighlighter>> {
        self.highlighter
            .get_or_init(|| self.library.create_highlighter(&SHIKI_THEMES))
            .as_ref()
            .ok()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `shikiThemeForMode`.
fn shiki_theme_for_mode(mode: TuiThemeMode) -> &'static str {
    match mode {
        TuiThemeMode::Light => SHIKI_LIGHT_THEME,
        TuiThemeMode::Dark => SHIKI_DARK_THEME,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Instant;

    use serde_json::{Value, json};
    use zc_rt::latch::{Deferred, Resolver};

    use super::*;
    use crate::app_effort_command::tests::components_record;

    /// What the scripted library was told to do and what it was asked.
    #[derive(Default)]
    struct Script {
        act: Vec<String>,
        calls: Vec<Value>,
        /// What a language that never loads waits for: the end of the test.
        end: Option<Deferred<()>>,
    }

    /// The library of the probe.
    #[derive(Clone, Default)]
    pub(crate) struct ScriptedLibrary(Arc<Mutex<Script>>);

    impl ScriptedLibrary {
        /// From now on the library does this; the calls are counted anew.
        pub(crate) fn begin(&self, act: Vec<String>) {
            let mut script = lock(&self.0);
            script.act = act;
            script.calls.clear();
        }

        pub(crate) fn calls(&self) -> Vec<Value> {
            lock(&self.0).calls.clone()
        }

        fn never_ends_before(&self) -> Resolver<()> {
            let (resolve, end) = deferred();
            lock(&self.0).end = Some(end);
            resolve
        }

        fn called(&self, call: Value) {
            lock(&self.0).calls.push(call);
        }

        fn does(&self, what: &str) -> bool {
            lock(&self.0).act.iter().any(|one| one == what)
        }
    }

    /// The pieces the probe's library makes of a line: one per word, its blank included.
    fn fake_tokens(line: &str) -> Vec<ShikiHighlightSegment> {
        line.split_inclusive(' ')
            .enumerate()
            .map(|(index, text)| ShikiHighlightSegment {
                color: (index != 1).then(|| "#112233".to_string()),
                font_style: (index != 2).then(|| [0, 1, 0, 2, 12, 15][index % 6]),
                text: text.to_string(),
            })
            .collect()
    }

    impl ShikiLibrary for ScriptedLibrary {
        fn create_highlighter(&self, themes: &[&str]) -> Result<Arc<dyn ShikiHighlighter>, String> {
            self.called(json!(["create", {"langs": [], "themes": themes}]));
            if self.does("create fails") {
                return Err("no wasm".to_string());
            }
            Ok(Arc::new(self.clone()))
        }
    }

    impl ShikiHighlighter for ScriptedLibrary {
        fn load_language(&self, language: &str) -> Result<(), String> {
            self.called(json!(["load", language]));
            if self.does("load fails") {
                return Err("no grammar".to_string());
            }
            if self.does("hangs") {
                let end = lock(&self.0).end.take().unwrap();
                let _ = end.wait(&CancelToken::new());
            }
            Ok(())
        }

        fn code_to_tokens(
            &self,
            code: &str,
            language: &str,
            theme: &str,
        ) -> Result<ShikiHighlightLines, String> {
            self.called(json!(["tokens", code, {"lang": language, "theme": theme}]));
            if self.does("tokens fail") {
                return Err("no tokens".to_string());
            }
            let mut lines: ShikiHighlightLines = code.split('\n').map(fake_tokens).collect();
            if self.does("one line less") {
                lines.pop();
            }
            if self.does("one line more") {
                lines.push(fake_tokens("more"));
            }
            Ok(lines)
        }
    }

    fn segment_value(segment: &ShikiHighlightSegment) -> Value {
        let mut value = json!({"text": segment.text});
        if let Some(color) = &segment.color {
            value["color"] = json!(color);
        }
        if let Some(font_style) = segment.font_style {
            value["fontStyle"] = json!(font_style);
        }
        value
    }

    fn texts(value: &Value) -> Vec<String> {
        serde_json::from_value(value.clone()).unwrap()
    }

    #[test]
    fn the_language_of_a_file_is_the_recorded_one() {
        let names: Vec<&str> = BUNDLED_LANGUAGES.split(' ').collect();
        assert_eq!(components_record("shikiLanguages"), [json!(names)]);
        let rows = components_record("shikiLanguage");
        assert_eq!(rows.len(), 41);
        for row in rows {
            let language = infer_shiki_language(row["filePath"].as_str());
            assert_eq!(json!(language), row["language"], "{}", row["filePath"]);
        }
    }

    #[test]
    fn lines_are_coloured_failed_and_remembered_as_recorded() {
        let records = components_record("shikiHighlight");
        assert_eq!(records.len(), 6);
        for record in records {
            let library = ScriptedLibrary::default();
            let end_of_test = library.never_ends_before();
            let highlighting = Arc::new(ShikiHighlighting::new(Arc::new(library.clone())));
            for row in record["rows"].as_array().unwrap() {
                let step = &row["step"];
                library.begin(texts(&step["act"]));
                let from = Instant::now();
                let answer = highlighting.highlight_shiki_code_lines(
                    &ShikiHighlightInput {
                        file_path: step["filePath"].as_str().map(str::to_string),
                        lines: texts(&step["lines"]),
                        mode: if step["mode"] == "light" {
                            TuiThemeMode::Light
                        } else {
                            TuiThemeMode::Dark
                        },
                    },
                    &CancelToken::new(),
                );
                if row["waited"] == true {
                    assert!(from.elapsed() >= HIGHLIGHT_TIMEOUT);
                }
                let answer = answer.map(|lines| {
                    lines
                        .iter()
                        .map(|line| line.iter().map(segment_value).collect::<Value>())
                        .collect::<Value>()
                });
                assert_eq!(json!(library.calls()), row["calls"], "{step}");
                assert_eq!(json!(answer), row["answer"], "{step}");
            }
            drop(end_of_test);
        }
    }

    #[test]
    fn without_the_library_nothing_is_coloured() {
        let answer = Arc::new(ShikiHighlighting::default()).highlight_shiki_code_lines(
            &ShikiHighlightInput {
                file_path: Some("a.rs".to_string()),
                lines: vec!["let a = 1;".to_string()],
                mode: TuiThemeMode::Dark,
            },
            &CancelToken::new(),
        );
        assert_eq!(answer, None);
    }
}
