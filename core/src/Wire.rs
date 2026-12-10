//! Reads of wire values after the boundary that admitted them. The Protocol
//! schema names the fields an object always carries: a value without one is a
//! fault of the response, raised as `protocol.invalid`, and an empty value
//! never stands in for it. Fields the schema leaves optional are read through
//! the accessors that say so.
use crate::Transport::{Failure, Result};
use serde::de::DeserializeOwned;
use serde_json::Value;

fn invalid(field: &str, expected: &str) -> Failure {
    Failure::new(
        "protocol.invalid",
        format!("Field {field} must be {expected}"),
    )
}
/// Decodes a wire value into its Protocol type.
pub fn decode<T: DeserializeOwned>(value: &Value) -> Result<T> {
    T::deserialize(value).map_err(|error| Failure::new("protocol.invalid", error.to_string()))
}
/// The text of a field the schema requires.
pub fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value[field]
        .as_str()
        .ok_or_else(|| invalid(field, "a string"))
}
/// The number of a field the schema requires.
pub fn number(value: &Value, field: &str) -> Result<u64> {
    value[field]
        .as_u64()
        .ok_or_else(|| invalid(field, "a nonnegative integer"))
}
/// The position a required decimal-string field names.
pub fn decimal(value: &Value, field: &str) -> Result<u64> {
    text(value, field)?
        .parse()
        .map_err(|_| invalid(field, "a decimal string"))
}
/// The items of a field the schema requires to be an array.
pub fn items<'a>(value: &'a Value, field: &str) -> Result<&'a [Value]> {
    value[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(field, "an array"))
}
/// The wire name of a Protocol enumeration value, as state texts are keyed.
pub fn name(value: &impl serde::Serialize) -> Result<String> {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => Ok(name),
        _ => Err(Failure::new("protocol.invalid", "Value has no wire name")),
    }
}
/// The text of a field the schema leaves optional, as it is shown: empty when
/// the object does not carry it.
pub fn optionalText<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().unwrap_or_default()
}
/// Indented JSON of a wire value.
pub fn pretty(value: &Value) -> String {
    format!("{value:#}")
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn requiredFieldsThatAreAbsentOrMistypedAreProtocolFaults() {
        let value = json!({"id":"a","count":3,"cursor":"12","items":[1],"wrong":7,"word":"x"});
        assert_eq!(text(&value, "id").unwrap(), "a");
        assert_eq!(number(&value, "count").unwrap(), 3);
        assert_eq!(decimal(&value, "cursor").unwrap(), 12);
        assert_eq!(items(&value, "items").unwrap().len(), 1);
        for fault in [
            text(&value, "absent").err(),
            text(&value, "wrong").err(),
            number(&value, "absent").err(),
            number(&value, "id").err(),
            decimal(&value, "absent").err(),
            decimal(&value, "word").err(),
            items(&value, "absent").map(|_| "").err(),
            decode::<ArmillaryProtocol::SessionView>(&value).err(),
        ] {
            assert_eq!(fault.unwrap().code, "protocol.invalid");
        }
        assert_eq!(optionalText(&value, "absent"), "");
        assert_eq!(
            name(&ArmillaryProtocol::RunState::AwaitingPermission).unwrap(),
            "awaitingPermission"
        );
        assert_eq!(name(&7).unwrap_err().code, "protocol.invalid");
    }
    #[test]
    fn prettyIsIndentedJson() {
        let value = json!({"a":[1,{"b":null}]});
        assert_eq!(
            pretty(&value),
            serde_json::to_string_pretty(&value).unwrap()
        );
    }
}
