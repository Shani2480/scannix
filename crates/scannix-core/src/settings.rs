//! App settings (`~/.config/scannix/settings.json`) and workflow presets (`presets.json`).

use serde::{Deserialize, Serialize};

use crate::model::WorkflowPreset;

/// Everything the user can change in Settings or the first-run setup. The UI owns the scan
/// choices (`prefs`, kept as JSON so the inspector can grow without a schema change here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// The first-run setup was finished or skipped; it never shows again.
    pub setup_done: bool,
    /// "New: …" feature hints are shown.
    pub hints_enabled: bool,
    /// Hints the user has dismissed, by id.
    pub dismissed_hints: Vec<String>,
    /// Look for a newer version at start.
    pub check_updates: bool,
    /// Optional on-device AI models may be downloaded (asked in the setup; nothing is
    /// downloaded without this).
    pub ai_models: bool,
    /// The version whose "What's new" the user has seen (shown once after an update).
    pub last_seen_version: Option<String>,
    /// Inspector and appearance choices, owned by the UI.
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Unknown))]
    pub prefs: serde_json::Value,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            setup_done: false,
            hints_enabled: true,
            dismissed_hints: Vec::new(),
            check_updates: true,
            ai_models: false,
            last_seen_version: None,
            prefs: serde_json::Value::Null,
        }
    }
}

/// The presets file: the built-in ones until the user changes anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetList(pub Vec<WorkflowPreset>);

impl Default for PresetList {
    fn default() -> Self {
        Self(WorkflowPreset::builtin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"setupDone":true}"#).unwrap();
        assert!(s.setup_done);
        assert!(s.hints_enabled && s.check_updates && !s.ai_models);
        assert!(s.prefs.is_null());
    }

    #[test]
    fn presets_start_with_the_builtins_and_round_trip() {
        let p = PresetList::default();
        assert_eq!(p.0.len(), 3);
        let back: PresetList = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
    }
}
