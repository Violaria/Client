//! Host sign-in and selection scopes. The caller obtains secrets and presents notices.
use ArmillaryClientCore::{
    ClientSettings::{Settings, UpdateSettings},
    Ports::{ClientApiCommand, ClientPort, Command, SessionCommand},
    Profile::{KeyPath, RemoveKey, StoreKey},
    Transport::{Client, Result},
    Wire::Text,
};
use std::path::Path;

pub const FallbackServer: &str = "http://127.0.0.1:8642";
pub async fn PrincipalOf(Client: &ClientPort) -> Result<String> {
    let Identity = Client
        .Request(Command::ClientApi(Box::new(ClientApiCommand::Identity)))
        .await?;
    Ok(Text(&Identity["Principal"], "Id")?.into())
}
pub async fn Login(
    Settings: &mut Settings,
    Server: &str,
    KeyFile: &Path,
    Key: &str,
) -> Result<String> {
    let Client = ClientPort(Client::WithKey(Server, Key)?);
    let Principal = PrincipalOf(&Client).await?;
    StoreKey(KeyFile, Key)?;
    if KeyFile == KeyPath()? {
        UpdateSettings(Settings, |Fresh| Fresh.Server = Some(Server.into()))?;
    }
    Ok(Principal)
}
pub fn Logout(Settings: &mut Settings, KeyFile: &Path) -> Result<()> {
    RemoveKey(KeyFile)?;
    if KeyFile == KeyPath()? && Settings.Server.is_some() {
        UpdateSettings(Settings, |Fresh| Fresh.Server = None)?;
    }
    Ok(())
}

pub struct Connection {
    pub Client: ClientPort,
    pub Scope: String,
    pub SubmissionScope: String,
}
pub async fn Connect(Settings: &mut Settings, Server: &str, KeyFile: &Path) -> Result<Connection> {
    let Client = ClientPort::ConnectRemote(Server, KeyFile).await?;
    let Meta = Client.Discover().await?;
    let Scope = format!("remote:{Server}:{}", Meta.ServerInstanceId);
    // A previous unscoped selection can only belong to the original local service.
    if Server == FallbackServer
        && !Settings.SelectedSessions.contains_key(&Scope)
        && let Some(Previous) = Settings.SessionId.clone()
        && Client
            .Request(Command::Session(SessionCommand::Snapshot(Previous.clone())))
            .await
            .is_ok()
    {
        UpdateSettings(Settings, |Fresh| {
            Fresh
                .SelectedSessions
                .entry(Scope.clone())
                .or_insert(Previous);
        })?;
    }
    let SubmissionScope = format!(
        "remote:{}:{}",
        Meta.ServerInstanceId,
        PrincipalOf(&Client).await?
    );
    Ok(Connection {
        Client,
        Scope,
        SubmissionScope,
    })
}
