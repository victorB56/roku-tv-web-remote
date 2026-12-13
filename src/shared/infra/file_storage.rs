use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::sync::RwLock;

use crate::shared::domain::macros::MacroDefinition;
use crate::shared::domain::rca::{AppError, DiagnosticIncident};
use crate::shared::domain::tv_identity::{PersistedDevice, PersistedDevicesFile};
use crate::shared::infra::firetv_adb::generate_adb_keypair;
use crate::shared::ports::{AdbKeyPair, IconAsset, StoragePort};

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

    async fn load_devices_file(&self) -> Result<Option<PersistedDevicesFile>, AppError> {
        let v2_path = self.data_dir.join("devices.json");
        if let Some(existing) = self.read_json::<PersistedDevicesFile>(&v2_path).await? {
            return Ok(Some(existing));
        }

        // Transparent automatic migration: data/device.json (+ favorites.json + hidden_apps.json) -> data/devices.json
        // Preserves data/device.json intact as a safe backup.
        if let Some(v1) = self.load_device().await? {
            let favorites = self.load_favorites().await.unwrap_or_default();
            let hidden_apps = self.load_hidden_apps().await.unwrap_or_default();
            let migrated = PersistedDevicesFile::from_v1(v1, favorites, hidden_apps);
            self.write_json_atomic(&v2_path, &migrated).await?;
            return Ok(Some(migrated));
        }

        Ok(None)
    }

    async fn save_devices_file(&self, file: &PersistedDevicesFile) -> Result<(), AppError> {
        self.write_json_atomic(&self.data_dir.join("devices.json"), file)
            .await
    }

    async fn load_or_create_adb_keys(&self) -> Result<AdbKeyPair, AppError> {
        self.ensure_dirs().await?;
        let priv_path = self.data_dir.join("adbkey");
        let pub_path = self.data_dir.join("adbkey.pub");

        if let (Ok(priv_pem), Ok(pub_b64)) = (
            tokio::fs::read_to_string(&priv_path).await,
            tokio::fs::read_to_string(&pub_path).await,
        ) {
            if !priv_pem.trim().is_empty() && !pub_b64.trim().is_empty() {
                return Ok(AdbKeyPair {
                    private_pem: priv_pem,
                    public_android_b64: pub_b64.trim().to_string(),
                });
            }
        }

        let generated = generate_adb_keypair()?;
        let priv_tmp = self.data_dir.join("adbkey.tmp");
        let pub_tmp = self.data_dir.join("adbkey.pub.tmp");

        tokio::fs::write(&priv_tmp, generated.private_pem.as_bytes())
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::storage_io_error(
                    &priv_tmp.display().to_string(),
                    e.to_string(),
                ))
            })?;
        tokio::fs::rename(&priv_tmp, &priv_path)
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::storage_io_error(
                    &priv_path.display().to_string(),
                    e.to_string(),
                ))
            })?;

        tokio::fs::write(&pub_tmp, format!("{}\n", generated.public_android_b64))
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::storage_io_error(
                    &pub_tmp.display().to_string(),
                    e.to_string(),
                ))
            })?;
        tokio::fs::rename(&pub_tmp, &pub_path)
            .await
            .map_err(|e| {
                AppError::from(DiagnosticIncident::storage_io_error(
                    &pub_path.display().to_string(),
                    e.to_string(),
                ))
            })?;

        Ok(generated)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::domain::tv_identity::{DeviceKind, DiscoveryMethod, DEVICES_SCHEMA_VERSION};

    #[tokio::test]
    async fn migrates_v1_device_json_to_v2_without_deleting_v1() {
        let dir = std::env::temp_dir().join(format!("roku_web_mig_{}", uuid::Uuid::new_v4()));
        let storage = FileStorage::new(dir.clone());

        let v1 = PersistedDevice {
            ip: "192.168.1.100".to_string(),
            mac: Some("aa:bb:cc:dd:ee:01".to_string()),
            serial: Some("ROKU_SER_01".to_string()),
            friendly_name: Some("Hisense Roku TV".to_string()),
            model_name: Some("40H4+".to_string()),
            room: Some("Recámara principal".to_string()),
            last_discovery_method: DiscoveryMethod::ManualSetup,
            updated_at: "2026-12-13T06:00:00Z".to_string(),
        };
        storage.save_device(&v1).await.unwrap();
        storage
            .save_favorites(&["837".to_string(), "12".to_string()])
            .await
            .unwrap();
        storage
            .save_hidden_apps(&["99999".to_string()])
            .await
            .unwrap();

        let migrated = storage.load_devices_file().await.unwrap().unwrap();
        assert_eq!(migrated.schema_version, DEVICES_SCHEMA_VERSION);
        assert_eq!(migrated.devices.len(), 1);
        assert_eq!(migrated.devices[0].kind, DeviceKind::RokuEcp);
        assert_eq!(migrated.devices[0].favorites, vec!["837", "12"]);
        assert_eq!(migrated.devices[0].hidden_apps, vec!["99999"]);
        assert_eq!(
            migrated.active_device_id.as_deref(),
            Some("roku-recamara-principal")
        );

        // Both v1 backup and v2 file exist
        assert!(dir.join("device.json").exists());
        assert!(dir.join("devices.json").exists());

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[tokio::test]
    async fn creates_and_reloads_adb_keypair_persistently() {
        let dir = std::env::temp_dir().join(format!("roku_web_adb_{}", uuid::Uuid::new_v4()));
        let storage = FileStorage::new(dir.clone());

        let kp1 = storage.load_or_create_adb_keys().await.unwrap();
        let kp2 = storage.load_or_create_adb_keys().await.unwrap();
        assert_eq!(kp1.private_pem, kp2.private_pem);
        assert_eq!(kp1.public_android_b64, kp2.public_android_b64);
        assert!(dir.join("adbkey").exists());
        assert!(dir.join("adbkey.pub").exists());

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
