//! Port of `packages/services/src/collection.ts` (48 lines): the registry of the services.
//!
//! NOT PORTED: `exposeOnChannelServer` (lines 33 to 47), which puts every registered service on the
//! original's RPC channel server, and `ServiceExposurePolicy` (lines 4 to 6), which that method
//! alone reads in this file. They are glue between processes: this program runs its services in one
//! process, and crates/zc-rpc holds no channel server.
//!
//! One lock, held for one lookup or one insert and never while code of a service runs; a service
//! that is replaced is dropped after the lock is free. No thread.
//!
//! Difference: the original hands out whatever stands under a channel name, of any type. Here a
//! service that is asked for with another type than it was registered with is an error that names
//! the channel, and [`ServiceCollection::get_optional`] answers none. One descriptor for each
//! channel cannot reach that case (read, not counted).
//!
//! NO DEBUG: [`ServiceCollection`], which holds services of every kind.
//!
//! Proven by the 7 `steps` rows of lanes/t26/service_collection_probe.out (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use zc_shared::errors::SharedError;

use crate::descriptors::ServiceDescriptor;

/// An `Arc<T>` of the type its descriptor names.
type Registered = Box<dyn Any + Send + Sync>;

/// The services, each under the channel name of its descriptor.
#[derive(Default)]
pub struct ServiceCollection {
    services: RwLock<HashMap<&'static str, Registered>>,
}

impl ServiceCollection {
    /// A collection without a service.
    pub fn new() -> ServiceCollection {
        ServiceCollection::default()
    }

    /// Registers a service; it takes the place of one that has the same channel name.
    pub fn register<T: ?Sized + Send + Sync + 'static>(
        &self,
        descriptor: ServiceDescriptor<T>,
        instance: Arc<T>,
    ) -> &Self {
        let replaced = self
            .services
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(descriptor.channel_name, Box::new(instance));
        drop(replaced);
        self
    }

    /// The service, or an error that names its channel.
    pub fn get<T: ?Sized + Send + Sync + 'static>(
        &self,
        descriptor: ServiceDescriptor<T>,
    ) -> Result<Arc<T>, SharedError> {
        let name = descriptor.channel_name;
        let services = self.services.read().unwrap_or_else(PoisonError::into_inner);
        let registered = services
            .get(name)
            .ok_or_else(|| SharedError::message(format!("Service not registered: {name}")))?;
        registered.downcast_ref::<Arc<T>>().cloned().ok_or_else(|| {
            SharedError::message(format!("Service registered with another type: {name}"))
        })
    }

    /// The service, if it is registered.
    pub fn get_optional<T: ?Sized + Send + Sync + 'static>(
        &self,
        descriptor: ServiceDescriptor<T>,
    ) -> Option<Arc<T>> {
        self.get(descriptor).ok()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::descriptors::create_service_descriptor;

    const RECORD: &str = include_str!("../../../lanes/t26/service_collection_probe.out");
    const CHANNELS: [&str; 5] = ["git", "file", "hooks", "Git", ""];

    trait Named: Send + Sync {
        fn name(&self) -> String;
    }

    struct Service(String);

    impl Named for Service {
        fn name(&self) -> String {
            self.0.clone()
        }
    }

    fn descriptor(channel: &Value) -> ServiceDescriptor<dyn Named> {
        let known = CHANNELS.iter().find(|name| channel == **name);
        create_service_descriptor(known.expect("the row names a known channel"))
    }

    #[test]
    fn services_are_registered_and_found_as_in_the_original() {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == "steps")
            .collect();
        assert_eq!(rows.len(), 7);
        let mut failed = Vec::new();
        for row in &rows {
            let collection = ServiceCollection::new();
            let steps = row["steps"].as_array().expect("a list");
            let answers: Vec<Value> = steps
                .iter()
                .map(|step| {
                    let descriptor = descriptor(&step[1]);
                    match step[0].as_str() {
                        Some("register") => {
                            let name = step[2].as_str().expect("a name").to_string();
                            let same = collection.register(descriptor, Arc::new(Service(name)));
                            assert!(std::ptr::eq(same, &collection), "another collection");
                            json!("the collection")
                        }
                        Some("get") => match collection.get(descriptor) {
                            Ok(service) => json!(service.name()),
                            Err(error) => json!({ "error": error.to_string() }),
                        },
                        _ => json!(collection.get_optional(descriptor).map(|it| it.name())),
                    }
                })
                .collect();
            if row["answers"] != Value::Array(answers) {
                failed.push(row["name"].to_string());
            }
        }
        assert!(failed.is_empty(), "rows that differ: {failed:?}");
    }

    #[test]
    fn a_service_asked_for_with_another_type_is_an_error() {
        let collection = ServiceCollection::new();
        collection.register(create_service_descriptor("git"), Arc::new(7_u32));
        let wrong: ServiceDescriptor<dyn Named> = create_service_descriptor("git");
        let error = collection.get(wrong).err().map(|error| error.to_string());
        assert_eq!(
            error.as_deref(),
            Some("Service registered with another type: git")
        );
        assert!(
            collection.get_optional(wrong).is_none(),
            "a wrong type was found"
        );
    }

    #[test]
    fn a_service_can_ask_the_collection_while_it_is_replaced() {
        struct Asks(Arc<ServiceCollection>, Arc<RwLock<Option<bool>>>);
        impl Drop for Asks {
            fn drop(&mut self) {
                // A lock that is still held is seen here and not waited for.
                let free = self.0.services.try_read().is_ok();
                *self.1.write().unwrap_or_else(PoisonError::into_inner) = Some(free);
            }
        }
        let collection = Arc::new(ServiceCollection::new());
        let seen = Arc::new(RwLock::new(None));
        let descriptor: ServiceDescriptor<Asks> = create_service_descriptor("git");
        let asks = Asks(collection.clone(), seen.clone());
        collection.register(descriptor, Arc::new(asks));
        collection.register(create_service_descriptor("git"), Arc::new(7_u32));
        let seen = *seen.read().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(seen, Some(true), "the lock was free at the drop");
    }
}
