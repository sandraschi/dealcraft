#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! `dealcraft-app`: the DealCraft window.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

fn main() -> std::process::ExitCode {
    craft_biz_ui::app::main_with(
        dealcraft_core::default_db(),
        dealcraft_app::open,
        "deal_demo_seed",
    )
}
