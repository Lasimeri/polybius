# Requests from lane f03 (zc-json, zc-regex)

lib.rs is not mine, so these re-exports are requests to the coordinator. Nothing in the lane
depends on them; callers can use the module paths until they are added.

## crates/zc-json/src/lib.rs

```rust
pub use maybe::Maybe;
pub use value::{Map, Value, json};
```

## crates/zc-regex/src/lib.rs

```rust
pub use js_regex::{Captures, JsRegex, Match, RegexError};
pub use translate::Flags;
```

`RegexError` is defined in `js_regex.rs` and also reachable as `zc_regex::translate::RegexError`.
The replace methods (`replace`, `replace_all`, `replace_with`, `replace_all_with`) are inherent
methods of `JsRegex`, so they need no re-export; `zc_regex::replace::expand_replacement` is the
free function for `GetSubstitution`.

## Dependency note (no change asked)

`docs/FOUNDATIONS.md` says zc-regex match indices convert to UTF-16 offsets "via zc_json::utf16".
zc-regex depends on `regex` only, so `js_regex.rs` carries its own two conversions
(`byte_to_utf16`, `utf16_to_byte`). If the coordinator prefers one implementation, zc-regex would
need a `zc-json` dependency in its Cargo.toml; the duplicated code is 20 lines.
