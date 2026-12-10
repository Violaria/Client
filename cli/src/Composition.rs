use crate::{
    Locale,
    Transport::{Failure, Result},
};
use serde_json::Value;

pub fn validate(value: &Value, session: &str) -> Result<()> {
    ArmillaryProtocol::ValidateDocument("SessionCapabilities", value)
        .map_err(|error| Failure::new("protocol.invalid", error))?;
    if value["sessionId"] != session {
        return Err(Failure::new(
            "protocol.identity",
            "Capabilities belong to another Session",
        ));
    }
    Ok(())
}
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::composition(value, locale, None)?.unstyled())
}
