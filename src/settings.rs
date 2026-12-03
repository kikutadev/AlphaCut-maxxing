//! Persistent desktop preferences for AlphaCut-maxxing, stored as formatted JSON in
//! the per-user application-data directory and replaced atomically on every save.

use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Background rendered behind the transparent preview.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PreviewBackground {
    #[default]
    Checkerboard,
    Dark,
    Light,
    Green,
}

/// How the original image and the cutout are compared in the preview pane.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompareMode {
    #[default]
    SideBySide,
    SplitSlider,
}

/// Everything the desktop app remembers between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppSettings {
    /// Inference backend selected in the settings pane.
    pub backend: crate::Backend,
    /// Optional path to a local model file overriding the bundled search order.
    pub model: Option<PathBuf>,
    /// Whether the flip ensemble is applied before averaging.
    pub flip_ensemble: bool,
    /// Cutout strength applied when compositing (`-100` softest to `100` sharpest).
    pub strength: i8,
    /// Preview background style.
    pub preview_bg: PreviewBackground,
    /// Preview comparison layout.
    pub compare_mode: CompareMode,
}

/// Platform-specific location of `settings.json`, or `None` when unavailable.
#[cfg(windows)]
pub fn config_path() -> Option<PathBuf> {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join("AlphaCut-maxxing").join("settings.json"))
}

#[cfg(target_os = "macos")]
pub fn config_path() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from).map(|dir| {
        dir.join("Library")
            .join("Application Support")
            .join("AlphaCut-maxxing")
            .join("settings.json")
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn config_path() -> Option<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|dir| dir.join("alphacut-maxxing").join("settings.json"))
}

/// Loads settings from `path`, falling back to the defaults for a missing or invalid
/// file and clamping out-of-range values into their supported ranges.
pub fn load_from(path: &Path) -> AppSettings {
    let mut loaded: AppSettings = fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    loaded.strength = loaded
        .strength
        .clamp(crate::MIN_STRENGTH, crate::MAX_STRENGTH);
    loaded
}

/// Loads settings from the platform configuration path.
pub fn load() -> AppSettings {
    config_path()
        .map(|path| load_from(&path))
        .unwrap_or_default()
}

/// Saves `settings` to `path`, creating parent directories and replacing the file
/// atomically through a temporary file.
pub fn save_to(path: &Path, settings: &AppSettings) -> Result<()> {
    let parent = path
        .parent()
        .context("Settings path has no parent directory")?;
    fs::create_dir_all(parent)
        .with_context(|| format!("Failed to create settings directory {}", parent.display()))?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".ben3-settings")
        .tempfile_in(parent)
        .context("Failed to create a temporary settings file")?;
    serde_json::to_writer_pretty(&mut temporary, settings)
        .context("Failed to serialize settings")?;
    temporary.flush().context("Failed to flush settings")?;
    temporary
        .as_file()
        .sync_all()
        .context("Failed to sync settings")?;
    temporary
        .persist(path)
        .context("Failed to replace the settings file")?;
    Ok(())
}

/// Saves `settings` to the platform configuration path.
pub fn save(settings: &AppSettings) -> Result<()> {
    let path = config_path().context("No configuration directory is available on this platform")?;
    save_to(&path, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_non_default_settings() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("nested").join("settings.json");
        let settings = AppSettings {
            backend: crate::Backend::Gpu,
            model: Some(PathBuf::from("models/isnet.fp16.onnx")),
            flip_ensemble: true,
            strength: 35,
            preview_bg: PreviewBackground::Green,
            compare_mode: CompareMode::SplitSlider,
        };
        save_to(&path, &settings)?;
        assert_eq!(load_from(&path), settings);
        Ok(())
    }

    #[test]
    fn clamps_out_of_range_strength_values() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("settings.json");
        fs::write(&path, r#"{"strength": 120}"#)?;
        assert_eq!(load_from(&path).strength, 100);
        fs::write(&path, r#"{"strength": -120}"#)?;
        assert_eq!(load_from(&path).strength, -100);
        Ok(())
    }

    #[test]
    fn overwrites_an_existing_settings_file() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("settings.json");
        save_to(&path, &AppSettings::default())?;
        let updated = AppSettings {
            flip_ensemble: true,
            preview_bg: PreviewBackground::Dark,
            ..AppSettings::default()
        };
        save_to(&path, &updated)?;
        assert_eq!(load_from(&path), updated);
        Ok(())
    }

    #[test]
    fn falls_back_to_defaults_for_missing_and_corrupt_files() -> Result<()> {
        assert_eq!(
            load_from(Path::new("definitely-missing/settings.json")),
            AppSettings::default()
        );
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("settings.json");
        fs::write(&path, "{ not json")?;
        assert_eq!(load_from(&path), AppSettings::default());
        Ok(())
    }
}
