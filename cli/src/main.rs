fn main() {
    // The local offset is read while the process still has one thread.
    ArmillaryCli::HostReadings::KeepLocalOffset();
    let Runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("The runtime starts");
    Runtime.block_on(ArmillaryCli::App::Run());
}
