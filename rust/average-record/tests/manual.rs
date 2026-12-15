//! Mirrors the hand-written `Model` example in `rust/README.md` to ensure the documented
//! macro-free API compiles.

use average_record::{Error, Model, ModelHooks, Result, SqlValue};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, Row, Sqlite, SqliteConnection, sqlite::SqliteRow};
use std::str::FromStr;

pub struct User {
    pub id: i64,
    pub team_id: i64,
    pub name: String,
    pub locked: bool,
    pub created_at: String,
    pub updated_at: String,
    /// Not persisted.
    pub team_name: Option<String>,
}

impl Model for User {
    const TABLE_NAME: &'static str = "users";
    const PRIMARY_KEY: &'static str = "id";
    const COLUMNS: &'static [&'static str] = &[
        "id",
        "team_id",
        "name",
        "locked",
        "created_at",
        "updated_at",
    ];
    const REDACTED_COLUMNS: &'static [&'static str] = &[];

    fn from_row(row: &SqliteRow) -> Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            team_id: row.try_get("team_id")?,
            name: row.try_get("name")?,
            locked: row.try_get("locked")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            team_name: row.try_get("team_name").ok(),
        })
    }

    fn to_values(&self) -> Result<Vec<SqlValue>> {
        Ok(vec![
            self.id.into(),
            self.team_id.into(),
            self.name.clone().into(),
            self.locked.into(),
            self.created_at.clone().into(),
            self.updated_at.clone().into(),
        ])
    }

    fn primary_key_value(&self) -> i64 {
        self.id
    }

    fn set_primary_key(&mut self, id: i64) {
        self.id = id;
    }
}

impl ModelHooks for User {}

#[test]
fn manual_model_matches_the_documented_shape() {
    assert_eq!(User::COLUMNS.len(), 6);
    assert_eq!(User::query().to_sql().sql, "SELECT * FROM users");
    let user = User {
        id: 0,
        team_id: 1,
        name: "Alice".to_string(),
        locked: true,
        created_at: String::new(),
        updated_at: String::new(),
        team_name: None,
    };
    assert!(user.is_new());
    assert_eq!(user.primary_key_value(), 0);
    assert_eq!(user.to_values().unwrap().len(), User::COLUMNS.len());
    assert!(User::BELONGS_TO.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn manual_model_prefixed_decoding_requires_an_explicit_implementation() {
    let options = SqliteConnectOptions::from_str("sqlite::memory:").unwrap();
    let mut conn = SqliteConnection::connect_with(&options).await.unwrap();
    let row = sqlx::query::<Sqlite>("SELECT 1 AS role__id")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    match User::from_row_prefixed(&row, "role__") {
        Err(Error::Record(_)) => {}
        _ => panic!("expected Error::Record"),
    }
}
