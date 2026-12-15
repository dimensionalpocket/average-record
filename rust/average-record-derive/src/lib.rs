#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Type, parse_macro_input};

/// Derives `average_record::Model` (and `serde::Serialize`) for a struct.
///
/// Struct attributes:
/// - `#[model(table = "users")]` — required table name.
/// - `#[model(timestamps = "iso8601" | "epoch_millis" | "none")]` — where and how timestamps are
///   written. `iso8601` (the default) uses `created_at`/`updated_at` as `String`; `epoch_millis`
///   uses `created_ts`/`updated_ts` as `i64`; `none` disables them.
/// - `#[model(timestamps(created = "...", updated = "...", format = "..."))]` — custom column names.
///   An omitted `created`/`updated` disables that column; `format` defaults to `iso8601`.
///
/// Field attributes:
/// - `#[model(primary_key)]` — marks the primary key (defaults to a field named `id`). Must be a
///   plain `i64`; `0` means "new record".
/// - `#[model(column = "locked")]` — maps a Rust field to a differently named column.
/// - `#[model(virtual)]` — non-persisted projection field.
/// - `#[model(json)]` — persist the field as JSON text using `serde_json`; combine with
///   `column = "..."` when the field and column names differ.
/// - `#[model(belongs_to)]` — non-persisted `Option<Target>` association field populated by
///   `Query::includes`; combine with `foreign_key = "..."` inside `belongs_to(...)` when the FK
///   column does not follow `{association_name}_{Target::PRIMARY_KEY}`.
/// - `#[redacted]` — redacted in `to_json`, `persisted`, and `changes`.
#[proc_macro_derive(Model, attributes(model, redacted))]
pub fn derive_model(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(input) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.to_compile_error().into(),
    }
}

struct FieldInfo {
    ident: syn::Ident,
    ty: Type,
    column: String,
    is_virtual: bool,
    is_primary: bool,
    is_json: bool,
    is_redacted: bool,
    is_belongs_to: bool,
    association_name: Option<String>,
    belongs_to_target: Option<Type>,
    belongs_to_foreign_key: Option<String>,
}

#[derive(Default)]
struct FieldOptions {
    column: Option<String>,
    is_virtual: bool,
    is_primary: bool,
    is_json: bool,
    is_belongs_to: bool,
    foreign_key: Option<String>,
}

fn expand(input: DeriveInput) -> syn::Result<TokenStream2> {
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let StructOptions { table, timestamps } = struct_options(&input)?;

    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            name,
            "#[derive(Model)] can only be used on structs",
        ));
    };
    let Fields::Named(named) = &data.fields else {
        return Err(syn::Error::new_spanned(
            name,
            "#[derive(Model)] requires named fields",
        ));
    };

    let mut fields = Vec::new();
    for field in &named.named {
        let ident = field.ident.clone().expect("named field");
        let options = field_options(field)?;
        if options.is_belongs_to {
            if options.is_virtual {
                return Err(syn::Error::new_spanned(
                    &ident,
                    "#[derive(Model)] belongs_to fields are already non-persisted; do not also mark them virtual",
                ));
            }
            if options.is_primary {
                return Err(syn::Error::new_spanned(
                    &ident,
                    "#[derive(Model)] belongs_to fields cannot be primary keys",
                ));
            }
            if options.is_json {
                return Err(syn::Error::new_spanned(
                    &ident,
                    "#[derive(Model)] belongs_to fields cannot be JSON columns",
                ));
            }
            if options.column.is_some() {
                return Err(syn::Error::new_spanned(
                    &ident,
                    "#[derive(Model)] belongs_to fields cannot use `column = \"...\"`",
                ));
            }
        } else if options.foreign_key.is_some() {
            return Err(syn::Error::new_spanned(
                &ident,
                "#[derive(Model)] `foreign_key` is only valid inside `#[model(belongs_to(...))]`",
            ));
        }
        let belongs_to_target = if options.is_belongs_to {
            Some(option_inner_type(&field.ty).cloned().ok_or_else(|| {
                syn::Error::new_spanned(
                    &field.ty,
                    format!(
                        "#[derive(Model)] belongs_to field `{ident}` must have type `Option<Target>`"
                    ),
                )
            })?)
        } else {
            None
        };
        let association_name = options
            .is_belongs_to
            .then(|| ident.to_string().trim_start_matches("r#").to_string());
        let column = options.column.unwrap_or_else(|| ident.to_string());
        fields.push(FieldInfo {
            ident,
            ty: field.ty.clone(),
            column,
            is_virtual: options.is_virtual,
            is_primary: options.is_primary,
            is_json: options.is_json,
            is_redacted: field
                .attrs
                .iter()
                .any(|attr| attr.path().is_ident("redacted")),
            is_belongs_to: options.is_belongs_to,
            association_name,
            belongs_to_target,
            belongs_to_foreign_key: options.foreign_key,
        });
    }

    let primary = fields
        .iter()
        .find(|field| field.is_primary)
        .or_else(|| {
            fields
                .iter()
                .find(|field| !field.is_virtual && !field.is_belongs_to && field.column == "id")
        })
        .ok_or_else(|| {
            syn::Error::new_spanned(
                name,
                "#[derive(Model)] requires a primary-key field (mark one with #[model(primary_key)] or name it `id`)",
            )
        })?;
    let primary_ident = &primary.ident;
    let primary_column = primary.column.clone();

    if !is_i64(&primary.ty) {
        return Err(syn::Error::new_spanned(
            &primary.ident,
            "#[derive(Model)] primary key must be a plain `i64` (`0` means new); `Option<i64>` is no longer supported",
        ));
    }

    let persisted: Vec<&FieldInfo> = fields
        .iter()
        .filter(|field| !field.is_virtual && !field.is_belongs_to)
        .collect();
    let columns: Vec<&str> = persisted
        .iter()
        .map(|field| field.column.as_str())
        .collect();
    let redacted: Vec<&str> = persisted
        .iter()
        .filter(|field| field.is_redacted)
        .map(|field| field.column.as_str())
        .collect();
    let json_columns: Vec<&str> = persisted
        .iter()
        .filter(|field| field.is_json)
        .map(|field| field.column.as_str())
        .collect();

    validate_timestamps(name, &persisted, &timestamps)?;
    let timestamp_columns = [timestamps.created.as_deref(), timestamps.updated.as_deref()];
    validate_json_fields(&fields, primary, &timestamp_columns)?;
    validate_belongs_to_fields(&fields, &persisted)?;
    let created_column = option_str(&timestamps.created);
    let updated_column = option_str(&timestamps.updated);
    let timestamp_format = match timestamps.format {
        TimestampFormat::Iso8601 => quote!(Iso8601),
        TimestampFormat::EpochMillis => quote!(EpochMillis),
    };

    let from_row_fields = fields.iter().map(|field| {
        let ident = &field.ident;
        let column = &field.column;
        if field.is_belongs_to {
            let decode = belongs_to_decode_expr(field);
            quote! {
                #ident: #decode
            }
        } else if field.is_virtual {
            let ty = &field.ty;
            quote! {
                #ident: row.try_get::<#ty, _>(#column).ok().flatten()
            }
        } else {
            let value = persisted_field_value(field, &table, &quote!(#column));
            quote! {
                #ident: #value
            }
        }
    });

    let from_row_prefixed_fields = fields.iter().map(|field| {
        let ident = &field.ident;
        if field.is_belongs_to || field.is_virtual {
            quote! {
                #ident: ::std::option::Option::None
            }
        } else {
            let column = &field.column;
            let value = persisted_field_value(field, &table, &quote!(__column.as_str()));
            quote! {
                #ident: {
                    let __column = ::std::format!("{}{}", prefix, #column);
                    #value
                }
            }
        }
    });

    let belongs_to_entries = fields
        .iter()
        .filter(|field| field.is_belongs_to)
        .map(|field| {
            let name = field
                .association_name
                .as_deref()
                .expect("belongs_to association has a name");
            let prefix = format!("{name}__");
            let target = field
                .belongs_to_target
                .as_ref()
                .expect("belongs_to association has a target type");
            let foreign_key = match &field.belongs_to_foreign_key {
                Some(foreign_key) => quote!(::std::option::Option::Some(#foreign_key)),
                None => quote!(::std::option::Option::None),
            };
            quote! {
                average_record::BelongsTo {
                    name: #name,
                    target_table: <#target as average_record::Model>::TABLE_NAME,
                    target_columns: <#target as average_record::Model>::COLUMNS,
                    target_primary_key: <#target as average_record::Model>::PRIMARY_KEY,
                    foreign_key: #foreign_key,
                    prefix: #prefix,
                }
            }
        });

    let association_consts = fields
        .iter()
        .filter(|field| field.is_belongs_to)
        .map(|field| {
            let name = field
                .association_name
                .as_deref()
                .expect("belongs_to association has a name");
            let const_ident = syn::Ident::new(&name.to_ascii_uppercase(), field.ident.span());
            quote! {
                /// Association name for use with `Query::includes`.
                pub const #const_ident: &'static str = #name;
            }
        });

    let to_values = persisted.iter().map(|field| {
        let ident = &field.ident;
        let column = &field.column;
        if field.is_json {
            if option_inner_type(&field.ty).is_some() {
                quote! {
                    match &self.#ident {
                        ::std::option::Option::Some(value) => {
                            average_record::__private::json_to_sql(value, #table, #column)?
                        }
                        ::std::option::Option::None => average_record::SqlValue::Null,
                    }
                }
            } else {
                quote! {
                    average_record::__private::json_to_sql(&self.#ident, #table, #column)?
                }
            }
        } else {
            quote! { self.#ident.clone().into() }
        }
    });

    let set_column_arms = persisted
        .iter()
        .filter(|field| !field.is_json)
        .filter_map(|field| {
            let ident = &field.ident;
            let column = &field.column;
            if is_string_type(&field.ty) {
                Some(quote! {
                    #column => {
                        if let Some(text) = value.as_str() {
                            self.#ident = text.to_string();
                        }
                    }
                })
            } else if is_option_string(&field.ty) {
                Some(quote! {
                    #column => {
                        self.#ident = value.as_str().map(str::to_string);
                    }
                })
            } else if timestamp_columns.contains(&Some(column.as_str())) {
                // Integer timestamp columns. Scoped to the configured timestamp columns so other
                // numeric columns do not become settable through `set_column`.
                if is_i64(&field.ty) {
                    Some(quote! {
                        #column => {
                            if let Some(value) = value.as_i64() {
                                self.#ident = value;
                            }
                        }
                    })
                } else if is_option_i64(&field.ty) {
                    Some(quote! {
                        #column => {
                            self.#ident = value.as_i64();
                        }
                    })
                } else {
                    None
                }
            } else {
                None
            }
        });

    let has_validate = derives_validate(&input) || has_validate_attributes(&input);
    let validate_fields = if has_validate {
        quote! {
            fn validate_fields(&self) -> ::std::vec::Vec<average_record::ValidationError> {
                match <Self as average_record::__private::validator::Validate>::validate(self) {
                    ::std::result::Result::Ok(()) => ::std::vec::Vec::new(),
                    ::std::result::Result::Err(report) => {
                        average_record::__private::validation_errors(&report)
                    }
                }
            }
        }
    } else {
        TokenStream2::new()
    };

    let expanded = quote! {
        impl #impl_generics average_record::Model for #name #ty_generics #where_clause {
            const TABLE_NAME: &'static str = #table;
            const PRIMARY_KEY: &'static str = #primary_column;
            const COLUMNS: &'static [&'static str] = &[#(#columns),*];
            const REDACTED_COLUMNS: &'static [&'static str] = &[#(#redacted),*];
            const JSON_COLUMNS: &'static [&'static str] = &[#(#json_columns),*];
            const TIMESTAMPS: average_record::Timestamps = average_record::Timestamps {
                created: #created_column,
                updated: #updated_column,
                format: average_record::TimestampFormat::#timestamp_format,
            };
            const BELONGS_TO: &'static [average_record::BelongsTo] = &[#(#belongs_to_entries),*];

            fn from_row(row: &average_record::__private::sqlx::sqlite::SqliteRow) -> average_record::Result<Self> {
                use average_record::__private::sqlx::Row as _;
                ::std::result::Result::Ok(Self {
                    #(#from_row_fields),*
                })
            }

            fn from_row_prefixed(
                row: &average_record::__private::sqlx::sqlite::SqliteRow,
                prefix: &str,
            ) -> average_record::Result<Self> {
                use average_record::__private::sqlx::Row as _;
                ::std::result::Result::Ok(Self {
                    #(#from_row_prefixed_fields),*
                })
            }

            fn to_values(&self) -> average_record::Result<::std::vec::Vec<average_record::SqlValue>> {
                ::std::result::Result::Ok(vec![#(#to_values),*])
            }

            fn primary_key_value(&self) -> i64 {
                self.#primary_ident
            }

            fn set_primary_key(&mut self, id: i64) {
                self.#primary_ident = id;
            }

            fn set_column(&mut self, column: &str, value: average_record::SqlValue) {
                match column {
                    #(#set_column_arms),*
                    _ => {}
                }
            }

            #validate_fields
        }

        impl #impl_generics #name #ty_generics #where_clause {
            #(#association_consts)*

            /// Validates the record against its declarative field rules and
            /// [`ModelHooks::validate_custom`](average_record::ModelHooks::validate_custom).
            ///
            /// Generated by `#[derive(Model)]` so that `.validate(conn)` resolves unambiguously
            /// even when `validator::Validate` is also in scope.
            pub async fn validate(
                &self,
                conn: &mut average_record::__private::sqlx::SqliteConnection,
            ) -> average_record::Result<::std::vec::Vec<average_record::ValidationError>> {
                <Self as average_record::ModelHooks>::validate(self, conn).await
            }
        }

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
    };

    Ok(expanded)
}

/// Struct-level options parsed from `#[model(...)]`.
struct StructOptions {
    table: String,
    timestamps: TimestampSpec,
}

/// Timestamp columns and representation, as configured by `#[model(timestamps = ...)]`.
struct TimestampSpec {
    created: Option<String>,
    updated: Option<String>,
    format: TimestampFormat,
    /// Whether configured columns must exist in `COLUMNS` and match the format.
    ///
    /// Off for the implicit default and the `none` preset (every model has that default, including
    /// models with no timestamp columns at all). On for anything the model author opted into.
    strict: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimestampFormat {
    Iso8601,
    EpochMillis,
}

impl TimestampSpec {
    /// The default column pair for a format.
    fn for_format(format: TimestampFormat) -> Self {
        match format {
            TimestampFormat::Iso8601 => Self {
                created: Some("created_at".to_string()),
                updated: Some("updated_at".to_string()),
                format,
                strict: true,
            },
            TimestampFormat::EpochMillis => Self {
                created: Some("created_ts".to_string()),
                updated: Some("updated_ts".to_string()),
                format,
                strict: true,
            },
        }
    }
}

impl Default for TimestampSpec {
    /// The implicit default for every derived model: ISO-8601 columns when they exist.
    fn default() -> Self {
        Self {
            created: Some("created_at".to_string()),
            updated: Some("updated_at".to_string()),
            format: TimestampFormat::Iso8601,
            strict: false,
        }
    }
}

fn struct_options(input: &DeriveInput) -> syn::Result<StructOptions> {
    for attr in &input.attrs {
        if !attr.path().is_ident("model") {
            continue;
        }
        let mut table = None;
        let mut timestamps = TimestampSpec::default();
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("table") {
                let value: syn::LitStr = meta.value()?.parse()?;
                table = Some(value.value());
                Ok(())
            } else if meta.path.is_ident("timestamps") {
                timestamps = parse_timestamps(&meta)?;
                Ok(())
            } else {
                Err(meta.error(
                    "unknown #[model(...)] option on the struct; expected `table` or `timestamps`",
                ))
            }
        })?;
        if let Some(table) = table {
            return Ok(StructOptions { table, timestamps });
        }
    }
    Err(syn::Error::new_spanned(
        &input.ident,
        "#[derive(Model)] requires #[model(table = \"...\")]",
    ))
}

fn parse_timestamps(meta: &syn::meta::ParseNestedMeta) -> syn::Result<TimestampSpec> {
    if !meta.input.peek(syn::token::Paren) {
        let preset: syn::LitStr = meta.value()?.parse()?;
        return match preset.value().as_str() {
            "iso8601" => Ok(TimestampSpec::default()),
            "epoch_millis" => Ok(TimestampSpec::for_format(TimestampFormat::EpochMillis)),
            "none" => Ok(TimestampSpec {
                created: None,
                updated: None,
                format: TimestampFormat::Iso8601,
                strict: false,
            }),
            other => Err(syn::Error::new_spanned(
                &preset,
                format!(
                    "unknown timestamps preset `{other}`; expected `iso8601`, `epoch_millis`, or `none`"
                ),
            )),
        };
    }

    // `timestamps(created = "...", updated = "...", format = "...")`.
    let mut created = None;
    let mut updated = None;
    let mut format = TimestampFormat::Iso8601;
    meta.parse_nested_meta(|inner| {
        if inner.path.is_ident("created") {
            created = Some(inner.value()?.parse::<syn::LitStr>()?.value());
        } else if inner.path.is_ident("updated") {
            updated = Some(inner.value()?.parse::<syn::LitStr>()?.value());
        } else if inner.path.is_ident("format") {
            let value: syn::LitStr = inner.value()?.parse()?;
            format = match value.value().as_str() {
                "iso8601" => TimestampFormat::Iso8601,
                "epoch_millis" => TimestampFormat::EpochMillis,
                other => {
                    return Err(inner.error(format!(
                        "unknown timestamp format `{other}`; expected `iso8601` or `epoch_millis`"
                    )));
                }
            };
        } else {
            return Err(inner
                .error("unknown `timestamps` option; expected `created`, `updated`, or `format`"));
        }
        Ok(())
    })?;

    // A bare `timestamps(format = "...")` would otherwise disable both columns; fall back to the
    // format's preset names. Once either column is named, an omitted one means "disabled".
    if created.is_none() && updated.is_none() {
        return Ok(TimestampSpec::for_format(format));
    }
    Ok(TimestampSpec {
        created,
        updated,
        format,
        strict: true,
    })
}

fn validate_timestamps(
    name: &syn::Ident,
    persisted: &[&FieldInfo],
    spec: &TimestampSpec,
) -> syn::Result<()> {
    if !spec.strict {
        return Ok(());
    }
    if let (Some(created), Some(updated)) = (&spec.created, &spec.updated)
        && created == updated
    {
        return Err(syn::Error::new_spanned(
            name,
            format!(
                "#[derive(Model)] timestamps: `created` and `updated` both point at `{created}`; use two distinct columns"
            ),
        ));
    }

    for column in [spec.created.as_deref(), spec.updated.as_deref()]
        .into_iter()
        .flatten()
    {
        let Some(field) = persisted.iter().find(|field| field.column == column) else {
            return Err(syn::Error::new_spanned(
                name,
                format!(
                    "#[derive(Model)] timestamps: `{column}` is not a persisted column of `{name}`"
                ),
            ));
        };
        let matches = match spec.format {
            TimestampFormat::Iso8601 => is_string_type(&field.ty) || is_option_string(&field.ty),
            TimestampFormat::EpochMillis => is_i64(&field.ty) || is_option_i64(&field.ty),
        };
        if !matches {
            let (kind, expected) = match spec.format {
                TimestampFormat::Iso8601 => ("ISO-8601", "`String` or `Option<String>`"),
                TimestampFormat::EpochMillis => ("epoch-millisecond", "`i64` or `Option<i64>`"),
            };
            return Err(syn::Error::new_spanned(
                &field.ident,
                format!(
                    "#[derive(Model)] timestamps: `{column}` is an {kind} timestamp, so it must be {expected}"
                ),
            ));
        }
    }
    Ok(())
}

/// Builds an `Option<&'static str>` expression for a column name.
fn option_str(value: &Option<String>) -> TokenStream2 {
    match value {
        Some(value) => quote!(::std::option::Option::Some(#value)),
        None => quote!(::std::option::Option::None),
    }
}

fn field_options(field: &syn::Field) -> syn::Result<FieldOptions> {
    let mut options = FieldOptions::default();
    for attr in &field.attrs {
        if !attr.path().is_ident("model") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("column") {
                let value: syn::LitStr = meta.value()?.parse()?;
                options.column = Some(value.value());
            } else if meta.path.is_ident("virtual") {
                options.is_virtual = true;
            } else if meta.path.is_ident("primary_key") {
                options.is_primary = true;
            } else if meta.path.is_ident("json") {
                options.is_json = true;
            } else if meta.path.is_ident("belongs_to") {
                options.is_belongs_to = true;
                if meta.input.peek(syn::token::Paren) {
                    meta.parse_nested_meta(|inner| {
                        if inner.path.is_ident("foreign_key") {
                            let value: syn::LitStr = inner.value()?.parse()?;
                            options.foreign_key = Some(value.value());
                            Ok(())
                        } else {
                            Err(inner.error(
                                "unknown `belongs_to` option; expected `foreign_key = \"...\"`",
                            ))
                        }
                    })?;
                }
            } else if meta.path.is_ident("foreign_key") {
                return Err(meta.error(
                    "`foreign_key` must be nested inside `#[model(belongs_to(foreign_key = \"...\"))]`",
                ));
            }
            Ok(())
        })?;
    }
    Ok(options)
}

fn persisted_field_value(field: &FieldInfo, table: &str, column: &TokenStream2) -> TokenStream2 {
    let ty = &field.ty;
    if field.is_json {
        if let Some(inner) = option_inner_type(ty) {
            quote! {
                match row.try_get::<::std::option::Option<::std::string::String>, _>(#column)? {
                    ::std::option::Option::Some(raw) => ::std::option::Option::Some(
                        average_record::__private::json_from_sql::<#inner>(&raw, #table, #column)?
                    ),
                    ::std::option::Option::None => ::std::option::Option::None,
                }
            }
        } else {
            quote! {
                {
                    let raw: ::std::string::String = row.try_get(#column)?;
                    average_record::__private::json_from_sql::<#ty>(&raw, #table, #column)?
                }
            }
        }
    } else {
        quote! {
            row.try_get(#column)?
        }
    }
}

fn belongs_to_decode_expr(field: &FieldInfo) -> TokenStream2 {
    let target = field
        .belongs_to_target
        .as_ref()
        .expect("belongs_to association has a target type");
    let prefix = format!(
        "{}__",
        field
            .association_name
            .as_deref()
            .expect("belongs_to association has a name")
    );
    let prefix = prefix.as_str();
    quote! {
        {
            let __prefix = #prefix;
            let __pk_column = ::std::format!(
                "{}{}",
                __prefix,
                <#target as average_record::Model>::PRIMARY_KEY
            );
            if average_record::__private::row_has_column(row, &__pk_column) {
                let __pk: ::std::option::Option<i64> = row
                    .try_get::<::std::option::Option<i64>, _>(__pk_column.as_str())?;
                if __pk.is_some() {
                    ::std::option::Option::Some(
                        <#target as average_record::Model>::from_row_prefixed(row, __prefix)?
                    )
                } else {
                    ::std::option::Option::None
                }
            } else {
                ::std::option::Option::None
            }
        }
    }
}

fn validate_belongs_to_fields(fields: &[FieldInfo], persisted: &[&FieldInfo]) -> syn::Result<()> {
    for field in fields.iter().filter(|field| field.is_belongs_to) {
        let Some(foreign_key) = &field.belongs_to_foreign_key else {
            continue;
        };
        let Some(fk_field) = persisted
            .iter()
            .find(|candidate| candidate.column == *foreign_key)
        else {
            return Err(syn::Error::new_spanned(
                &field.ident,
                format!(
                    "#[derive(Model)] belongs_to: foreign-key column `{foreign_key}` is not a persisted column of this model"
                ),
            ));
        };
        if !(is_i64(&fk_field.ty) || is_option_i64(&fk_field.ty)) {
            return Err(syn::Error::new_spanned(
                &fk_field.ident,
                format!(
                    "#[derive(Model)] belongs_to: foreign-key column `{foreign_key}` must be `i64` or `Option<i64>`"
                ),
            ));
        }
    }
    Ok(())
}

fn validate_json_fields(
    fields: &[FieldInfo],
    primary: &FieldInfo,
    timestamp_columns: &[Option<&str>],
) -> syn::Result<()> {
    for field in fields.iter().filter(|field| field.is_json) {
        if field.is_virtual {
            return Err(syn::Error::new_spanned(
                &field.ident,
                "#[derive(Model)] json is only valid on persisted fields",
            ));
        }
        if field.ident == primary.ident {
            return Err(syn::Error::new_spanned(
                &field.ident,
                "#[derive(Model)] the primary key cannot be a JSON column",
            ));
        }
        if timestamp_columns.contains(&Some(field.column.as_str())) {
            return Err(syn::Error::new_spanned(
                &field.ident,
                format!(
                    "#[derive(Model)] timestamp column `{}` cannot be a JSON column",
                    field.column
                ),
            ));
        }
    }
    Ok(())
}

fn derives_validate(input: &DeriveInput) -> bool {
    input.attrs.iter().any(|attr| {
        if !attr.path().is_ident("derive") {
            return false;
        }
        let mut found = false;
        let _ = attr.parse_nested_meta(|meta| {
            if meta
                .path
                .segments
                .last()
                .is_some_and(|segment| segment.ident == "Validate")
            {
                found = true;
            }
            Ok(())
        });
        found
    })
}

/// The compiler strips `#[derive(...)]` from the token stream before invoking a derive macro, so
/// detect a `validator::Validate` derive by the presence of any `#[validate(...)]` attribute
/// instead.
fn has_validate_attributes(input: &DeriveInput) -> bool {
    let struct_level = input
        .attrs
        .iter()
        .any(|attr| attr.path().is_ident("validate"));
    let field_level = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) => fields.named.iter().any(|field| {
                field
                    .attrs
                    .iter()
                    .any(|attr| attr.path().is_ident("validate"))
            }),
            Fields::Unnamed(fields) => fields.unnamed.iter().any(|field| {
                field
                    .attrs
                    .iter()
                    .any(|attr| attr.path().is_ident("validate"))
            }),
            Fields::Unit => false,
        },
        _ => false,
    };
    struct_level || field_level
}

fn is_string_type(ty: &Type) -> bool {
    matches!(ty, Type::Path(path) if path.path.is_ident("String"))
}

fn is_i64(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Path(path)
            if path.qself.is_none()
                && path.path.segments.last().is_some_and(|s| s.ident == "i64")
    )
}

fn is_option_i64(ty: &Type) -> bool {
    is_option_of(ty, is_i64)
}

fn is_option_string(ty: &Type) -> bool {
    is_option_of(ty, is_string_type)
}

fn is_option_of(ty: &Type, inner: fn(&Type) -> bool) -> bool {
    let Type::Path(path) = ty else {
        return false;
    };
    let Some(segment) = path.path.segments.last() else {
        return false;
    };
    if segment.ident != "Option" {
        return false;
    }
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return false;
    };
    arguments.args.iter().any(|argument| match argument {
        syn::GenericArgument::Type(ty) => inner(ty),
        _ => false,
    })
}

fn option_inner_type(ty: &Type) -> Option<&Type> {
    let Type::Path(path) = ty else {
        return None;
    };
    let segment = path.path.segments.last()?;
    if segment.ident != "Option" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    let mut types = arguments.args.iter().filter_map(|argument| match argument {
        syn::GenericArgument::Type(ty) => Some(ty),
        _ => None,
    });
    let inner = types.next()?;
    if types.next().is_some() || arguments.args.len() != 1 {
        return None;
    }
    Some(inner)
}
