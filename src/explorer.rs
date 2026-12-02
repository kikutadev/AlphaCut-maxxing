#[cfg(windows)]
use std::path::Path;

#[cfg(windows)]
use {
    crate::SUPPORTED_EXTENSIONS,
    anyhow::{Context, Result, ensure},
    winreg::{RegKey, enums::HKEY_CURRENT_USER},
};

#[cfg(windows)]
pub fn install(executable: &Path) -> Result<()> {
    let executable = std::path::absolute(executable)?;
    ensure!(
        executable.is_file(),
        "Desktop executable is missing: {}",
        executable.display()
    );
    let path = executable
        .to_str()
        .context("The desktop executable path is not valid Unicode")?;
    ensure!(
        !path.contains('%'),
        "Install from a folder without percent signs"
    );
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for extension in SUPPORTED_EXTENSIONS {
        let key = association(extension);
        let (verb, _) = user.create_subkey(&key)?;
        verb.set_value("MUIVerb", &"BEN3 Cutout · 背景を透過")?;
        verb.set_value("Icon", &format!("\"{path}\",0"))?;
        verb.set_value("MultiSelectModel", &"Single")?;
        let (command, _) = verb.create_subkey("command")?;
        command.set_value("", &format!("\"{path}\" --cut \"%1\""))?;
    }
    Ok(())
}

#[cfg(windows)]
pub fn uninstall() -> Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    for extension in SUPPORTED_EXTENSIONS {
        match user.delete_subkey_all(association(extension)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn association(extension: &str) -> String {
    format!(r"Software\Classes\SystemFileAssociations\.{extension}\shell\BEN3Cutout")
}
