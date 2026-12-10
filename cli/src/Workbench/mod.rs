//! The workbench of the terminal interface: spaces, tabs and split panes,
//! each pane showing a view, with attention rolled up per tab and the rule
//! that decides what the person is told. Layouts stay on this device.
pub mod Model;
pub mod Notification;
pub mod Split;
pub mod Store;
pub use Model::{View, Workbench};
