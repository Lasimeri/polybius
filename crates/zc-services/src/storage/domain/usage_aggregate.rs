//! Port of `packages/services/src/storage/domain/usageAggregate.ts` (105 lines): folds the files of a
//! scan into the usage of one root directory. It opens nothing and keeps no thread.
//!
//! The size of a snapshot is bounded: a category keeps its largest entries, and the rest is folded
//! into one entry named [`STORAGE_MORE_ENTRIES_PATH`].
//!
//! Entries of one size stand in the order of `localeCompare`; two that it calls equal stand in the
//! order in which they were first added.
//!
//! Differences: a size is a whole number of 64 bits, and a sum that would pass its end stays there
//! (the original's floats lose single bytes above 2 to the power of 53). `mtimeMs` is not read, as
//! in the original.
//!
//! No Debug: [`StorageScanEntry`] and [`StorageUsageAccumulator`], they hold the paths of a user.
//!
//! Proven by the 17 `usage` rows of lanes/t26/import_usage_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use std::collections::HashMap;

use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_shared::storage::{
    STORAGE_CATEGORY_IDS, STORAGE_MORE_ENTRIES_PATH, StorageCategoryId, StorageCategoryUsage,
    StorageEntryUsage, StorageRootSpec, StorageRootUsage, StorageVolume,
};

use crate::storage::domain::storage_catalog::{
    StorageCatalogContext, classify_storage_path, get_storage_category_cleanability,
};

/// How many entries a category keeps when nothing else is asked for.
pub const DEFAULT_MAX_ENTRIES_PER_CATEGORY: usize = 100;

/// One file that a scan met.
#[derive(Clone, PartialEq)]
pub struct StorageScanEntry {
    /// The path below the root.
    pub relative_path: String,
    /// The size.
    pub bytes: u64,
    /// When it changed last (epoch milliseconds).
    pub mtime_ms: f64,
}

#[derive(Default)]
struct CategoryBucket {
    bytes: u64,
    file_count: u64,
    /// In the order in which they were first added.
    entries: Vec<StorageEntryUsage>,
    /// Where the entry of a key stands.
    places: HashMap<String, usize>,
}

/// The usage of one root, file by file.
pub struct StorageUsageAccumulator {
    spec: StorageRootSpec,
    max_entries: usize,
    buckets: HashMap<StorageCategoryId, CategoryBucket>,
    bytes: u64,
    file_count: u64,
}

/// An empty accumulator for a root. Without a number a category keeps
/// [`DEFAULT_MAX_ENTRIES_PER_CATEGORY`] entries.
pub fn create_storage_usage_accumulator(
    spec: &StorageRootSpec,
    max_entries_per_category: Option<usize>,
) -> StorageUsageAccumulator {
    StorageUsageAccumulator {
        spec: spec.clone(),
        max_entries: max_entries_per_category.unwrap_or(DEFAULT_MAX_ENTRIES_PER_CATEGORY),
        buckets: HashMap::new(),
        bytes: 0,
        file_count: 0,
    }
}

impl StorageUsageAccumulator {
    /// Counts one file.
    pub fn add(&mut self, entry: &StorageScanEntry) {
        let context = StorageCatalogContext {
            root_id: self.spec.id,
            has_custom_data_base_dir: self.spec.has_custom_data_base_dir,
        };
        let found = classify_storage_path(&entry.relative_path, &context);
        let bucket = self.buckets.entry(found.category_id).or_default();
        bucket.bytes = bucket.bytes.saturating_add(entry.bytes);
        bucket.file_count += 1;
        if let Some(place) = bucket.places.get(&found.entry_key) {
            let current = &mut bucket.entries[*place];
            current.bytes = current.bytes.saturating_add(entry.bytes);
            current.file_count += 1;
        } else {
            bucket
                .places
                .insert(found.entry_key.clone(), bucket.entries.len());
            bucket.entries.push(StorageEntryUsage {
                relative_path: found.entry_key,
                bytes: entry.bytes,
                file_count: 1,
            });
        }
        self.bytes = self.bytes.saturating_add(entry.bytes);
        self.file_count += 1;
    }

    /// The usage of everything that was added so far, with every category, also an empty one.
    pub fn snapshot(&self, volume: Option<StorageVolume>) -> StorageRootUsage {
        let categories = STORAGE_CATEGORY_IDS
            .iter()
            .map(|id| {
                let bucket = self.buckets.get(id);
                StorageCategoryUsage {
                    id: *id,
                    bytes: bucket.map_or(0, |bucket| bucket.bytes),
                    file_count: bucket.map_or(0, |bucket| bucket.file_count),
                    cleanability: get_storage_category_cleanability(*id),
                    entries: bucket.map_or_else(Vec::new, |bucket| {
                        fold_entries(&bucket.entries, self.max_entries)
                    }),
                }
            })
            .collect();
        StorageRootUsage {
            id: self.spec.id,
            path: self.spec.path.clone(),
            volume,
            bytes: self.bytes,
            file_count: self.file_count,
            categories,
        }
    }
}

/// The largest entries first, and one entry for all behind the first `max_entries`.
fn fold_entries(entries: &[StorageEntryUsage], max_entries: usize) -> Vec<StorageEntryUsage> {
    let mut kept = entries.to_vec();
    kept.sort_by(|a, b| {
        b.bytes.cmp(&a.bytes).then_with(|| {
            locale_compare(
                &a.relative_path,
                &b.relative_path,
                CompareOptions::default(),
            )
        })
    });
    if kept.len() <= max_entries {
        return kept;
    }
    let rest = kept.split_off(max_entries);
    kept.push(StorageEntryUsage {
        relative_path: STORAGE_MORE_ENTRIES_PATH.to_owned(),
        bytes: rest
            .iter()
            .fold(0, |sum, entry| entry.bytes.saturating_add(sum)),
        file_count: rest.iter().map(|entry| entry.file_count).sum(),
    });
    kept
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/import_usage_probe.out");

    fn entry(path: &str, bytes: u64) -> StorageScanEntry {
        StorageScanEntry {
            relative_path: path.to_owned(),
            bytes,
            mtime_ms: 0.0,
        }
    }

    #[test]
    fn every_snapshot_is_the_originals() {
        let mut count = 0;
        let mut wrong = Vec::new();
        for line in RECORD.lines() {
            let row = zc_json::js_parse::js_json_parse(line).expect("a row is JSON");
            if row["kind"] != "usage" {
                continue;
            }
            count += 1;
            let spec: StorageRootSpec =
                serde_json::from_value(row["spec"].clone()).expect("a root of the record");
            let volume: Option<StorageVolume> =
                serde_json::from_value(row["volume"].clone()).expect("a volume of the record");
            let max = row["max"].as_u64().map(|max| max as usize);
            let adds = row["adds"].as_array().expect("the adds");
            let after = row["after"].as_array().expect("the counts");
            let mut accumulator = create_storage_usage_accumulator(&spec, max);
            let mut answers = Vec::new();
            for number in 0..=adds.len() {
                if let Some(add) = number.checked_sub(1).map(|at| &adds[at]) {
                    let path = add[0].as_str().expect("a path");
                    accumulator.add(&entry(path, add[1].as_u64().expect("a size")));
                }
                if after.iter().any(|at| *at == number) {
                    let snapshot = accumulator.snapshot(volume.clone());
                    answers.push(serde_json::to_value(snapshot).expect("a snapshot is JSON"));
                }
            }
            if Value::from(answers) != row["answers"] {
                wrong.push(row["name"].clone());
            }
        }
        assert_eq!(count, 17);
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn a_sum_stays_at_the_end_of_its_range() {
        let spec: StorageRootSpec = serde_json::from_value(serde_json::json!({
            "id": "home", "path": "/root/one", "hasCustomDataBaseDir": false
        }))
        .expect("a root");
        let mut accumulator = create_storage_usage_accumulator(&spec, Some(1));
        for path in ["backup/a/x", "backup/a/y", "backup/b/x", "backup/c/x"] {
            accumulator.add(&entry(path, u64::MAX));
        }
        let usage = accumulator.snapshot(None);
        assert!(usage.bytes == u64::MAX, "the root");
        for category in usage.categories.iter().filter(|it| it.file_count > 0) {
            assert!(category.bytes == u64::MAX, "the category");
            assert!(category.entries.len() == 2, "one entry and the rest");
            for entry in &category.entries {
                assert!(entry.bytes == u64::MAX, "an entry");
            }
        }
    }
}
