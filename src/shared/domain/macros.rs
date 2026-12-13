use serde::{Deserialize, Serialize};

use crate::shared::domain::catalog::ActiveApp;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::remote_keys::RemoteKey;
use crate::shared::domain::tv_identity::DeviceKind;

fn default_repeat() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroStep {
    pub key: RemoteKey,
    pub delay_after_ms: u64,
    #[serde(default = "default_repeat")]
    pub repeat: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroDefinition {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub steps: Vec<MacroStep>,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub target_kind: Option<DeviceKind>,
}

impl MacroDefinition {
    /// Returns `true` if any step in this macro presses `Info` (`*`).
    pub fn uses_info_key(&self) -> bool {
        self.steps.iter().any(|s| s.key == RemoteKey::Info)
    }

    /// Returns `true` if this macro can run on `kind` (`None` means compatible with all devices).
    pub fn is_compatible_with(&self, kind: DeviceKind) -> bool {
        self.target_kind.is_none_or(|t| t == kind)
    }
}

/// Prevents running `Info (*)` picture/audio macros while the TV is on Roku Home
/// (where `*` opens channel options instead of Picture/Audio settings).
pub struct HomeScreenGuard;

impl HomeScreenGuard {
    pub fn check(macro_def: &MacroDefinition, active_app: &ActiveApp) -> Result<(), AppError> {
        if macro_def.uses_info_key() && active_app.is_roku_home() {
            return Err(DiagnosticIncident::macro_guard_roku_home(&macro_def.name).into());
        }
        Ok(())
    }
}

/// Calibrated seed macros for Hisense Roku TV 40H4+ (Roku OS 16.0.4 `Info (*)` Options sidebar).
pub fn default_seed_macros() -> Vec<MacroDefinition> {
    vec![
        MacroDefinition {
            id: "picture-night".to_string(),
            name: "Brillo Noche (Más oscuro)".to_string(),
            description: "Abre menú * → Ajustes de imagen → Brillo de TV → sube 4 opciones hasta Más oscuro y cierra.".to_string(),
            category: "picture".to_string(),
            builtin: true,
            target_kind: Some(DeviceKind::RokuEcp),
            steps: vec![
                MacroStep { key: RemoteKey::Info, delay_after_ms: 850, repeat: 1 },
                MacroStep { key: RemoteKey::Select, delay_after_ms: 550, repeat: 2 },
                MacroStep { key: RemoteKey::Up, delay_after_ms: 350, repeat: 4 },
                MacroStep { key: RemoteKey::Select, delay_after_ms: 550, repeat: 1 },
                MacroStep { key: RemoteKey::Back, delay_after_ms: 350, repeat: 2 },
            ],
        },
        MacroDefinition {
            id: "picture-bright".to_string(),
            name: "Brillo Día (Más brillante)".to_string(),
            description: "Abre menú * → Ajustes de imagen → Brillo de TV → baja 4 opciones hasta Más brillante y cierra.".to_string(),
            category: "picture".to_string(),
            builtin: true,
            target_kind: Some(DeviceKind::RokuEcp),
            steps: vec![
                MacroStep { key: RemoteKey::Info, delay_after_ms: 850, repeat: 1 },
                MacroStep { key: RemoteKey::Select, delay_after_ms: 550, repeat: 2 },
                MacroStep { key: RemoteKey::Down, delay_after_ms: 350, repeat: 4 },
                MacroStep { key: RemoteKey::Select, delay_after_ms: 550, repeat: 1 },
                MacroStep { key: RemoteKey::Back, delay_after_ms: 350, repeat: 2 },
            ],
        },
        MacroDefinition {
            id: "picture-cinema".to_string(),
            name: "Modo Imagen Cine".to_string(),
            description: "Abre menú * → Ajustes de imagen → baja a Modo de imagen, cambia preset y cierra.".to_string(),
            category: "picture".to_string(),
            builtin: true,
            target_kind: Some(DeviceKind::RokuEcp),
            steps: vec![
                MacroStep { key: RemoteKey::Info, delay_after_ms: 850, repeat: 1 },
                MacroStep { key: RemoteKey::Select, delay_after_ms: 550, repeat: 1 },
                MacroStep { key: RemoteKey::Down, delay_after_ms: 350, repeat: 1 },
                MacroStep { key: RemoteKey::Right, delay_after_ms: 350, repeat: 1 },
                MacroStep { key: RemoteKey::Back, delay_after_ms: 350, repeat: 2 },
            ],
        },
        MacroDefinition {
            id: "audio-night".to_string(),
            name: "Audio Modo Nocturno".to_string(),
            description: "Abre menú * → Ajustes de sonido → Nivelación de volumen / Modo Noche y cierra.".to_string(),
            category: "audio".to_string(),
            builtin: true,
            target_kind: Some(DeviceKind::RokuEcp),
            steps: vec![
                MacroStep { key: RemoteKey::Info, delay_after_ms: 850, repeat: 1 },
                MacroStep { key: RemoteKey::Down, delay_after_ms: 350, repeat: 1 },
                MacroStep { key: RemoteKey::Select, delay_after_ms: 550, repeat: 1 },
                MacroStep { key: RemoteKey::Down, delay_after_ms: 350, repeat: 1 },
                MacroStep { key: RemoteKey::Right, delay_after_ms: 350, repeat: 1 },
                MacroStep { key: RemoteKey::Back, delay_after_ms: 350, repeat: 2 },
            ],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::catalog::AppKind;
    use crate::shared::domain::rca::RootCauseCode;

    #[test]
    fn home_screen_guard_blocks_info_macro_on_roku_home() {
        let macros = default_seed_macros();
        let night = &macros[0];
        assert!(night.uses_info_key());

        let home = ActiveApp {
            id: None,
            name: "Roku".to_string(),
            kind: None,
            app_type: None,
            ui_location: None,
        };
        let err = HomeScreenGuard::check(night, &home).unwrap_err();
        assert_eq!(err.incident().code, RootCauseCode::MacroGuardRokuHome);
    }

    #[test]
    fn home_screen_guard_allows_info_macro_inside_app_or_hdmi() {
        let macros = default_seed_macros();
        let night = &macros[0];

        let hdmi2 = ActiveApp {
            id: Some("tvinput.hdmi2".to_string()),
            name: "HDMI 2 · Amazon Fire T".to_string(),
            kind: Some(AppKind::TvInput),
            app_type: Some("tvin".to_string()),
            ui_location: Some("tvinput.hdmi2".to_string()),
        };
        assert!(HomeScreenGuard::check(night, &hdmi2).is_ok());
    }

    #[test]
    fn home_screen_guard_allows_non_info_macro_on_roku_home() {
        let nav_macro = MacroDefinition {
            id: "go-home".to_string(),
            name: "Ir a Inicio".to_string(),
            description: "Solo navega".to_string(),
            category: "custom".to_string(),
            builtin: false,
            target_kind: None,
            steps: vec![MacroStep {
                key: RemoteKey::Home,
                delay_after_ms: 200,
                repeat: 1,
            }],
        };
        let home = ActiveApp {
            id: None,
            name: "Roku".to_string(),
            kind: None,
            app_type: None,
            ui_location: None,
        };
        assert!(HomeScreenGuard::check(&nav_macro, &home).is_ok());
    }

    #[test]
    fn seed_macros_use_roku_os16_calibrated_timings() {
        let macros = default_seed_macros();
        let night = macros.iter().find(|m| m.id == "picture-night").unwrap();
        assert_eq!(night.steps[0].key, RemoteKey::Info);
        assert_eq!(night.steps[0].delay_after_ms, 850);
        assert_eq!(night.steps[1].key, RemoteKey::Select);
        assert_eq!(night.steps[1].repeat, 2);
        assert_eq!(night.steps[1].delay_after_ms, 550);
        assert_eq!(night.steps[2].key, RemoteKey::Up);
        assert_eq!(night.steps[2].repeat, 4);
        assert_eq!(night.steps[2].delay_after_ms, 350);
        assert_eq!(night.steps[3].key, RemoteKey::Select);
        assert_eq!(night.steps[3].delay_after_ms, 550);
        assert_eq!(night.steps[4].key, RemoteKey::Back);
        assert_eq!(night.steps[4].repeat, 2);
        assert_eq!(night.steps[4].delay_after_ms, 350);

        let bright = macros.iter().find(|m| m.id == "picture-bright").unwrap();
        assert_eq!(bright.steps[1].key, RemoteKey::Select);
        assert_eq!(bright.steps[1].repeat, 2);
        assert_eq!(bright.steps[2].key, RemoteKey::Down);
        assert_eq!(bright.steps[2].repeat, 4);
        assert_eq!(bright.steps[4].key, RemoteKey::Back);
        assert_eq!(bright.steps[4].repeat, 2);

        let cinema = macros.iter().find(|m| m.id == "picture-cinema").unwrap();
        assert_eq!(cinema.steps[1].key, RemoteKey::Select);
        assert_eq!(cinema.steps[4].key, RemoteKey::Back);
        assert_eq!(cinema.steps[4].repeat, 2);

        let audio = macros.iter().find(|m| m.id == "audio-night").unwrap();
        assert_eq!(audio.steps[2].key, RemoteKey::Select);
        assert_eq!(audio.steps[5].key, RemoteKey::Back);
        assert_eq!(audio.steps[5].repeat, 2);
    }
}
