#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(e) = remedy_ui::run(guitar_remedy::config(), guitar_remedy::app) {
        eprintln!("GuitarRemedy: {e}");
        std::process::exit(1);
    }
}
