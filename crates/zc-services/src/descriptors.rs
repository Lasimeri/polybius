//! Port of `packages/services/src/descriptors.ts` (16 lines).
//!
//! A descriptor names a service by its channel and ties the service's type to that name.
//!
//! THE FORM FOR EVERY SERVICE FILE. The original gives a service's interface and its descriptor one
//! name (`interface IGitService` and `const IGitService`). Here the trait keeps that name and the
//! constant is its upper snake case, both in the file where the original has both:
//!
//! ```
//! use zc_services::descriptors::{ServiceDescriptor, create_service_descriptor};
//!
//! pub trait IExampleService: Send + Sync {}
//! pub const I_EXAMPLE_SERVICE: ServiceDescriptor<dyn IExampleService> =
//!     create_service_descriptor("example");
//! ```
//!
//! A file that is given a service when it is constructed takes it as `Arc<dyn Trait>`. A file that
//! asks the service collection later takes the collection and asks at the same moment as the
//! original, so that an unregistered service is an error at the same call.
//!
//! In one process the channel name is the key of the service in the collection and the name in its
//! error texts. The original also uses it as the address on its RPC channels; that glue between
//! processes has no counterpart here.
//!
//! Difference: `_brand` is private and holds no value, so no caller can set it.
//!
//! Proven by the `descriptor` rows of lanes/t26/group_one_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::fmt;
use std::marker::PhantomData;

/// Names a service by its channel; `T` is the service's type, usually `dyn` of its trait.
pub struct ServiceDescriptor<T: ?Sized> {
    /// The channel name of the service.
    pub channel_name: &'static str,
    /// Ties the type to the name. A function type, so that a descriptor is `Send` and `Sync`
    /// whatever `T` is.
    _brand: PhantomData<fn() -> T>,
}

// Written by hand: a derive would ask `T` for the same trait.
impl<T: ?Sized> Clone for ServiceDescriptor<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized> Copy for ServiceDescriptor<T> {}

impl<T: ?Sized> fmt::Debug for ServiceDescriptor<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceDescriptor")
            .field("channel_name", &self.channel_name)
            .finish()
    }
}

/// The descriptor of the service of type `T` on the channel `channel_name`.
pub const fn create_service_descriptor<T: ?Sized>(
    channel_name: &'static str,
) -> ServiceDescriptor<T> {
    ServiceDescriptor {
        channel_name,
        _brand: PhantomData,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use zc_shared::channels::ServiceChannels;

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/group_one_probe.out");

    trait Named {
        fn name(&self) -> String;
    }

    const BY_CHANNEL: ServiceDescriptor<dyn Named> =
        create_service_descriptor(ServiceChannels::Git.as_str());
    const AGENT: ServiceDescriptor<dyn Named> =
        create_service_descriptor(ServiceChannels::ZCodeAgent.as_str());
    const BY_LITERAL: ServiceDescriptor<dyn Named> = create_service_descriptor("gen-ui");
    const UNKNOWN: ServiceDescriptor<dyn Named> = create_service_descriptor("no such channel");
    const EMPTY: ServiceDescriptor<dyn Named> = create_service_descriptor("");

    #[test]
    fn a_descriptor_holds_the_channel_name_of_every_row() {
        let made = [BY_CHANNEL, AGENT, BY_LITERAL, UNKNOWN, EMPTY];
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == "descriptor")
            .collect();
        assert_eq!(rows.len(), made.len());
        for (row, descriptor) in rows.iter().zip(made) {
            assert_eq!(row["channelName"], descriptor.channel_name);
            // The original's object holds the name alone: the brand never exists at run time.
            assert_eq!(row["keys"], serde_json::json!(["channelName"]));
            let member = ServiceChannels::ALL
                .iter()
                .any(|channel| channel.as_str() == descriptor.channel_name);
            assert_eq!(row["member"], member, "{descriptor:?}");
        }
    }

    #[test]
    fn a_descriptor_of_a_trait_that_is_not_shareable_is_shareable_and_copied() {
        fn shareable<D: Send + Sync + Copy + 'static>(descriptor: D) -> D {
            descriptor
        }
        struct Git;
        impl Named for Git {
            fn name(&self) -> String {
                "git".to_owned()
            }
        }
        let descriptor = shareable(BY_CHANNEL);
        let service: Box<dyn Named> = Box::new(Git);
        assert_eq!(service.name(), descriptor.channel_name);
        assert_eq!(size_of_val(&descriptor), size_of::<&str>());
    }
}
