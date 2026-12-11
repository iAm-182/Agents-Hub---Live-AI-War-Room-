#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
  #[cfg(feature = "desktop")]
  muse_hub_lib::run();
}
