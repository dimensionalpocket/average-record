use average_record::{Direction, Error, Model, ModelHooks, SqlValue, Timestamps};
use serde_json::json;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{AssertSqlSafe, Connection, Sqlite, SqliteConnection};
use std::str::FromStr;
use validator::Validate;

#[derive(Model, Validate, Debug, Clone, Default)]
#[model(table = "users")]
struct User {
    #[model(primary_key)]
    #[validate(skip)]
    id: i64,

    #[validate(length(min = 1, max = 200))]
    name: String,

    #[redacted]
    #[validate(skip)]
    password_digest: Option<String>,

    #[model(column = "locked")]
    #[validate(skip)]
    locked: bool,

    #[validate(skip)]
    created_at: String,

    #[validate(skip)]
    updated_at: String,

    /// Not persisted.
    #[model(virtual)]
    #[validate(skip)]
    post_count: Option<i64>,
}

impl ModelHooks for User {}

#[derive(Model, Debug, Clone, Default)]
#[model(table = "events", timestamps = "epoch_millis")]
struct Event {
    #[model(primary_key)]
    id: i64,
    name: String,
    created_ts: i64,
    updated_ts: i64,
}

impl ModelHooks for Event {}

#[derive(Model, Debug, Clone, Default)]
#[model(
    table = "audits",
    timestamps(
        created = "inserted_ms",
        updated = "modified_ms",
        format = "epoch_millis"
    )
)]
struct Audit {
    #[model(primary_key)]
    id: i64,
    action: String,
    inserted_ms: i64,
    modified_ms: i64,
}

impl ModelHooks for Audit {}

#[derive(Model, Debug, Clone, Default)]
#[model(table = "optional_ts", timestamps = "epoch_millis")]
struct OptionalTs {
    #[model(primary_key)]
    id: i64,
    created_ts: Option<i64>,
    updated_ts: Option<i64>,
}

impl ModelHooks for OptionalTs {}

#[derive(Model, Debug, Clone, Default)]
#[model(table = "untimed", timestamps = "none")]
struct Untimed {
    #[model(primary_key)]
    id: i64,
    created_at: String,
    updated_at: String,
}

impl ModelHooks for Untimed {}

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

#[derive(Debug, Clone, Default, PartialEq)]
struct FailingJson;

impl serde::Serialize for FailingJson {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        Err(serde::ser::Error::custom(
            "intentional serialization failure",
        ))
    }
}

impl<'de> serde::Deserialize<'de> for FailingJson {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let _ = <serde::de::IgnoredAny as serde::Deserialize>::deserialize(deserializer)?;
        Ok(Self)
    }
}

#[derive(Model, Debug, Clone, Default)]
#[model(table = "failing_json_models")]
struct FailingModel {
    #[model(primary_key)]
    id: i64,
    #[model(json)]
    bad: FailingJson,
}

impl ModelHooks for FailingModel {}

#[derive(Model, Debug, Clone, Default, PartialEq)]
#[model(table = "roles")]
struct Role {
    #[model(primary_key)]
    id: i64,
    name: String,
    #[model(column = "permissions_json", json)]
    permissions: Vec<String>,
}

impl ModelHooks for Role {}

#[derive(Model, Debug, Clone, Default, PartialEq)]
#[model(table = "teams")]
struct Team {
    #[model(primary_key)]
    uuid: i64,
    name: String,
}

impl ModelHooks for Team {}

#[derive(Model, Debug, Clone, Default, PartialEq)]
#[model(table = "members")]
struct Member {
    #[model(primary_key)]
    id: i64,
    role_id: Option<i64>,
    team_uuid: Option<i64>,
    name: String,
    #[model(belongs_to)]
    role: Option<Role>,
    #[model(belongs_to)]
    team: Option<Team>,
}

impl ModelHooks for Member {}

#[derive(Model, Debug, Clone, Default, PartialEq)]
#[model(table = "accounts")]
struct Account {
    #[model(primary_key)]
    id: i64,
    role_id: i64,
    name: String,
    #[model(belongs_to)]
    role: Option<Role>,
}

impl ModelHooks for Account {}

#[derive(Model, Debug, Clone, Default, PartialEq)]
#[model(table = "posts")]
struct Post {
    #[model(primary_key)]
    id: i64,
    author_id: i64,
    editor_id: i64,
    #[model(belongs_to)]
    author: Option<Member>,
    #[model(belongs_to)]
    editor: Option<Member>,
}

impl ModelHooks for Post {}

#[derive(Model, Debug, Clone, Default, PartialEq)]
#[model(table = "notes")]
struct Note {
    #[model(primary_key)]
    id: i64,
    writer_id: i64,
    body: String,
    #[model(belongs_to(foreign_key = "writer_id"))]
    author: Option<Member>,
}

impl ModelHooks for Note {}

#[derive(Model, Debug, Clone, Default)]
#[model(table = "broken")]
struct Broken {
    #[model(primary_key)]
    id: i64,
    name: String,
    #[model(belongs_to)]
    role: Option<Role>,
}

impl ModelHooks for Broken {}

async fn connection() -> SqliteConnection {
    let options = SqliteConnectOptions::from_str("sqlite::memory:").unwrap();
    let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, password_digest TEXT, locked INTEGER, created_at TEXT, updated_at TEXT);\
         CREATE TABLE events (id INTEGER PRIMARY KEY, name TEXT NOT NULL, created_ts INTEGER NOT NULL, updated_ts INTEGER NOT NULL);\
         CREATE TABLE audits (id INTEGER PRIMARY KEY, action TEXT NOT NULL, inserted_ms INTEGER NOT NULL, modified_ms INTEGER NOT NULL);\
         CREATE TABLE optional_ts (id INTEGER PRIMARY KEY, created_ts INTEGER, updated_ts INTEGER);\
         CREATE TABLE untimed (id INTEGER PRIMARY KEY, created_at TEXT, updated_at TEXT);\
         CREATE TABLE json_models (id INTEGER PRIMARY KEY, name TEXT NOT NULL, permissions_json TEXT NOT NULL, metadata TEXT, secret_metadata TEXT, created_at TEXT, updated_at TEXT);\
         CREATE TABLE failing_json_models (id INTEGER PRIMARY KEY, bad TEXT NOT NULL);\
         CREATE TABLE roles (id INTEGER PRIMARY KEY, name TEXT NOT NULL, permissions_json TEXT NOT NULL);\
         CREATE TABLE teams (uuid INTEGER PRIMARY KEY, name TEXT NOT NULL);\
         CREATE TABLE members (id INTEGER PRIMARY KEY, role_id INTEGER, team_uuid INTEGER, name TEXT NOT NULL);\
         CREATE TABLE accounts (id INTEGER PRIMARY KEY, role_id INTEGER NOT NULL, name TEXT NOT NULL);\
         CREATE TABLE posts (id INTEGER PRIMARY KEY, author_id INTEGER NOT NULL, editor_id INTEGER NOT NULL);\
         CREATE TABLE notes (id INTEGER PRIMARY KEY, writer_id INTEGER NOT NULL, body TEXT NOT NULL)"
            .to_string(),
    ))
    .execute(&mut conn)
    .await
    .unwrap();
    conn
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_metadata_excludes_virtual_fields() {
    assert_eq!(User::TABLE_NAME, "users");
    assert_eq!(
        User::COLUMNS,
        &[
            "id",
            "name",
            "password_digest",
            "locked",
            "created_at",
            "updated_at"
        ]
    );
    assert_eq!(User::REDACTED_COLUMNS, &["password_digest"]);
    assert!(User::JSON_COLUMNS.is_empty());
    assert_eq!(User::TIMESTAMPS, Timestamps::ISO8601);
}

#[test]
fn json_model_metadata_lists_json_columns_in_declaration_order() {
    assert_eq!(
        JsonModel::JSON_COLUMNS,
        &["permissions_json", "metadata", "secret_metadata"]
    );
    assert_eq!(
        JsonModel::COLUMNS,
        &[
            "id",
            "name",
            "permissions_json",
            "metadata",
            "secret_metadata",
            "created_at",
            "updated_at"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_crud_and_bool_mapping() {
    let mut conn = connection().await;
    let mut user = User {
        name: "Alice".to_string(),
        locked: true,
        post_count: Some(42),
        ..Default::default()
    };
    user.save(&mut conn).await.unwrap();
    assert_eq!(user.id, 1);
    assert!(!user.created_at.is_empty());

    let found = User::find(&mut conn, user.id).await.unwrap().unwrap();
    assert!(found.locked);
    assert_eq!(found.name, "Alice");
    assert_eq!(found.post_count, None);

    user.name = "Alice Smith".to_string();
    user.save(&mut conn).await.unwrap();

    let query = User::query()
        .where_eq("name", "Alice Smith")
        .unwrap()
        .all(&mut conn)
        .await
        .unwrap();
    assert_eq!(query.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_validation_and_redaction() {
    let mut conn = connection().await;

    let invalid = User {
        name: String::new(),
        ..Default::default()
    };
    let errors = invalid.validate(&mut conn).await.unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].column, "name");
    assert_eq!(errors[0].code, "length");
    // Interpolation values for the host's translation; the submitted value is never echoed back.
    assert_eq!(errors[0].params["min"], serde_json::json!(1));
    assert_eq!(errors[0].params["max"], serde_json::json!(200));
    assert!(!errors[0].params.contains_key("value"));

    let serialized = serde_json::to_value(&errors).unwrap();
    assert_eq!(serialized[0]["column"], serde_json::json!("name"));
    assert_eq!(serialized[0]["code"], serde_json::json!("length"));

    let mut user = User {
        name: "Alice".to_string(),
        password_digest: Some("hunter2".to_string()),
        ..Default::default()
    };
    assert!(user.validate(&mut conn).await.unwrap().is_empty());
    user.save(&mut conn).await.unwrap();

    let json = user.to_json(true).unwrap();
    assert_eq!(json["password_digest"], serde_json::json!("[redacted]"));
    assert!(json.get("post_count").is_none());

    let serialized = serde_json::to_value(&user).unwrap();
    assert_eq!(serialized["name"], serde_json::json!("Alice"));
    assert!(serialized.get("post_count").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_field_rules_abort_the_save() {
    let mut conn = connection().await;
    let mut invalid = User {
        name: String::new(),
        ..Default::default()
    };

    let error = invalid.save(&mut conn).await.unwrap_err();
    match error {
        Error::Validation(errors) => {
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].column, "name");
            assert_eq!(errors[0].code, "length");
        }
        other => panic!("expected Error::Validation, got {other:?}"),
    }
    assert_eq!(User::count(&mut conn).await.unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_change_tracking() {
    let mut conn = connection().await;
    let mut user = User {
        name: "Alice".to_string(),
        ..Default::default()
    };
    user.save_with_options(
        &mut conn,
        average_record::SaveOptions {
            track_changes: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();

    let changes = user.tracked_changes().unwrap();
    assert_eq!(
        changes.get("name").unwrap().after,
        Some(SqlValue::Text("Alice".to_string()))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn zero_primary_key_is_treated_as_new() {
    let mut conn = connection().await;
    let mut user = User {
        id: 0,
        name: "Zero".to_string(),
        ..Default::default()
    };
    assert!(user.is_new());
    assert!(user.persisted(&mut conn, false).await.unwrap().is_none());
    assert!(user.changes(&mut conn, false).await.unwrap().is_empty());

    user.save(&mut conn).await.unwrap();
    assert_eq!(user.id, 1);
    assert!(!user.is_new());
    assert_eq!(User::count(&mut conn).await.unwrap(), 1);
    assert!(User::find(&mut conn, 0).await.unwrap().is_none());

    // A second save updates the assigned row rather than inserting a duplicate.
    user.name = "Zero Updated".to_string();
    user.save(&mut conn).await.unwrap();
    assert_eq!(User::count(&mut conn).await.unwrap(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn destroy_rejects_an_unsaved_record() {
    let mut conn = connection().await;
    let mut user = User {
        name: "Unsaved".to_string(),
        ..Default::default()
    };
    let error = user.destroy(&mut conn).await.unwrap_err();
    assert!(matches!(error, average_record::Error::Record(_)));
    assert_eq!(User::count(&mut conn).await.unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn epoch_millisecond_timestamps_are_integers() {
    let mut conn = connection().await;
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let mut event = Event {
        name: "boot".to_string(),
        ..Default::default()
    };

    assert_eq!(Event::TIMESTAMPS, Timestamps::EPOCH_MILLIS);
    event.save(&mut conn).await.unwrap();

    assert_eq!(event.created_ts, event.updated_ts);
    assert!(event.created_ts >= before);
    assert!(event.created_ts <= before + 5_000);

    // Stored as INTEGER, not TEXT.
    let raw = Event::query().all_raw(&mut conn).await.unwrap();
    assert!(matches!(
        raw[0].get("created_ts"),
        Some(SqlValue::Integer(_))
    ));
    let found = Event::find(&mut conn, event.id).await.unwrap().unwrap();
    assert_eq!(found.created_ts, event.created_ts);
}

#[tokio::test(flavor = "multi_thread")]
async fn update_advances_only_the_updated_ts() {
    let mut conn = connection().await;
    let mut event = Event {
        name: "boot".to_string(),
        ..Default::default()
    };
    event.save(&mut conn).await.unwrap();
    let created = event.created_ts;

    event.name = "restart".to_string();
    event.updated_ts = 1;
    event.save(&mut conn).await.unwrap();

    assert_eq!(event.created_ts, created);
    assert!(event.updated_ts > 1);

    let found = Event::find(&mut conn, event.id).await.unwrap().unwrap();
    assert_eq!(found.created_ts, created);
    assert_eq!(found.updated_ts, event.updated_ts);
}

#[tokio::test(flavor = "multi_thread")]
async fn skip_updated_at_preserves_the_updated_ts() {
    let mut conn = connection().await;
    let mut event = Event {
        name: "boot".to_string(),
        ..Default::default()
    };
    event.save(&mut conn).await.unwrap();
    let created = event.created_ts;

    event.updated_ts = 1;
    event
        .save_with_options(
            &mut conn,
            average_record::SaveOptions {
                skip_updated_at: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(event.updated_ts, 1);
    assert_eq!(event.created_ts, created);
}

#[tokio::test(flavor = "multi_thread")]
async fn custom_timestamp_columns_are_used() {
    let mut conn = connection().await;
    let mut audit = Audit {
        action: "login".to_string(),
        ..Default::default()
    };
    audit.save(&mut conn).await.unwrap();

    assert_eq!(audit.inserted_ms, audit.modified_ms);
    assert!(audit.inserted_ms > 0);

    let raw = Audit::query().all_raw(&mut conn).await.unwrap();
    assert!(!raw[0].contains_key("created_at"));
    assert!(matches!(
        raw[0].get("inserted_ms"),
        Some(SqlValue::Integer(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn zero_created_ts_is_treated_as_unset() {
    let mut conn = connection().await;
    let mut event = Event {
        name: "boot".to_string(),
        created_ts: 0,
        ..Default::default()
    };
    event.save(&mut conn).await.unwrap();
    assert_ne!(event.created_ts, 0);
    assert_eq!(event.created_ts, event.updated_ts);
}

#[tokio::test(flavor = "multi_thread")]
async fn caller_supplied_created_ts_is_preserved() {
    let mut conn = connection().await;
    let fixed = 1_600_000_000_000;
    let mut event = Event {
        name: "boot".to_string(),
        created_ts: fixed,
        ..Default::default()
    };
    event.save(&mut conn).await.unwrap();
    assert_eq!(event.created_ts, fixed);
    assert!(event.updated_ts >= fixed);
}

#[tokio::test(flavor = "multi_thread")]
async fn optional_timestamp_columns_are_set() {
    let mut conn = connection().await;
    let mut model = OptionalTs::default();
    model.save(&mut conn).await.unwrap();

    assert!(model.created_ts.is_some());
    assert_eq!(model.created_ts, model.updated_ts);

    let found = OptionalTs::find(&mut conn, model.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.created_ts, model.created_ts);
}

#[tokio::test(flavor = "multi_thread")]
async fn timestamps_none_disables_stamping() {
    let mut conn = connection().await;
    let mut model = Untimed::default();
    assert_eq!(Untimed::TIMESTAMPS, Timestamps::NONE);
    model.save(&mut conn).await.unwrap();
    assert!(model.created_at.is_empty());
    assert!(model.updated_at.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn json_columns_round_trip_and_store_text() {
    let mut conn = connection().await;
    let mut model = JsonModel {
        name: "admin".to_string(),
        permissions: vec!["is_admin".to_string(), "can_manage_roles".to_string()],
        metadata: Some(json!({"enabled": true, "tags": ["a", "b"]})),
        secret_metadata: Some(json!({"token": "secret"})),
        ..Default::default()
    };
    model.save(&mut conn).await.unwrap();

    let raw = JsonModel::query().all_raw(&mut conn).await.unwrap();
    assert_eq!(raw.len(), 1);
    match raw[0].get("permissions_json") {
        Some(SqlValue::Text(text)) => {
            let parsed: serde_json::Value = serde_json::from_str(text).unwrap();
            assert_eq!(parsed, json!(["is_admin", "can_manage_roles"]));
        }
        other => panic!("expected TEXT permissions_json, got {other:?}"),
    }
    match raw[0].get("metadata") {
        Some(SqlValue::Text(text)) => {
            let parsed: serde_json::Value = serde_json::from_str(text).unwrap();
            assert_eq!(parsed, json!({"enabled": true, "tags": ["a", "b"]}));
        }
        other => panic!("expected TEXT metadata, got {other:?}"),
    }
    match raw[0].get("secret_metadata") {
        Some(SqlValue::Text(text)) => {
            let parsed: serde_json::Value = serde_json::from_str(text).unwrap();
            assert_eq!(parsed, json!({"token": "secret"}));
        }
        other => panic!("expected TEXT secret_metadata, got {other:?}"),
    }

    let found = JsonModel::find(&mut conn, model.id).await.unwrap().unwrap();
    assert_eq!(found, model);

    model.permissions.push("auditor".to_string());
    model.metadata = Some(json!({"enabled": false}));
    model.save(&mut conn).await.unwrap();

    let found = JsonModel::find(&mut conn, model.id).await.unwrap().unwrap();
    assert_eq!(found, model);
    assert_eq!(
        found.permissions,
        vec!["is_admin", "can_manage_roles", "auditor"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn json_columns_render_decoded_json_and_redact() {
    let mut conn = connection().await;
    let mut model = JsonModel {
        name: "admin".to_string(),
        permissions: vec!["is_admin".to_string(), "can_manage_roles".to_string()],
        metadata: Some(json!({"enabled": true, "tags": ["a", "b"]})),
        secret_metadata: Some(json!({"token": "secret"})),
        ..Default::default()
    };
    model.save(&mut conn).await.unwrap();

    let rendered = model.to_json(false).unwrap();
    assert_eq!(
        rendered["permissions_json"],
        json!(["is_admin", "can_manage_roles"])
    );
    assert_eq!(
        rendered["metadata"],
        json!({"enabled": true, "tags": ["a", "b"]})
    );
    assert_eq!(rendered["secret_metadata"], json!({"token": "secret"}));

    let serialized = serde_json::to_value(&model).unwrap();
    assert_eq!(serialized, rendered);

    let redacted = model.to_json(true).unwrap();
    assert_eq!(redacted["secret_metadata"], json!("[redacted]"));
    assert_eq!(
        redacted["permissions_json"],
        json!(["is_admin", "can_manage_roles"])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn json_optional_fields_map_none_to_null() {
    let mut conn = connection().await;
    let mut model = JsonModel {
        name: "none".to_string(),
        permissions: Vec::new(),
        metadata: None,
        secret_metadata: None,
        ..Default::default()
    };
    model.save(&mut conn).await.unwrap();

    let raw = JsonModel::query().all_raw(&mut conn).await.unwrap();
    assert_eq!(raw[0].get("metadata"), Some(&SqlValue::Null));
    assert_eq!(raw[0].get("secret_metadata"), Some(&SqlValue::Null));
    assert_eq!(
        raw[0].get("permissions_json"),
        Some(&SqlValue::Text("[]".to_string()))
    );

    let found = JsonModel::find(&mut conn, model.id).await.unwrap().unwrap();
    assert_eq!(found.metadata, None);
    assert_eq!(found.secret_metadata, None);
    assert!(found.permissions.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_stored_json_returns_json_error() {
    let mut conn = connection().await;
    sqlx::query::<Sqlite>(
        "INSERT INTO json_models (name, permissions_json) VALUES ('bad', 'not json')",
    )
    .execute(&mut conn)
    .await
    .unwrap();

    let error = JsonModel::find(&mut conn, 1).await.unwrap_err();
    match error {
        Error::Json(message) => {
            assert!(message.contains("permissions_json"));
            assert!(message.contains("json_models"));
        }
        other => panic!("expected Error::Json, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn json_encoding_failures_propagate() {
    let mut conn = connection().await;
    let mut model = FailingModel::default();

    assert!(matches!(model.to_values(), Err(Error::Json(_))));
    assert!(matches!(model.to_json(false), Err(Error::Json(_))));
    assert!(matches!(model.save(&mut conn).await, Err(Error::Json(_))));
    assert_eq!(FailingModel::count(&mut conn).await.unwrap(), 0);
}

#[test]
fn belongs_to_metadata_excludes_association_fields() {
    assert_eq!(Member::COLUMNS, &["id", "role_id", "team_uuid", "name"]);
    assert_eq!(Member::ROLE, "role");
    assert_eq!(Member::TEAM, "team");
    assert_eq!(Member::BELONGS_TO.len(), 2);

    let role = Member::BELONGS_TO[0];
    assert_eq!(role.name, "role");
    assert_eq!(role.target_table, Role::TABLE_NAME);
    assert_eq!(role.target_columns, Role::COLUMNS);
    assert_eq!(role.target_primary_key, Role::PRIMARY_KEY);
    assert_eq!(role.foreign_key, None);
    assert_eq!(role.prefix, "role__");
    assert_eq!(role.foreign_key(), "role_id");

    let team = Member::BELONGS_TO[1];
    assert_eq!(team.name, "team");
    assert_eq!(team.target_table, Team::TABLE_NAME);
    assert_eq!(team.target_primary_key, "uuid");
    assert_eq!(team.foreign_key(), "team_uuid");
    assert_eq!(Team::PRIMARY_KEY, "uuid");

    let note = Note::BELONGS_TO[0];
    assert_eq!(note.foreign_key, Some("writer_id"));
    assert_eq!(note.foreign_key(), "writer_id");
}

#[test]
fn includes_generate_prefixed_select_and_association_joins() {
    let query = Member::query()
        .includes("role")
        .unwrap()
        .includes("team")
        .unwrap()
        .to_sql();
    assert_eq!(
        query.sql,
        "SELECT members.*, role.id AS role__id, role.name AS role__name, \
         role.permissions_json AS role__permissions_json, \
         team.uuid AS team__uuid, team.name AS team__name \
         FROM members \
         LEFT JOIN roles AS role ON role.id = members.role_id \
         LEFT JOIN teams AS team ON team.uuid = members.team_uuid"
    );
    assert!(query.params.is_empty());

    let post = Post::query()
        .includes("author")
        .unwrap()
        .includes("editor")
        .unwrap()
        .to_sql();
    assert_eq!(
        post.sql,
        "SELECT posts.*, author.id AS author__id, author.role_id AS author__role_id, \
         author.team_uuid AS author__team_uuid, author.name AS author__name, \
         editor.id AS editor__id, editor.role_id AS editor__role_id, \
         editor.team_uuid AS editor__team_uuid, editor.name AS editor__name \
         FROM posts \
         LEFT JOIN members AS author ON author.id = posts.author_id \
         LEFT JOIN members AS editor ON editor.id = posts.editor_id"
    );

    let note = Note::query().includes("author").unwrap().to_sql();
    assert_eq!(
        note.sql,
        "SELECT notes.*, author.id AS author__id, author.role_id AS author__role_id, \
         author.team_uuid AS author__team_uuid, author.name AS author__name \
         FROM notes LEFT JOIN members AS author ON author.id = notes.writer_id"
    );

    let account = Account::query().includes("role").unwrap().to_sql();
    assert_eq!(
        account.sql,
        "SELECT accounts.*, role.id AS role__id, role.name AS role__name, \
         role.permissions_json AS role__permissions_json \
         FROM accounts LEFT JOIN roles AS role ON role.id = accounts.role_id"
    );
}

#[test]
fn includes_report_unknown_associations_and_missing_foreign_keys() {
    let error = Member::query().includes("missing").err().unwrap();
    assert!(matches!(error, Error::Record(_)));

    let error = Broken::query().includes("role").err().unwrap();
    match error {
        Error::Record(message) => {
            assert!(message.contains("role_id"));
            assert!(message.contains("broken"));
        }
        other => panic!("expected Error::Record, got {other:?}"),
    }
    let broken = Broken {
        id: 0,
        name: "unused".to_string(),
        role: None,
    };
    assert!(broken.role.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn includes_populate_belongs_to_fields_in_one_query() {
    let mut conn = connection().await;
    let mut admin = Role {
        name: "admin".to_string(),
        permissions: vec!["read".to_string()],
        ..Default::default()
    };
    admin.save(&mut conn).await.unwrap();
    let mut team = Team {
        name: "blue".to_string(),
        ..Default::default()
    };
    team.save(&mut conn).await.unwrap();

    let mut alice = Member {
        role_id: Some(admin.id),
        team_uuid: Some(team.uuid),
        name: "Alice".to_string(),
        ..Default::default()
    };
    alice.save(&mut conn).await.unwrap();
    let mut bob = Member {
        role_id: Some(admin.id),
        team_uuid: None,
        name: "Bob".to_string(),
        ..Default::default()
    };
    bob.save(&mut conn).await.unwrap();
    let mut dangling = Member {
        role_id: Some(9_999),
        team_uuid: None,
        name: "Dangling".to_string(),
        ..Default::default()
    };
    dangling.save(&mut conn).await.unwrap();
    let mut no_role = Member {
        role_id: None,
        team_uuid: None,
        name: "NoRole".to_string(),
        ..Default::default()
    };
    no_role.save(&mut conn).await.unwrap();

    let plain = Member::query()
        .order_by("id", Direction::Asc)
        .unwrap()
        .all(&mut conn)
        .await
        .unwrap();
    assert_eq!(plain.len(), 4);
    assert!(
        plain
            .iter()
            .all(|member| member.role.is_none() && member.team.is_none())
    );

    let members = Member::query()
        .includes("role")
        .unwrap()
        .includes("team")
        .unwrap()
        .order_by("id", Direction::Asc)
        .unwrap()
        .all(&mut conn)
        .await
        .unwrap();
    assert_eq!(members.len(), 4);
    assert_eq!(members[0].role.as_ref().unwrap(), &admin);
    assert_eq!(
        members[0].role.as_ref().unwrap().permissions,
        vec!["read".to_string()]
    );
    assert_eq!(members[0].team.as_ref().unwrap(), &team);
    assert_eq!(members[1].role.as_ref().unwrap(), &admin);
    assert!(members[1].team.is_none());
    assert!(members[2].role.is_none());
    assert!(members[3].role.is_none());

    let rendered = members[0].to_json(false).unwrap();
    assert!(rendered.get("role").is_none());
    assert!(rendered.get("team").is_none());

    let first = Member::query()
        .where_eq("name", "Alice")
        .unwrap()
        .includes("role")
        .unwrap()
        .first(&mut conn)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.role.as_ref().unwrap().name, "admin");

    let count = Member::query()
        .includes("role")
        .unwrap()
        .count(&mut conn)
        .await
        .unwrap();
    assert_eq!(count, 4);

    let raw = Member::query()
        .where_eq("name", "Alice")
        .unwrap()
        .includes("role")
        .unwrap()
        .all_raw(&mut conn)
        .await
        .unwrap();
    assert_eq!(raw[0].get("role__id"), Some(&SqlValue::Integer(admin.id)));
    assert_eq!(
        raw[0].get("role__name"),
        Some(&SqlValue::Text("admin".to_string()))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn includes_decode_multiple_associations_and_same_target_joins() {
    let mut conn = connection().await;
    let mut writer = Member {
        name: "Writer".to_string(),
        ..Default::default()
    };
    writer.save(&mut conn).await.unwrap();
    let mut editor = Member {
        name: "Editor".to_string(),
        ..Default::default()
    };
    editor.save(&mut conn).await.unwrap();

    let mut post = Post {
        author_id: writer.id,
        editor_id: editor.id,
        ..Default::default()
    };
    post.save(&mut conn).await.unwrap();
    let mut note = Note {
        writer_id: writer.id,
        body: "hello".to_string(),
        ..Default::default()
    };
    note.save(&mut conn).await.unwrap();
    let mut account = Account {
        role_id: 0,
        name: "Account".to_string(),
        ..Default::default()
    };
    account.save(&mut conn).await.unwrap();

    let posts = Post::query()
        .includes("author")
        .unwrap()
        .includes("editor")
        .unwrap()
        .all(&mut conn)
        .await
        .unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].author.as_ref().unwrap().name, "Writer");
    assert_eq!(posts[0].editor.as_ref().unwrap().name, "Editor");
    // Nested associations are not populated by belongs_to includes.
    assert!(posts[0].author.as_ref().unwrap().role.is_none());

    let notes = Note::query()
        .includes("author")
        .unwrap()
        .all(&mut conn)
        .await
        .unwrap();
    assert_eq!(notes[0].author.as_ref().unwrap().id, writer.id);

    let accounts = Account::query()
        .includes("role")
        .unwrap()
        .all(&mut conn)
        .await
        .unwrap();
    assert!(accounts[0].role.is_none());

    use futures_util::TryStreamExt;
    let streamed: Vec<Post> = Post::query()
        .includes("author")
        .unwrap()
        .fetch(&mut conn)
        .try_collect()
        .await
        .unwrap();
    assert_eq!(streamed[0].author.as_ref().unwrap().name, "Writer");
    assert!(streamed[0].editor.is_none());
}
