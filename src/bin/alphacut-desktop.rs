#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[path = "../desktop.rs"]
mod desktop;

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn main() {
    if let Err(error) = desktop::run() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("AlphaCut-maxxing")
            .set_description(error.to_string())
            .show();
        eprintln!("{error:#}");
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn main() {
    eprintln!(
        "The AlphaCut-maxxing desktop app requires Windows, macOS, or Linux. Use the alphacut CLI on this platform."
    );
}
