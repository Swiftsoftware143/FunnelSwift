//! Exact-decimal request input for money and rate fields (kanban t_72e1fae7).
//!
//! WHY THIS MODULE EXISTS
//!   Every money/rate column in this app is `numeric(14,4)` and the commission math is `Decimal`
//!   end to end (kanban t_bc427202, commit 8e3ff63) — but the ENTRY side still crossed an f64:
//!   the console ran the typed text through `parseFloat`, and the request structs deserialised
//!   through `rust_decimal`'s `float` helper, which parses a JSON number as a binary float and
//!   only then converts it. This module is the one door a typed price or rate comes through now:
//!   the digits the operator typed are parsed by `Decimal::from_str`, so the value that reaches
//!   the column is the value that was typed.
//!
//! WHAT IT ACCEPTS
//!   * a JSON string — the console sends the box's own text (`"1234.5678"`), nothing rounded;
//!   * a JSON number — kept for callers that already send numbers. The number is read from its
//!     literal text (`Number::to_string`), never from its binary value; `19.99` stays nineteen
//!     ninety-nine. `serde_json` stores a decimal literal as an f64, so this arm is as exact as
//!     the shortest round-trip text of that number — for a money value at four decimal places it
//!     is the same digits the caller sent. A JSON `null` (or an absent key) is `None`.
//!
//! WHAT IT REFUSES
//!   * anything that is not a decimal number, with a sentence naming the field;
//!   * more than four decimal places, or a magnitude the `numeric(14,4)` column cannot hold —
//!     silently rounding an operator's number is how a rate stops matching what was typed.
//!
//! The DB itself is the authority on scale: `numeric(14,4)` keeps four places and ten integer
//! digits, so those are the bounds enforced here.

use rust_decimal::Decimal;
use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;
use serde_json::Value;
use std::fmt;
use std::str::FromStr;

/// Decimal places kept by every money/rate column (`numeric(14,4)`).
pub const SCALE: u32 = 4;
/// Integer digits a `numeric(14,4)` column can hold.
pub const MAX_INTEGER_DIGITS: usize = 10;

/// Parse the exact decimal a person typed. `Ok` is the value as typed; `Err` is a sentence a
/// screen can show (the caller prefixes the field name).
pub fn parse(raw: &str) -> Result<Decimal, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("is required".to_string());
    }
    let value = Decimal::from_str(text)
        .or_else(|_| Decimal::from_scientific(text))
        .map_err(|_| format!("`{text}` is not a number"))?;
    check(text, value)?;
    Ok(value)
}

/// The column's own limits. A value outside them cannot be stored exactly, so it is refused
/// rather than rounded on the operator's behalf.
fn check(text: &str, value: Decimal) -> Result<(), String> {
    if value.scale() > SCALE {
        return Err(format!(
            "`{text}` has more than {SCALE} decimal places; prices and rates are stored to {SCALE} \
             places, so round it before saving"
        ));
    }
    let integer_digits = value
        .trunc()
        .abs()
        .normalize()
        .to_string()
        .trim_start_matches('0')
        .len();
    if integer_digits > MAX_INTEGER_DIGITS {
        return Err(format!(
            "`{text}` is too large; prices and rates hold at most {MAX_INTEGER_DIGITS} digits \
             before the decimal point"
        ));
    }
    Ok(())
}

/// Same as [`parse`] for a field that may be left blank: an empty (or whitespace-only) string means
/// "not set", the way an empty box on a form means it. Anything else must be a real decimal.
pub fn parse_optional(raw: &str) -> Result<Option<Decimal>, String> {
    if raw.trim().is_empty() {
        Ok(None)
    } else {
        parse(raw).map(Some)
    }
}

/// Parse one value from an already-decoded JSON body (the routes that take `serde_json::Value`).
/// `None` for a JSON null; `Err` is a sentence naming the field.
pub fn from_value(field: &str, value: Option<&Value>) -> Result<Option<Decimal>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => parse_optional(s).map_err(|e| format!("`{field}` {e}")),
        Some(Value::Number(n)) => parse(&n.to_string())
            .map(Some)
            .map_err(|e| format!("`{field}` {e}")),
        Some(_) => Err(format!(
            "`{field}` must be a number or a numeric string, for example 12.3456"
        )),
    }
}

struct DecimalVisitor;

impl<'de> Visitor<'de> for DecimalVisitor {
    type Value = Decimal;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a decimal number or a numeric string")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Decimal, E> {
        parse(v).map_err(E::custom)
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<Decimal, E> {
        self.visit_str(&v)
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Decimal, E> {
        parse(&v.to_string()).map_err(E::custom)
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Decimal, E> {
        parse(&v.to_string()).map_err(E::custom)
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Decimal, E> {
        // The JSON parser has already turned the digits into an f64. Read the shortest text it
        // round-trips to, so the digits the caller sent are what gets parsed — never the binary
        // expansion of the float. A caller that needs guaranteed-exact entry sends a string.
        if !v.is_finite() {
            return Err(E::custom("is not a finite number"));
        }
        parse(&v.to_string()).map_err(E::custom)
    }
}

/// `deserialize_with` for a required money/rate field.
pub fn de_decimal<'de, D>(de: D) -> Result<Decimal, D::Error>
where
    D: Deserializer<'de>,
{
    de.deserialize_any(DecimalVisitor)
}

struct OptionalInnerVisitor;

impl<'de> Visitor<'de> for OptionalInnerVisitor {
    type Value = Option<Decimal>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a decimal number or a numeric string")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Option<Decimal>, E> {
        parse_optional(v).map_err(E::custom)
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<Option<Decimal>, E> {
        self.visit_str(&v)
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<Option<Decimal>, E> {
        parse(&v.to_string()).map(Some).map_err(E::custom)
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<Option<Decimal>, E> {
        parse(&v.to_string()).map(Some).map_err(E::custom)
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Option<Decimal>, E> {
        if !v.is_finite() {
            return Err(E::custom("is not a finite number"));
        }
        parse(&v.to_string()).map(Some).map_err(E::custom)
    }
}

struct OptionalDecimalVisitor;

impl<'de> Visitor<'de> for OptionalDecimalVisitor {
    type Value = Option<Decimal>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a decimal number, a numeric string, or null")
    }

    fn visit_none<E: de::Error>(self) -> Result<Option<Decimal>, E> {
        Ok(None)
    }

    fn visit_unit<E: de::Error>(self) -> Result<Option<Decimal>, E> {
        Ok(None)
    }

    fn visit_some<D>(self, de: D) -> Result<Option<Decimal>, D::Error>
    where
        D: Deserializer<'de>,
    {
        de.deserialize_any(OptionalInnerVisitor)
    }
}

/// `deserialize_with` for an optional money/rate field (absent or null = `None`).
pub fn de_opt_decimal<'de, D>(de: D) -> Result<Option<Decimal>, D::Error>
where
    D: Deserializer<'de>,
{
    de.deserialize_option(OptionalDecimalVisitor)
}

/// The three-state variant: absent (`None`), explicit JSON null (`Some(None)`), or a value
/// (`Some(Some(v))`). Used where "clear the stored number" is a real intent — the affiliate rate
/// band's monthly cap, where plain `Option<Decimal>` would fold "absent" and "null" together.
pub fn de_opt_opt_exact<'de, D>(de: D) -> Result<Option<Option<Decimal>>, D::Error>
where
    D: Deserializer<'de>,
{
    struct Outer;

    impl<'de> Visitor<'de> for Outer {
        type Value = Option<Option<Decimal>>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a decimal number, a numeric string, or null")
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(Some(None))
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(Some(None))
        }

        fn visit_some<D>(self, de: D) -> Result<Self::Value, D::Error>
        where
            D: Deserializer<'de>,
        {
            de.deserialize_any(OptionalInnerVisitor).map(Some)
        }
    }

    de.deserialize_option(Outer)
}

/// Serialise a required Decimal as a JSON *number* — the wire shape every console/mapper caller
/// already reads (the console's contract), while the stored value stays exact.
pub fn ser_decimal<S>(value: &Decimal, ser: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    use rust_decimal::prelude::ToPrimitive;
    ser.serialize_f64(value.to_f64().unwrap_or(0.0))
}

/// Serialise an optional Decimal as a JSON *number*.
pub fn ser_opt_decimal<S>(value: &Option<Decimal>, ser: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    use rust_decimal::prelude::ToPrimitive;
    match value {
        Some(v) => ser.serialize_f64(v.to_f64().unwrap_or(0.0)),
        None => ser.serialize_none(),
    }
}

/// Serialise the three-state variant as a JSON *number* (or null).
pub fn ser_opt_opt_decimal<S>(value: &Option<Option<Decimal>>, ser: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(inner) => ser_opt_decimal(inner, ser),
        None => ser.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "de_opt_decimal")]
        price: Option<Decimal>,
    }

    #[test]
    fn typed_text_is_exact() {
        let p: Probe = serde_json::from_str(r#"{"price":"1234.5678"}"#).unwrap();
        assert_eq!(p.price, Some(Decimal::from_str("1234.5678").unwrap()));
        assert_eq!(p.price.unwrap().scale(), 4);
    }

    #[test]
    fn json_number_is_read_from_its_literal() {
        let p: Probe = serde_json::from_str(r#"{"price":12.3456}"#).unwrap();
        assert_eq!(p.price, Some(Decimal::from_str("12.3456").unwrap()));
    }

    #[test]
    fn blank_optional_string_is_not_set() {
        let p: Probe = serde_json::from_str(r#"{"price":""}"#).unwrap();
        assert!(p.price.is_none());
    }

    #[test]
    fn null_and_absent_are_none() {
        let p: Probe = serde_json::from_str(r#"{"price":null}"#).unwrap();
        assert!(p.price.is_none());
        let p: Probe = serde_json::from_str("{}").unwrap();
        assert!(p.price.is_none());
    }

    #[test]
    fn more_than_four_places_is_refused_not_rounded() {
        let err = serde_json::from_str::<Probe>(r#"{"price":"1.23456"}"#).unwrap_err();
        assert!(err.to_string().contains("more than 4 decimal places"));
    }

    #[test]
    fn junk_is_refused() {
        let err = serde_json::from_str::<Probe>(r#"{"price":"12,34"}"#).unwrap_err();
        assert!(err.to_string().contains("is not a number"));
    }

    #[test]
    fn value_helper_matches() {
        let v: Value = serde_json::json!({"price": "99.9999"});
        assert_eq!(
            from_value("price", v.get("price")).unwrap(),
            Some(Decimal::from_str("99.9999").unwrap())
        );
        assert!(from_value("price", v.get("absent")).unwrap().is_none());
        assert!(from_value("price", Some(&Value::Bool(true))).is_err());
    }

    #[test]
    fn serialises_as_a_number() {
        #[derive(Serialize)]
        struct Out {
            #[serde(serialize_with = "ser_opt_decimal")]
            price: Option<Decimal>,
        }
        let out = serde_json::to_value(Out {
            price: Some(Decimal::from_str("0.1").unwrap()),
        })
        .unwrap();
        assert_eq!(out["price"], serde_json::json!(0.1));
    }
}
