//! The workbench of the terminal interface: spaces, tabs and split panes,
//! each pane showing a view, with attention rolled up per tab and the rule
//! that decides what the person is told. Layouts stay on this device.
pub mod model;
pub mod notification;
pub mod split;
pub mod store;
pub use model::{View, Workbench};
