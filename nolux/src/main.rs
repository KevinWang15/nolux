#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod config;
mod platform;
mod state;

fn main() {
    platform::entry_point();
}
