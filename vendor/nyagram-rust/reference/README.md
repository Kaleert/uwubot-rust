# Telegram API reference snapshots

`reference/generated/` is a snapshot for reading only, excluded from Cargo packaging.

Compiled Telegram DTOs and methods live directly under `src/api/objects/` and
`src/api/methods/`. Java-inspired DTO functions live in the corresponding `src/api/objects/<category>/<type>.rs` files
with protected sections retained by the generator. The client and runtime share
the compiled DTOs from `src/api/objects/`.

Run `python3 tools/generate_api.py` from repository root to update both the
compiled API and the reference snapshot from the pinned schema.
