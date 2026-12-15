# Plan: named `belongs_to` associations with `Query::includes`

## Date Created

2026-12-15

## Status

Implemented.

Implementation notes:

- When includes are active, structured `where_*` conditions, fuzzy-search columns, and `order_by`
  columns are qualified with the main table (`members.name`) so joins that share column names such
  as `name` or `id` do not make the SQL ambiguous. Raw `where_raw`/`order_by_raw` fragments are left
  untouched, and `count()` ignores includes and renders its conditions unqualified as before.
- Association joins are appended after user-supplied raw joins; generated joins carry no bind
  parameters, so raw join params still precede where params.
- `AssociationName` accepts `&str`, `String`, and `&String` via `From`; the derive emits
  `User::ROLE`-style constants. The `AssociationName` wrapper uses `Cow<'static, str>` and owns
  non-static strings.
- The generated `from_row_prefixed` shares the persisted-field decoding expression with `from_row`,
  including JSON and optional-field handling; virtual/association fields are `None` on prefixed
  targets (nested includes remain out of scope).
- Tests cover metadata, SQL assembly (default select, explicit select, qualification, parameter
  ordering, deduplication, errors, count), nullable/non-null FKs, missing targets, shared targets,
  custom PK column names (`team_uuid`), explicit FK overrides, duplicated-target joins
  (`author`/`editor`), `first`/`fetch`/`all_raw`, and JSON decoding on an included target.

## Goal

Add `belongs_to` associations to the Rust crate with named association fields populated by
`Query::includes(...)`, without N+1 queries and without method-based association accessors.

```rust
#[derive(Model, Default)]
#[model(table = "users")]
struct User {
    #[model(primary_key)]
    id: i64,
    role_id: i64,
    name: String,

    #[model(belongs_to)]
    role: Option<Role>,
}

let users: Vec<User> = User::query()
    .where_eq("team_id", 1)?
    .includes("role")?
    .order_by("name", Direction::Asc)?
    .all(&mut conn)
    .await?;

for user in &users {
    if let Some(role) = &user.role {
        println!("{}: {}", user.name, role.name);
    }
}
```

`includes("role")` adds a `LEFT JOIN` for the association and prefixed select columns for the
target table. `user.role` is a normal struct field decoded by `User::from_row`; it is not a method,
and loading a list of users still executes exactly one SQL query.

Scope for this plan is `belongs_to` only. The later association phases, in order, are
`has_many`, `has_one`, and `has_and_belongs_to_many`. Their design is intentionally not detailed
here, but the metadata/query seams should not prevent them.

## Scope

### In scope

- `rust/average-record/src/model.rs`:
  - `BelongsTo` association metadata type.
  - `Model::BELONGS_TO: &'static [BelongsTo]` (default empty).
  - `Model::from_row_prefixed(&SqliteRow, prefix: &str) -> Result<Self>` (generated for derived
    models; default returns a clear unsupported error for hand-written models).
- `rust/average-record/src/query.rs`:
  - `AssociationName` (`Cow<'static, str>` wrapper with `From<&str>`, `From<String>`, and related
    ergonomic conversions).
  - `Query::includes(self, name: impl Into<AssociationName>) -> Result<Self>`.
  - Association join/select generation and default-`*` replacement.
  - Query internal storage for includes so `count()` ignores them and row terminals apply them.
- `rust/average-record-derive/src/lib.rs`:
  - Parse `#[model(belongs_to)]` on association fields, including optional
    `foreign_key = "..."`.
  - Validate association field shape and foreign-key rules (explicit FK overrides at compile time;
    default FK derived from the target primary-key name at query time).
  - Generate `BELONGS_TO` metadata.
  - Generate `from_row_prefixed`.
  - Generate association-field decoding in `from_row`.
  - Generate convenience associated constants such as `User::ROLE: &'static str = "role"`.
- `rust/average-record/src/lib.rs`:
  - Re-export `AssociationName`, `BelongsTo` (and any helper needed by generated code under
    `__private`).
- Tests:
  - SQL-assembly tests in `query.rs` (no database).
  - Derive/integration tests in `rust/average-record/tests/derive.rs` (in-memory SQLite).
  - Hand-written-model tests in `rust/average-record/tests/manual.rs` for the default
    `from_row_prefixed`/empty metadata behavior and, if a manual model is used as a target, its
    explicit implementation.
- Documentation:
  - `rust/README.md` — association section covering `belongs_to`, named associations,
    `includes`, field/`Option` semantics, generated SQL, and limitations.
  - `dev/average-record-rust.md` — capture the association approach and the phase order.
  - `dev/parity-comparison.md` — note Rust association support if/when relevant to parity.

### Out of scope for this phase

- `has_many`, `has_one`, and `has_and_belongs_to_many`. They will be designed and implemented
  later in that exact order.
- Nested includes (including an association on the included target). `Role::from_row_prefixed`
  leaves `Role`'s own association fields as `None`; prefixed column detection only looks at the
  immediate association prefixes selected by `includes`.
- Lazy loading. Accessing `user.role` when the association was not included returns `None`; it
  never queries.
- Association writes/creation through the parent, deletion cascades, polymorphic associations,
  `through` associations, scopes on associations, or association caching.
- Serializing included associations in `to_json`/serde. Association fields remain non-persisted and
  are excluded from `COLUMNS` and `to_json`, matching virtual fields.
- Bun parity. Associations are a Rust-side feature for now.
- Schema/migration generation. Hosts still define the FK columns and tables.

## Current state

- `Model` (`rust/average-record/src/model.rs`) has associated metadata (`TABLE_NAME`,
  `PRIMARY_KEY`, `COLUMNS`, `REDACTED_COLUMNS`, `JSON_COLUMNS`, `TIMESTAMPS`) and row/write methods.
  `from_row` is required; there is no prefixed-row mapping or association metadata.
- `Query<M>` (`rust/average-record/src/query.rs`) stores `select: Vec<String>` initialized to
  `["*"]`, raw `joins: Vec<String>`, conditions, parameters, order/limit/offset. `to_sql()` builds
  `SELECT <select> FROM <table> <joins> ...`. `count()` uses `build_count_sql()`, which ignores the
  select list and order/limit/offset but includes raw joins. Terminals `all`, `first`, `fetch`,
  `all_raw`, `fetch_raw` consume the same generated select.
- `Query::selected` fragments can be appended without `select_clear`; for example
  `Query::new().select("name")` currently produces `SELECT *, name FROM ...`. Existing tests assert
  this behavior and must keep passing when no includes are active.
- The derive macro (`rust/average-record-derive/src/lib.rs`) parses field attributes
  `primary_key`, `column = "..."`, `virtual`, `json`, `redacted`, and `validate`; it has no
  association concept. `#[model(json)]` demonstrates the pattern for generating field decoding
  helpers for derived models.
- Hand-written models implement `Model` directly; new trait items should have defaults so existing
  manual models keep compiling.

## Target contract (public API)

### Model declaration

Association fields are non-persisted fields named after the association:

```rust
#[derive(Model, Default)]
#[model(table = "users")]
struct User {
    #[model(primary_key)]
    id: i64,
    role_id: i64,          // or Option<i64> for a nullable FK
    name: String,

    #[model(belongs_to)]
    role: Option<Role>,
}
```

Rules:

- `#[model(belongs_to)]` marks a field `Option<Target>` as a `belongs_to` association. The field
  name is the association name. `Option<Role>` is required for now: `None` means either “not
  included”, “not loaded”, or “no matching target row”.
- The default foreign key is `{association_name}_{target_primary_key}`, where the suffix is the
  associated model's `Model::PRIMARY_KEY` column name, not a hard-coded `id`:
  - `Role::PRIMARY_KEY == "id"` → `role_id`;
  - `Role::PRIMARY_KEY == "uuid"` → `role_uuid`;
  - `Post::author` targeting `User::PRIMARY_KEY == "id"` → `author_id`.

  Override with `#[model(belongs_to(foreign_key = "custom_role_id"))]`.
- The FK field must be a persisted field of the parent and must match the crate's primary-key
  value type (`i64` or `Option<i64>` today). The association's prefixed primary-key presence check
  and decode use the target's `PRIMARY_KEY` column/type rather than assuming `id`. Supporting
  non-`i64` primary-key values (such as `TEXT` UUIDs) is outside this plan; the name plumbing here
  works for custom primary-key column names (for example `uuid: i64` with `PRIMARY_KEY == "uuid"`).
- The derive macro cannot evaluate another model's `PRIMARY_KEY` associated const during macro
  expansion, so the default FK column name is computed at runtime from the target metadata.
  `includes()` validates that the resulting FK is in the parent's `COLUMNS` and returns a clear
  `Error::Record` otherwise. An explicit `foreign_key = "..."` override can be validated at compile
  time.
- Association fields are excluded from `COLUMNS`, `to_values()`, `to_json()`/`Serialize`, writes,
  and validation of persisted columns. They default to `None` when constructing a new struct.
- Association names are explicit and not pluralized or otherwise inflected. Two associations to
  the same target use distinct names and fields:

  ```rust
  struct Post {
      author_id: i64,
      editor_id: i64,

      #[model(belongs_to)]
      author: Option<User>,

      #[model(belongs_to)]
      editor: Option<User>,
  }
  ```

- The derive rejects incompatible attributes on an association field (for example `column`,
  `json`, `primary_key`, or a duplicate `virtual`) with a clear compile error.

### Metadata

```rust
/// Static metadata for one named `belongs_to` association.
#[derive(Debug, Clone, Copy)]
pub struct BelongsTo {
    /// Association name, also used as the SQL table alias and prefix stem (`role`).
    pub name: &'static str,
    /// Target table (`Role::TABLE_NAME`).
    pub target_table: &'static str,
    /// Target persisted columns (`Role::COLUMNS`).
    pub target_columns: &'static [&'static str],
    /// Target primary-key column (`Role::PRIMARY_KEY`).
    pub target_primary_key: &'static str,
    /// Optional explicit foreign-key override on the parent model. When `None`, the FK column is
    /// computed as `{name}_{target_primary_key}` (for example `role_id` or `role_uuid`).
    pub foreign_key: Option<&'static str>,
    /// Result-column prefix (`role__`).
    pub prefix: &'static str,
}

impl BelongsTo {
    /// Resolves the FK column on the parent: the override when present, otherwise
    /// `{association_name}_{target_primary_key}`.
    pub fn foreign_key(&self) -> std::borrow::Cow<'static, str> {
        match self.foreign_key {
            Some(foreign_key) => std::borrow::Cow::Borrowed(foreign_key),
            None => std::borrow::Cow::Owned(format!("{}_{}", self.name, self.target_primary_key)),
        }
    }
}
```

`Model` gains:

```rust
pub trait Model: Sized + Send + 'static {
    const BELONGS_TO: &'static [BelongsTo] = &[];

    fn from_row_prefixed(row: &SqliteRow, prefix: &str) -> Result<Self> {
        let _ = (row, prefix);
        Err(Error::Record(format!(
            "{} does not support prefixed row decoding",
            Self::TABLE_NAME
        )))
    }
}
```

- The derive generates `BELONGS_TO` with one entry per `belongs_to` field, in declaration order.
- The derive generates `from_row_prefixed` for all derived models, whether or not they declare
  associations, so any derived model can be a `belongs_to` target.
- Hand-written models keep compiling via the default `BELONGS_TO = &[]` and the default
  `from_row_prefixed` error. A hand-written model used as an include target must implement
  `from_row_prefixed` explicitly.
- The derive also emits `impl User { pub const ROLE: &'static str = "role"; }` for each named
  association, so callers can use `includes(User::ROLE)` instead of a magic string. Constants are
  generated from the association field name (uppercased), with collisions left as ordinary Rust
  compile errors.

### `AssociationName` and `includes`

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssociationName(std::borrow::Cow<'static, str>);

impl From<&'static str> for AssociationName { /* ... */ }
impl From<String> for AssociationName { /* ... */ }
impl From<&str> for AssociationName { /* owned conversion for non-static &str */ }

impl<M: Model> Query<M> {
    /// Adds a named `belongs_to` association to the query projection and joins.
    ///
    /// Returns an error when the model has no association with that name.
    pub fn includes(self, name: impl Into<AssociationName>) -> Result<Self>;
}
```

Ergonomics and behavior:

- `includes("role")?`, `includes(String::from("role"))?`, and `includes(User::ROLE)?` all work
  through `impl Into<AssociationName>`.
- Lookup is an exact match against `M::BELONGS_TO`. An unknown name returns
  `Err(Error::Record("unknown association `...` for `...`"))`.
- Repeated `includes` calls with the same association name are idempotent (no duplicate join or
  select columns). Multiple different includes accumulate in call order.
- Includes are stored separately from raw user `joins` so `count()` can ignore association joins.
- `to_sql()` includes the generated joins and select list, keeping SQL assertions query-only.

## Generated SQL and decoding

### Default projection when the current select is `*`

If the current select state is exactly the untouched default `*`, `includes` replaces it with
`{main_table}.*` plus prefixed target columns:

```sql
SELECT
    users.*,
    role.id   AS role__id,
    role.name AS role__name
FROM users
LEFT JOIN roles AS role ON role.id = users.role_id
WHERE users.team_id = ?
ORDER BY users.name ASC
```

- The joined target table is aliased to the association name (`roles AS role`). This makes
  multiple associations to the same table (`users AS author`, `users AS editor`) unambiguous and
  gives each association a distinct prefix (`author__`, `editor__`).
- Only the main table is selected with `.*` / explicit user columns; the target table always
  contributes explicitly aliased `{prefix}{column}` columns. This avoids duplicate `id`,
  `created_at`, etc.
- User columns keep their original result names (`id`, `role_id`, `name`), so the existing
  `User::from_row` persisted-field decoding needs no changes.
- When the target uses a custom primary-key column, the join condition and aliased select use that
  column and the FK uses the same suffix. For example, with `Role::PRIMARY_KEY == "uuid"`:

  ```sql
  SELECT
      users.*,
      role.uuid AS role__uuid,
      role.name AS role__name
  FROM users
  LEFT JOIN roles AS role ON role.uuid = users.role_uuid
  ```
- Use `LEFT JOIN`, never `INNER JOIN`: including an association must not filter out parent rows
  with a null or missing target.
- Association joins have no bind parameters. Any raw user joins keep their existing parameter
  ordering (join params before where params).
- For the expected shared schema, the query executes as a single SQL statement; no second query or
  per-row lookup is issued.

### Explicit/custom select interaction

Track the exact default case rather than always expanding columns:

- If the select list is exactly `["*"]` (untouched default), replace it with
  `{main_table}.*` and append the prefixed association columns.
- If the user supplied an explicit select (`select_clear()` + `select(...)`, or `select(...)` on
  top of the default), preserve the user fragments and append the association columns needed for
  decoding. If a raw `*` fragment remains while includes are active, rewrite that fragment to
  `{main_table}.*` so the joined table’s unaliased columns are not selected.
- A custom select is still responsible for including whatever user columns `from_row` needs, as it
  is today.

### Decoding

For each `belongs_to` field, generated `from_row` code checks whether the association’s prefixed
primary-key column is present in the row:

- column absent → field is `None` (query did not include the association);
- column present but `NULL` → field is `None` (LEFT JOIN found no target row);
- column present and non-null → `Some(Target::from_row_prefixed(row, "role__")?)`.

`from_row_prefixed` generated for a model reads each persisted column from
`format!("{prefix}{column}")`, using the same decoding rules as `from_row` (including JSON
columns and primitive types). For this phase, association fields and virtual fields on the target
are initialized to `None`; nested includes are out of scope.

Generation should share the per-field row-decoding logic between `from_row` and
`from_row_prefixed` so JSON/timestamp/`Option` behavior cannot drift between the two paths.

## Implementation order

1. **Core types and trait hooks**
   - Add `BelongsTo` and `AssociationName` to the crate and export them.
   - Add `Model::BELONGS_TO` default and `Model::from_row_prefixed` default.
   - Add `Query::includes`, include metadata storage, SQL select/join generation, count/row
     terminal separation, and SQL-assembly tests.

2. **Derive support**
   - Parse `#[model(belongs_to)]` and `foreign_key = "..."`.
   - Validate `Option<Target>` field shape and conflicting attributes; validate explicit FK
     overrides against the parent schema at compile time.
   - Generate `BELONGS_TO`, `from_row_prefixed`, prefixed association decoding in `from_row`, and
     `User::ROLE`-style constants. Generate default FK resolution from
     `{name}_{Target::PRIMARY_KEY}` at runtime in `includes()`.
   - Ensure serialization/`COLUMNS`/`to_values` exclude association fields.

3. **Database behavior tests**
   - In-memory SQLite tables with nullable and non-nullable FKs; shared roles; missing target row;
     multiple users with the same role; self-referential association names (`author`/`editor`).
   - A target with a custom primary-key column name (for example `Role::PRIMARY_KEY == "uuid"`
     backed by an `INTEGER` column) verifying the default FK resolves to `role_uuid`, the join uses
     `role.uuid`, and decoding checks `role__uuid`. Also cover an explicit `foreign_key` override
     and an unknown default FK returning `Error::Record` from `includes()`.
   - Query-only SQL assertions for default select conversion, custom select, multiple includes,
     joins/params ordering, unknown association errors, duplicate includes, and `count()` ignoring
     association joins.
   - Verify `all`, `first`, `fetch` populate fields; plain queries leave them `None`.

4. **Documentation**
   - Add the Rust README association section with the example, query syntax, SQL shape, naming,
     `Option` semantics, and the "not nested yet / no lazy loading / no serialization" caveats.
   - Record the association design and future ordering (`has_many` → `has_one` →
     `has_and_belongs_to_many`) in `dev/average-record-rust.md`.
   - Update `dev/parity-comparison.md` if appropriate.

5. **Verification**
   - Run the repo's standard Rust verification commands:
     `cargo test --workspace --all-features`, `cargo fmt --all -- --check`,
     `cargo clippy --workspace --all-targets --all-features -- -D warnings`.
   - Run `bun check` only if any Bun files or shared docs checks require it; no Bun source changes
     are planned for this feature.

## Deferred design notes for later associations

The following are deliberately only seams for later phases, not implementation commitments:

- Named association metadata can gain variants/kinds for `has_many`, `has_one`, and
  `has_and_belongs_to_many` after `belongs_to` is complete.
- `Query::includes` stores association names separately from raw joins and owns select composition;
  later associations can reuse the same include pipeline and add target-side join/duplicate-row
  semantics.
- Prefixed row decoding and table aliasing are named per association, so later associations can use
  their own prefixes/aliases.
- `has_many` will need batch/preload or distinct-row handling to avoid parent row multiplication;
  that is intentionally not decided in this plan.
- `has_one` and `has_and_belongs_to_many` follow in that order after `has_many`.
