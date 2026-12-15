# Plan: Bun parity for typed JSON columns (future)

## Date Created

2026-12-15

## Status

Not started — future reference only. Do **not** implement as part of the Rust JSON columns work
(`dev/plans/2026/12/15-json-columns.md`).

## Goal

Bring typed JSON columns to the Bun implementation of `average-record`, matching the Rust
contract where practical:

- A persisted field stores JSON text in SQLite while the model instance holds its normal JS/TS
  value (array, object, string, `null`, etc.).
- Optional/nullable fields map `null`/`undefined` to SQL `NULL`.
- Reads decode stored JSON; writes encode typed values as JSON text.
- `toJSON()` / change tracking expose decoded values; raw row APIs (`allRaw()`, `eachRaw()`)
  continue to expose SQLite storage values.
- Optionally support a model property name that differs from its column name (for example,
  command: column `permissions_json`, model property `permissions`).

Bun has no derive macro; the design must fit its runtime Valibot schema.

## Current Bun architecture

- `ApplicationRecord.schema` is a Valibot object schema. Its entry keys are used as **both** model
  property names and SQL column names.
- `fromRow()` only copies the row into a new instance; there is no per-column hydration hook.
- `find()` calls `fromRow()`, but `ApplicationRecordQuery.all()` / `each()` instantiate instances
  directly with `new this.model(row)`.
- `save()` validates via Valibot, then uses schema keys directly as columns and bound values.
- `toJSON()` returns the values held on the instance, keyed by schema key.
- `persisted()` returns the raw DB row; `changes()` compares `persisted()` against `toJSON()`;
  `_captureChanges()` compares a raw `before` snapshot against `toJSON()`.
- `redacted()` / `redact()` use schema keys directly.
- There is no column/property mapping layer and no typed error enum (it throws plain `Error` or
  `RecordInvalid`).

## Required capabilities

### 1. JSON column metadata

Use Valibot metadata, following the existing `redacted: true` convention:

```ts
class Role extends ApplicationRecord {
  static database = db;
  static tableName = "roles";
  static schema = v.object({
    id: v.optional(v.number()),
    name: v.string(),
    permissions: v.pipe(
      v.array(v.string()),
      v.metadata({ json: true, column: "permissions_json" }),
    ),
    metadata: v.optional(
      v.pipe(v.unknown(), v.metadata({ json: true })),
    ),
  });

  declare id: number;
  declare name: string;
  declare permissions: string[];
  declare metadata: unknown | null;
}
```

- Add a memoized per-model descriptor/helper (`static columns()` or similar), analogous to
  `redactedCache`.
- Detect metadata through `optional`/`nullable`/`pipe` wrappers recursively.
- Default `column` to the schema/property key when omitted.
- The Valibot field schema describes the **decoded/typed** value, not the stored JSON string.

### 2. Column-name mapping layer (needed for `permissions` ↔ `permissions_json`)

Bun currently assumes schema key === column everywhere. If property/column names may differ, add a
per-model descriptor:

```ts
interface ColumnConfig {
  property: string; // model property / validation path: "permissions"
  column: string;   // physical SQLite column: "permissions_json"
  json: boolean;
  redacted: boolean;
}
```

This mapping must be used consistently by every path that currently uses `Object.keys(schema)` or
`schema.entries` as SQL metadata:

- **Reads/hydration:** map raw row columns to model properties.
- **Writes:** bind model property values to physical columns; omit/map the primary key correctly.
- **Redaction:** apply to the right key namespace (property keys on instances/`toJSON`, column keys
  on raw rows/persisted rows).
- **Timestamps:** configured timestamp names are columns; resolve them to model properties.
- **Change tracking/diffing:** compare the same key namespace and normalized JSON values.
- **Validation:** Valibot continues to operate on model properties; decide whether validation error
  `column` paths report properties or physical columns.
- **Query builder:** keep raw SQL column APIs (`where`, `orderBy`, etc.) unless resolving model
  property names is explicitly desired.
- **Projection/join rows:** preserve extra selected columns not present in the schema, as the
  constructor currently does.

Add guardrails for duplicate column mappings, JSON on the primary-key column, and JSON on
configured timestamp columns. Bun has no schema equivalent of Rust's virtual fields, so there is no
virtual-field check.

### 3. Read hydration / decoding

Centralize row hydration so every read path behaves the same:

- Update `fromRow()` to map/decode schema columns from the raw row.
- Update `ApplicationRecordQuery.all()` and `each()` to call the shared hydration method instead of
  `new this.model(row)` directly (may require exposing the hydration helper).
- For a JSON column present in the row:
  - `null` / `undefined` → preserve as `null` / absent (optional semantics).
  - string → `JSON.parse(text)`.
  - other non-null value → throw a JSON codec error with table/column context.
- Skip JSON keys missing from partial `select(...)` results so projections continue to work.
- `allRaw()` / `eachRaw()` remain raw SQLite rows with JSON columns as text.

Malformed stored JSON should throw synchronously with a message naming the table and column.
Rust exposes `Error::Json`; Bun has no typed error enum. Decide between adding/exporting a small
`JsonError` class (parallel to `RecordInvalid`) or using plain `Error` consistently.

### 4. Write encoding

In `ApplicationRecord.save()`:

- Validate the typed values with Valibot as today.
- Keep the in-memory instance fields typed; encode only the values bound to SQLite.
- For each JSON column, bind `JSON.stringify(value)` as `TEXT`, except `null`/`undefined`, which
  bind SQL `NULL`.
- Preserve JSON value distinctions:
  - `null` on an optional/nullable field means SQL `NULL`.
  - A non-optional JSON field whose value is JSON `null` must store the text `"null"`.
  - A JSON field whose JS/TS type is `string` must store a quoted JSON string (via
    `JSON.stringify`), not raw text.
- Wrap `JSON.stringify` failures (for example circular objects or `BigInt`) in the JSON codec error
  with table/column context.
- Apply encoding to both INSERT and UPDATE paths after hooks, timestamps, and re-validation.

`BunSqliteDatabase` should not need changes; it already binds strings and `null`.

### 5. Output, raw values, and change tracking

- `toJSON()` automatically returns the typed values held by the instance once reads decode and
  writes keep fields typed. Redaction still applies.
- **Decision required — key names in `toJSON()` / `changes()` / `trackedChanges()`:**
  - **Model property names** (`permissions`) are natural TypeScript/API behavior and match existing
    model-facing keys when there is no mapping.
  - **Physical column names** (`permissions_json`) match Rust's `Model::to_json` and `Change.column`
    contract.
  - Pick one and apply it consistently, including redaction and tracked-change keys.
- **Decision required — raw vs decoded comparison:** `persisted()` returns raw DB rows (JSON text)
  while `toJSON()` returns typed values, so `changes()` and `_captureChanges()` would report every
  JSON column as changed unless normalized. Either:
  - decode raw `before` rows before comparing/diffing (tracked changes then hold typed values), or
  - encode the typed `after` snapshot to canonical JSON text before comparing (closer to Rust's
    raw `Change` values).
  - Whichever is chosen must handle redaction and key mapping consistently.
- Keep raw storage accessible through `allRaw()` / `eachRaw()` and (if kept raw) `persisted()`.

### 6. Error handling and validation

- Validation runs on decoded typed values through the Valibot schema.
- Invalid JSON shape in user input continues to produce `RecordInvalid` with the existing
  `ValidationError` codes/paths.
- Codec failures (malformed stored JSON, unserializable value on save, non-text storage) throw a
  JSON-specific error with table and column context.
- Runtime guardrails reject JSON metadata on primary-key and configured timestamp columns.

## Likely files to change

- `bun/src/ApplicationRecord.ts` — descriptor/metadata helpers, hydration/decoding, save encoding,
  redaction/timestamp/change mapping, error type, guards.
- `bun/src/ApplicationRecordQuery.ts` — use the shared hydration path for `all()` / `each()`.
- `bun/index.ts` — export any new error class/helper/type (if added).
- `bun/src/ApplicationRecord.test.ts` — JSON and mapping coverage.
- `bun/README.md` — document schema metadata, column mapping, typed values, raw vs decoded APIs,
  null/undefined semantics, and errors.
- `dev/parity-comparison.md` — move typed JSON columns/column mapping from "Only Rust supports" to
  parity (or note remaining differences).

## Out of scope

- Changes to the Rust implementation (`dev/plans/2026/12/15-json-columns.md`).
- Dedicated compile-time validation for JSON/PK/timestamp misuse (Valibot schemas are runtime in
  Bun).
- Automatic schema/migration generation; hosts still own DDL (`TEXT` for JSON, nullable `TEXT` for
  optional fields).
- Changing existing Bun query-builder APIs to translate property names into columns (unless decided
  separately).
- Implementing this plan now.

## Test plan

- Metadata detection: JSON columns in schema order, metadata through `optional`/`nullable`,
  `column` mapping, default column = property, duplicate/forbidden mappings rejected.
- Round-trip: save typed arrays/objects, `find` / `all` / `first` / `each` / query results return
  equal typed values; update and reload.
- Storage: raw rows show JSON as `TEXT`; optional `null` stores SQL `NULL`; non-optional JSON `null`
  stores text `"null"`; string JSON fields store quoted JSON.
- Partial selects/projections: missing JSON columns do not error; extra joined/projected columns are
  preserved.
- Output: `toJSON()` decoded values and redaction; raw `allRaw()`/`eachRaw()` text.
- Changes/tracked changes: unchanged JSON fields do not report false diffs; updates capture
  before/after consistently; key-naming decision is covered.
- Errors: malformed stored JSON, unserializable save value, non-text storage, PK/timestamp misuse.
- Existing Bun behavior remains green with no `json`/`column` metadata.

## Acceptance criteria (when implemented)

- [ ] Schema metadata marks JSON columns and optional column-name mapping.
- [ ] Every read path hydrates decoded values for JSON columns.
- [ ] Save encodes JSON values to JSON text / SQL `NULL` without mutating instance values.
- [ ] `toJSON()`/redaction, raw rows, `persisted()`, `changes()`, and `trackedChanges()` have a
      documented, consistent value/key contract.
- [ ] Codec failures and invalid PK/timestamp JSON metadata throw clear errors.
- [ ] Bun tests, `bun check`, and formatting pass; docs and parity comparison updated.
