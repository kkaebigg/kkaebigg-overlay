// Windows 릴리스에서 콘솔 창이 뜨지 않게.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    kkaebigg_overlay_lib::run();
}
