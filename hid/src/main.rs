//! A private pipe from the node bounds the lifetime of this USB owner.
#[cfg(target_os = "linux")]
mod Owner;
#[cfg(target_os = "linux")]
mod Supervision;
#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    Owner::Run()
}
#[cfg(not(target_os = "linux"))]
fn main() -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
