//! Desktop entry point.

// A release launch from Explorer or a shortcut is a desktop app, not a console program: hide
// the console window. Debug builds keep it so `--snap`, `--tree` and `--list-scenes` still
// print while developing (the same split Rune's own GUI examples use).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    rune_music::start();
}
