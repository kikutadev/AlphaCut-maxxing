#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../desktop.rs"]
mod desktop;

#[cfg(windows)]
fn main() {
    if let Err(error) = desktop::run() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("BEN3 Cutout")
            .set_description(error.to_string())
            .show();
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The desktop app requires Windows. Use the ben3-cutout CLI on this platform.");
}
