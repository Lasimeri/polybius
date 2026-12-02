# Notice for the Rust port

This repository is a Rust port of ZCodium (https://github.com/ZCodium-project/ZCodium, commit
`cf24e347`, v1.18.0), which is itself a fork of ZCode (https://github.com/zai-org/ZCode).

- Code translated from upstream ZCode remains under the Apache License 2.0 (`LICENSE-APACHE`),
  with the upstream notices in `NOTICE.md`.
- Code translated from ZCodium's own changes, and the new code written for this port, is under
  the MIT License (`LICENSE`).
- `crates/polybius/src/zcode_builtin.json` is ZCodium's own built-in provider release
  (`config/provider/zcode-builtin.json`), byte for byte, under the licences of its origin as
  above. It is data: provider names, addresses and model rules. This program contacts none of
  them unless a user stored a key for a provider and selected one of its models.
- Third-party crates under `vendor/` keep their own licences; each crate directory carries them.

## Third-party code translated or embedded by this port

- `crates/zc-libs/src/bash/` is a Rust translation of the `unbash` npm package, version 4.0.1
  (ISC License, text below).
- `crates/zc-core/src/tool/handlers/generated/bash_command_registry.json` is the command registry
  that ZCodium generates from `@withfig/autocomplete` 2.692.3 (its source repository carries the
  MIT License, text below; the npm package metadata says ISC).

### unbash 4.0.1

```text
ISC License

Copyright (c) Lars Kappert

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY
AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR
OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
PERFORMANCE OF THIS SOFTWARE.

```

### Fig autocomplete (withfig/autocomplete)

```text
MIT License

Copyright (c) 2021 Hercules Labs Inc. (Fig)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

```
