//! Configuration revisions and the Host's read-only catalogs.
use super::{Invocation, Valid};
use crate::{
    App::{Commands::CatalogOperation, Configuration},
    Ports::{Command, HostCommand, SessionCommand},
    Transport::{Result, Segment},
};
use serde_json::Value;

pub(super) async fn Execute(
    Invocation: &Invocation<'_>,
    Operation: CatalogOperation,
) -> Result<Option<Value>> {
    let Client = Invocation.Client;
    Ok(Some(match Operation {
        CatalogOperation::ConfigList => {
            let History = Invocation.Arguments.get_flag("History");
            let Revisions = Configuration::List(Client, &Kind(Invocation)?, History).await?;
            if !Invocation.JsonMode {
                crate::Output::Show(&crate::Views::Configurations(
                    Invocation.Locale,
                    &Revisions,
                    History,
                    crate::Output::Columns(),
                )?);
                return Ok(None);
            }
            Revisions
        }
        CatalogOperation::ConfigGet => {
            let Revision = Invocation
                .Optional("Revision")
                .map(|_| Invocation.Number("Revision", 1))
                .transpose()?;
            Configuration::Get(Client, &Kind(Invocation)?, Invocation.Text("Id")?, Revision).await?
        }
        CatalogOperation::ConfigPublish => {
            Configuration::Publish(
                Client,
                Invocation.SubmissionScope,
                Some((&Kind(Invocation)?, Invocation.Text("File")?)),
            )
            .await?
        }
        CatalogOperation::ConfigDelete => {
            Configuration::Delete(Client, &Kind(Invocation)?, Invocation.Text("Id")?).await?
        }
        CatalogOperation::ConfigPublication if Invocation.Command.Verb == "Pending" => {
            Configuration::Pending(Invocation.SubmissionScope)?
        }
        CatalogOperation::ConfigPublication => {
            Configuration::Publish(Client, Invocation.SubmissionScope, None).await?
        }
        CatalogOperation::DriverList => {
            let Drivers = Client.Request(Command::Host(HostCommand::Drivers)).await?;
            Valid("DriverCatalog", &Drivers)?;
            Drivers
        }
        CatalogOperation::SkillList => return Skills(Invocation).await,
        CatalogOperation::CapabilityList => return Capabilities(Invocation).await,
    }))
}
fn Kind(Invocation: &Invocation<'_>) -> Result<String> {
    let Kind = Invocation.Text("Kind")?;
    Segment(Kind)?;
    Ok(Kind.into())
}
async fn Skills(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Snapshot = Invocation
        .Client
        .Request(Command::Session(SessionCommand::Snapshot(
            Invocation.Text("Session")?.into(),
        )))
        .await?;
    if Invocation.JsonMode {
        return Ok(Some(Snapshot["ConfigSnapshot"]["SkillDefinitions"].clone()));
    }
    crate::Output::Show(&crate::Views::Resources::Skills(
        Some(&Snapshot),
        Invocation.Locale,
        crate::Output::Columns(),
    )?);
    Ok(None)
}
async fn Capabilities(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Session = Invocation.Text("Session")?;
    let Composition = Invocation
        .Client
        .Request(Command::Session(SessionCommand::Capabilities(
            Session.into(),
        )))
        .await?;
    crate::Composition::Validate(&Composition, Session)?;
    if Invocation.JsonMode {
        return Ok(Some(Composition));
    }
    crate::Output::Show(&crate::Views::Resources::Composition(
        &Composition,
        Invocation.Locale,
        crate::Output::Columns(),
    )?);
    Ok(None)
}
