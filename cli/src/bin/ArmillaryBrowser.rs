//! Optional local MCP process. Browser dependencies are not needed by the main client.
#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    ArmillaryClientCore::Browser::Run(std::env::args().skip(1).collect()).await
}
#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
