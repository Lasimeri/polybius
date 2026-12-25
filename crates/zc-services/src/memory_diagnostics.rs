//! Port of `packages/services/src/memoryDiagnostics.ts` (26 lines): the services' registry of
//! memory counters, one for the process.
//!
//! A service registers a provider that only reads when it is created, and disposes the handle when
//! it is disposed itself; the host collects at an interval and writes a local log. The functions
//! stand here and not on the services' own traits, so that a diagnostic call is no part of a
//! service's contract.
//!
//! The registry is ONE for the process, as in the original. A test that registers a provider
//! disposes its handle, and reads only the names it registered.
//!
//! A handle asks the registry at every `dispose`, not only at the first one, as the original's
//! does. That a second `dispose` removes the same provider when it was registered anew meanwhile is
//! read, not probed.
//!
//! Differences: the original exports the registry as a constant, here it is a function; the
//! counters are ordered pairs, as in [`zc_shared::memory_diagnostics`].
//!
//! Proven by the 13 `memory` rows of lanes/t26/group_three_probe.out, written by the original.

use std::sync::{Arc, OnceLock};

use zc_rpc::foundation::{Disposable, IDisposable};
use zc_shared::memory_diagnostics::{
    MemoryDiagnosticsProvider, MemoryDiagnosticsRegistration, MemoryDiagnosticsRegistry,
    create_memory_diagnostics_registry,
};

/// The registry of the process.
pub fn memory_diagnostics_registry() -> &'static MemoryDiagnosticsRegistry {
    static REGISTRY: OnceLock<MemoryDiagnosticsRegistry> = OnceLock::new();
    REGISTRY.get_or_init(create_memory_diagnostics_registry)
}

struct RegisteredProvider(MemoryDiagnosticsRegistration);

impl IDisposable for RegisteredProvider {
    fn dispose(&self) {
        self.0.dispose();
    }
}

/// Registers a provider under a name. A later one of the same name takes its place; the handle
/// removes its own provider alone.
pub fn register_memory_diagnostics_provider(
    name: &str,
    provider: MemoryDiagnosticsProvider,
) -> Disposable {
    Arc::new(RegisteredProvider(
        memory_diagnostics_registry().register(name, provider),
    ))
}

/// The counters of every provider, each under `<name>.<key>`.
pub fn collect_service_memory_diagnostics() -> Vec<(String, f64)> {
    memory_diagnostics_registry().collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::Value;
    use zc_shared::errors::SharedError;

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/group_three_probe.out");

    /// The counters of this test alone: other tests of the binary use the same registry.
    fn own(counters: Vec<(String, f64)>) -> Vec<(String, f64)> {
        counters
            .into_iter()
            .filter(|(name, _)| name.starts_with("t26-"))
            .collect()
    }

    fn number(value: &Value) -> f64 {
        match value.as_str() {
            Some("NaN") => f64::NAN,
            Some("Infinity") => f64::INFINITY,
            Some(other) => panic!("an unknown counter {other}"),
            None => value.as_f64().expect("a counter is a number"),
        }
    }

    fn pairs(value: &Value) -> Vec<(String, f64)> {
        let pairs = value.as_array().expect("a list of pairs");
        pairs
            .iter()
            .map(|pair| {
                let key = pair[0].as_str().expect("a key").to_owned();
                (key, number(&pair[1]))
            })
            .collect()
    }

    fn provider(values: &Value) -> MemoryDiagnosticsProvider {
        if values.as_str() == Some("throws") {
            return Arc::new(|| Err(SharedError::message("provider")));
        }
        let values = pairs(values);
        Arc::new(move || Ok(values.clone()))
    }

    #[test]
    fn the_registry_answers_every_row_and_is_left_as_it_was() {
        let mut cases = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "memory" {
                continue;
            }
            cases += 1;
            let name = &row["name"];
            let mut providers = HashMap::new();
            let mut handles = HashMap::new();
            for step in row["steps"].as_array().expect("the steps") {
                let text = |key: &str| step[key].as_str().unwrap_or_default().to_owned();
                match step["op"].as_str() {
                    Some("register") => {
                        let provider = provider(&step["values"]);
                        providers.insert(text("handle"), provider.clone());
                        let handle = register_memory_diagnostics_provider(&text("name"), provider);
                        handles.insert(text("handle"), handle);
                    }
                    Some("register-again") => {
                        let provider = providers[&text("of")].clone();
                        let handle = register_memory_diagnostics_provider(&text("name"), provider);
                        handles.insert(text("handle"), handle);
                    }
                    Some("dispose") => handles[&text("handle")].dispose(),
                    Some("collect") => {
                        let expected = pairs(&step["counters"]);
                        let collected = own(collect_service_memory_diagnostics());
                        assert_eq!(collected, expected, "{name}");
                        let by_registry = own(memory_diagnostics_registry().collect());
                        assert_eq!(by_registry, expected, "{name} by the registry");
                    }
                    other => panic!("an unknown step {other:?}"),
                }
            }
            for handle in handles.values() {
                handle.dispose();
            }
            assert_eq!(own(collect_service_memory_diagnostics()), [], "{name} left");
        }
        assert_eq!(cases, 13);
    }
}
