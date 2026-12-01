# Uwubot — Rust port (Nyagram 0.1.0)

A Rust port of the existing `Kaleert/Uwubot` Java bot. The schedule menu supports search by group, teacher, and classroom. Results open as PNG cards by default, with a compact layout available in settings.

## Configuration — `config.yml` right next to the binary

No `.env` is required. On startup Uwubot reads `config.yml` **from the directory containing its executable**, regardless of its current working directory. Set `UWUBOT_CONFIG=/path/to/config.yml` to override.

Existing Java-style YAML sections are recognized:

```yaml
nyagram:
  bot-token: "YOUR_BOT_TOKEN"
  bot-username: "Uwubot"
  admin-id: 123456789
  mode: POLLING
  schedule-url: "https://edu.tatar.ru/"
  scheduler:
    check-interval: 600000 # milliseconds
spring:
  datasource:
    url: "jdbc:mysql://localhost:3306/uwubot?useSSL=false&serverTimezone=UTC"
    username: uwubot
    password: "CHANGE_ME"
logging:
  level:
    pro.kaleert.uwubot: INFO
```

Spring-specific extras (hikari, jpa, logging namespace levels) are accepted but mostly not used by Rust. `spring.datasource.url` JDBC-specific query parameters are discarded, but host, port and DB name are preserved; username/password are percent-encoded.

## Build & deploy

Keep this folder next to the included `nyagram-rust` folder (the source archive includes both). Install Rust 1.95 or newer, then:

```bash
cd uwubot-rust
./build.sh
# dist/uwubot-rust
# dist/config.yml
```

`build.sh` attempts `cargo test` followed by a release build. It copies the executable and the initial YAML into **one `dist/` directory**, and does not overwrite an existing `dist/config.yml`.

The PNG renderer uses the Cairo and librsvg runtime libraries and a font with Cyrillic glyphs such as DejaVu Sans. On Debian or Ubuntu the packages are `libcairo2`, `librsvg2-2`, and `fonts-dejavu-core`.

Apply `menu-schema.sql` to an existing Uwubot database as a database administrator before starting this release. For a fresh local database, apply `local-schema.sql` and then `menu-schema.sql`. Grant the bot account SELECT, INSERT, UPDATE, and DELETE on the three new tables. Run `dist/uwubot-rust --check-db` to verify access before polling.

To avoid breaking production, **use a copied MySQL database** first. Java and Rust **cannot simultaneously long-poll Telegram with the same token**. See `uwubot.service.example` for a systemd skeleton; adjust paths/user.

## Implemented in Rust source

- Main menu, `/start`, `/help`, `/group`, `/rasp`, `/teacher`, `/bells`.
- Interactive group selection via FSM and `/cancel`.
- `/settings` with notification/code switches; `/alias` creation, listing and deletion; alias controls.
- `/stats` showing users, lesson count, last check/update and uptime.
- Admin-only `/update`; automatic scheduled Excel checks; URL selection by published date.
- Diff notifications per group, new-week messaging, bell change notifications; transaction-based MySQL update.
- `/broadcast` workflow with post, preview, audience filters, edit post, optional inline buttons, dispatch and summary. Also `reply -> /broadcast ALL` shortcut.
- Admin `/test parser URL` previews the selected group's schedule. `/test broadcast URL` (also `/tb URL`) previews changes in the current chat. `/test dump URL` sends a text dump of the first sheet, including merged ranges and formulas. Each mode accepts XLS and XLSX over HTTP(S).
- Admin `/test clear` removes the active schedule and its menu snapshot. The next automatic check can import the same file again.
- Command, callback and session handlers are registered through Nyagram controllers. Nyagram supplies the command help and checks admin permissions.
- Search by teacher surname/name includes group identifiers.
- Duplicate `(day, lesson number)` entries are stored as a list, never forced into a unique-key map. The diff is order-insensitive.
- Existing JPA table names are targeted: `lessons`, `students`, `parsing_meta`, `subject_aliases`.

## Known parity gaps / deployment blockers

2. **Excel parity unproven.** `calamine` parsing does not reproduce all Apache POI merged-region rules and cell formatting semantics. Verify newly encountered XLS and XLSX layouts against the source workbook.
3. **UI and FSM are similar but not byte-for-byte identical** to Java; for example, some callbacks create new messages rather than editing the same control message.
4. **`/test dump`** reports cell values, formulas and merged ranges. Java also reports presentation details such as fonts, borders and fills.
5. **Broadcast resilience:** no durable outbox, failover or Telegram 429 retry/backoff; button workflow is simplified.
6. **Notifications:** after DB commit, failed sends are logged/ignored; unlike a proper outbox-based delivery worker, these are not retried. A too-long HTML chunk may omit content.
7. **DB schema:** The connector introspects `INFORMATION_SCHEMA.COLUMNS` and supports both camelCase and snake_case names for the JPA-generated columns; still verify nonstandard schemas with `SHOW CREATE TABLE` on a copied DB.
8. **No automated Java vs Rust golden tests** for production Excel layouts, actual DB, Telegram updates or chat UX yet.

## Test commands

```bash
cargo test
cargo build --release
# Test with throwaway bot token and cloned database
./dist/uwubot-rust
```

Do not use the README as proof of functional parity; treat it as a checklist for the remaining release validation.

## Java hotfix

`java-hotfix.patch` fixes the Java `Collectors.toMap` duplicate-key exception in both diff formatters by retaining all distinct rows for a lesson slot. This avoids discarding one of the conflicting records, but does not repair the upstream Excel parser.
