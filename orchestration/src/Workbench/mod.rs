//! The workbench of the client: spaces of the Host's workspaces, tabs and split
//! panes, each pane showing a view, the sidebar's rows, with attention rolled up per tab and the rule
//! that decides what the person is told. Layouts stay on this device.
pub mod Model;
pub mod Sidebar;
pub use crate::Notification;
pub mod Split;
pub mod Store;
pub use Model::{View, Workbench};
