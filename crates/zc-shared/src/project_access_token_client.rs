//! Port of `packages/shared/src/project-access-token-client.ts`: resolving the project access
//! token of a signed-in account (key location metadata, the project API key, then the PAT).
//!
//! Differences from the TypeScript:
//! - `resolve` blocks. The shared pending key-location promise of concurrent callers is a slot
//!   with a condition variable (the pattern of `project_access_token.rs`): the first caller
//!   computes it, callers arriving meanwhile wait for its outcome. Session identity checks
//!   (`#sessions.get(key) !== current`) compare `Arc` pointers. No lock is held while a request,
//!   the location store or the observer runs.
//! - The injected `request` returns the decoded JSON body or a [`ProjectAccessTokenFailure`]
//!   (a confirmed transient failure is `ProjectAccessTokenFailure::Transient`).
//! - The location store is the trait [`ProjectAccessTokenLocationStore`]; a thrown store error
//!   is [`LocationStoreError`] (the error object as JSON, so that
//!   `isCredentialDecryptError` can read its `code` and `message`). The optional
//!   `recoverUnreadable` is `can_recover_unreadable` plus `recover_unreadable`.
//! - `resolve` fails with `SharedError::Error` whose message is the fixed code, exactly like the
//!   `throw new Error(code)` of the TypeScript. An invalid `origin` fails before that mapping
//!   with a `TypeError` ("Invalid URL"), as `new URL` throws outside the `try`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zc_json::number::is_js_whitespace;
use zc_net::url::{Url, encode_uri_component};
use zc_regex::JsRegex;
use zc_schema::Schema;
use zc_schema::schema::{array, number, object, string, union, unknown};

use crate::api_key_usage_scene::API_KEY_USAGE_SCENE;
use crate::errors::SharedError;
use crate::oauth::is_credential_decrypt_error;
use crate::project_access_token::{
    ProjectAccessTokenCache, ProjectAccessTokenCacheOptions, ProjectAccessTokenError,
    ProjectAccessTokenErrorCode, ProjectAccessTokenFailure, ProjectAccessTokenFamily,
    ProjectAccessTokenResult, ProjectAccessTokenScope,
};
use crate::project_access_token_response::project_token_success_code_schema;
use crate::version::ZCODE_VERSION;

const DEFAULT_ORGANIZATION_NAME: &str = "\u{9ed8}\u{8ba4}\u{673a}\u{6784}";
const DEFAULT_PROJECT_NAME: &str = "\u{9ed8}\u{8ba4}\u{9879}\u{76ee}";

fn customer_schema() -> Schema {
    object([(
        "organizations",
        array(object([
            ("organizationId", string()),
            ("organizationName", string().nullish()),
            (
                "projects",
                array(object([
                    ("projectId", string()),
                    ("projectName", string().nullish()),
                    ("projectType", union(vec![string(), number()]).nullish()),
                ]))
                .default_(json!([])),
            ),
        ]))
        .default_(json!([])),
    )])
}

fn key_schema() -> Schema {
    object([
        ("apiKey", string().trim().min(1)),
        ("name", string().nullish()),
        ("keyType", number().nullish()),
    ])
}

fn envelope_schema() -> Schema {
    object([
        ("code", project_token_success_code_schema()),
        ("data", unknown()),
    ])
}

/// Which personal project a caller selects: CLI's default project does not exclude team
/// projects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PersonalProjectSelection {
    /// `"non-team"`
    NonTeam,
    /// `"default"`
    Default,
}

/// The team project of a team-scoped token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAccessTokenTeam {
    /// The organization.
    pub organization_id: String,
    /// The project.
    pub project_id: String,
}

/// What [`ProjectAccessTokenClient::resolve`] needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAccessTokenInput {
    /// The fingerprint of a token the server rejected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected_project_token_fingerprint: Option<String>,
    /// The API origin.
    pub origin: String,
    /// The account family.
    pub family: ProjectAccessTokenFamily,
    /// The login token.
    pub login_token: String,
    /// The account.
    pub account_id: String,
    /// Keeps each caller's existing project selection; CLI's default project does not exclude
    /// the team type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal_project_selection: Option<PersonalProjectSelection>,
    /// The team project, for a team token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<ProjectAccessTokenTeam>,
}

/// A resolved token and where its key lives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAccessTokenMaterial {
    /// The project access token.
    pub token: String,
    /// The organization.
    pub organization_id: String,
    /// The project.
    pub project_id: String,
    /// The API key the token was issued for.
    pub api_key_id: String,
}

fn location_schema() -> Schema {
    object([
        ("organizationId", string().min(1)),
        ("projectId", string().min(1)),
        ("apiKeyId", string().min(1)),
    ])
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeyLocation {
    organization_id: String,
    project_id: String,
    api_key_id: String,
}

/// One request the client makes (`RequestInit`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectAccessTokenRequestInit {
    /// The HTTP method.
    pub method: String,
    /// The headers, in order.
    pub headers: Vec<(String, String)>,
    /// The JSON body text.
    pub body: Option<String>,
}

/// The injected transport: sends a request and returns the decoded JSON body.
pub type ProjectAccessTokenRequest = Arc<
    dyn Fn(&str, &ProjectAccessTokenRequestInit) -> Result<Value, ProjectAccessTokenFailure>
        + Send
        + Sync,
>;

/// A diagnostic event (`{ family, stage: "resolve", code }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAccessTokenObserveEvent {
    /// The account family (`"bigmodel"` or `"zai"`).
    pub family: String,
    /// Always `"resolve"`.
    pub stage: String,
    /// The fixed code.
    pub code: String,
}

/// The diagnostic observer.
pub type ProjectAccessTokenObserver = Arc<dyn Fn(&ProjectAccessTokenObserveEvent) + Send + Sync>;

/// An error thrown by the location store.
#[derive(Debug, Clone, PartialEq)]
pub enum LocationStoreError {
    /// The `assertCurrent` callback the client passed in failed.
    Token(ProjectAccessTokenError),
    /// Any other error, as its JSON form (`{ name, code, message }`).
    Other(Value),
}

impl fmt::Display for LocationStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LocationStoreError::Token(error) => error.fmt(f),
            LocationStoreError::Other(error) => f.write_str(
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("location store error"),
            ),
        }
    }
}

impl std::error::Error for LocationStoreError {}

impl From<ProjectAccessTokenError> for LocationStoreError {
    fn from(error: ProjectAccessTokenError) -> Self {
        LocationStoreError::Token(error)
    }
}

impl From<LocationStoreError> for ProjectAccessTokenFailure {
    fn from(error: LocationStoreError) -> Self {
        match error {
            LocationStoreError::Token(error) => ProjectAccessTokenFailure::Token(error),
            LocationStoreError::Other(error) => {
                ProjectAccessTokenFailure::Issue(SharedError::Error {
                    name: error
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("Error")
                        .to_owned(),
                    message: error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                })
            }
        }
    }
}

/// The check the client hands to the store: fails once the login session was replaced.
pub type AssertCurrent<'a> = &'a dyn Fn() -> Result<(), ProjectAccessTokenError>;

/// Where key locations persist (never login state or tokens).
pub trait ProjectAccessTokenLocationStore: Send + Sync {
    /// The saved value of `key`.
    fn load(&self, key: &str) -> Result<Option<String>, LocationStoreError>;
    /// Saves `value` under `key`.
    fn save(
        &self,
        key: &str,
        value: &str,
        assert_current: AssertCurrent<'_>,
    ) -> Result<(), LocationStoreError>;
    /// Deletes `key`.
    fn delete(
        &self,
        key: &str,
        assert_current: AssertCurrent<'_>,
    ) -> Result<(), LocationStoreError>;
    /// Whether [`ProjectAccessTokenLocationStore::recover_unreadable`] exists.
    fn can_recover_unreadable(&self) -> bool {
        false
    }
    /// Re-reads `key` under the shared lock and deletes it only when it is still unreadable.
    fn recover_unreadable(
        &self,
        key: &str,
        assert_current: AssertCurrent<'_>,
    ) -> Result<Option<String>, LocationStoreError> {
        let _ = (key, assert_current);
        Ok(None)
    }
}

/// The constructor options of [`ProjectAccessTokenClient`].
pub struct ProjectAccessTokenClientOptions {
    /// The transport.
    pub request: ProjectAccessTokenRequest,
    /// The diagnostic observer.
    pub observe: Option<ProjectAccessTokenObserver>,
    /// The key location store.
    pub location_store: Option<Arc<dyn ProjectAccessTokenLocationStore>>,
    /// The clock (`Date.now`).
    pub now: Option<Arc<dyn Fn() -> f64 + Send + Sync>>,
    /// The random source (`Math.random`).
    pub random: Option<Arc<dyn Fn() -> f64 + Send + Sync>>,
}

type LocationOutcome = Result<KeyLocation, ProjectAccessTokenFailure>;

#[derive(Default)]
struct LocationPending {
    outcome: Mutex<Option<LocationOutcome>>,
    ready: Condvar,
}

impl LocationPending {
    fn publish(&self, outcome: LocationOutcome) {
        *self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(outcome);
        self.ready.notify_all();
    }

    fn wait(&self) -> LocationOutcome {
        let mut outcome = self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if let Some(outcome) = outcome.as_ref() {
                return outcome.clone();
            }
            outcome = self
                .ready
                .wait(outcome)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

struct LoginSession {
    token: String,
    generation: String,
    locations: Mutex<HashMap<String, Arc<LocationPending>>>,
    cache: ProjectAccessTokenCache,
}

impl LoginSession {
    fn locations(&self) -> MutexGuard<'_, HashMap<String, Arc<LocationPending>>> {
        self.locations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Default)]
struct Sessions {
    map: HashMap<String, Arc<LoginSession>>,
    generation: u64,
}

/// The host and the CLI each hold an instance; the network is injected by the existing
/// adapter, and credentials never enter configuration or disk.
pub struct ProjectAccessTokenClient {
    sessions: Mutex<Sessions>,
    options: ProjectAccessTokenClientOptions,
}

impl fmt::Debug for ProjectAccessTokenClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectAccessTokenClient")
            .finish_non_exhaustive()
    }
}

static BEARER_PREFIX: std::sync::LazyLock<JsRegex> = std::sync::LazyLock::new(|| {
    JsRegex::new(r"^Bearer\s+", "i").expect("the Bearer prefix pattern is valid")
});

fn family_name(family: ProjectAccessTokenFamily) -> &'static str {
    match family {
        ProjectAccessTokenFamily::Bigmodel => "bigmodel",
        ProjectAccessTokenFamily::Zai => "zai",
    }
}

fn plain_error(message: &str) -> ProjectAccessTokenFailure {
    ProjectAccessTokenFailure::Issue(SharedError::message(message))
}

fn invalid_response() -> ProjectAccessTokenFailure {
    plain_error("project_token_invalid_response")
}

fn header(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

impl ProjectAccessTokenClient {
    /// A client with the given transport, observer, store, clock and random source.
    pub fn new(options: ProjectAccessTokenClientOptions) -> Self {
        ProjectAccessTokenClient {
            sessions: Mutex::new(Sessions::default()),
            options,
        }
    }

    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn observe(&self, family: ProjectAccessTokenFamily, code: &str) {
        if let Some(observe) = &self.options.observe {
            observe(&ProjectAccessTokenObserveEvent {
                family: family_name(family).to_owned(),
                stage: "resolve".to_owned(),
                code: code.to_owned(),
            });
        }
    }

    /// Forgets every login session and its cached tokens.
    pub fn clear(&self) {
        let sessions = std::mem::take(&mut self.sessions().map);
        for session in sessions.values() {
            session.cache.clear();
        }
    }

    fn session_for(
        &self,
        session_key: &str,
        login_token: &str,
        family: ProjectAccessTokenFamily,
    ) -> Arc<LoginSession> {
        let mut sessions = self.sessions();
        if let Some(session) = sessions.map.get(session_key)
            && session.token == login_token
        {
            return session.clone();
        }
        if let Some(previous) = sessions.map.get(session_key) {
            previous.cache.clear();
        }
        sessions.generation += 1;
        let observe = self.options.observe.clone();
        let on_refresh_deferred: Box<dyn Fn() + Send + Sync> = Box::new(move || {
            if let Some(observe) = &observe {
                observe(&ProjectAccessTokenObserveEvent {
                    family: family_name(family).to_owned(),
                    stage: "resolve".to_owned(),
                    code: "project_token_refresh_deferred".to_owned(),
                });
            }
        });
        let now = self.options.now.clone().map(|now| {
            let boxed: Box<dyn Fn() -> f64 + Send + Sync> = Box::new(move || now());
            boxed
        });
        let random = self.options.random.clone().map(|random| {
            let boxed: Box<dyn Fn() -> f64 + Send + Sync> = Box::new(move || random());
            boxed
        });
        let session = Arc::new(LoginSession {
            token: login_token.to_owned(),
            generation: sessions.generation.to_string(),
            locations: Mutex::new(HashMap::new()),
            cache: ProjectAccessTokenCache::new(ProjectAccessTokenCacheOptions {
                now,
                random,
                on_refresh_deferred: Some(on_refresh_deferred),
            }),
        });
        sessions.map.insert(session_key.to_owned(), session.clone());
        session
    }

    /// The project access token of the account, issuing one when needed.
    pub fn resolve(
        &self,
        input: &ProjectAccessTokenInput,
    ) -> Result<ProjectAccessTokenMaterial, SharedError> {
        let origin = Url::parse(&input.origin)
            .map_err(|_| SharedError::Error {
                name: "TypeError".to_owned(),
                message: "Invalid URL".to_owned(),
            })?
            .origin();
        let login_token =
            BEARER_PREFIX.replace(input.login_token.trim_matches(is_js_whitespace), "");
        if login_token.is_empty() || input.account_id.trim_matches(is_js_whitespace).is_empty() {
            return Err(SharedError::message("project_token_login_required"));
        }
        let session_key =
            zc_json::stringify::to_string(&json!([origin, family_name(input.family)]));
        let current = self.session_for(&session_key, &login_token, input.family);
        match self.resolve_in_session(input, &origin, &login_token, &session_key, &current) {
            Ok(material) => Ok(material),
            Err(error) => {
                // An upstream error body or network failure may carry credentials; only the
                // fixed error code is propagated, never the original cause or message.
                let code = match &error {
                    ProjectAccessTokenFailure::Token(error) => error.code.as_str().to_owned(),
                    ProjectAccessTokenFailure::Issue(SharedError::Error { message, .. })
                        if [
                            "project_token_disabled",
                            "project_token_project_unavailable",
                            "project_token_invalid_response",
                        ]
                        .contains(&message.as_str()) =>
                    {
                        message.clone()
                    }
                    _ => "project_token_request_failed".to_owned(),
                };
                self.observe(input.family, &code);
                Err(SharedError::message(code))
            }
        }
    }

    fn assert_current(
        &self,
        session_key: &str,
        current: &Arc<LoginSession>,
    ) -> Result<(), ProjectAccessTokenError> {
        let same = self
            .sessions()
            .map
            .get(session_key)
            .is_some_and(|session| Arc::ptr_eq(session, current));
        if same {
            Ok(())
        } else {
            Err(ProjectAccessTokenError::new(
                ProjectAccessTokenErrorCode::ProjectTokenScopeInvalidated,
            ))
        }
    }

    fn request(
        &self,
        session_key: &str,
        current: &Arc<LoginSession>,
        url: &str,
        init: &ProjectAccessTokenRequestInit,
    ) -> Result<Value, ProjectAccessTokenFailure> {
        self.assert_current(session_key, current)?;
        let result = (self.options.request)(url, init)?;
        self.assert_current(session_key, current)?;
        Ok(result)
    }

    fn resolve_in_session(
        &self,
        input: &ProjectAccessTokenInput,
        origin: &str,
        login_token: &str,
        session_key: &str,
        current: &Arc<LoginSession>,
    ) -> Result<ProjectAccessTokenMaterial, ProjectAccessTokenFailure> {
        let assert_current = || self.assert_current(session_key, current);
        let headers = vec![
            header("Authorization", &format!("Bearer {login_token}")),
            header("Content-Type", "application/json"),
        ];
        let selection = match input.team {
            Some(_) => Value::Null,
            None => serde_json::to_value(
                input
                    .personal_project_selection
                    .unwrap_or(PersonalProjectSelection::NonTeam),
            )
            .expect("a selection always serializes"),
        };
        let team = serde_json::to_value(&input.team).expect("a team always serializes");
        let location_key =
            zc_json::stringify::to_string(&json!([input.account_id, team, selection]));
        let storage_key = format!(
            "project-key-location:v1:{}",
            encode_uri_component(&zc_json::stringify::to_string(&json!([
                origin,
                family_name(input.family),
                input.account_id,
                team,
                API_KEY_USAGE_SCENE.coding_plan.as_i64(),
                selection
            ])))
        );
        let (pending, owner) = {
            let mut locations = current.locations();
            match locations.get(&location_key) {
                Some(pending) => (pending.clone(), false),
                None => {
                    let pending = Arc::new(LocationPending::default());
                    locations.insert(location_key.clone(), pending.clone());
                    (pending, true)
                }
            }
        };
        if owner {
            let outcome = self.load_location(
                input,
                origin,
                login_token,
                session_key,
                current,
                &storage_key,
            );
            if outcome.is_err() {
                let mut locations = current.locations();
                if locations
                    .get(&location_key)
                    .is_some_and(|registered| Arc::ptr_eq(registered, &pending))
                {
                    locations.remove(&location_key);
                }
            }
            pending.publish(outcome);
        }
        let location = pending.wait()?;
        assert_current()?;
        let scope = ProjectAccessTokenScope {
            origin: origin.to_owned(),
            family: input.family,
            account_id: input.account_id.clone(),
            organization_id: location.organization_id.clone(),
            project_id: location.project_id.clone(),
            api_key_id: location.api_key_id.clone(),
            usage_scene: API_KEY_USAGE_SCENE.coding_plan,
            login_generation: current.generation.clone(),
        };
        let issue = || -> Result<Value, ProjectAccessTokenFailure> {
            let raw = self.request(
                session_key,
                current,
                &format!(
                    "{}/{}/access_tokens",
                    key_list_url(origin, &location.organization_id, &location.project_id),
                    encode_uri_component(&location.api_key_id)
                ),
                &ProjectAccessTokenRequestInit {
                    method: "POST".to_owned(),
                    headers: headers.clone(),
                    body: Some(zc_json::stringify::to_string(&json!({
                        "clientType": "zcode",
                        "clientVersion": ZCODE_VERSION,
                    }))),
                },
            )?;
            // Only an explicit "not found" drops the id; permission / network / switch errors
            // must not trigger a creation or a key fallback.
            if raw.get("code").and_then(Value::as_f64) == Some(404.0) {
                current.locations().remove(&location_key);
                if let Some(store) = &self.options.location_store {
                    store.delete(&storage_key, &assert_current)?;
                }
            }
            Ok(raw)
        };
        let value = current.cache.resolve(
            &scope,
            &issue,
            input.rejected_project_token_fingerprint.as_deref(),
        )?;
        assert_current()?;
        match value {
            ProjectAccessTokenResult::Disabled => Err(plain_error("project_token_disabled")),
            ProjectAccessTokenResult::Enabled { token, .. } => Ok(ProjectAccessTokenMaterial {
                token,
                organization_id: location.organization_id,
                project_id: location.project_id,
                api_key_id: location.api_key_id,
            }),
        }
    }

    fn load_location(
        &self,
        input: &ProjectAccessTokenInput,
        origin: &str,
        login_token: &str,
        session_key: &str,
        current: &Arc<LoginSession>,
        storage_key: &str,
    ) -> LocationOutcome {
        let assert_current = || self.assert_current(session_key, current);
        let store = self.options.location_store.as_ref();
        let saved = match store.map(|store| store.load(storage_key)) {
            None => None,
            Some(Ok(saved)) => saved,
            Some(Err(error)) => {
                // The error branch checks the generation first as well: a late failure after
                // clear must not trigger recovery side effects.
                assert_current()?;
                let decrypt = match &error {
                    LocationStoreError::Other(value) => is_credential_decrypt_error(value),
                    LocationStoreError::Token(_) => false,
                };
                let Some(store) = store.filter(|store| decrypt && store.can_recover_unreadable())
                else {
                    return Err(error.into());
                };
                // The recovery port itself may fail with an I/O error; the fixed diagnostic
                // goes out first, so the decryption clue survives the outer error mapping.
                self.observe(input.family, "project_token_location_unreadable");
                // The location is a rebuildable cache, not a login fact. The recovery port
                // re-reads under the shared lock and deletes only a record that is still bad.
                let saved = store.recover_unreadable(storage_key, &assert_current)?;
                assert_current()?;
                self.observe(input.family, "project_token_location_recovery");
                saved
            }
        };
        assert_current()?;
        if let Some(saved) = saved.filter(|saved| !saved.is_empty()) {
            // A damaged record is rebuilt through the normal metadata flow.
            let parsed = serde_json::from_str::<Value>(&saved).unwrap_or(Value::Null);
            let value = location_schema().safe_parse(&parsed);
            if let Some(data) = value.data
                && let Ok(location) = serde_json::from_value::<KeyLocation>(data)
                && input.team.as_ref().is_none_or(|team| {
                    location.organization_id == team.organization_id
                        && location.project_id == team.project_id
                })
            {
                return Ok(location);
            }
        }
        let result = self.resolve_location(input, origin, login_token, session_key, current)?;
        assert_current()?;
        if let Some(store) = store {
            let text = zc_json::stringify::stringify(&result)
                .expect("a key location holds only strings and always serializes");
            store.save(storage_key, &text, &assert_current)?;
        }
        assert_current()?;
        Ok(result)
    }

    fn resolve_location(
        &self,
        input: &ProjectAccessTokenInput,
        origin: &str,
        login_token: &str,
        session_key: &str,
        current: &Arc<LoginSession>,
    ) -> LocationOutcome {
        // customerInfo wants the bare business token; a rejected Bearer format would be
        // mistaken for an expired login.
        let headers = vec![
            header("Authorization", login_token),
            header("Content-Type", "application/json"),
        ];
        let customer = customer_schema().safe_parse(&read_data(self.request(
            session_key,
            current,
            &format!("{origin}/api/biz/customer/getCustomerInfo"),
            &ProjectAccessTokenRequestInit {
                method: "GET".to_owned(),
                headers: headers.clone(),
                body: None,
            },
        )?)?);
        let customer = customer.data.ok_or_else(invalid_response)?;
        let organizations = customer["organizations"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let (organization_id, project_id) = match &input.team {
            Some(team) => {
                let available = organizations.iter().any(|org| {
                    str_field(org, "organizationId").trim_matches(is_js_whitespace)
                        == team.organization_id.trim_matches(is_js_whitespace)
                        && projects(org).iter().any(|project| {
                            str_field(project, "projectId").trim_matches(is_js_whitespace)
                                == team.project_id.trim_matches(is_js_whitespace)
                        })
                });
                if !available {
                    return Err(plain_error("project_token_project_unavailable"));
                }
                (team.organization_id.clone(), team.project_id.clone())
            }
            None => {
                let personal: Vec<(Value, Vec<Value>)> = if input.personal_project_selection
                    == Some(PersonalProjectSelection::Default)
                {
                    organizations
                        .iter()
                        .map(|org| (org.clone(), projects(org)))
                        .collect()
                } else {
                    organizations
                        .iter()
                        .map(|org| {
                            let kept = projects(org)
                                .into_iter()
                                .filter(|project| {
                                    project_type_text(project).trim_matches(is_js_whitespace) != "2"
                                })
                                .collect::<Vec<_>>();
                            (org.clone(), kept)
                        })
                        .filter(|(org, kept)| {
                            !str_field(org, "organizationId").is_empty() && !kept.is_empty()
                        })
                        .collect()
                };
                let org = personal
                    .iter()
                    .find(|(org, _)| {
                        org.get("organizationName")
                            .and_then(Value::as_str)
                            .is_some_and(|name| name.contains(DEFAULT_ORGANIZATION_NAME))
                    })
                    .or_else(|| personal.first());
                let project = org.and_then(|(_, kept)| {
                    kept.iter()
                        .find(|project| {
                            project
                                .get("projectName")
                                .and_then(Value::as_str)
                                .is_some_and(|name| name.contains(DEFAULT_PROJECT_NAME))
                        })
                        .or_else(|| kept.first())
                });
                let organization_id = org.map(|(org, _)| str_field(org, "organizationId"));
                let project_id = project.map(|project| str_field(project, "projectId"));
                match (organization_id, project_id) {
                    (Some(organization_id), Some(project_id))
                        if !organization_id.is_empty() && !project_id.is_empty() =>
                    {
                        (organization_id.to_owned(), project_id.to_owned())
                    }
                    _ => return Err(plain_error("project_token_project_unavailable")),
                }
            }
        };
        let url = key_list_url(origin, &organization_id, &project_id);
        let name = if input.team.is_some() {
            "zcode-team-api-key"
        } else {
            "zcode-api-key"
        };
        let key_headers = if input.team.is_some() {
            vec![
                header("Authorization", login_token),
                header("Content-Type", "application/json"),
                header("bigmodel-organization", &organization_id),
                header("bigmodel-project", &project_id),
            ]
        } else {
            // Personal key management keeps its existing format; it must not adopt the
            // authentication convention of customerInfo.
            let authorization = if input.family == ProjectAccessTokenFamily::Zai {
                format!("Bearer {login_token}")
            } else {
                login_token.to_owned()
            };
            vec![
                header("Authorization", &authorization),
                header("Content-Type", "application/json"),
            ]
        };
        let list = array(unknown()).safe_parse(&read_data(self.request(
            session_key,
            current,
            &url,
            &ProjectAccessTokenRequestInit {
                method: "GET".to_owned(),
                headers: key_headers.clone(),
                body: None,
            },
        )?)?);
        let list = list.data.ok_or_else(invalid_response)?;
        // The list may hold unrelated broken entries. A personal entry with the same name but
        // no id forbids a second creation; a team only reuses valid entries.
        let candidate = list.as_array().into_iter().flatten().find(|entry| {
            if entry.get("name").and_then(Value::as_str) != Some(name) {
                return false;
            }
            if input.team.is_none() {
                return true;
            }
            key_schema()
                .safe_parse(entry)
                .data
                .is_some_and(|key| key.get("keyType").and_then(Value::as_f64) == Some(2.0))
        });
        let raw_key = match candidate {
            Some(candidate) => candidate.clone(),
            None => {
                let mut body = serde_json::Map::new();
                body.insert("name".to_owned(), Value::from(name));
                if input.team.is_some() {
                    body.insert("keyType".to_owned(), Value::from(2));
                }
                body.insert(
                    "usageScene".to_owned(),
                    Value::from(API_KEY_USAGE_SCENE.coding_plan.as_i64()),
                );
                read_data(self.request(
                    session_key,
                    current,
                    &url,
                    &ProjectAccessTokenRequestInit {
                        method: "POST".to_owned(),
                        headers: key_headers,
                        body: Some(zc_json::stringify::to_string(&Value::Object(body))),
                    },
                )?)?
            }
        };
        let key = key_schema()
            .safe_parse(&raw_key)
            .data
            .ok_or_else(invalid_response)?;
        if input.team.is_some()
            && (key.get("name").and_then(Value::as_str) != Some(name)
                || key.get("keyType").and_then(Value::as_f64) != Some(2.0))
        {
            return Err(invalid_response());
        }
        Ok(KeyLocation {
            organization_id,
            project_id,
            api_key_id: str_field(&key, "apiKey").to_owned(),
        })
    }
}

fn str_field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn projects(org: &Value) -> Vec<Value> {
    org.get("projects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `String(p.projectType ?? "")`.
fn project_type_text(project: &Value) -> String {
    match project.get("projectType") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => {
            zc_json::number::to_js_string(number.as_f64().unwrap_or(f64::NAN))
        }
        _ => String::new(),
    }
}

fn key_list_url(origin: &str, organization_id: &str, project_id: &str) -> String {
    format!(
        "{origin}/api/biz/v1/organization/{}/projects/{}/api_keys",
        encode_uri_component(organization_id),
        encode_uri_component(project_id)
    )
}

fn read_data(raw: Value) -> Result<Value, ProjectAccessTokenFailure> {
    let value = envelope_schema().safe_parse(&raw);
    let data = value.data.ok_or_else(invalid_response)?;
    Ok(data.get("data").cloned().unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;
    use crate::oauth::CREDENTIAL_DECRYPT_ERROR_CODE;
    use crate::project_access_token::{
        ProjectAccessTokenTransientError, project_access_token_fingerprint,
    };

    fn input() -> ProjectAccessTokenInput {
        ProjectAccessTokenInput {
            rejected_project_token_fingerprint: None,
            origin: "https://example.invalid".to_owned(),
            family: ProjectAccessTokenFamily::Bigmodel,
            login_token: "login".to_owned(),
            account_id: "user".to_owned(),
            personal_project_selection: None,
            team: None,
        }
    }

    fn now_seconds() -> f64 {
        use zc_rt::Clock;
        zc_rt::SystemClock::new().wall_ms() as f64 / 1000.0
    }

    type Log = Arc<Mutex<Vec<(String, ProjectAccessTokenRequestInit)>>>;

    fn fixture(existing: bool) -> (ProjectAccessTokenRequest, Log) {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let requests = log.clone();
        let request: ProjectAccessTokenRequest = Arc::new(move |url, init| {
            requests
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((url.to_owned(), init.clone()));
            if url.ends_with("/getCustomerInfo") {
                return Ok(json!({"code": 200, "data": {"organizations": [
                    {"organizationId": "org", "projects": [{"projectId": "project"}]}]}}));
            }
            if url.ends_with("/api_keys") {
                let data = if init.method == "POST" {
                    json!({"apiKey": "key"})
                } else if existing {
                    json!([{"apiKey": "key", "name": "zcode-api-key"}])
                } else {
                    json!([])
                };
                return Ok(json!({"code": 200, "data": data}));
            }
            if url.ends_with("/key/access_tokens") {
                return Ok(json!({"code": 200, "data": {"accessToken": "short-token",
                    "tokenType": "Bearer", "expiresIn": 600, "expiresAt": now_seconds() + 600.0}}));
            }
            Err(plain_error("unexpected request"))
        });
        (request, log)
    }

    fn options(request: ProjectAccessTokenRequest) -> ProjectAccessTokenClientOptions {
        ProjectAccessTokenClientOptions {
            request,
            observe: None,
            location_store: None,
            now: None,
            random: None,
        }
    }

    #[derive(Default)]
    struct MapStore {
        values: Mutex<Vec<(String, String)>>,
        deletes: AtomicUsize,
    }

    impl ProjectAccessTokenLocationStore for MapStore {
        fn load(&self, key: &str) -> Result<Option<String>, LocationStoreError> {
            Ok(self
                .values
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone()))
        }
        fn save(
            &self,
            key: &str,
            value: &str,
            _: AssertCurrent<'_>,
        ) -> Result<(), LocationStoreError> {
            let mut values = self.values.lock().unwrap_or_else(|p| p.into_inner());
            values.retain(|(k, _)| k != key);
            values.push((key.to_owned(), value.to_owned()));
            Ok(())
        }
        fn delete(&self, key: &str, _: AssertCurrent<'_>) -> Result<(), LocationStoreError> {
            self.deletes.fetch_add(1, Ordering::SeqCst);
            self.values
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .retain(|(k, _)| k != key);
            Ok(())
        }
    }

    struct FailingStore {
        failure: &'static str,
        recovers: AtomicUsize,
        observed_before_recover: Mutex<Vec<String>>,
        observed: Arc<Mutex<Vec<String>>>,
    }

    impl ProjectAccessTokenLocationStore for FailingStore {
        fn load(&self, _: &str) -> Result<Option<String>, LocationStoreError> {
            let code = if self.failure == "load-io" {
                "EACCES"
            } else {
                CREDENTIAL_DECRYPT_ERROR_CODE
            };
            Err(LocationStoreError::Other(
                json!({"name": "Error", "message": "private ciphertext", "code": code}),
            ))
        }
        fn save(&self, _: &str, _: &str, _: AssertCurrent<'_>) -> Result<(), LocationStoreError> {
            panic!("save must not be called");
        }
        fn delete(&self, _: &str, _: AssertCurrent<'_>) -> Result<(), LocationStoreError> {
            panic!("delete must not be called");
        }
        fn can_recover_unreadable(&self) -> bool {
            true
        }
        fn recover_unreadable(
            &self,
            _: &str,
            _: AssertCurrent<'_>,
        ) -> Result<Option<String>, LocationStoreError> {
            self.recovers.fetch_add(1, Ordering::SeqCst);
            *self
                .observed_before_recover
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = self
                .observed
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if self.failure == "recovery-io" {
                return Err(LocationStoreError::Other(
                    json!({"name": "Error", "message": "private storage error"}),
                ));
            }
            Ok(None)
        }
    }

    // From test/projectAccessTokenClient.test.ts.
    #[test]
    fn diagnostics_before_recovery_and_plain_load_errors() {
        for failure in ["recovery-io", "metadata-503", "load-io"] {
            let observed: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
            let sink = observed.clone();
            let store = Arc::new(FailingStore {
                failure,
                recovers: AtomicUsize::new(0),
                observed_before_recover: Mutex::new(Vec::new()),
                observed: observed.clone(),
            });
            let requests = Arc::new(AtomicUsize::new(0));
            let counter = requests.clone();
            let client = ProjectAccessTokenClient::new(ProjectAccessTokenClientOptions {
                request: Arc::new(move |_, _| {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Err(ProjectAccessTokenTransientError.into())
                }),
                observe: Some(Arc::new(move |event| {
                    assert_eq!(event.family, "bigmodel");
                    assert_eq!(event.stage, "resolve");
                    sink.lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .push(event.code.clone());
                })),
                location_store: Some(store.clone()),
                now: None,
                random: None,
            });
            let error = client.resolve(&input()).expect_err("fails");
            assert_eq!(error.to_string(), "project_token_request_failed");
            let codes: Vec<&str> = match failure {
                "load-io" => vec!["project_token_request_failed"],
                "recovery-io" => vec![
                    "project_token_location_unreadable",
                    "project_token_request_failed",
                ],
                _ => vec![
                    "project_token_location_unreadable",
                    "project_token_location_recovery",
                    "project_token_request_failed",
                ],
            };
            assert_eq!(*observed.lock().unwrap_or_else(|p| p.into_inner()), codes);
            let expected_recovers = if failure == "load-io" { 0 } else { 1 };
            assert_eq!(store.recovers.load(Ordering::SeqCst), expected_recovers);
            if failure != "load-io" {
                assert_eq!(
                    *store
                        .observed_before_recover
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()),
                    vec!["project_token_location_unreadable".to_owned()]
                );
            }
            let expected_requests = if failure == "metadata-503" { 1 } else { 0 };
            assert_eq!(requests.load(Ordering::SeqCst), expected_requests);
        }
    }

    #[test]
    fn rejected_fingerprint_reuses_the_key_and_issues_once() {
        let (base, log) = fixture(true);
        let issues = Arc::new(AtomicUsize::new(0));
        let counter = issues.clone();
        let request: ProjectAccessTokenRequest = Arc::new(move |url, init| {
            let mut value = base(url, init)?;
            if url.ends_with("/access_tokens") {
                let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
                value["data"]["accessToken"] = json!(format!("pat-{n}"));
            }
            Ok(value)
        });
        let client = ProjectAccessTokenClient::new(options(request));
        client.resolve(&input()).expect("first");
        let mut recovery = input();
        recovery.rejected_project_token_fingerprint =
            Some(project_access_token_fingerprint("pat-1"));
        let results: Vec<String> = std::thread::scope(|scope| {
            let a = scope.spawn(|| client.resolve(&recovery));
            let b = scope.spawn(|| client.resolve(&recovery));
            [a, b]
                .into_iter()
                .map(|handle| handle.join().expect("joined").expect("resolved").token)
                .collect()
        });
        assert_eq!(results, vec!["pat-2".to_owned(), "pat-2".to_owned()]);
        assert_eq!(client.resolve(&recovery).expect("again").token, "pat-2");
        assert_eq!(issues.load(Ordering::SeqCst), 2);
        let log = log.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(
            log.iter()
                .filter(|(url, _)| url.ends_with("/api_keys"))
                .count(),
            1
        );
        let fingerprint = recovery
            .rejected_project_token_fingerprint
            .as_deref()
            .unwrap_or("");
        assert!(log.iter().all(|(url, init)| {
            !url.contains(fingerprint)
                && init
                    .body
                    .as_deref()
                    .is_none_or(|body| !body.contains(fingerprint))
        }));
    }

    #[test]
    fn reuses_or_creates_the_dedicated_key_without_copying() {
        for existing in [true, false] {
            let (request, log) = fixture(existing);
            let client = ProjectAccessTokenClient::new(options(request));
            let result = client.resolve(&input()).expect("resolved");
            assert_eq!(result.token, "short-token");
            assert_eq!(result.api_key_id, "key");
            assert_eq!(client.resolve(&input()).expect("cached"), result);
            let log = log.lock().unwrap_or_else(|p| p.into_inner());
            let issues: Vec<_> = log
                .iter()
                .filter(|(url, _)| url.ends_with("/access_tokens"))
                .collect();
            assert_eq!(issues.len(), 1);
            assert!(!log.iter().any(|(url, _)| url.contains("/copy/")));
            let (_, issue) = issues[0];
            assert!(
                issue
                    .headers
                    .contains(&header("Authorization", "Bearer login"))
            );
            let body: Value =
                serde_json::from_str(issue.body.as_deref().unwrap_or("")).expect("json body");
            assert_eq!(body["clientType"], json!("zcode"));
            let created = log
                .iter()
                .find(|(url, init)| url.ends_with("/api_keys") && init.method == "POST");
            assert_eq!(created.is_some(), !existing);
            if let Some((_, created)) = created {
                assert_eq!(
                    created.body.as_deref(),
                    Some(r#"{"name":"zcode-api-key","usageScene":1}"#)
                );
            }
        }
    }

    #[test]
    fn sign_out_invalidates_metadata_in_flight() {
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<Value>();
        let release_rx = Mutex::new(release_rx);
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let started_tx = Mutex::new(started_tx);
        let client = ProjectAccessTokenClient::new(options(Arc::new(move |_, _| {
            counter.fetch_add(1, Ordering::SeqCst);
            started_tx
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .send(())
                .map_err(|_| plain_error("test channel closed"))?;
            release_rx
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .recv()
                .map_err(|_| plain_error("test channel closed"))
        })));
        let result = std::thread::scope(|scope| {
            let handle = scope.spawn(|| client.resolve(&input()));
            started_rx.recv().expect("request started");
            client.clear();
            release_tx
                .send(json!({"code": 200, "data": {"organizations": []}}))
                .expect("released");
            handle.join().expect("joined")
        });
        assert_eq!(
            result.expect_err("invalidated").to_string(),
            "project_token_scope_invalidated"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn explicitly_disabled_fails_without_copying() {
        let (base, log) = fixture(true);
        let client = ProjectAccessTokenClient::new(options(Arc::new(move |url, init| {
            if url.ends_with("/access_tokens") {
                Ok(json!({"code": 200, "data": {"enable": false}}))
            } else {
                base(url, init)
            }
        })));
        assert_eq!(
            client.resolve(&input()).expect_err("disabled").to_string(),
            "project_token_disabled"
        );
        let log = log.lock().unwrap_or_else(|p| p.into_inner());
        assert!(!log.iter().any(|(url, _)| url.contains("copy")));
    }

    #[test]
    fn key_ids_persist_per_scope_without_login_state_or_tokens() {
        let store = Arc::new(MapStore::default());
        let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = calls.clone();
        let request: ProjectAccessTokenRequest = Arc::new(move |url, _| {
            sink.lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(url.to_owned());
            if url.ends_with("getCustomerInfo") {
                return Ok(json!({"code": 200, "data": {"organizations": [
                    {"organizationId": "org", "projects": [{"projectId": "project"}]}]}}));
            }
            if url.ends_with("api_keys") {
                return Ok(
                    json!({"code": 200, "data": [{"apiKey": "key", "name": "zcode-api-key"}]}),
                );
            }
            Ok(
                json!({"code": 200, "data": {"accessToken": "private-token", "tokenType": "Bearer",
                "expiresIn": 600, "expiresAt": now_seconds() + 600.0}}),
            )
        });
        let client_options =
            |request: &ProjectAccessTokenRequest| ProjectAccessTokenClientOptions {
                request: request.clone(),
                observe: None,
                location_store: Some(store.clone()),
                now: None,
                random: None,
            };
        let mut scope = input();
        scope.origin = "https://bigmodel.cn".to_owned();
        scope.login_token = "private-login".to_owned();
        scope.account_id = "account-a".to_owned();
        ProjectAccessTokenClient::new(client_options(&request))
            .resolve(&scope)
            .expect("first");
        calls.lock().unwrap_or_else(|p| p.into_inner()).clear();
        ProjectAccessTokenClient::new(client_options(&request))
            .resolve(&scope)
            .expect("restart");
        {
            let calls = calls.lock().unwrap_or_else(|p| p.into_inner());
            assert_eq!(calls.len(), 1);
            assert!(calls[0].contains("/api_keys/key/access_tokens"));
        }
        let stored = format!(
            "{:?}",
            store.values.lock().unwrap_or_else(|p| p.into_inner())
        );
        assert!(!stored.contains("private-token") && !stored.contains("private-login"));
        scope.account_id = "account-b".to_owned();
        ProjectAccessTokenClient::new(client_options(&request))
            .resolve(&scope)
            .expect("other account");
        assert_eq!(
            store.values.lock().unwrap_or_else(|p| p.into_inner()).len(),
            2
        );
    }

    #[test]
    fn persisted_id_is_dropped_only_on_an_explicit_404() {
        for code in [403, 404] {
            let store = Arc::new(MapStore::default());
            let with_store = |request: ProjectAccessTokenRequest| ProjectAccessTokenClientOptions {
                request,
                observe: None,
                location_store: Some(store.clone()),
                now: None,
                random: None,
            };
            let (request, log) = fixture(true);
            ProjectAccessTokenClient::new(with_store(request.clone()))
                .resolve(&input())
                .expect("first");
            let failing_calls = Arc::new(AtomicUsize::new(0));
            let counter = failing_calls.clone();
            let error = ProjectAccessTokenClient::new(with_store(Arc::new(move |_, _| {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(json!({ "code": code }))
            })))
            .resolve(&input())
            .expect_err("invalid");
            assert_eq!(error.to_string(), "project_token_invalid_response");
            assert_eq!(failing_calls.load(Ordering::SeqCst), 1);
            let expected_deletes = if code == 404 { 1 } else { 0 };
            assert_eq!(store.deletes.load(Ordering::SeqCst), expected_deletes);
            log.lock().unwrap_or_else(|p| p.into_inner()).clear();
            ProjectAccessTokenClient::new(with_store(request))
                .resolve(&input())
                .expect("again");
            let log = log.lock().unwrap_or_else(|p| p.into_inner());
            assert_eq!(
                log.iter().any(|(url, _)| url.ends_with("/api_keys")),
                code == 404
            );
            assert!(!log.iter().any(|(url, _)| url.contains("/copy/")));
        }
    }
}
