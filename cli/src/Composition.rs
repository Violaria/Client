use crate::{
    Locale,
    Transport::{Failure, Result},
};
use serde_json::Value;

pub fn Validate(Value: &Value, Session: &str) -> Result<()> {
    ArmillaryProtocol::ValidateDocument("SessionCapabilities", Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    if Value["SessionId"] != Session {
        return Err(Failure::New(
            "Protocol.Identity",
            "Capabilities belong to another Session",
        ));
    }
    Ok(())
}
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Composition(Value, Locale, None)?.Unstyled())
}
