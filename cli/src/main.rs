fn main() -> std::io::Result<()> {
    if let Some(Ended) = ArmillaryClientCore::Platform::Helpers::Run() {
        return Ended;
    }
    // The local offset is read while the process still has one thread.
    ArmillaryCli::HostReadings::KeepLocalOffset();
    let Runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("The runtime starts");
    Runtime.block_on(ArmillaryCli::App::Run());
    Ok(())
}
