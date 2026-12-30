//! gitem's UI, as a library so tests can drive it headlessly.
#[cfg(test)]
gitem_testenv::isolate!();

pub mod action;
pub mod app;
pub mod chrome;
pub mod crash;
pub mod logo;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod notify;
pub mod data;
pub mod editor;
pub mod filegroups;
pub mod forms;
pub mod i18n;
pub mod keys;
pub mod layouts;
pub mod menus;
pub mod palette;
pub mod standalone;
pub mod svg;
pub mod syntax;
pub mod task;
#[cfg(windows)]
pub mod taskbar;
pub mod theme;
pub mod update_view;
pub mod views;
pub mod widgets;
