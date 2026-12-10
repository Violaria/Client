//! Configuration revisions and the Host's read-only catalogs.
use super::{Invocation, valid};
use crate::{
    App::{Commands::CatalogOperation, Configuration},
    Ports::{Command, HostCommand, SessionCommand},
    Transport::{Result, segment},
};
use serde_json::Value;

pub(super) async fn execute(
    invocation: &Invocation<'_>,
    operation: CatalogOperation,
) -> Result<Option<Value>> {
    let client = invocation.client;
    Ok(Some(match operation {
        CatalogOperation::ConfigList => {
            let history = invocation.arguments.get_flag("history");
            let revisions = Configuration::list(client, &kind(invocation)?, history).await?;
            if !invocation.jsonMode {
                crate::Output::show(&crate::Views::configurations(
                    invocation.locale,
                    &revisions,
                    history,
                    crate::Output::columns(),
                )?);
                return Ok(None);
            }
            revisions
        }
        CatalogOperation::ConfigGet => {
            let revision = invocation
                .optional("revision")
                .map(|_| invocation.number("revision", 1))
                .transpose()?;
            Configuration::get(client, &kind(invocation)?, invocation.text("id")?, revision).await?
        }
        CatalogOperation::ConfigPublish => {
            Configuration::publish(
                client,
                invocation.submissionScope,
                Some((&kind(invocation)?, invocation.text("file")?)),
            )
            .await?
        }
        CatalogOperation::ConfigPublication if invocation.command.verb == "pending" => {
            Configuration::pending(invocation.submissionScope)?
        }
        CatalogOperation::ConfigPublication => {
            Configuration::publish(client, invocation.submissionScope, None).await?
        }
        CatalogOperation::DriverList => {
            let drivers = client.request(Command::Host(HostCommand::Drivers)).await?;
            valid("DriverCatalog", &drivers)?;
            drivers
        }
        CatalogOperation::SkillList => return skills(invocation).await,
        CatalogOperation::CapabilityList => return capabilities(invocation).await,
    }))
}
fn kind(invocation: &Invocation<'_>) -> Result<String> {
    let kind = invocation.text("kind")?;
    segment(kind)?;
    Ok(kind.into())
}
async fn skills(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let snapshot = invocation
        .client
        .request(Command::Session(SessionCommand::Snapshot(
            invocation.text("session")?.into(),
        )))
        .await?;
    if invocation.jsonMode {
        return Ok(Some(snapshot["configSnapshot"]["skillDefinitions"].clone()));
    }
    crate::Output::show(&crate::Views::Resources::skills(
        Some(&snapshot),
        invocation.locale,
        crate::Output::columns(),
    )?);
    Ok(None)
}
async fn capabilities(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let session = invocation.text("session")?;
    let composition = invocation
        .client
        .request(Command::Session(SessionCommand::Capabilities(
            session.into(),
        )))
        .await?;
    crate::Composition::validate(&composition, session)?;
    if invocation.jsonMode {
        return Ok(Some(composition));
    }
    crate::Output::show(&crate::Views::Resources::composition(
        &composition,
        invocation.locale,
        crate::Output::columns(),
    )?);
    Ok(None)
}
