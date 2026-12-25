//! Enums that live in a `VARCHAR` column under their own name.
//!
//! `sqlx`'s own `#[derive(Type)]` makes an enum that refuses to be read
//! from a `VARCHAR` column on MySQL. The macro here does the mapping by hand:
//! one list names the Rust variant, the text in the database and the text in
//! JSON, so the three cannot drift apart.
//!
//! ```
//! use estudy_backend::varchar_enum;
//!
//! varchar_enum! {
//!     /// Which way.
//!     pub enum Way {
//!         Up = "up",
//!         Down = "down",
//!     }
//! }
//!
//! assert_eq!(Way::Up.as_str(), "up");
//! assert_eq!(Way::parse("down"), Some(Way::Down));
//! assert_eq!(Way::parse("sideways"), None);
//! ```

/// A value this build does not know was read from the database: a newer
/// version of the service wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownValue(pub String);

impl std::fmt::Display for UnknownValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a value this build does not know: `{}`", self.0)
    }
}

impl std::error::Error for UnknownValue {}

/// An enum stored in a `VARCHAR` column under the text given for each variant.
#[macro_export]
macro_rules! varchar_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$variant_meta:meta])* $variant:ident = $text:literal ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $( $(#[$variant_meta])* $variant, )*
        }

        impl $name {
            /// The text it is stored and sent as.
            $vis fn as_str(self) -> &'static str {
                match self {
                    $( Self::$variant => $text, )*
                }
            }

            /// `None` for any other text.
            $vis fn parse(text: &str) -> Option<Self> {
                match text {
                    $( $text => Some(Self::$variant), )*
                    _ => None,
                }
            }

            fn decode_text(text: &str) -> Result<Self, $crate::shared::sql_enum::UnknownValue> {
                Self::parse(text).ok_or_else(|| $crate::shared::sql_enum::UnknownValue(text.to_owned()))
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'r> sqlx::Decode<'r, sqlx::MySql> for $name {
            fn decode(value: sqlx::mysql::MySqlValueRef<'r>) -> Result<Self, sqlx::error::BoxDynError> {
                let text = <&'r str as sqlx::Decode<'r, sqlx::MySql>>::decode(value)?;
                Ok(Self::decode_text(text)?)
            }
        }

        impl<'a> sqlx::Encode<'a, sqlx::MySql> for $name {
            fn encode_by_ref(
                &self,
                buf: &mut <sqlx::MySql as sqlx::Database>::ArgumentBuffer<'a>,
            ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
                <&str as sqlx::Encode<'a, sqlx::MySql>>::encode_by_ref(&self.as_str(), buf)
            }

            fn size_hint(&self) -> usize {
                self.as_str().len()
            }
        }

        // In the interface document: one string, among the texts above.
        impl utoipa::PartialSchema for $name {
            fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
                utoipa::openapi::schema::ObjectBuilder::new()
                    .schema_type(utoipa::openapi::schema::Type::String)
                    .enum_values(Some(vec![$($text.to_owned()),*]))
                    .build()
                    .into()
            }
        }

        impl utoipa::ToSchema for $name {}

        // Read from, and written to, any string column.
        impl sqlx::Type<sqlx::MySql> for $name {
            fn type_info() -> sqlx::mysql::MySqlTypeInfo {
                <String as sqlx::Type<sqlx::MySql>>::type_info()
            }

            fn compatible(ty: &sqlx::mysql::MySqlTypeInfo) -> bool {
                <String as sqlx::Type<sqlx::MySql>>::compatible(ty)
            }
        }
    };
}
