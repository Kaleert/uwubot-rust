# Java package layout for Telegram API

The public Rust Telegram API mirrors Java Nyagram categories:

- `src/api/methods/send/`, `updates/`, `groupadministration/`, `forum/`, etc.
- `src/api/objects/message/`, `chat/`, `replykeyboard/buttons/`, etc.
- Types remain available via flat `nyagram::api::methods::SendMessage` and
  `nyagram::api::objects::Message` re-exports, as well as category paths
  `nyagram::api::methods::send::SendMessage` and
  `nyagram::api::objects::message::Message`.

`schema/java-layout.json` pins the category mapping used by `tools/generate_api.py`.
Methods and object field declarations remain generated from `schema/bot-api-10.4.json`.
Java-parity `impl` blocks sit at the bottom of their respective DTO source files,
marked by `BEGIN/END NYAGRAM JAVA PARITY`. The generator preserves those marked
sections while updating the generated declarations. Do not move helper methods
outside these sections without updating generator preservation logic.

`src/api/mod.rs` wires everything together. `meta/support.rs` contains generated
support union types; `validation/mod.rs` implements limits and input validation.
`reference/generated/` is only a snapshot, never a compiled module and excluded
from the Cargo package. The snapshot intentionally excludes handwritten parity
sections.

Context, client responses, and handlers now share these public DTOs.
Top-level aliases such as `api::Message` refer to `api::objects::Message`;
the former `api::runtime` layer has been removed. Layout alone does not prove
complete behavioral parity; see the internal tests and `docs/parity.md`.

## Validation

```sh
python3 tools/check_api_layout.py
python3 tools/audit_java_parity.py
python3 tools/generate_api.py --check
cargo fmt --all -- --check
cargo test --all-features
cargo clippy --all-targets --all-features -- -D warnings
```

`generate_api.py --check` requires rustfmt. In environments without a Rust toolchain,
the Python inventory checks still verify file paths, snapshot identity and coverage.

## Expanded category migration (v5)

All 193 generated Telegram methods and all 424 generated Telegram object
modules are categorized; the roots of `methods/` and `objects/` contain only
`mod.rs`. The additional categories cover API areas introduced after the Java
1.2.4 source inventory, such as `stories/`, `checklist/`, `users/`,
`richtext/`, `callback/`, and `files/`. These are conceptual counterparts
rather than claims that every category exists in the original Java source.

The canonical location for every generated Rust item is
`schema/java-layout.json`. To move an item, update the mapping and regenerate
with `tools/generate_api.py`, then remove any obsolete old file paths. In
particular, do not regenerate using stale layout data: it would reintroduce
uncategorized files. The generated `mod.rs` modules re-export all items, so
simple imports such as `nyagram::api::objects::User` remain supported.

`tests/api_package_layout.rs` checks both categorized and flat public paths at
compile time. `tools/check_api_layout.py` statically audits the package and
reference copy without needing a Rust compiler.
