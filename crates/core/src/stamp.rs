//! A `timestamptz` column. It reads as RFC 3339 text in UTC (`2026-12-22T09:00:00Z`), the form of
//! the API, and derefs to `&str`; [`Stamp::at`] gives the instant (ADR-018).

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgArgumentBuffer, PgTypeInfo, PgValueRef};
use sqlx::{Decode, Encode, Postgres, Type};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    at: DateTime<Utc>,
    text: String,
}

impl Stamp {
    pub fn parse(raw: &str) -> Option<Self> {
        DateTime::parse_from_rfc3339(raw)
            .ok()
            .map(|d| d.with_timezone(&Utc).into())
    }

    pub fn at(&self) -> DateTime<Utc> {
        self.at
    }
}

impl From<DateTime<Utc>> for Stamp {
    fn from(at: DateTime<Utc>) -> Self {
        Self {
            at,
            text: at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        }
    }
}

impl From<Stamp> for String {
    fn from(stamp: Stamp) -> Self {
        stamp.text
    }
}

impl std::ops::Deref for Stamp {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for Stamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&self.text)
    }
}

impl Serialize for Stamp {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text)
    }
}

impl<'de> Deserialize<'de> for Stamp {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        DateTime::<Utc>::deserialize(d).map(Into::into)
    }
}

impl Type<Postgres> for Stamp {
    fn type_info() -> PgTypeInfo {
        <DateTime<Utc> as Type<Postgres>>::type_info()
    }

    fn compatible(ty: &PgTypeInfo) -> bool {
        <DateTime<Utc> as Type<Postgres>>::compatible(ty)
    }
}

impl<'r> Decode<'r, Postgres> for Stamp {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        <DateTime<Utc> as Decode<Postgres>>::decode(value).map(Into::into)
    }
}

impl Encode<'_, Postgres> for Stamp {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        <DateTime<Utc> as Encode<Postgres>>::encode_by_ref(&self.at, buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_an_instant_gives_the_same_stamp() {
        let z = Stamp::parse("2026-12-22T09:00:00Z").unwrap();
        assert_eq!(&*z, "2026-12-22T09:00:00Z");
        assert_eq!(Stamp::parse("2026-12-22T09:00:00+00:00").unwrap(), z);
        assert_eq!(Stamp::parse("2026-12-22T10:00:00+01:00").unwrap(), z);
        assert_eq!(serde_json::to_value(&z).unwrap(), "2026-12-22T09:00:00Z");
        assert!(Stamp::parse("pas une date").is_none());
    }

    #[tokio::test]
    async fn an_instant_goes_through_postgres_unchanged() {
        let pool = crate::testdb::pool().await;
        let sent = Stamp::parse("2026-12-22T09:00:00.123456Z").unwrap();
        let (back, none): (Stamp, Option<Stamp>) = sqlx::query_as("SELECT $1, NULL::timestamptz")
            .bind(&sent)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!((back, none), (sent, None));
    }
}
