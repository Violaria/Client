//! Reads of wire values after the boundary that admitted them. The Protocol
//! schema names the fields an object always carries: a value without one is a
//! fault of the response, raised as `protocol.invalid`, and an empty value
//! never stands in for it. Fields the schema leaves optional are read through
//! the accessors that say so.
use crate::Transport::{Failure, Result};
use serde::de::DeserializeOwned;
use serde_json::Value;

fn Invalid(Field: &str, Expected: &str) -> Failure {
    Failure::New(
        "Protocol.Invalid",
        format!("Field {Field} must be {Expected}"),
    )
}
/// Decodes a wire value into its Protocol type.
pub fn Decode<T: DeserializeOwned>(Value: &Value) -> Result<T> {
    T::deserialize(Value).map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))
}
/// The text of a field the schema requires.
pub fn Text<'a>(Value: &'a Value, Field: &str) -> Result<&'a str> {
    Value[Field]
        .as_str()
        .ok_or_else(|| Invalid(Field, "a string"))
}
/// The number of a field the schema requires.
pub fn Number(Value: &Value, Field: &str) -> Result<u64> {
    Value[Field]
        .as_u64()
        .ok_or_else(|| Invalid(Field, "a nonnegative integer"))
}
/// The position a required decimal-string field names.
pub fn Decimal(Value: &Value, Field: &str) -> Result<u64> {
    Text(Value, Field)?
        .parse()
        .map_err(|_| Invalid(Field, "a decimal string"))
}
/// The items of a field the schema requires to be an array.
pub fn Items<'a>(Value: &'a Value, Field: &str) -> Result<&'a [Value]> {
    Value[Field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| Invalid(Field, "an array"))
}
/// The wire name of a Protocol enumeration value, as state texts are keyed.
pub fn Name(Value: &impl serde::Serialize) -> Result<String> {
    match serde_json::to_value(Value) {
        Ok(Value::String(Name)) => Ok(Name),
        _ => Err(Failure::New("Protocol.Invalid", "Value has no wire name")),
    }
}
/// The text of a field the schema leaves optional, as it is shown: empty when
/// the object does not carry it.
pub fn OptionalText<'a>(Value: &'a Value, Field: &str) -> &'a str {
    Value[Field].as_str().unwrap_or_default()
}
/// Indented JSON of a wire value.
pub fn Pretty(Value: &Value) -> String {
    format!("{Value:#}")
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn RequiredFieldsThatAreAbsentOrMistypedAreProtocolFaults() {
        let Value = json!({"Id":"a","Count":3,"Cursor":"12","Items":[1],"wrong":7,"word":"x"});
        assert_eq!(Text(&Value, "Id").unwrap(), "A");
        assert_eq!(Number(&Value, "Count").unwrap(), 3);
        assert_eq!(Decimal(&Value, "Cursor").unwrap(), 12);
        assert_eq!(Items(&Value, "Items").unwrap().len(), 1);
        for Fault in [
            Text(&Value, "Absent").err(),
            Text(&Value, "Wrong").err(),
            Number(&Value, "Absent").err(),
            Number(&Value, "Id").err(),
            Decimal(&Value, "Absent").err(),
            Decimal(&Value, "Word").err(),
            Items(&Value, "Absent").map(|_| "").err(),
            Decode::<ArmillaryProtocol::SessionView>(&Value).err(),
        ] {
            assert_eq!(Fault.unwrap().Code, "Protocol.Invalid");
        }
        assert_eq!(OptionalText(&Value, "Absent"), "");
        assert_eq!(
            Name(&ArmillaryProtocol::RunState::AwaitingPermission).unwrap(),
            "AwaitingPermission"
        );
        assert_eq!(Name(&7).unwrap_err().Code, "Protocol.Invalid");
    }
    #[test]
    fn PrettyIsIndentedJson() {
        let Value = json!({"a":[1,{"b":null}]});
        assert_eq!(
            Pretty(&Value),
            serde_json::to_string_pretty(&Value).unwrap()
        );
    }
}
