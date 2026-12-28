//! Reject ambiguous duplicate object keys before permissions, arguments or charges are evaluated.
use serde::{
    de::{self, MapAccess, SeqAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::{Map, Number, Value};
use std::fmt;

struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Checked)
    }
}
struct Checked;
impl<'de> Visitor<'de> for Checked {
    type Value = Unique;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an unambiguous JSON value")
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Unique, E> {
        Number::from_f64(v)
            .map(|n| Unique(Value::Number(n)))
            .ok_or_else(|| E::custom("non-finite number"))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_unit<E: de::Error>(self) -> Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Unique, A::Error> {
        let mut values = Vec::new();
        while let Some(Unique(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(Unique(Value::Array(values)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut pairs: A) -> Result<Unique, A::Error> {
        let mut values = Map::new();
        while let Some(key) = pairs.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(de::Error::custom("duplicate field"));
            }
            values.insert(key, pairs.next_value::<Unique>()?.0);
        }
        Ok(Unique(Value::Object(values)))
    }
}
pub(crate) fn parse(raw: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Unique>(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw))
        .ok()
        .map(|v| v.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unambiguous_objects_and_numbers() {
        assert!(parse(br#"{"id":2,"id":3}"#).is_none());
        assert!(parse(br#"[{"id":2,"\u0069d":3}]"#).is_none());
        assert!(parse(br#"{"x":NaN}"#).is_none());
        assert!(parse(br#"{"x":1e999}"#).is_none());
        assert!(parse(br#"{"x":"\uD83D"}"#).is_none());
        assert_eq!(parse(b"\xef\xbb\xbf[true,1.5,null]").unwrap()[1], 1.5);
    }
}
