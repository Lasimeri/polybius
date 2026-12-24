//! Port of `apps/zcode-cli/packages/adapters/src/browser/executable.ts` (93 lines): the browser
//! that the managed runtime starts.
//!
//! NOT WHOLE: `loadPlaywrightChromium`, the load of the library, is missing. It is the last step of
//! the block, together with the library's child process.
//!
//! What differs: the library is not handed in as a module; of `playwright.chromium` this file needs
//! the one answer `executablePath()`, which comes as a function. `accessSync(path, X_OK)` is read
//! from the mode and the owner of the file (no `access(2)` in this crate): of a file of another
//! user every execute bit counts, whichever class this process belongs to.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::sync::Arc;

use serde_json::Value;
use zc_shared::port_env::process_env;
use zc_shared::runtime_env::EnvRecord;

use super::request::BrowserError;
use crate::network::subprocess_env::node_platform;
use crate::skills::roots::join;

/// The number of an object of the library. The same object has the same number until it is
/// disposed, so two numbers are compared where the original compares two objects.
pub type LibraryObject = u64;

/// What goes into a call of the library or comes out of it.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryValue {
    /// `undefined`, which is not `null`.
    Undefined,
    /// Plain data, `null` included.
    Json(Value),
    Object(LibraryObject),
    List(Vec<LibraryValue>),
    /// A `Map` with texts as keys, in its order.
    Entries(Vec<(String, LibraryValue)>),
    /// A `Buffer`.
    Bytes(Vec<u8>),
    /// The source text of a function that runs in the web page.
    PageFunction(&'static str),
}

/// Is told the object of an event, the name of the event and its first argument.
pub type LibraryListener = Arc<dyn Fn(LibraryObject, &str, LibraryValue) + Send + Sync>;

/// The library (playwright-core) as the files of this directory see it: objects are numbers, and
/// a method of one of them is called by its name. It knows no command of the browser port and no
/// rule of it.
pub trait PlaywrightLibrary: Send + Sync {
    /// Calls `object.method(...arguments)` and waits for its promise, if it gives one. `method`
    /// may go through properties (`mouse.click`). Several threads may call at the same time; a
    /// call that nobody waits for any more runs on. What is thrown is the error.
    fn call(
        &self,
        object: LibraryObject,
        method: &str,
        arguments: Vec<LibraryValue>,
    ) -> Result<LibraryValue, BrowserError> {
        self.call_in_order(object, method, arguments, &|| ())
    }

    /// Like [`PlaywrightLibrary::call`], and says when the call has its place in the order in which
    /// the library works: a call that begins after `sent` comes after this one. `sent` runs on the
    /// calling thread, at most once, at that moment and before the answer is waited for. It runs
    /// inside the library's ordering: it must not call the library, must not block and takes no
    /// lock that is held across a call. A call that fails before it is sent may return without it,
    /// so nobody relies on `sent` alone.
    fn call_in_order(
        &self,
        object: LibraryObject,
        method: &str,
        arguments: Vec<LibraryValue>,
        sent: &dyn Fn(),
    ) -> Result<LibraryValue, BrowserError>;

    /// `object.on(event, listener)`. When the event delivers an object, that object is subscribed
    /// to the events `follow` with the same listener before anything else can happen to it, as a
    /// JavaScript listener does that subscribes the object itself.
    ///
    /// An event that the library emits before it answers a call has reached its listener before
    /// that call returns. A listener may subscribe and dispose; it must not call.
    fn subscribe(
        &self,
        object: LibraryObject,
        event: &str,
        follow: &[&str],
        listener: LibraryListener,
    );

    /// Forgets the number of an object; its subscriptions end with it. This is what the garbage
    /// collector does in the original, not the method `dispose()` of a handle.
    fn dispose(&self, object: LibraryObject);
}

/// The library after its load.
#[derive(Clone)]
pub struct PlaywrightChromiumModule {
    pub library: Arc<dyn PlaywrightLibrary>,
    /// `playwright.chromium`.
    pub chromium: LibraryObject,
}

/// Does `work` with an object that is needed for it alone, and disposes it.
pub fn with_object<T>(
    library: &dyn PlaywrightLibrary,
    made: LibraryValue,
    work: impl FnOnce(LibraryObject) -> Result<T, BrowserError>,
) -> Result<T, BrowserError> {
    let LibraryValue::Object(object) = made else {
        return Err(BrowserError::new("The browser library gave no object"));
    };
    let outcome = work(object);
    library.dispose(object);
    outcome
}

/// What [`resolve_installed_browser_executable`] is told; what is absent is this process's own.
#[derive(Debug, Clone, Default)]
pub struct BrowserExecutableResolutionOptions {
    pub env: Option<EnvRecord>,
    pub executable_path: Option<String>,
    /// The Node platform name (`linux`, `darwin`, `win32`).
    pub platform: Option<String>,
}

const LINUX_BROWSER_PATHS: [&str; 5] = [
    "/usr/bin/google-chrome-stable",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/snap/bin/chromium",
];

const MAC_BROWSER_PATHS: [&str; 3] = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
];

/// `!text.trim()` of JavaScript, whose blanks hold U+FEFF and not U+0085.
fn is_blank(text: &str) -> bool {
    text.chars()
        .all(|c| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

fn windows_browser_paths(env: &EnvRecord) -> Vec<String> {
    ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(|name| env.get(*name))
        .filter(|root| !is_blank(root))
        .flat_map(|root| {
            [
                join(root, "Google/Chrome/Application/chrome.exe"),
                join(root, "Chromium/Application/chrome.exe"),
                join(root, "Microsoft/Edge/Application/msedge.exe"),
            ]
        })
        .collect()
}

fn is_usable_executable(path: &str, platform: &str) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    if platform == "win32" {
        return true;
    }
    let mode = metadata.permissions().mode();
    let own = std::fs::metadata("/proc/self").map(|process| process.uid());
    match own {
        Ok(uid) if uid != 0 && uid == metadata.uid() => mode & 0o100 != 0,
        _ => mode & 0o111 != 0,
    }
}

/// The path that the user gave for the browser, or the reason why it cannot be started.
pub fn validate_explicit_browser_executable(
    path: Option<&str>,
    platform: Option<&str>,
) -> Result<Option<String>, BrowserError> {
    validate_with(
        path,
        platform.unwrap_or(node_platform()),
        &is_usable_executable,
    )
}

fn validate_with(
    path: Option<&str>,
    platform: &str,
    is_usable: &dyn Fn(&str, &str) -> bool,
) -> Result<Option<String>, BrowserError> {
    let Some(path) = path else {
        return Ok(None);
    };
    if !path.starts_with('/') {
        return Err(BrowserError::new(format!(
            "Browser executable path must be absolute: {path}"
        )));
    }
    if !is_usable(path, platform) {
        return Err(BrowserError::new(format!(
            "Browser executable is missing or not executable: {path}"
        )));
    }
    Ok(Some(path.to_string()))
}

/// The browser to start: the explicit path, or else the library's own browser, or else the first
/// one that is installed at a known place. `playwright_executable_path` is the library's
/// `chromium.executablePath()`; it is not asked when there is an explicit path.
pub fn resolve_installed_browser_executable(
    playwright_executable_path: &dyn Fn() -> Result<String, BrowserError>,
    options: &BrowserExecutableResolutionOptions,
) -> Result<String, BrowserError> {
    resolve_with(playwright_executable_path, options, &is_usable_executable)
}

fn resolve_with(
    playwright_executable_path: &dyn Fn() -> Result<String, BrowserError>,
    options: &BrowserExecutableResolutionOptions,
    is_usable: &dyn Fn(&str, &str) -> bool,
) -> Result<String, BrowserError> {
    let platform = options.platform.as_deref().unwrap_or(node_platform());
    let explicit = validate_with(options.executable_path.as_deref(), platform, is_usable)?;
    if let Some(explicit) = explicit {
        return Ok(explicit);
    }

    let playwright_path = playwright_executable_path()?;
    let mut candidates = Vec::new();
    if !playwright_path.is_empty() {
        candidates.push(playwright_path);
    }
    match platform {
        "darwin" => candidates.extend(MAC_BROWSER_PATHS.map(String::from)),
        "win32" => candidates.extend(match &options.env {
            Some(env) => windows_browser_paths(env),
            None => windows_browser_paths(&process_env()),
        }),
        _ => candidates.extend(LINUX_BROWSER_PATHS.map(String::from)),
    }
    candidates
        .into_iter()
        .find(|candidate| is_usable(candidate, platform))
        .ok_or_else(|| {
            BrowserError::new(
                "No installed Chrome or Chromium executable was found. \
                 Install Chromium or pass --browser-executable <absolute-path>.",
            )
        })
}

/// The library of the tests: it answers what the script of a recorded row says. The probes play the
/// same script to the original with `lanes/t18/browser_script.mjs`.
#[cfg(test)]
pub(crate) mod scripted {
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard, mpsc};
    use std::thread;

    use serde_json::json;
    use zc_rt::{CancelReason, CancelToken, Latch};

    use super::*;

    /// `script` holds for each `object.method` a list of answers; the last one stays. An answer is
    /// an object with one of `value`, `object` (a name), `list`, `entries`, `bytes` (their text)
    /// and `throws`, or none for `undefined`; its events `emit` come first.
    ///
    /// `sets` replaces the answers of other methods before that, their count starts anew. `wait`
    /// (a name) keeps all of it back until [`ScriptedLibrary::let_go`] opens that name; `never`
    /// gives no answer, its `sets` and `emit` come at once. A call that waits blocks its thread,
    /// until [`ScriptedLibrary::finish`] at the latest.
    pub(crate) struct ScriptedLibrary {
        /// The texts for the page that the record knows; the log holds their index.
        texts: Vec<String>,
        state: Mutex<State>,
        /// The end of the script: what still waits then gets an error.
        ended: CancelToken,
    }

    #[derive(Default)]
    struct State {
        script: Value,
        /// The objects by name; the number of one is its index and one.
        names: Vec<String>,
        asked: HashMap<String, usize>,
        log: Vec<Value>,
        disposed: Vec<String>,
        subscriptions: Vec<Subscription>,
        /// What a waiting answer waits for, by name.
        gates: HashMap<String, Latch>,
    }

    #[derive(Clone)]
    struct Subscription {
        object: LibraryObject,
        event: String,
        follow: Vec<String>,
        listener: LibraryListener,
    }

    impl ScriptedLibrary {
        pub(crate) fn new(script: &Value, texts: &[String]) -> Arc<ScriptedLibrary> {
            Arc::new(ScriptedLibrary {
                texts: texts.to_vec(),
                state: Mutex::new(State {
                    script: script.clone(),
                    ..State::default()
                }),
                ended: CancelToken::new(),
            })
        }

        fn state(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(|p| p.into_inner())
        }

        /// The number of the object with this name.
        pub(crate) fn object(&self, name: &str) -> LibraryObject {
            let mut state = self.state();
            let known = state.names.iter().position(|known| known == name);
            let index = known.unwrap_or_else(|| {
                state.names.push(name.to_string());
                state.names.len() - 1
            });
            index as LibraryObject + 1
        }

        /// The name of the object with this number.
        pub(crate) fn name(&self, object: LibraryObject) -> String {
            self.state().names[object as usize - 1].clone()
        }

        /// The calls and subscriptions so far, as the probe logs them.
        pub(crate) fn log(&self) -> Value {
            Value::Array(self.state().log.clone())
        }

        /// The names of the disposed objects, in their order.
        pub(crate) fn disposed(&self) -> Vec<String> {
            self.state().disposed.clone()
        }

        /// Lets `object` emit `event`.
        pub(crate) fn emit(&self, object: &str, event: &str, argument: &Value) {
            let number = self.object(object);
            let argument = self.answer(argument).unwrap();
            let reached: Vec<Subscription> = self
                .state()
                .subscriptions
                .iter()
                .filter(|one| one.object == number && one.event == event)
                .cloned()
                .collect();
            for one in reached {
                if let LibraryValue::Object(delivered) = argument {
                    for event in &one.follow {
                        self.subscribe(delivered, event, &[], Arc::clone(&one.listener));
                    }
                }
                (one.listener)(number, event, argument.clone());
            }
        }

        /// Replaces the answers of the methods named in `answers`.
        pub(crate) fn set(&self, answers: &Value) {
            let mut state = self.state();
            for (key, answers) in answers.as_object().into_iter().flatten() {
                state.script[key] = answers.clone();
                state.asked.remove(key);
            }
        }

        fn gate(&self, name: &str) -> Latch {
            let mut state = self.state();
            state.gates.entry(name.to_string()).or_default().clone()
        }

        /// Waits as an answer does that comes later or never.
        fn keep_back(&self, gate: &Latch) -> Result<(), BrowserError> {
            gate.wait(&self.ended)
                .map_err(|_| BrowserError::new("The script has ended"))
        }

        fn answer(&self, answer: &Value) -> Result<LibraryValue, BrowserError> {
            if let Some(error) = answer.get("throws") {
                return Err(BrowserError {
                    name: error["name"].as_str().unwrap_or("Error").to_string(),
                    message: error["message"].as_str().unwrap().to_string(),
                });
            }
            Ok(if let Some(value) = answer.get("value") {
                LibraryValue::Json(value.clone())
            } else if let Some(name) = answer.get("object") {
                LibraryValue::Object(self.object(name.as_str().unwrap()))
            } else if let Some(list) = answer.get("list") {
                let list = list.as_array().unwrap().iter();
                LibraryValue::List(list.map(|one| self.answer(one)).collect::<Result<_, _>>()?)
            } else if let Some(entries) = answer.get("entries") {
                let entries = entries.as_array().unwrap().iter();
                LibraryValue::Entries(
                    entries
                        .map(|one| {
                            let key = one[0].as_str().unwrap().to_string();
                            Ok((key, self.answer(&one[1])?))
                        })
                        .collect::<Result<_, BrowserError>>()?,
                )
            } else if let Some(text) = answer.get("bytes") {
                LibraryValue::Bytes(text.as_str().unwrap().as_bytes().to_vec())
            } else {
                LibraryValue::Undefined
            })
        }

        fn logged(&self, argument: &LibraryValue) -> Value {
            match argument {
                LibraryValue::Undefined => Value::Null,
                LibraryValue::Json(value) => value.clone(),
                LibraryValue::Object(object) => json!({ "object": self.name(*object) }),
                LibraryValue::List(list) => list.iter().map(|one| self.logged(one)).collect(),
                LibraryValue::Entries(_) | LibraryValue::Bytes(_) => json!("no argument"),
                LibraryValue::PageFunction(text) => {
                    json!({ "text": self.texts.iter().position(|known| known == text) })
                }
            }
        }
    }

    impl PlaywrightLibrary for ScriptedLibrary {
        fn call_in_order(
            &self,
            object: LibraryObject,
            method: &str,
            arguments: Vec<LibraryValue>,
            sent: &dyn Fn(),
        ) -> Result<LibraryValue, BrowserError> {
            let key = format!("{}.{method}", self.name(object));
            let arguments: Vec<Value> = arguments.iter().map(|one| self.logged(one)).collect();
            let answer = {
                let mut state = self.state();
                state
                    .log
                    .push(json!({ "call": key, "arguments": arguments }));
                let asked = state.asked.entry(key.clone()).or_default();
                *asked += 1;
                let count = *asked;
                let answers = state.script[&key].as_array();
                answers.and_then(|list| list.get(count - 1).or(list.last()).cloned())
            };
            sent();
            let Some(answer) = answer else {
                return Err(BrowserError::new(format!("The script has no {key}")));
            };
            if let Some(name) = answer["wait"].as_str() {
                self.keep_back(&self.gate(name))?;
            }
            self.set(&answer["sets"]);
            for event in answer["emit"].as_array().into_iter().flatten() {
                self.emit(
                    event["object"].as_str().unwrap(),
                    event["event"].as_str().unwrap(),
                    &event["argument"],
                );
            }
            if answer["never"] == true {
                self.keep_back(&Latch::new())?;
            }
            self.answer(&answer)
        }

        fn subscribe(
            &self,
            object: LibraryObject,
            event: &str,
            follow: &[&str],
            listener: LibraryListener,
        ) {
            let on = format!("{}.{event}", self.name(object));
            let mut state = self.state();
            state.log.push(json!({ "on": on }));
            state.subscriptions.push(Subscription {
                object,
                event: event.to_string(),
                follow: follow.iter().map(|one| one.to_string()).collect(),
                listener,
            });
        }

        fn dispose(&self, object: LibraryObject) {
            let name = self.name(object);
            let mut state = self.state();
            state.subscriptions.retain(|one| one.object != object);
            state.disposed.push(name);
        }
    }

    /// The order that the trait promises: the event of a call reaches its listener before the
    /// answer, the delivered object is followed, and an object keeps its number.
    #[test]
    fn events_come_before_the_answer_of_their_call() {
        let script = json!({
            "context.newPage": [{
                "emit": [
                    { "object": "context", "event": "page", "argument": { "object": "page" } },
                    { "object": "page", "event": "close", "argument": {} },
                ],
                "object": "page",
            }],
            "page.title": [{ "value": "first" }, { "throws": { "message": "gone" } }],
        });
        let library = ScriptedLibrary::new(&script, &[]);
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hears = Arc::clone(&heard);
        let context = library.object("context");
        library.subscribe(
            context,
            "page",
            &["close"],
            Arc::new(move |object, event, argument| {
                let mut heard = hears.lock().unwrap();
                heard.push((object, event.to_string(), argument));
            }),
        );
        let made = library.call(context, "newPage", Vec::new()).unwrap();
        let page = library.object("page");
        assert_eq!(made, LibraryValue::Object(page));
        assert_eq!(
            *heard.lock().unwrap(),
            [
                (context, "page".to_string(), LibraryValue::Object(page)),
                (page, "close".to_string(), LibraryValue::Undefined),
            ]
        );
        let titles = with_object(&*library, made, |page| {
            let first = library.call(page, "title", Vec::new());
            Ok([first, library.call(page, "title", Vec::new())])
        });
        assert_eq!(
            titles,
            Ok([
                Ok(LibraryValue::Json(json!("first"))),
                Err(BrowserError::new("gone")),
            ])
        );
        assert_eq!(library.disposed(), ["page"]);
        library.emit("page", "close", &json!({}));
        assert_eq!(heard.lock().unwrap().len(), 2);
        let no_object = with_object(&*library, LibraryValue::Undefined, |_| Ok(()));
        assert!(no_object.is_err());
        assert_eq!(library.log().as_array().unwrap().len(), 5);
    }

    impl ScriptedLibrary {
        /// Lets the answers come that wait for `name`, those that are asked for later too.
        pub(crate) fn let_go(&self, name: &str) {
            self.gate(name).set();
        }

        /// Ends the script: what still waits, or waits from now on, answers with an error.
        pub(crate) fn finish(&self) {
            self.ended.cancel(CancelReason::Shutdown);
        }
    }

    /// An answer that waits keeps its events and its `sets` back too, one that never comes gives
    /// them at once, and the end of the script frees every thread.
    #[test]
    fn an_answer_comes_when_it_is_let_go() {
        let script = json!({
            "page.goto": [{
                "wait": "goto",
                "sets": { "page.url": [{ "value": "second" }] },
                "emit": [{ "object": "page", "event": "load", "argument": {} }],
                "value": "arrived",
            }],
            "page.url": [{ "value": "first" }],
            "page.close": [{ "never": true, "sets": { "page.url": [{ "value": "third" }] } }],
        });
        let library = ScriptedLibrary::new(&script, &[]);
        let page = library.object("page");
        let (hears, heard) = mpsc::channel();
        let listener: LibraryListener = Arc::new(move |_, event, _| {
            hears.send(event.to_string()).unwrap();
        });
        library.subscribe(page, "load", &[], listener);
        let url = || library.call(page, "url", Vec::new());
        let (answers, answered) = mpsc::channel();
        thread::scope(|scope| {
            for method in ["goto", "close"] {
                let (library, answers) = (&library, answers.clone());
                scope.spawn(move || {
                    let answer = library.call(page, method, Vec::new());
                    answers.send((method, answer)).unwrap();
                });
                while !library.log().to_string().contains(method) {
                    thread::yield_now();
                }
                if method == "goto" {
                    assert_eq!(url(), Ok(LibraryValue::Json(json!("first"))));
                    assert!(heard.try_recv().is_err() && answered.try_recv().is_err());
                    library.let_go("goto");
                    let arrived = Ok(LibraryValue::Json(json!("arrived")));
                    assert_eq!(answered.recv().unwrap(), ("goto", arrived));
                    assert_eq!(heard.try_recv().unwrap(), "load");
                    assert_eq!(url(), Ok(LibraryValue::Json(json!("second"))));
                }
            }
            while url() != Ok(LibraryValue::Json(json!("third"))) {
                thread::yield_now();
            }
            assert!(answered.try_recv().is_err());
            library.finish();
            let ended = Err(BrowserError::new("The script has ended"));
            assert_eq!(answered.recv().unwrap(), ("close", ended));
        });
        let again = library.call(page, "goto", Vec::new());
        assert_eq!(again, Ok(LibraryValue::Json(json!("arrived"))));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::OnceLock;

    use serde_json::{Value, json};

    use super::*;

    /// The rows of one kind of lanes/t18/browser_executable_probe.out, with the scratch directory
    /// of this process in the place of the probe's, and that directory. Its files are the
    /// record's, made once.
    fn rows(kind: &str) -> (Vec<Value>, &'static str) {
        static SCRATCH: OnceLock<String> = OnceLock::new();
        let record = include_str!("../../../../lanes/t18/browser_executable_probe.out");
        let scratch = SCRATCH.get_or_init(|| {
            let root = std::env::current_exe()
                .expect("the test executable has a path")
                .parent()
                .expect("it is in a directory")
                .join(format!("browser-executable-{}", std::process::id()));
            let first: Value = serde_json::from_str(record.lines().next().unwrap()).unwrap();
            for file in first["files"].as_array().unwrap() {
                let path = root.join(file["path"].as_str().unwrap());
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                match file["type"].as_str().unwrap() {
                    "link" => {
                        std::os::unix::fs::symlink(file["to"].as_str().unwrap(), &path).unwrap();
                        continue;
                    }
                    "dir" => std::fs::create_dir_all(&path).unwrap(),
                    _ => std::fs::write(&path, "placeholder\n").unwrap(),
                }
                let mode = u32::from_str_radix(file["mode"].as_str().unwrap(), 8).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            }
            root.to_string_lossy().into_owned()
        });
        let rows = record
            .lines()
            .map(|line| serde_json::from_str(&line.replace("SCRATCH", scratch)).unwrap())
            .filter(|row: &Value| row["kind"] == kind)
            .collect();
        (rows, scratch)
    }

    /// Whether `result` is what the row holds: its `value`, or its `error`.
    fn is_answer(result: Result<Value, BrowserError>, row: &Value) -> bool {
        match result {
            Ok(value) => row.get("value") == Some(&value),
            Err(error) => {
                row.get("error") == Some(&json!({ "name": error.name, "message": error.message }))
            }
        }
    }

    fn assert_none_wrong(wrong: &[String], count: usize, expected: usize) {
        let first: Vec<&str> = wrong.iter().take(5).map(String::as_str).collect();
        assert_eq!((count, wrong.len()), (expected, 0), "{}", first.join("\n"));
    }

    #[test]
    fn an_explicit_browser_is_checked_as_the_originals() {
        let (rows, _) = rows("explicit");
        let wrong: Vec<String> = rows
            .iter()
            .filter(|row| {
                let answer = validate_explicit_browser_executable(
                    row["path"].as_str(),
                    row["platform"].as_str(),
                );
                !is_answer(answer.map(|path| json!(path)), row)
            })
            .map(Value::to_string)
            .collect();
        assert_none_wrong(&wrong, rows.len(), 69);
    }

    /// Outside the scratch directory no file exists, here as in the probe: what the machine of the
    /// test has installed plays no part.
    #[test]
    fn the_installed_browser_is_found_as_the_original_finds_it() {
        let (rows, scratch) = rows("installed");
        let wrong: Vec<String> = rows
            .iter()
            .filter(|row| {
                let calls = Cell::new(0);
                let asked = RefCell::new(Vec::new());
                let library = || {
                    calls.set(calls.get() + 1);
                    match row["library"]["throws"].as_str() {
                        Some(message) => Err(BrowserError::new(message)),
                        None => Ok(row["library"]["returns"].as_str().unwrap().to_string()),
                    }
                };
                let is_usable = |path: &str, platform: &str| {
                    asked.borrow_mut().push(path.to_string());
                    path.starts_with(&format!("{scratch}/")) && is_usable_executable(path, platform)
                };
                let options = BrowserExecutableResolutionOptions {
                    env: Some(serde_json::from_value(row["env"].clone()).unwrap()),
                    executable_path: row["executablePath"].as_str().map(String::from),
                    platform: row["platform"].as_str().map(String::from),
                };
                let answer = resolve_with(&library, &options, &is_usable);
                !is_answer(answer.map(|path| json!(path)), row)
                    || row["calls"] != json!(calls.get())
                    || row["asked"] != json!(asked.into_inner())
            })
            .map(Value::to_string)
            .collect();
        assert_none_wrong(&wrong, rows.len(), 58);
    }
}
