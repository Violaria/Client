//! Shared client workflows for interactive and headless interfaces.
pub mod Dialogue;
pub mod Notification;
pub mod Outbox;
pub mod Sessions;
pub use Sessions::Conversation;
pub mod Profile;
pub mod SessionLabels;
pub mod Settings;
pub mod Slash;
pub mod Workbench;
