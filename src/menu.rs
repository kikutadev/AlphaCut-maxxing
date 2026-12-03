//! Cross-platform right-click integration for AlphaCut-maxxing.
//!
//! Windows registers per-user Explorer verbs under
//! `Software\Classes\SystemFileAssociations`, macOS
//! writes a Finder Quick Action service workflow into `~/Library/Services`, and Linux
//! writes a Freedesktop application entry, hicolor icon, GNOME Files script, and KDE
//! Dolphin service menu into the user's XDG data directory. Any other platform reports
//! the integration as unavailable. The plist, shell-quoting, and desktop-entry helpers
//! are compiled on every platform so they can be unit tested anywhere.

use std::path::Path;

use anyhow::Result;

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
use anyhow::{Context, ensure};

#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::{env, fs, path::PathBuf};

#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;

#[cfg(windows)]
use {
    crate::SUPPORTED_EXTENSIONS,
    winreg::{RegKey, enums::HKEY_CURRENT_USER},
};

/// User-facing name of the right-click integration on the current platform.
#[cfg(windows)]
pub fn platform_menu_name() -> &'static str {
    "Explorer menu"
}

#[cfg(target_os = "macos")]
pub fn platform_menu_name() -> &'static str {
    "Finder Quick Action"
}

#[cfg(target_os = "linux")]
pub fn platform_menu_name() -> &'static str {
    "Desktop & file manager menu"
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn platform_menu_name() -> &'static str {
    "Context menu"
}

/// User-facing hint describing where to find the integration once installed.
#[cfg(windows)]
pub fn install_hint() -> &'static str {
    "In Windows 11, open Show more options to find AlphaCut-maxxing · 背景を透過."
}

#[cfg(target_os = "macos")]
pub fn install_hint() -> &'static str {
    "Right-click an image in Finder -> Quick Actions -> AlphaCut-maxxing."
}

#[cfg(target_os = "linux")]
pub fn install_hint() -> &'static str {
    "Right-click an image in GNOME Files (Scripts -> AlphaCut-maxxing) or KDE Dolphin (Actions -> AlphaCut-maxxing), or launch from your app menu."
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn install_hint() -> &'static str {
    "Context menu integration is available on Windows, macOS, and Linux."
}

/// Registers the AlphaCut-maxxing verb for every supported image extension.
#[cfg(windows)]
pub fn install(executable: &Path) -> Result<()> {
    // Drop any `\\?\` verbatim prefix so the HKCU Registry never records one.
    let executable = crate::strip_windows_verbatim(std::path::absolute(executable)?);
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
        verb.set_value("MUIVerb", &"AlphaCut-maxxing · 背景を透過")?;
        verb.set_value("Icon", &format!("\"{path}\",0"))?;
        verb.set_value("MultiSelectModel", &"Single")?;
        let (command, _) = verb.create_subkey("command")?;
        command.set_value("", &format!("\"{path}\" --cut \"%1\""))?;
    }
    Ok(())
}

/// Removes the AlphaCut-maxxing verb from every supported image extension.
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

/// Whether the Explorer integration is currently registered for `.png` files.
#[cfg(windows)]
pub fn is_installed() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Classes\SystemFileAssociations\.png\shell\AlphaCutMaxxing")
        .is_ok()
}

#[cfg(windows)]
fn association(extension: &str) -> String {
    format!(r"Software\Classes\SystemFileAssociations\.{extension}\shell\AlphaCutMaxxing")
}

/// Writes the Finder Quick Action service workflow for `executable` and refreshes the
/// services cache.
#[cfg(target_os = "macos")]
pub fn install(executable: &Path) -> Result<()> {
    let executable = std::path::absolute(executable)?;
    ensure!(
        executable.is_file(),
        "Desktop executable is missing: {}",
        executable.display()
    );
    let executable = executable
        .to_str()
        .context("The desktop executable path is not valid Unicode")?;
    let home = env::var_os("HOME").context("$HOME is not set")?;
    let contents = PathBuf::from(home)
        .join("Library")
        .join("Services")
        .join("AlphaCut-maxxing.workflow")
        .join("Contents");
    fs::create_dir_all(&contents)
        .with_context(|| format!("Failed to create {}", contents.display()))?;
    fs::write(contents.join("Info.plist"), render_macos_info_plist())
        .with_context(|| format!("Failed to write {}", contents.join("Info.plist").display()))?;
    fs::write(
        contents.join("document.wflow"),
        render_macos_workflow_xml(executable),
    )
    .with_context(|| {
        format!(
            "Failed to write {}",
            contents.join("document.wflow").display()
        )
    })?;
    // Refresh the services cache so Finder notices the new workflow. Best effort only.
    let _ = std::process::Command::new("/System/Library/CoreServices/pbs")
        .arg("-update")
        .status();
    Ok(())
}

/// Removes the Quick Action bundle if it exists and refreshes the services cache.
#[cfg(target_os = "macos")]
pub fn uninstall() -> Result<()> {
    if let Some(home) = env::var_os("HOME") {
        let bundle = PathBuf::from(home)
            .join("Library")
            .join("Services")
            .join("AlphaCut-maxxing.workflow");
        match fs::remove_dir_all(&bundle) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    // Refresh the services cache so Finder notices the removal. Best effort only.
    let _ = std::process::Command::new("/System/Library/CoreServices/pbs")
        .arg("-update")
        .status();
    Ok(())
}

/// Whether the Quick Action workflow is installed for the current user.
#[cfg(target_os = "macos")]
pub fn is_installed() -> bool {
    env::var_os("HOME").is_some_and(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Services")
            .join("AlphaCut-maxxing.workflow")
            .join("Contents")
            .join("document.wflow")
            .is_file()
    })
}

/// 256×256 hicolor icon installed beside the Freedesktop application entry on Linux.
#[cfg(target_os = "linux")]
const LINUX_ICON_256: &[u8] = include_bytes!("../assets/icon-256.png");

/// The user's XDG data directory: `$XDG_DATA_HOME` when set and non-empty, else
/// `$HOME/.local/share` per the Freedesktop basedir specification.
#[cfg(target_os = "linux")]
fn linux_data_dir() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let home = env::var_os("HOME").context("$HOME is not set")?;
    Ok(PathBuf::from(home).join(".local/share"))
}

/// Installs the Freedesktop application entry, hicolor icon, GNOME Files script, and
/// KDE Dolphin service menu for `executable` into the user's XDG data directory.
#[cfg(target_os = "linux")]
pub fn install(executable: &Path) -> Result<()> {
    let executable = std::path::absolute(executable)?;
    ensure!(
        executable.is_file(),
        "Desktop executable is missing: {}",
        executable.display()
    );
    let executable = executable
        .to_str()
        .context("The desktop executable path is not valid Unicode")?;
    let data_dir = linux_data_dir()?;
    fs::create_dir_all(data_dir.join("applications"))?;
    let entry = data_dir.join("applications/alphacut-maxxing.desktop");
    fs::write(&entry, render_linux_desktop_entry(executable))
        .with_context(|| format!("Failed to write {}", entry.display()))?;
    fs::create_dir_all(data_dir.join("icons/hicolor/256x256/apps"))?;
    let icon = data_dir.join("icons/hicolor/256x256/apps/alphacut-maxxing.png");
    fs::write(&icon, LINUX_ICON_256)
        .with_context(|| format!("Failed to write {}", icon.display()))?;
    fs::create_dir_all(data_dir.join("nautilus/scripts"))?;
    let script = data_dir.join("nautilus/scripts/AlphaCut-maxxing");
    fs::write(&script, render_linux_nautilus_script(executable))
        .with_context(|| format!("Failed to write {}", script.display()))?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    fs::create_dir_all(data_dir.join("kio/servicemenus"))?;
    let service = data_dir.join("kio/servicemenus/alphacut-maxxing.desktop");
    fs::write(&service, render_linux_dolphin_service_menu(executable))
        .with_context(|| format!("Failed to write {}", service.display()))?;
    Ok(())
}

/// Removes the Linux menu files, ignoring entries that are already absent.
#[cfg(target_os = "linux")]
pub fn uninstall() -> Result<()> {
    let Ok(data_dir) = linux_data_dir() else {
        return Ok(());
    };
    for relative in [
        "applications/alphacut-maxxing.desktop",
        "icons/hicolor/256x256/apps/alphacut-maxxing.png",
        "nautilus/scripts/AlphaCut-maxxing",
        "kio/servicemenus/alphacut-maxxing.desktop",
    ] {
        match fs::remove_file(data_dir.join(relative)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Whether the Freedesktop application entry is installed for the current user.
#[cfg(target_os = "linux")]
pub fn is_installed() -> bool {
    linux_data_dir().is_ok_and(|data_dir| {
        data_dir
            .join("applications/alphacut-maxxing.desktop")
            .is_file()
    })
}

/// Context-menu integration is not implemented outside Windows, macOS, and Linux.
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn install(_executable: &Path) -> Result<()> {
    anyhow::bail!("Context menu integration is currently supported on Windows, macOS, and Linux")
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn uninstall() -> Result<()> {
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn is_installed() -> bool {
    false
}

/// Escapes `&`, `<`, `>`, `"`, and `'` for embedding text inside XML plists.
pub fn xml_escape(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Single-quotes `input` for POSIX shells, replacing embedded quotes the `'\''` way so
/// the result survives spaces, `$`, and apostrophes.
pub fn shell_single_quote(input: &str) -> String {
    let mut quoted = String::with_capacity(input.len() + 2);
    quoted.push('\'');
    for character in input.chars() {
        if character == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(character);
        }
    }
    quoted.push('\'');
    quoted
}

/// Quotes `argument` for a Freedesktop desktop entry `Exec` line. Arguments holding
/// reserved characters are wrapped in double quotes with `\`, `"`, `` ` ``, and `$`
/// escaped, and a literal `%` is always doubled to `%%` so it is never parsed as a
/// field code.
pub fn desktop_exec_quote(argument: &str) -> String {
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#!()`";
    let needs_quotes = argument.is_empty() || argument.chars().any(|c| RESERVED.contains(c));
    let mut quoted = String::with_capacity(argument.len() + 2);
    if needs_quotes {
        quoted.push('"');
    }
    for character in argument.chars() {
        match character {
            '%' => quoted.push_str("%%"),
            // `\`, `"`, `` ` ``, and `$` are all reserved characters, so the argument
            // is already double-quoted when this arm fires.
            '\\' | '"' | '`' | '$' => {
                quoted.push('\\');
                quoted.push(character);
            }
            other => quoted.push(other),
        }
    }
    if needs_quotes {
        quoted.push('"');
    }
    quoted
}

/// Renders the Freedesktop application entry that launches the desktop executable with
/// the cut subcommand over every selected file.
pub fn render_linux_desktop_entry(executable_path: &str) -> String {
    format!(
        r"[Desktop Entry]
Type=Application
Name=AlphaCut-maxxing
Comment=Remove image backgrounds locally
Exec={} --cut %F
Icon=alphacut-maxxing
Terminal=false
Categories=Graphics;Photography;Utility;
MimeType=image/png;image/jpeg;image/webp;image/bmp;image/tiff;
",
        desktop_exec_quote(executable_path)
    )
}

/// Renders the GNOME Files (Nautilus) user script: with a selection it cuts those
/// files, otherwise it launches the desktop executable with no inputs.
pub fn render_linux_nautilus_script(executable_path: &str) -> String {
    let executable = shell_single_quote(executable_path);
    format!(
        r#"#!/usr/bin/env sh
# AlphaCut-maxxing: remove image backgrounds locally.
if [ "$#" -gt 0 ]; then
    {executable} --cut "$@" >/dev/null 2>&1 &
else
    {executable} >/dev/null 2>&1 &
fi
"#
    )
}

/// Renders the KDE Dolphin service menu that cuts every selected file.
pub fn render_linux_dolphin_service_menu(executable_path: &str) -> String {
    format!(
        r"[Desktop Entry]
Type=Service
X-KDE-ServiceTypes=KonqPopupMenu/Plugin
MimeType=image/png;image/jpeg;image/webp;image/bmp;image/tiff;
Actions=AlphaCut;

[Desktop Action AlphaCut]
Name=AlphaCut-maxxing · Remove Background
Icon=alphacut-maxxing
Exec={} --cut %F
",
        desktop_exec_quote(executable_path)
    )
}

/// Renders the `Info.plist` of the `AlphaCut-maxxing.workflow` service bundle, stamped
/// with the crate version.
pub fn render_macos_info_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	<string>dev.studioyebisu.alphacut-maxxing.quickaction</string>
	<key>CFBundleName</key>
	<string>AlphaCut-maxxing</string>
	<key>CFBundleShortVersionString</key>
	<string>{}</string>
	<key>CFBundleVersion</key>
	<string>1</string>
	<key>LSMinimumSystemVersion</key>
	<string>14.0</string>
	<key>NSServices</key>
	<array>
		<dict>
			<key>NSBackgroundColorName</key>
			<string>background</string>
			<key>NSMenuItem</key>
			<dict>
				<key>default</key>
				<string>AlphaCut-maxxing</string>
			</dict>
			<key>NSIconName</key>
			<string>NSActionTemplate</string>
			<key>NSMessage</key>
			<string>runWorkflowAsService</string>
			<key>NSRequiredContext</key>
			<dict>
				<key>NSApplicationIdentifier</key>
				<string>com.apple.finder</string>
			</dict>
			<key>NSSendFileTypes</key>
			<array>
				<string>public.image</string>
			</array>
		</dict>
	</array>
</dict>
</plist>
"#,
        env!("CARGO_PKG_VERSION")
    )
}

/// Renders the Automator `document.wflow` that cuts the image files Finder hands to the
/// Quick Action. Inside an `.app` bundle the command launches the bundle with
/// `open -n -a <bundle> --args --cut "$@"`; a bare executable is backgrounded with its
/// output discarded so zsh never waits on it.
pub fn render_macos_workflow_xml(executable_path: &str) -> String {
    // Running the bare executable of an `.app` bundle synchronously hangs the workflow
    // and leaves its window unfocused; `open -n -a` returns immediately. A standalone
    // executable is backgrounded with its output discarded so zsh never waits on it.
    let command = if let Some(pos) = executable_path.find(".app/Contents/MacOS/") {
        let bundle = &executable_path[..pos + 4];
        format!(
            "open -n -a {} --args --cut \"$@\"",
            shell_single_quote(bundle)
        )
    } else {
        format!(
            "{} --cut \"$@\" >/dev/null 2>&1 &",
            shell_single_quote(executable_path)
        )
    };
    let command = xml_escape(&command);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>AMApplicationBuild</key>
	<string>523</string>
	<key>AMApplicationVersion</key>
	<string>2.10</string>
	<key>AMDocumentVersion</key>
	<string>2</string>
	<key>actions</key>
	<array>
		<dict>
			<key>action</key>
			<dict>
				<key>AMAccepts</key>
				<dict>
					<key>Container</key>
					<string>List</string>
					<key>Optional</key>
					<true/>
					<key>Types</key>
					<array>
						<string>com.apple.cocoa.string</string>
					</array>
				</dict>
				<key>AMActionVersion</key>
				<string>2.0.3</string>
				<key>AMApplication</key>
				<array>
					<string>Automator</string>
				</array>
				<key>AMParameterProperties</key>
				<dict>
					<key>COMMAND_STRING</key>
					<dict/>
					<key>CheckedForUserAppleScript</key>
					<dict/>
					<key>inputMethod</key>
					<dict/>
					<key>shell</key>
					<dict/>
					<key>source</key>
					<dict/>
				</dict>
				<key>AMProvides</key>
				<dict>
					<key>Container</key>
					<string>List</string>
					<key>Types</key>
					<array>
						<string>com.apple.cocoa.string</string>
					</array>
				</dict>
				<key>ActionBundlePath</key>
				<string>/System/Library/Automator/Run Shell Script.action</string>
				<key>ActionName</key>
				<string>Run Shell Script</string>
				<key>ActionParameters</key>
				<dict>
					<key>COMMAND_STRING</key>
					<string>{command}</string>
					<key>CheckedForUserAppleScript</key>
					<false/>
					<key>inputMethod</key>
					<integer>1</integer>
					<key>shell</key>
					<string>/bin/zsh</string>
					<key>source</key>
					<string></string>
				</dict>
				<key>BundleIdentifier</key>
				<string>com.apple.RunShellScript</string>
				<key>CFBundleVersion</key>
				<string>2.0.3</string>
				<key>CanShowSelectedItemsWhenRun</key>
				<false/>
				<key>CanShowWhenRun</key>
				<true/>
				<key>Category</key>
				<array>
					<string>AMCategoryUtilities</string>
				</array>
				<key>Class Name</key>
				<string>RunShellScriptAction</string>
				<key>InputUUID</key>
				<string>2C7E9A41-3F6B-4D58-8A0C-B1E24D6F739A</string>
				<key>Keywords</key>
				<array>
					<string>Shell</string>
				</array>
				<key>OutputUUID</key>
				<string>9A4D1B7E-5C23-4F86-AE91-D3B70F4C6E25</string>
				<key>UUID</key>
				<string>E5B0F2A6-9C1D-4E7A-B3F2-6D84C1A90E37</string>
				<key>UnlocalizedApplications</key>
				<array>
					<string>Automator</string>
				</array>
			</dict>
		</dict>
	</array>
	<key>connectors</key>
	<dict/>
	<key>workflowMetaData</key>
	<dict>
		<key>applicationBundleIDsByPath</key>
		<dict/>
		<key>applicationPaths</key>
		<array/>
		<key>inputTypeIdentifier</key>
		<string>com.apple.Automator.fileSystemObject.image</string>
		<key>outputTypeIdentifier</key>
		<string>com.apple.Automator.nothing</string>
		<key>presentationMode</key>
		<integer>15</integer>
		<key>processesInput</key>
		<integer>0</integer>
		<key>serviceInputTypeIdentifier</key>
		<string>com.apple.Automator.fileSystemObject.image</string>
		<key>serviceOutputTypeIdentifier</key>
		<string>com.apple.Automator.nothing</string>
		<key>serviceProcessesInput</key>
		<integer>0</integer>
		<key>systemImageName</key>
		<string>NSActionTemplate</string>
		<key>useAutomaticInputType</key>
		<integer>0</integer>
		<key>workflowTypeIdentifier</key>
		<string>com.apple.Automator.servicesMenu</string>
	</dict>
</dict>
</plist>
"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escape_replaces_special_characters() {
        assert_eq!(
            xml_escape("a & b < c > d \" e ' f"),
            "a &amp; b &lt; c &gt; d &quot; e &apos; f"
        );
        assert_eq!(xml_escape("plain text"), "plain text");
        assert_eq!(xml_escape("背景を透過"), "背景を透過");
    }

    #[test]
    fn shell_single_quote_wraps_paths_safely() {
        assert_eq!(
            shell_single_quote("/Applications/AlphaCut-maxxing.app"),
            "'/Applications/AlphaCut-maxxing.app'"
        );
        assert_eq!(shell_single_quote("O'Connor"), "'O'\\''Connor'");
        assert_eq!(shell_single_quote("$VAR"), "'$VAR'");
        assert_eq!(shell_single_quote("A & B"), "'A & B'");
        assert_eq!(shell_single_quote("/Users/山田/画像"), "'/Users/山田/画像'");
    }

    #[test]
    fn info_plist_declares_the_service_menu_entry() {
        let plist = render_macos_info_plist();
        assert!(plist.contains("<key>NSServices</key>"));
        assert!(plist.contains("<string>AlphaCut-maxxing</string>"));
        assert!(plist.contains("runWorkflowAsService"));
        assert!(plist.contains("public.image"));
        assert!(plist.contains("<string>dev.studioyebisu.alphacut-maxxing.quickaction</string>"));
        assert!(plist.contains("<string>14.0</string>"));
        assert!(plist.contains("<key>NSIconName</key>\n\t\t\t<string>NSActionTemplate</string>"));
        assert!(plist.contains(&format!(
            "<key>CFBundleShortVersionString</key>\n\t<string>{}</string>",
            env!("CARGO_PKG_VERSION")
        )));
    }

    #[test]
    fn workflow_xml_embeds_an_escaped_shell_command() {
        let xml = render_macos_workflow_xml("/Applications/Ben & Co's Cutout.app/ben3 cutout");
        assert!(xml.contains("<key>BundleIdentifier</key>"));
        assert!(xml.contains("com.apple.RunShellScript"));
        assert!(xml.contains("/bin/zsh"));
        assert!(xml.contains("&apos;/Applications/Ben &amp; Co"));
        assert!(xml.contains("--cut &quot;$@&quot;"));
        assert!(!xml.contains("--cut \"$@\""));
        assert!(!xml.contains("' --cut"));
        assert_eq!(xml.matches("com.apple.cocoa.string").count(), 2);
        assert!(xml.contains("com.apple.Automator.fileSystemObject.image"));
        assert!(xml.contains("&gt;/dev/null 2&gt;&amp;1 &amp;"));
    }

    #[test]
    fn workflow_xml_launches_app_bundle_with_open() {
        let xml = render_macos_workflow_xml(
            "/Applications/Ben & Co's Cutout.app/Contents/MacOS/alphacut-desktop",
        );
        assert!(xml.contains(
            "open -n -a &apos;/Applications/Ben &amp; Co&apos;\\&apos;&apos;s Cutout.app&apos; --args --cut &quot;$@&quot;"
        ));
        assert!(!xml.contains(">/dev/null"));
        assert!(!xml.contains("&gt;/dev/null"));
    }

    #[test]
    fn linux_desktop_entry_quotes_the_executable() {
        let entry = render_linux_desktop_entry("/home/Yamada Taro/bin/alphacut-desktop");
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("Type=Application"));
        assert!(entry.contains("Name=AlphaCut-maxxing"));
        assert!(entry.contains("Comment=Remove image backgrounds locally"));
        assert!(entry.contains("Exec=\"/home/Yamada Taro/bin/alphacut-desktop\" --cut %F"));
        assert!(entry.contains("Icon=alphacut-maxxing"));
        assert!(entry.contains("Terminal=false"));
        assert!(entry.contains("Categories=Graphics;Photography;Utility;"));
        assert!(entry.contains("MimeType=image/png;image/jpeg;image/webp;image/bmp;image/tiff;"));
    }

    #[test]
    fn linux_nautilus_script_launches_the_executable() {
        let script = render_linux_nautilus_script("/home/Yamada Taro/bin/alphacut-desktop");
        assert!(script.starts_with("#!/usr/bin/env sh\n"));
        assert!(script.contains("if [ \"$#\" -gt 0 ]; then"));
        assert!(
            script.contains(
                "'/home/Yamada Taro/bin/alphacut-desktop' --cut \"$@\" >/dev/null 2>&1 &"
            )
        );
        assert!(script.contains("'/home/Yamada Taro/bin/alphacut-desktop' >/dev/null 2>&1 &"));
    }

    #[test]
    fn linux_dolphin_service_menu_declares_the_action() {
        let menu = render_linux_dolphin_service_menu("/home/Yamada Taro/bin/alphacut-desktop");
        assert!(menu.contains("[Desktop Entry]"));
        assert!(menu.contains("Type=Service"));
        assert!(menu.contains("X-KDE-ServiceTypes=KonqPopupMenu/Plugin"));
        assert!(menu.contains("MimeType=image/png;image/jpeg;image/webp;image/bmp;image/tiff;"));
        assert!(menu.contains("Actions=AlphaCut;"));
        assert!(menu.contains("[Desktop Action AlphaCut]"));
        assert!(menu.contains("Name=AlphaCut-maxxing · Remove Background"));
        assert!(menu.contains("Icon=alphacut-maxxing"));
        assert!(menu.contains("Exec=\"/home/Yamada Taro/bin/alphacut-desktop\" --cut %F"));
    }

    #[test]
    fn desktop_exec_quote_wraps_reserved_characters_in_double_quotes() {
        assert_eq!(
            desktop_exec_quote("/opt/alphacut-desktop"),
            "/opt/alphacut-desktop"
        );
        assert_eq!(
            desktop_exec_quote("/opt/my apps/alphacut-desktop"),
            "\"/opt/my apps/alphacut-desktop\""
        );
        assert_eq!(desktop_exec_quote(""), "\"\"");
        assert_eq!(desktop_exec_quote("/opt/a$b"), "\"/opt/a\\$b\"");
        assert_eq!(
            desktop_exec_quote("/opt/100%/alphacut"),
            "/opt/100%%/alphacut"
        );
    }
}
