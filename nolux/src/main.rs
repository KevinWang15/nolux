#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Nolux — a 0-nit HDR / EDR OLED screensaver for Windows and macOS.
//!
//! Layering (each layer only depends on the ones listed before it):
//! - [`i18n`]: locales and string catalogs (leaf module).
//! - [`state`], [`config`]: platform-independent domain logic and persisted settings.
//! - [`platform`]: OS backends behind one shared interface; typed errors, no UI text.
//! - [`app`]: the GPUI dashboard, which turns domain state into localized UI.

mod app;
mod config;
mod i18n;
mod platform;
mod state;

fn main() {
    platform::entry_point();
}
