use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::sync::RwLock;

use crate::shared::domain::macros::MacroDefinition;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::PersistedDevice;
use crate::shared::ports::{IconAsset, StoragePort};

pub struct FileStorage {
    data_dir: PathBuf,
    icons_dir: PathBuf,
    icon_ram_cache: RwLock<HashMap<String, IconAsset>>,
}

impl FileStorage {
    pub fn new(data_dir: PathBuf) -> Self {
        let icons_dir = data_dir.join("icons");
        Self {
            data_dir,
            icons_dir,
            icon_ram_cache: RwLock::new(HashMap::new()),
        }
    }

    async fn ensure_dirs(&self) -> Result<(), AppError> {
        tokio::fs::create_dir_all(&self.icons_dir)
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::storage_io_error(
                    &self.icons_dir.display().to_string(),
                    e.to_string(),
                ))
            })
    }

    async fn read_json<T: DeserializeOwned>(&self, path: &Path) -> Result<Option<T>, AppError> {
        match tokio::fs::read(path).await {
            Ok(bytes) => {
                let parsed = serde_json::from_slice(&bytes).map_err(|e| {
                    AppError::from(DiagnosticIncident::storage_io_error(
                        &path.display().to_string(),
                        format!("JSON corrupto: {e}"),
                    ))
                })?;
                Ok(Some(parsed))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(DiagnosticIncident::storage_io_error(
                &path.display().to_string(),
                e.to_string(),
            )
            .into()),
        }
    }

    async fn write_json_atomic<T: Serialize>(&self, path: &Path, value: &T) -> Result<(), AppError> {
        self.ensure_dirs().await?;
        let bytes = serde_json::to_vec_pretty(value).map_err(|e| {
            AppError::from(DiagnosticIncident::storage_io_error(
                &path.display().to_string(),
                e.to_string(),
            ))
        })?;
        let tmp_path = path.with_extension("json.tmp");
        tokio::fs::write(&tmp_path, bytes).await.map_err(|e| {
            AppError::from(DiagnosticIncident::storage_io_error(
                &tmp_path.display().to_string(),
                e.to_string(),
            ))
        })?;
        tokio::fs::rename(&tmp_path, path).await.map_err(|e| {
            AppError::from(DiagnosticIncident::storage_io_error(
                &path.display().to_string(),
                e.to_string(),
            ))
        })?;
        Ok(())
    }

    fn sanitize_app_id(app_id: &str) -> String {
        app_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }
}

#[async_trait]
impl StoragePort for FileStorage {
    async fn load_device(&self) -> Result<Option<PersistedDevice>, AppError> {
        self.read_json(&self.data_dir.join("device.json")).await
    }

    async fn save_device(&self, device: &PersistedDevice) -> Result<(), AppError> {
        self.write_json_atomic(&self.data_dir.join("device.json"), device)
            .await
    }

    async fn load_favorites(&self) -> Result<Vec<String>, AppError> {
        Ok(self
            .read_json(&self.data_dir.join("favorites.json"))
            .await?
            .unwrap_or_default())
    }

    async fn save_favorites(&self, favorites: &[String]) -> Result<(), AppError> {
        self.write_json_atomic(&self.data_dir.join("favorites.json"), &favorites)
            .await
    }

    async fn load_hidden_apps(&self) -> Result<Vec<String>, AppError> {
        Ok(self
            .read_json(&self.data_dir.join("hidden_apps.json"))
            .await?
            .unwrap_or_default())
    }

    async fn save_hidden_apps(&self, hidden: &[String]) -> Result<(), AppError> {
        self.write_json_atomic(&self.data_dir.join("hidden_apps.json"), &hidden)
            .await
    }

    async fn load_macros(&self) -> Result<Option<Vec<MacroDefinition>>, AppError> {
        self.read_json(&self.data_dir.join("macros.json")).await
    }

    async fn save_macros(&self, macros: &[MacroDefinition]) -> Result<(), AppError> {
        self.write_json_atomic(&self.data_dir.join("macros.json"), &macros)
            .await
    }

    async fn get_cached_icon(&self, app_id: &str) -> Result<Option<IconAsset>, AppError> {
        let key = Self::sanitize_app_id(app_id);
        if let Some(asset) = self.icon_ram_cache.read().await.get(&key).cloned() {
            return Ok(Some(asset));
        }

        for (ext, ct) in [("webp", "image/webp"), ("png", "image/png"), ("jpg", "image/jpeg")] {
            let path = self.icons_dir.join(format!("{key}.{ext}"));
            if let Ok(bytes) = tokio::fs::read(&path).await {
                let asset = IconAsset {
                    bytes,
                    content_type: ct.to_string(),
                };
                self.icon_ram_cache
                    .write()
                    .await
                    .insert(key, asset.clone());
                return Ok(Some(asset));
            }
        }
        Ok(None)
    }

    async fn put_cached_icon(&self, app_id: &str, icon: &IconAsset) -> Result<(), AppError> {
        let key = Self::sanitize_app_id(app_id);
        self.icon_ram_cache
            .write()
            .await
            .insert(key.clone(), icon.clone());

        self.ensure_dirs().await?;
        let ext = match icon.content_type.as_str() {
            "image/webp" => "webp",
            "image/jpeg" => "jpg",
            _ => "png",
        };
        let path = self.icons_dir.join(format!("{key}.{ext}"));
        let tmp_path = self.icons_dir.join(format!("{key}.{ext}.tmp"));
        tokio::fs::write(&tmp_path, &icon.bytes).await.map_err(|e| {
            AppError::from(DiagnosticIncident::storage_io_error(
                &tmp_path.display().to_string(),
                e.to_string(),
            ))
        })?;
        tokio::fs::rename(&tmp_path, &path).await.map_err(|e| {
            AppError::from(DiagnosticIncident::storage_io_error(
                &path.display().to_string(),
                e.to_string(),
            ))
        })?;
        Ok(())
    }

    async fn icon_cache_count(&self) -> usize {
        self.icon_ram_cache.read().await.len()
    }
}
