# Plan: typed JSON columns (`#[model(json)]`) and fallible value conversion

## Date Created

2026-12-15

## Status

Implemented and verified; **pending user review**. No commit has been created. A commit requires
the user's review and approval; the commit-sized task order below describes intended commits, not
permission to commit without that review.

## Goal

Add first-class typed JSON columns to the Rust crate and make model value conversion fallible.

- A persisted field marked with `#[model(json)]` is stored in SQLite as JSON text but exposed on the
  Rust model as its normal typed value (`Vec<String>`, a struct, `serde_json::Value`, etc.).
  Combining `column = "..."` with `json` in `#[model(...)]` (either in one attribute or as separate
  `#[model(...)]` attributes) supports a field name that differs from the column name:

  ```rust
  #[derive(Model, Debug, Clone, Default)]
  #[model(table = "roles", timestamps = "epoch_millis")]
  pub struct Role {
      #[model(primary_key)]
      pub id: i64,
      pub name: String,
      #[model(column = "permissions_json", json)]
      pub permissions: Vec<String>,
      pub is_default: bool,
      pub created_ts: i64,
      pub updated_ts: i64,
  }
  ```

- `Option<T>` JSON fields map `None` to SQL `NULL` and `Some(value)` to serialized JSON text. A
  non-`Option` field always serializes its value, so `serde_json::Value::Null` becomes the JSON text
  `null`, not SQL `NULL`.
- JSON encoding and decoding use `serde_json` (already a dependency). Encoding or decoding failures
  are reported as `Error::Json` with the table and column name in the message.
- `Model::to_values` becomes fallible. All methods that convert model values to SQL values propagate
  that error.
- `Model::to_json` and the derived `serde::Serialize` implementation expose **decoded** JSON values
  for JSON columns (arrays/objects/scalars), not escaped JSON strings.
- `Model::JSON_COLUMNS: &'static [&'static str]` lets the generic model code know which persisted
  columns need JSON decoding when rendering JSON.

This is a breaking Rust API change (`to_values`, `to_json`, `get_column`, `set_timestamps`, and the
required `primary_key_value`), so it should ship as the next breaking release (release-please will
cut `0.6.0` if the commit uses `feat!:`).

## Scope

### In scope

- `rust/average-record/src/error.rs` — add an `Error::Json(String)` variant for JSON codec
  failures.
- `rust/average-record/src/model.rs` — fallible model conversion, `JSON_COLUMNS`, decoded `to_json`,
  internal propagation, JSON helper functions for the derive.
- `rust/average-record/src/lib.rs` — re-export the JSON conversion helpers under `__private`.
- `rust/average-record/src/test_support.rs` — update hand-written test models for the fallible
  trait, add JSON coverage if useful.
- `rust/average-record-derive/src/lib.rs` — parse `#[model(json)]`, validate it, generate JSON
  encode/decode code, `JSON_COLUMNS`, and fallible `to_values`.
- `rust/average-record/tests/derive.rs` — JSON round-trip, `Option` semantics, decoded JSON output,
  error propagation, malformed stored JSON, and existing test updates.
- `rust/average-record/tests/manual.rs` — update the mirror of the README manual model.
- `rust/README.md`, `dev/average-record-rust.md` — document the attribute, fallible trait methods,
  error behavior, and JSON output semantics.
- `dev/parity-comparison.md` — note that typed JSON columns are a Rust-only capability for now.

### Out of scope

- Downstream application changes (`dps-backend` updates its own `average-record` pin and uses the
  attribute in its own Role slice).
- Bun parity. Bun's `ApplicationRecord` has no typed column codec layer today and its `toJSON`
  already returns JS values held by the instance; adding a `static jsonColumns` equivalent is a
  separate feature. Document the Rust-only gap instead.
- Automatic schema/migration generation. Hosts still own DDL; JSON columns are expected to be
  `TEXT` (nullable `TEXT` for `Option<T>`).
- Changing the REST/DTO representation of `metadata_json` or other `*_json: String` fields in
  consumers; `#[model(json)]` is opt-in.
- A `trybuild` compile-fail suite (the repo has none; verify compile errors manually or add a
  reviewed dev-dependency later).

## Current state (0.5.0)

- `Model` in `rust/average-record/src/model.rs`:

  ```rust
  fn from_row(row: &SqliteRow) -> Result<Self>;
  fn to_values(&self) -> Vec<SqlValue>;
  fn primary_key_value(&self) -> i64 { /* default reads to_values() */ }
  fn set_primary_key(&mut self, id: i64);
  fn get_column(&self, column: &str) -> Option<SqlValue> { /* uses to_values() */ }
  fn to_json(&self, redact: bool) -> Value { /* uses to_values() */ }
  fn set_timestamps(&mut self, skip_updated_at: bool);
  ```

- `primary_key_value` has a default implementation that calls `to_values()` and extracts the PK column.
  Derived models override it with direct field access; the manual README example relies on the
  default.
- `to_json` is infallible and simply converts each `SqlValue` through `SqlValue::to_json()`.
  Derive-generated `Serialize` calls `Model::to_json(self, false)`.
- The derive macro (`rust/average-record-derive/src/lib.rs`) recognizes field attributes
  `primary_key`, `column = "..."`, and `virtual`; `FieldInfo` has no JSON flag. `from_row` generates
  `row.try_get(column)?` per persisted field, and `to_values` generates
  `vec![self.field.clone().into(), ...]`.
- `serde_json` is already a direct dependency, and `rust/average-record/src/lib.rs` re-exports
  `serde` and `serde_json` under `__private`. The workspace `sqlx` dependency already enables its
  `json` feature, but this design intentionally uses explicit `serde_json` text encoding rather than
  `sqlx` JSON wrappers.
- `Error` (`rust/average-record/src/error.rs`) has `Validation`, `Sqlite`, `Io`, `Migration`, and
  `Record(String)` variants. There is no JSON-specific variant; `Record` is the catch-all for
  record/query contract errors.

## Target contract (public API)

### `Model` trait

```rust
pub trait Model: Sized + Send + 'static {
    const TABLE_NAME: &'static str;
    const PRIMARY_KEY: &'static str = "id";
    const COLUMNS: &'static [&'static str];
    const REDACTED_COLUMNS: &'static [&'static str] = &[];

    /// Persisted columns whose SQLite value is JSON text; generated by `#[model(json)]`.
    const JSON_COLUMNS: &'static [&'static str] = &[];

    const TIMESTAMPS: Timestamps = Timestamps::ISO8601;

    fn from_row(row: &SqliteRow) -> Result<Self>;

    /// Returns the persisted values in `COLUMNS` order. Fallible because JSON columns
    /// must be encoded with `serde_json`.
    fn to_values(&self) -> Result<Vec<SqlValue>>;

    /// Required: direct field access avoids a fallible `to_values()` conversion for the PK.
    fn primary_key_value(&self) -> i64;

    fn set_primary_key(&mut self, id: i64);

    fn get_column(&self, column: &str) -> Result<Option<SqlValue>>;

    fn to_json(&self, redact: bool) -> Result<Value>;

    fn set_timestamps(&mut self, skip_updated_at: bool) -> Result<()>;

    // remaining methods keep their existing signatures; internal calls use `?` on the fallible
    // helpers above.
}
```

`primary_key_value` becomes required rather than extracting the PK via `to_values()`. A fallible
conversion must not make the PK silently return `0` (which means "unsaved") when an unrelated JSON
field fails to encode. The derive already emits `self.id`; hand-written models add one line
(`fn primary_key_value(&self) -> i64 { self.id }`).

### JSON attribute

```rust
#[derive(Model)]
#[model(table = "roles")]
struct Role {
    #[model(primary_key)]
    id: i64,

    // Field name differs from the column name.
    #[model(column = "permissions_json", json)]
    permissions: Vec<String>,

    // Field name matches the column name; nullable JSON column.
    #[model(json)]
    metadata: Option<serde_json::Value>,
}
```

- `#[model(json)]` is a flag on a persisted field. Combine it with the existing
  `#[model(column = "...")]` when the field and column names differ. Both forms are supported:
  `#[model(column = "permissions_json", json)]` and separate attributes
  `#[model(column = "permissions_json")] #[model(json)]`. Multiple `#[model(...)]` attributes on
  one field remain supported.
- A JSON field's Rust type must implement `serde::Serialize` and `serde::de::DeserializeOwned`.
  Missing trait implementations produce the normal compiler error at the generated conversion.
- `#[model(json)]` is invalid on primary-key, virtual, or timestamp columns (see validation below).
- `JSON_COLUMNS` contains the JSON fields' column names in declaration order. `COLUMNS` continues to
  list all persisted columns in declaration order.

### Value semantics

| Rust field | SQLite value | `from_row` | `to_values` |
| --- | --- | --- | --- |
| `T` (JSON) | `TEXT` containing JSON | `serde_json::from_str::<T>(text)` | `serde_json::to_string(&value)` as `SqlValue::Text` |
| `Option<T>` (JSON), `Some(value)` | `TEXT` containing JSON | parse into `Some(T)` | serialize inner value as `SqlValue::Text` |
| `Option<T>` (JSON), `None` | `NULL` | `None` | `SqlValue::Null` |

Encoding/decoding failures return `Error::Json` with a message naming the table and column, e.g.
`failed to serialize JSON column \`permissions_json\` on \`roles\`: ...`. The original
`serde_json::Error` text is included for debugging; values are not exposed in the error.

### JSON output representation

- `Model::to_json(redact)` and derived `Serialize` emit **decoded values** for `JSON_COLUMNS`:
  an array/object/scalar as stored in the typed Rust field. For example, `permissions` in the
  `Role` above appears under the column-name key `"permissions_json"` as `["is_admin", ...]`, not
  as the string `"[\"is_admin\", ...]"`. Existing `to_json` behavior always uses column names as
  keys; this is unchanged.
- `to_json` is fallible because assembling values runs `to_values()` and parsing hand-written JSON
  columns can fail. The derived `Serialize` maps a `to_json` error to a `serde` serializer error.
- `persisted()` stays a raw `ValueMap` of SQLite `SqlValue`s, so JSON columns are
  `SqlValue::Text` there. `changes()` compares raw SQL values, and `Change.before`/`after` remain
  raw `SqlValue`s.
- Rationale for decoded output: JSON columns represent typed values, not transport strings.
  Emitting a quoted JSON string would double-encode data and force every consumer to parse it again.
  The raw storage representation remains available through `persisted()`/`Change`/`SqlValue`.

## Implementation

### 1. `rust/average-record/src/error.rs`

Add a dedicated JSON codec error variant:

```rust
/// JSON encoding or decoding failed for a column.
#[error("json error: {0}")]
Json(String),
```

Keep the message string carrying the table/column context and the underlying `serde_json` error
text.

### 2. `rust/average-record/src/model.rs`

**Add JSON helper functions** (public so the derive macro can call them through `__private`):

```rust
/// Serializes a typed JSON field into a SQLite text value.
pub fn json_to_sql<T: serde::Serialize>(
    value: &T,
    table: &str,
    column: &str,
) -> Result<SqlValue> {
    serde_json::to_string(value)
        .map(SqlValue::Text)
        .map_err(|error| {
            Error::Json(format!(
                "failed to serialize JSON column `{column}` on `{table}`: {error}"
            ))
        })
}

/// Deserializes a JSON text value read from SQLite into a typed field.
pub fn json_from_sql<T: serde::de::DeserializeOwned>(
    raw: &str,
    table: &str,
    column: &str,
) -> Result<T> {
    serde_json::from_str(raw).map_err(|error| {
        Error::Json(format!(
            "failed to deserialize JSON column `{column}` on `{table}`: {error}"
        ))
    })
}
```

Add a private helper for `to_json` that converts a SQL value for a declared JSON column:

```rust
fn json_column_to_value(table: &str, column: &str, value: &SqlValue) -> Result<Value> {
    match value {
        SqlValue::Null => Ok(Value::Null),
        SqlValue::Text(raw) => serde_json::from_str(raw).map_err(|error| {
            Error::Json(format!(
                "failed to parse JSON column `{column}` on `{table}`: {error}"
            ))
        }),
        _ => Err(Error::Json(format!(
            "JSON column `{column}` on `{table}` must store TEXT or NULL"
        ))),
    }
}
```

**Trait changes**

- Add `const JSON_COLUMNS: &'static [&'static str] = &[];` with documentation explaining that it is
  the subset of `COLUMNS` holding JSON text and is used by `to_json` when rendering JSON.
- `fn to_values(&self) -> Result<Vec<SqlValue>>;`
- Make `primary_key_value` required:
  ```rust
  fn primary_key_value(&self) -> i64;
  ```
- `fn get_column(&self, column: &str) -> Result<Option<SqlValue>>`:
  ```rust
  fn get_column(&self, column: &str) -> Result<Option<SqlValue>> {
      let Some(index) = Self::COLUMNS.iter().position(|candidate| *candidate == column) else {
          return Ok(None);
      };
      Ok(self.to_values()?.into_iter().nth(index))
  }
  ```
- `fn to_json(&self, redact: bool) -> Result<Value>`:
  ```rust
  fn to_json(&self, redact: bool) -> Result<Value> {
      let values = self.to_values()?;
      if values.len() != Self::COLUMNS.len() {
          return Err(Error::Record(format!(
              "{}::to_values() returned {} values for {} columns",
              Self::TABLE_NAME,
              values.len(),
              Self::COLUMNS.len()
          )));
      }
      let mut map = serde_json::Map::with_capacity(Self::COLUMNS.len());
      for (column, value) in Self::COLUMNS.iter().zip(values) {
          let rendered = if Self::JSON_COLUMNS.contains(column) {
              json_column_to_value(Self::TABLE_NAME, column, &value)?
          } else {
              value.to_json()
          };
          map.insert((*column).to_string(), rendered);
      }
      if redact {
          for column in Self::REDACTED_COLUMNS {
              if map.contains_key(*column) {
                  map.insert(
                      (*column).to_string(),
                      Value::String("[redacted]".to_string()),
                  );
              }
          }
      }
      Ok(Value::Object(map))
  }
  ```
- `fn set_timestamps(&mut self, skip_updated_at: bool) -> Result<()>`; propagate
  `self.get_column(column)?`. Return `Ok(())` after stamping. Update its call in
  `save_within_with_options` to `self.set_timestamps(options.skip_updated_at)?;`.

**Internal propagation**

- `save_within_with_options`:
  - `let values = self.to_values()?;`
  - `let changes = self.build_tracked_changes(before.as_ref())?;`
  - Keep the post-conversion `values.len() != COLUMNS.len()` check.
- `changes`: `let after = self.get_column(column)?;`; the existing `Changes::with_redacted` call is
  unchanged.
- `build_tracked_changes(&self, before: Option<&ValueMap>) -> Result<Changes>`: use
  `let after = self.get_column(column)?;`, return `Ok(Changes::with_redacted(entries, Self::REDACTED_COLUMNS))`.
- `destroy_within_with_options`: tracked-delete entries are now built with fallible `get_column`;
  collect into `Result<Vec<Change>>` with `?` before passing them to the existing
  `Changes::with_redacted` call.
- `persisted`/`changed`/`tracked_changes`/uniqueness/save/destroy signatures do not change except
  internal `?` propagation.
- Update `debug_assert_timestamp_set`: `get_column` now returns `Result`, and an `Err` can be an
  ordinary JSON encoding failure from an unrelated field (in particular in the `updated` timestamp
  branch, which does not call `get_column` before asserting). Do **not** `unwrap`/`expect` the
  result: a failure there must propagate as `Error::Json` from the save rather than panic in debug
  builds. Assert only when the lookup succeeds:
  ```rust
  if let Ok(actual) = model.get_column(column) {
      debug_assert_eq!(
          actual,
          Some(value.clone()),
          "{}::set_column(\"{column}\") did not assign the timestamp; implement set_column for it",
          M::TABLE_NAME
      );
  }
  ```

### 3. `rust/average-record/src/lib.rs`

Re-export the two JSON helpers from `model` inside the hidden module so generated derive code can
call them:

```rust
pub mod __private {
    pub use crate::model::{json_from_sql, json_to_sql};
    // existing re-exports...
}
```

`serde_json` and `serde` are already re-exported there. No new Cargo dependencies.

### 4. `rust/average-record-derive/src/lib.rs`

**Field metadata and parsing**

- Add `is_json: bool` to `FieldInfo` and populate it with `has_flag(field, "json")?`.
- Update `has_flag` to accept `json` as a valueless flag alongside `virtual`/`primary_key`; it must
  continue to accept `column = "..."` without treating it as a flag. (Refactoring the two
  field-parsing helpers, currently `field_column` plus two `has_flag` calls, into one `FieldOptions`
  parser is acceptable and may be cleaner, as long as `column`, `primary_key`, `virtual`, and `json`
  combine on one field.)
- Validation in `expand` (after `validate_timestamps`):
  - reject `json` on a `virtual` field:
    `#[derive(Model)] json is only valid on persisted fields`;
  - reject `json` on the primary-key field:
    `#[derive(Model)] the primary key cannot be a JSON column`;
  - reject `json` on any field whose column is configured as a timestamp column by `TIMESTAMPS`
    (including implicit `created_at`/`updated_at` columns if present):
    `#[derive(Model)] timestamp column \`...\` cannot be a JSON column`. `set_timestamps` reads
    and writes timestamp columns as raw string/i64 representations through `get_column` and
    `set_column`; a JSON-encoded timestamp would store quoted JSON text and break timestamp
    handling. This check must run **outside** `validate_timestamps`'s `strict` guard, because the
    implicit default timestamp spec has `strict == false` while still resolving
    `created_at`/`updated_at`. Inspect the resolved `timestamps.created`/`timestamps.updated` column
    names directly after `validate_timestamps` returns (`timestamps = "none"` has both `None`, so no
    column is rejected).
  - A JSON field may be `String` or any other serializable type; no further type whitelist is
    needed (compiler checks `Serialize`/`DeserializeOwned` in generated calls).

**`set_column` codegen**

- Skip generating `set_column` arms for fields with `is_json`. The derive currently emits
  `set_column` arms for every `String`/`Option<String>` persisted field, not only timestamp
  columns; without this, a JSON `String`/`Option<String>` field could be assigned raw text through
  the public `set_column` method and bypass JSON decoding. Automatic timestamps never target JSON
  fields because timestamp columns are rejected above.

**`JSON_COLUMNS` codegen**

Emit inside `impl Model`:

```rust
const JSON_COLUMNS: &'static [&'static str] = &[#(json_columns),*];
```

where `json_columns` are the persisted fields with `is_json`, in declaration order. `COLUMNS` and
`REDACTED_COLUMNS` remain unchanged.

**`from_row` codegen**

For non-JSON fields keep the current `#ident: row.try_get(#column)?`.

For JSON fields, use helper functions and handle `Option<T>` syntactically:

```rust
// non-Option field type T:
#ident: {
    let raw: String = row.try_get(#column)?;
    average_record::__private::json_from_sql::<#ty>(&raw, #table, #column)?
}

// Option<T> field:
#ident: match row.try_get::<Option<String>, _>(#column)? {
    Some(raw) => Some(
        average_record::__private::json_from_sql::<#ty_inner>(&raw, #table, #column)?
    ),
    None => None,
}
```

Add an `option_inner_type(ty: &Type) -> Option<&Type>` helper (the inverse shape of the existing
`is_option_of`; only inspect `Option` with one type argument). Handle `Option<T>` before the
non-option case. `Option<T>` detection is syntactic, matching `is_option_of`: qualified `Option`
paths are recognized by their last segment, but type aliases such as `type Maybe<T> = Option<T>`
are not treated as optional. `from_row` already returns `Result<Self>`, so `?` is valid inside
struct field block expressions.

**`to_values` codegen**

Change the generated signature to:

```rust
fn to_values(&self) -> average_record::Result<::std::vec::Vec<average_record::SqlValue>> {
    ::std::result::Result::Ok(vec![#(#to_values),*])
}
```

For ordinary fields keep `self.#ident.clone().into()`. For JSON fields generate:

```rust
// non-Option:
average_record::__private::json_to_sql(&self.#ident, #table, #column)?

// Option<T>:
match &self.#ident {
    Some(value) => average_record::__private::json_to_sql(value, #table, #column)?,
    None => average_record::SqlValue::Null,
}
```

Ensure `?` inside the `vec![...]` elements propagates from the function (wrap the whole vec in
`Ok(...)` as shown).

**Derived `Serialize`**

`to_json` now returns `Result<Value>`. Map its error into the serializer's error. The crate
re-exports `serde` as `average_record::__private::serde`; `serde::ser::Error` is the trait needed
for `S::Error`, and `average_record::Error` implements `Display` via `thiserror`, so the `custom`
conversion accepts it:

```rust
impl #impl_generics average_record::__private::serde::Serialize for #name #ty_generics #where_clause {
    fn serialize<S>(&self, serializer: S) -> ::std::result::Result<S::Ok, S::Error>
    where
        S: average_record::__private::serde::Serializer,
    {
        let value = <Self as average_record::Model>::to_json(self, false)
            .map_err(<S::Error as average_record::__private::serde::ser::Error>::custom)?;
        average_record::__private::serde::Serialize::serialize(&value, serializer)
    }
}
```

Do not call `serde_json::to_value(self)` inside the generated `Serialize` impl: it would invoke the
same `Serialize` implementation recursively. `Model::to_json` is the single implementation of the
model JSON shape (column names, no virtual fields, decoded JSON columns).

### 5. `rust/average-record/src/test_support.rs`

- Update every hand-written `fn to_values(&self) -> Vec<SqlValue>` to return
  `Result<Vec<SqlValue>>` and wrap its vector in `Ok(vec![...])`. Existing `primary_key_value`
  overrides stay.
- Add a small hand-written JSON test model (or extend one test-only model) if needed to prove that
  `JSON_COLUMNS` + default `to_json` work without the derive; at minimum keep the existing models
  compiling with the fallible trait.

### 6. `rust/average-record/tests/derive.rs`

Extend the test schema (`connection()`) and add models:

```rust
#[derive(Model, Debug, Clone, Default, PartialEq)]
#[model(table = "json_models")]
struct JsonModel {
    #[model(primary_key)]
    id: i64,
    name: String,
    #[model(column = "permissions_json", json)]
    permissions: Vec<String>,
    #[model(json)]
    metadata: Option<serde_json::Value>,
    #[redacted]
    #[model(json)]
    secret_metadata: Option<serde_json::Value>,
    created_at: String,
    updated_at: String,
}

impl ModelHooks for JsonModel {}
```

Add nullable/non-nullable `TEXT` columns in `connection()` (including `secret_metadata TEXT`).
Tests to add:

1. **Metadata/codegen**
   - `JsonModel::JSON_COLUMNS == &["permissions_json", "metadata", "secret_metadata"]` in
     declaration order.
   - `JsonModel::COLUMNS` includes those column names in the same order as fields.
   - Existing `User::JSON_COLUMNS` is empty.
2. **Round-trip and storage format**
   - Save a `JsonModel` with `permissions: vec!["is_admin", "can_manage_roles"]`,
     `metadata: Some(json!({"enabled": true, "tags": ["a", "b"]}))`, and a secret object.
   - Raw `all_raw()` shows `permissions_json` and `metadata` as `SqlValue::Text` containing JSON
     text; `secret_metadata` is text when `Some`.
   - `find()` returns equal typed values; update a JSON field and save; reload reflects changes.
3. **Decoded JSON output**
   - `model.to_json(false).unwrap()["permissions_json"] == json!(["is_admin", ...])` (array, not a
     string).
   - `model.to_json(false).unwrap()["metadata"] == json!({"enabled": true, ...})`.
   - `serde_json::to_value(&model).unwrap()` has the same decoded values.
   - `to_json(true)` redacts `secret_metadata` to `"[redacted]"`.
   - Existing `User` test updates `user.to_json(true).unwrap()` and `serde_json::to_value(&user)`.
4. **Optional and null JSON semantics**
   - `metadata: None` stores `SqlValue::Null` and decodes back to `None`; `metadata: Some(...)`
     stores JSON text and round-trips.
   - If the test model includes a non-`Option` `serde_json::Value` field (optional), verify
     `Value::Null` is stored as the JSON text `"null"`, not SQL `NULL`, and decodes back to
     `Value::Null`.
5. **Malformed stored JSON**
   - Insert a raw invalid string into `permissions_json` with `sqlx` and assert
     `JsonModel::find(&mut conn, id)` returns `Err(Error::Json(_))` whose message mentions the
     column/table.
6. **Fallible encoding**
   - Add a test-only type whose `Serialize` returns a custom error (and a permissive `Deserialize`
     impl so the model compiles), e.g. `FailingJson`, plus a model with `#[model(json)]` on it.
   - Assert `to_values()` returns `Err(Error::Json(_))`, `save()` returns `Err(Error::Json(_))`
     and inserts no row, and `to_json(false)` returns `Err(Error::Json(_))`.
7. **Existing tests**
   - Update every `.to_json(...)` usage to `.unwrap()`.
   - Update any direct `to_values()` assertions to `.unwrap()`.
   - Also update the inline unit tests in `rust/average-record/src/model.rs` (such as the
     `to_json(...)` calls in `redaction_applies_to_json_and_persisted`) to `.unwrap()`.

`tests/manual.rs`:

- Add `fn primary_key_value(&self) -> i64 { self.id }`.
- Change `to_values` to `Result<Vec<SqlValue>>` returning `Ok(vec![...])`.
- Update the `to_values().len()` assertion to `user.to_values().unwrap().len()`.

### 7. Documentation

**`rust/README.md`**

- Add `#[model(json)]` to the model attributes table:
  "Field — serialize/deserialize the field with `serde_json` into its column (combine with
  `#[model(column = "...")]`); field type must implement `Serialize`/`DeserializeOwned`."
- Add a **JSON columns** section near Timestamps/CRUD with the `Role` example above, covering:
  - storage as `TEXT` JSON; `Option<T>` `None` -> SQL `NULL`; `Option<T>` detection is syntactic,
    so type aliases to `Option` are not recognized (combine `#[model(column = "...", json)]` or
    separate `#[model(column = "...")]` / `#[model(json)]` attributes as needed);
  - encoding/decoding failures -> `Error::Json` with table/column context;
  - `to_json`/`Serialize` emit decoded values under the column-name key;
  - `persisted()`/`Change` remain raw `SqlValue` storage values;
  - hand-written models: implement JSON encode/decode in `from_row`/`to_values`, list columns in
    `JSON_COLUMNS`, and implement `primary_key_value` directly.
- Update the manual model example:
  - `fn to_values(&self) -> Result<Vec<SqlValue>> { Ok(vec![...]) }`;
  - add `fn primary_key_value(&self) -> i64 { self.id }`.
- Update the redaction example (`user.to_json(true)?` or `.unwrap()`), any other `to_json` calls,
  add `Json(String)` to the error-variant list, and document `Error::Json` codec failures in the
  error-handling section.
- Update the statement about `Model::to_values` ordering to reflect the fallible signature.

**`dev/average-record-rust.md`**

- Update the trait reference/mockups (`to_values -> Result`, `get_column`, `to_json`, required
  `primary_key_value`, `JSON_COLUMNS`) and the error-enum mockup to include `Json(String)`.
- Add a short JSON-column note in the model/serde details section explaining `#[model(json)]`,
  helper error mapping, and decoded JSON output.
- Update `set_timestamps` snippet/call to propagate its `Result`.

**`dev/parity-comparison.md`**

- Add a row under "Only Rust supports" for typed JSON columns via `#[model(json)]` and fallible
  `to_values` / JSON-aware `to_json`; note Bun has no equivalent column codec configuration in this
  plan.

### 8. Release

- Only after the user has reviewed and approved the changes, commit with a breaking message, e.g.
  `feat!: add typed JSON columns and fallible model value conversion`.
- release-please cuts the next breaking tag (`0.6.0`). Do not hand-edit version files or commit
  `Cargo.lock`; never use `--locked`/`--frozen`.

## Task order (commit-sized)

Each step below is a unit of work for review and a proposed commit grouping; do not commit any step
until the user has reviewed the working tree and approved it.

1. **Atomic core API + derive commit**: add `Error::Json(String)` in `error.rs`; update `model.rs`
   (fallible trait methods, required `primary_key_value`, `JSON_COLUMNS`, JSON helpers, decoded
   `to_json`, internal propagation, inline unit tests), `lib.rs` private re-exports, the derive
   macro (parse/validate `json`,
   generate `JSON_COLUMNS`, JSON `from_row`/`to_values`, skip `set_column` arms for JSON fields,
   fallible `Serialize`), and hand-written test models in `test_support.rs`. These must land
   together because the trait and derive output are mutually dependent. Also migrate existing call
   sites in `tests/derive.rs` and `tests/manual.rs` in this commit so the workspace compiles and
   the existing suite stays green.
2. Add new JSON and fallibility coverage in `tests/derive.rs` (round-trip, `Option` semantics,
   decoded JSON output, malformed stored JSON, fallible encoding).
3. Documentation and parity notes (`rust/README.md`, `dev/average-record-rust.md`,
   `dev/parity-comparison.md`).
4. Full verification, then release.

## Verification

From the repository root (per `AGENTS.md`):

```bash
cargo test --workspace --all-features
cargo clippy --fix --workspace --all-targets --all-features --allow-dirty
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all
cargo fmt --all -- --check

bun test
bun check
bun fmt bun
bun fmt --check bun
```

Bun is not modified but keep its checks green.

## Acceptance criteria

- [x] `Model::to_values` returns `Result<Vec<SqlValue>>`; JSON serialization failures are
      `Error::Json` with table/column context.
- [x] `#[model(json)]` works with and without `#[model(column = "...")]`; non-`Option` and
      `Option<T>` JSON fields round-trip through SQLite as JSON text / SQL NULL.
- [x] `Model::from_row` returns `Error::Json` for malformed JSON text.
- [x] `Model::JSON_COLUMNS` is emitted by the derive in declaration order and defaults to `&[]` for
      non-JSON/hand-written models.
- [x] `Model::to_json` and derived `Serialize` return decoded JSON values (arrays/objects/scalars)
      for JSON columns; redaction still applies; `to_json` failures propagate.
- [x] `persisted()`, `Change.before/after`, and `changes()` continue to expose raw SQLite
      `SqlValue`s.
- [x] `Model::primary_key_value` is required and implemented directly by derived/hand-written
      models; `get_column`, `to_json`, and `set_timestamps` propagate fallibility.
- [x] All existing Rust and Bun checks pass; docs and parity notes describe the new contract.
- [x] Compile-time misuse checks are verified (JSON on virtual/PK/timestamp columns; missing serde
      trait bounds), even if manually rather than via `trybuild`.

## Rejected alternatives

| Alternative | Why not |
| --- | --- |
| Keep `Model::to_values` infallible and panic/fallback on JSON encode errors | Hides data-loss/encoding failures and makes custom `Serialize` errors landmines; the user chose a fallible conversion. |
| Store JSON as a raw `String` field with accessors (no library change) | Leaks storage representation into the model, allocates/parses repeatedly, and misses the chance to make `to_json` expose decoded values; the library change is straightforward. |
| Keep `primary_key_value` defaulting through `to_values` | With a fallible `to_values`, a failed JSON encode could make the PK appear `0`/unsaved; direct required PK access keeps identity infallible. |
| Keep `Model::to_json` infallible and emit JSON strings for JSON columns | Double-encodes typed data and forces every consumer to parse it again; decoded values match the model's typed contract. |
| Add `#[model(json = "permissions_json")]` only | Duplicates `column` semantics and makes combining attributes ambiguous. `#[model(json)]` + `#[model(column = "...")]` composes with the existing column mapping. |
| Use `sqlx::types::Json<T>` instead of explicit `serde_json` text helpers | Average-record's `SqlValue`/derive conversion is built around `From<T> for SqlValue`; explicit helper calls keep the model trait explicit and avoid coupling the field type to a sqlx wrapper. |
| Reuse generic `Error::Record` for codec failures | `Record` is a vague catch-all; a dedicated `Error::Json(String)` variant makes serialization/decoding failures explicit for callers, and `0.6.0` is already a breaking release. |
| Implement Bun parity now | Bun's schema/binding layer is untyped and has no column codec concept; this feature is driven by the Rust derive and downstream Rust model. Document it as Rust-only for now. |

## Risks and mitigations

| Risk | Mitigation |
| --- | --- |
| Breaking trait changes affect hand-written models | The README manual example and `tests/manual.rs` are updated; compiler errors point directly at missing methods/`?` propagation. |
| JSON encoding happens multiple times during save (`set_timestamps`/`to_values`) | Encoding is small and only occurs for declared JSON columns; correctness is prioritized over avoiding a second serialization. |
| Malformed JSON already in a host database | `from_row` returns a clear `Error::Json`. |
| Existing DB JSON text formatting differs from `serde_json::to_string` | `changes()` compares raw SQL text and may report a change until the record is saved in canonical compact form; document as storage-level comparison if needed. |
| JSON field marked on a timestamp/PK/virtual field | Derive validation rejects all three combinations with clear compile errors. |
| JSON output key mismatch expectations | Existing `to_json`/`Serialize` use `COLUMNS` names; document that `#[model(column = "permissions_json", json)]` emits `"permissions_json"` with a decoded array. |
| Bun/Rust capability drift | Record the Rust-only feature in `dev/parity-comparison.md`; a Bun JSON-column follow-up can be planned separately if needed. |
