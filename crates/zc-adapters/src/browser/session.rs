//! Port of `apps/zcode-cli/packages/adapters/src/browser/session.ts` (121 lines): the tabs of one
//! browser context, the active one among them, and the dialogs that wait for an answer.
//!
//! What differs: context, page and dialog are objects of the [`PlaywrightLibrary`], and a question
//! that the original answers from memory (`isClosed`, `url`, `pages`) is a call that can fail. The
//! numbers of pages and dialogs live as long as the library, since a call of another thread may
//! still name them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};
use zc_contracts::interfaces::browser_control_port::{
    BrowserTabLifecycle, BrowserTabSummary, BrowserViewportSize,
};
use zc_libs::ids::uuid_v4;

use super::executable::{LibraryListener, LibraryObject, LibraryValue, PlaywrightLibrary};
use super::request::BrowserError;

/// A page and the id under which the agent knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedCdpTab {
    pub id: String,
    pub page: LibraryObject,
}

const DEFAULT_VIEWPORT: BrowserViewportSize = BrowserViewportSize {
    width: 1280.0,
    height: 720.0,
};

/// What the events of the library change too.
#[derive(Default)]
struct State {
    dialogs: HashMap<String, LibraryObject>,
    /// In the order in which they were registered.
    tabs: Vec<ManagedCdpTab>,
    active_tab_id: Option<String>,
    /// The id of each page that was ever registered: a page keeps it in its listeners.
    ids: HashMap<LibraryObject, String>,
}

impl State {
    /// The tab of this page, and whether it is new.
    fn register(&mut self, page: LibraryObject) -> (ManagedCdpTab, bool) {
        if let Some(existing) = self.tabs.iter().find(|tab| tab.page == page) {
            return (existing.clone(), false);
        }
        let tab = ManagedCdpTab {
            id: format!("tab:{}", uuid_v4()),
            page,
        };
        self.tabs.push(tab.clone());
        self.ids.insert(page, tab.id.clone());
        self.active_tab_id.get_or_insert_with(|| tab.id.clone());
        (tab, true)
    }

    fn remove(&mut self, tab_id: &str) {
        self.tabs.retain(|tab| tab.id != tab_id);
        self.dialogs.remove(tab_id);
    }

    /// Hands the place of the active tab on when it was this one's.
    fn leave(&mut self, tab_id: &str) {
        if self.active_tab_id.as_deref() == Some(tab_id) {
            self.active_tab_id = self.tabs.last().map(|tab| tab.id.clone());
        }
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|p| p.into_inner())
}

/// The events of a page.
const PAGE_EVENTS: [&str; 2] = ["dialog", "close"];

/// The tabs of one browser context.
pub struct ManagedCdpSession {
    library: Arc<dyn PlaywrightLibrary>,
    context: LibraryObject,
    state: Arc<Mutex<State>>,
    listener: LibraryListener,
}

impl ManagedCdpSession {
    pub fn new(
        library: Arc<dyn PlaywrightLibrary>,
        context: LibraryObject,
    ) -> Result<ManagedCdpSession, BrowserError> {
        let state = Arc::new(Mutex::new(State::default()));
        let told = Arc::clone(&state);
        let listener: LibraryListener = Arc::new(move |object, event, argument| {
            let mut state = lock(&told);
            match (event, argument) {
                ("page", LibraryValue::Object(page)) => {
                    state.register(page);
                }
                ("dialog", LibraryValue::Object(dialog)) => {
                    if let Some(id) = state.ids.get(&object).cloned() {
                        state.dialogs.insert(id, dialog);
                    }
                }
                ("close", _) => {
                    if let Some(id) = state.ids.get(&object).cloned() {
                        state.remove(&id);
                        state.leave(&id);
                    }
                }
                _ => {}
            }
        });
        let session = ManagedCdpSession {
            library,
            context,
            state,
            listener,
        };
        if let LibraryValue::List(pages) = session.call(context, "pages", Vec::new())? {
            for page in pages {
                if let LibraryValue::Object(page) = page {
                    session.register_page(page);
                }
            }
        }
        session
            .library
            .subscribe(context, "page", &PAGE_EVENTS, Arc::clone(&session.listener));
        Ok(session)
    }

    /// The context of these tabs.
    pub fn context(&self) -> LibraryObject {
        self.context
    }

    pub fn tab_ids(&self) -> Vec<String> {
        let state = lock(&self.state);
        state.tabs.iter().map(|tab| tab.id.clone()).collect()
    }

    pub fn active_tab_id(&self) -> Option<String> {
        lock(&self.state).active_tab_id.clone()
    }

    pub fn create_tab(&self) -> Result<ManagedCdpTab, BrowserError> {
        let made = self.call(self.context, "newPage", Vec::new())?;
        let LibraryValue::Object(page) = made else {
            return Err(BrowserError::new("The browser library gave no page"));
        };
        let tab = self.register_page(page);
        lock(&self.state).active_tab_id = Some(tab.id.clone());
        self.call(page, "bringToFront", Vec::new())?;
        Ok(tab)
    }

    /// The tab with this id, or without an id the active one, or any that is open, or a new one.
    pub fn ensure_tab(&self, tab_id: Option<&str>) -> Result<ManagedCdpTab, BrowserError> {
        if let Some(tab_id) = tab_id.filter(|id| !id.is_empty()) {
            return match self.tab(tab_id) {
                Some(tab) if !self.is_closed(&tab) => Ok(tab),
                _ => Err(BrowserError::new(format!(
                    "Browser tab '{tab_id}' is unavailable"
                ))),
            };
        }
        let active = self.active_tab_id().and_then(|id| self.tab(&id));
        if let Some(active) = active
            && !self.is_closed(&active)
        {
            return Ok(active);
        }
        let tabs = lock(&self.state).tabs.clone();
        match tabs.into_iter().find(|tab| !self.is_closed(tab)) {
            Some(fallback) => Ok(fallback),
            None => self.create_tab(),
        }
    }

    pub fn activate_tab(&self, tab_id: &str) -> Result<ManagedCdpTab, BrowserError> {
        let tab = self.ensure_tab(Some(tab_id))?;
        lock(&self.state).active_tab_id = Some(tab.id.clone());
        self.call(tab.page, "bringToFront", Vec::new())?;
        Ok(tab)
    }

    pub fn close_tab(&self, tab_id: Option<&str>) -> Result<(), BrowserError> {
        let tab = self.ensure_tab(tab_id)?;
        lock(&self.state).remove(&tab.id);
        if !self.is_closed(&tab) {
            let options = LibraryValue::Json(json!({ "runBeforeUnload": false }));
            self.call(tab.page, "close", vec![options])?;
        }
        lock(&self.state).leave(&tab.id);
        Ok(())
    }

    /// The open tabs. One whose page goes away between two questions about it is not listed.
    pub fn list_tabs(&self) -> Vec<BrowserTabSummary> {
        let mut summaries = Vec::new();
        // The tabs may change between two calls: each step takes the next one that is there then.
        let mut seen: Vec<String> = Vec::new();
        loop {
            let next = {
                let state = lock(&self.state);
                let next = state.tabs.iter().find(|tab| !seen.contains(&tab.id));
                next.cloned()
            };
            let Some(tab) = next else {
                return summaries;
            };
            seen.push(tab.id.clone());
            if self.is_closed(&tab) {
                continue;
            }
            let url = self.call(tab.page, "url", Vec::new());
            let title = self.call(tab.page, "title", Vec::new());
            let size = self.call(tab.page, "viewportSize", Vec::new());
            let (Ok(url), Ok(size)) = (url, size) else {
                continue;
            };
            let viewport = match size {
                LibraryValue::Json(size) => serde_json::from_value(size).ok(),
                _ => None,
            };
            let active = self.active_tab_id().as_ref() == Some(&tab.id);
            summaries.push(BrowserTabSummary {
                tab_id: tab.id,
                url: text(url),
                title: title.map(text).unwrap_or_default(),
                viewport: viewport.unwrap_or(DEFAULT_VIEWPORT),
                active: active.then_some(true),
                lifecycle: Some(BrowserTabLifecycle::Active),
            });
        }
    }

    pub fn dialog_for(&self, tab_id: &str) -> Option<LibraryObject> {
        lock(&self.state).dialogs.get(tab_id).copied()
    }

    pub fn clear_dialog(&self, tab_id: &str) {
        lock(&self.state).dialogs.remove(tab_id);
    }

    /// `None` as the viewport is the default one.
    pub fn set_viewport(
        &self,
        tab_id: Option<&str>,
        viewport: Option<BrowserViewportSize>,
    ) -> Result<(), BrowserError> {
        let tab = self.ensure_tab(tab_id)?;
        let size = json!(viewport.unwrap_or(DEFAULT_VIEWPORT));
        self.call(tab.page, "setViewportSize", vec![LibraryValue::Json(size)])?;
        Ok(())
    }

    /// Forgets the tabs and closes the context, if its browser is still there.
    pub fn close(&self) {
        {
            let mut state = lock(&self.state);
            state.dialogs.clear();
            state.tabs.clear();
        }
        let Ok(LibraryValue::Object(browser)) = self.call(self.context, "browser", Vec::new())
        else {
            return;
        };
        let connected = self.call(browser, "isConnected", Vec::new());
        if connected == Ok(LibraryValue::Json(Value::Bool(true))) {
            // A context that cannot be closed is no failure of the end.
            let _ = self.call(self.context, "close", Vec::new());
        }
    }

    fn call(
        &self,
        object: LibraryObject,
        method: &str,
        arguments: Vec<LibraryValue>,
    ) -> Result<LibraryValue, BrowserError> {
        self.library.call(object, method, arguments)
    }

    /// `page.isClosed()`. In the original this cannot fail; a library that gives no answer has no
    /// open page any more.
    fn is_closed(&self, tab: &ManagedCdpTab) -> bool {
        let closed = self.call(tab.page, "isClosed", Vec::new());
        !matches!(closed, Ok(LibraryValue::Json(Value::Bool(false))))
    }

    fn tab(&self, tab_id: &str) -> Option<ManagedCdpTab> {
        let state = lock(&self.state);
        state.tabs.iter().find(|tab| tab.id == tab_id).cloned()
    }

    fn register_page(&self, page: LibraryObject) -> ManagedCdpTab {
        let (tab, is_new) = lock(&self.state).register(page);
        if is_new {
            for event in PAGE_EVENTS {
                let listener = Arc::clone(&self.listener);
                self.library.subscribe(page, event, &[], listener);
            }
        }
        tab
    }
}

/// A text that the library gave.
fn text(value: LibraryValue) -> String {
    match value {
        LibraryValue::Json(Value::String(text)) => text,
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::executable::scripted::ScriptedLibrary;
    use super::*;

    /// The real ids behind the record's `tab:1`, `tab:2`: numbered as they are first seen.
    #[derive(Default)]
    struct Ids(Vec<String>);

    impl Ids {
        fn mask(&mut self, id: &str) -> String {
            let known = self.0.iter().position(|seen| seen == id);
            let index = known.unwrap_or_else(|| {
                self.0.push(id.to_string());
                self.0.len() - 1
            });
            format!("tab:{}", index + 1)
        }

        fn real(&self, masked: &str) -> String {
            let number = masked.strip_prefix("tab:").and_then(|it| it.parse().ok());
            let index = number.and_then(|number: usize| number.checked_sub(1));
            let real = index.and_then(|index| self.0.get(index));
            real.cloned().unwrap_or_else(|| masked.to_string())
        }

        fn mask_text(&self, text: &str) -> String {
            let ids = self.0.iter().enumerate();
            ids.fold(text.to_string(), |all, (index, id)| {
                all.replace(id, &format!("tab:{}", index + 1))
            })
        }
    }

    fn state(session: &ManagedCdpSession, library: &ScriptedLibrary, ids: &mut Ids) -> Value {
        let tabs: Vec<String> = session.tab_ids().iter().map(|id| ids.mask(id)).collect();
        let active = session.active_tab_id().map(|id| ids.mask(&id));
        let dialogs = ids.0.iter().map(|id| session.dialog_for(id));
        let dialogs: Vec<_> = dialogs.map(|it| it.map(|it| library.name(it))).collect();
        json!({ "tabs": tabs, "active": active, "dialogs": dialogs })
    }

    fn step(
        one: &Value,
        session: &ManagedCdpSession,
        library: &ScriptedLibrary,
        ids: &mut Ids,
    ) -> Result<Value, BrowserError> {
        let id = one["tab"].as_str().map(|id| ids.real(id));
        let id = id.as_deref();
        let tab =
            |tab: ManagedCdpTab| json!({ "id": ids.mask(&tab.id), "page": library.name(tab.page) });
        let nothing = |()| Value::Null;
        match one["do"].as_str().unwrap() {
            "emit" => {
                let object = one["object"].as_str().unwrap();
                library.emit(object, one["event"].as_str().unwrap(), &one["argument"]);
                Ok(Value::Null)
            }
            "createTab" => session.create_tab().map(tab),
            "ensureTab" => session.ensure_tab(id).map(tab),
            "activateTab" => session.activate_tab(id.unwrap()).map(tab),
            "closeTab" => session.close_tab(id).map(nothing),
            "listTabs" => {
                let mut tabs = session.list_tabs();
                for tab in &mut tabs {
                    tab.tab_id = ids.mask(&tab.tab_id);
                }
                Ok(json!(tabs))
            }
            "clearDialog" => {
                session.clear_dialog(id.unwrap());
                Ok(Value::Null)
            }
            "setViewport" => {
                let viewport = serde_json::from_value(one["viewport"].clone()).unwrap();
                session.set_viewport(id, viewport).map(nothing)
            }
            "close" => {
                session.close();
                Ok(Value::Null)
            }
            other => panic!("no step {other}"),
        }
    }

    /// Every step of every case of lanes/t18/browser_session_probe.out: its answer, the tabs, the
    /// active one and the dialogs after it, and at the end the calls of the library in their order.
    #[test]
    fn a_session_keeps_its_tabs_as_the_original_does() {
        let mut wrong = Vec::new();
        let mut counts = (0, 0);
        for line in include_str!("../../../../lanes/t18/browser_session_probe.out").lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let library = ScriptedLibrary::new(&row["script"], &[]);
            let context = library.object("context");
            let session = ManagedCdpSession::new(library.clone(), context).unwrap();
            let mut ids = Ids::default();
            counts.0 += 1;
            if state(&session, &library, &mut ids) != row["start"] {
                wrong.push(format!("{}: start", row["name"]));
            }
            for (index, one) in row["steps"].as_array().unwrap().iter().enumerate() {
                counts.1 += 1;
                let answer = step(one, &session, &library, &mut ids);
                let is_right = match &answer {
                    Ok(value) => one.get("value") == Some(value),
                    Err(error) => {
                        let message = ids.mask_text(&error.message);
                        one["error"] == json!({ "name": error.name, "message": message })
                    }
                };
                if !is_right || state(&session, &library, &mut ids) != one["state"] {
                    wrong.push(format!("{}: step {index}: {answer:?}", row["name"]));
                }
            }
            if library.log() != row["log"] {
                wrong.push(format!("{}: the calls", row["name"]));
            }
        }
        let first = wrong.iter().take(5).cloned().collect::<Vec<_>>();
        assert_eq!((counts, wrong.len()), ((19, 93), 0), "{}", first.join("\n"));
    }

    /// The getters of the original never fail; a library that is gone answers none of them.
    #[test]
    fn a_library_that_is_gone_has_no_open_page_read_not_probed() {
        let script = json!({
            "context.pages": [{ "list": [{ "object": "p1" }, { "object": "p2" }] }],
            "p1.isClosed": [{ "value": false }],
        });
        let library = ScriptedLibrary::new(&script, &[]);
        let session = ManagedCdpSession::new(library.clone(), library.object("context")).unwrap();
        assert_eq!(session.list_tabs(), []);
        let id = session.tab_ids()[1].clone();
        let gone = BrowserError::new(format!("Browser tab '{id}' is unavailable"));
        assert_eq!(session.ensure_tab(Some(&id)), Err(gone));
    }
}
