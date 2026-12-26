package com.multitv.remote.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import com.multitv.remote.data.model.AppearanceSettings
import com.multitv.remote.data.model.DefaultMacros
import com.multitv.remote.data.model.MacroDefinition
import com.multitv.remote.data.model.TvDevice
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.IOException

private val Context.multiTvDataStore: DataStore<Preferences> by preferencesDataStore(
    name = "multitv_remote_prefs"
)

data class AppPreferences(
    val devices: List<TvDevice> = emptyList(),
    val activeDeviceId: String? = null,
    val easyModeEnabled: Boolean = false,
    val macros: List<MacroDefinition> = DefaultMacros.seed(),
    val appearance: AppearanceSettings = AppearanceSettings()
) {
    val activeDevice: TvDevice?
        get() = devices.firstOrNull { it.id == activeDeviceId } ?: devices.firstOrNull()
}

class DeviceStore(private val context: Context) {

    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        isLenient = true
    }

    private object Keys {
        val DEVICES_JSON = stringPreferencesKey("devices_json")
        val ACTIVE_DEVICE_ID = stringPreferencesKey("active_device_id")
        val EASY_MODE_ENABLED = booleanPreferencesKey("easy_mode_enabled")
        val MACROS_JSON = stringPreferencesKey("macros_json")
        val APPEARANCE_JSON = stringPreferencesKey("appearance_json")
    }

    val preferencesFlow: Flow<AppPreferences> = context.multiTvDataStore.data
        .catch { exception ->
            if (exception is IOException) {
                emit(emptyPreferences())
            } else {
                throw exception
            }
        }
        .map { prefs -> decodePreferences(prefs) }

    suspend fun getPreferences(): AppPreferences = preferencesFlow.first()

    suspend fun upsertDevice(device: TvDevice, setAsActive: Boolean = false) {
        context.multiTvDataStore.edit { prefs ->
            val current = decodeDevices(prefs[Keys.DEVICES_JSON]).toMutableList()
            val index = current.indexOfFirst { it.id == device.id }
            if (index >= 0) {
                current[index] = device
            } else {
                current.add(device)
            }
            prefs[Keys.DEVICES_JSON] = encodeDevices(current)
            if (setAsActive || prefs[Keys.ACTIVE_DEVICE_ID].isNullOrBlank()) {
                prefs[Keys.ACTIVE_DEVICE_ID] = device.id
            }
        }
    }

    suspend fun removeDevice(deviceId: String) {
        context.multiTvDataStore.edit { prefs ->
            val updated = decodeDevices(prefs[Keys.DEVICES_JSON]).filterNot { it.id == deviceId }
            prefs[Keys.DEVICES_JSON] = encodeDevices(updated)
            if (prefs[Keys.ACTIVE_DEVICE_ID] == deviceId) {
                val nextId = updated.firstOrNull()?.id
                if (nextId != null) {
                    prefs[Keys.ACTIVE_DEVICE_ID] = nextId
                } else {
                    prefs.remove(Keys.ACTIVE_DEVICE_ID)
                }
            }
        }
    }

    suspend fun setActiveDevice(deviceId: String) {
        context.multiTvDataStore.edit { prefs ->
            prefs[Keys.ACTIVE_DEVICE_ID] = deviceId
        }
    }

    suspend fun cycleActiveDevice(): TvDevice? {
        var selected: TvDevice? = null
        context.multiTvDataStore.edit { prefs ->
            val devices = decodeDevices(prefs[Keys.DEVICES_JSON])
            if (devices.isEmpty()) return@edit
            val currentId = prefs[Keys.ACTIVE_DEVICE_ID]
            val currentIndex = devices.indexOfFirst { it.id == currentId }
            val nextIndex = if (currentIndex < 0) 0 else (currentIndex + 1) % devices.size
            val nextDevice = devices[nextIndex]
            prefs[Keys.ACTIVE_DEVICE_ID] = nextDevice.id
            selected = nextDevice
        }
        return selected
    }

    suspend fun setEasyModeEnabled(enabled: Boolean) {
        context.multiTvDataStore.edit { prefs ->
            prefs[Keys.EASY_MODE_ENABLED] = enabled
        }
    }

    suspend fun updateAppearance(transform: (AppearanceSettings) -> AppearanceSettings) {
        context.multiTvDataStore.edit { prefs ->
            val current = decodeAppearance(prefs[Keys.APPEARANCE_JSON])
            val updated = transform(current)
            prefs[Keys.APPEARANCE_JSON] = json.encodeToString(updated)
        }
    }

    suspend fun updatePairingCredentials(
        deviceId: String,
        paired: Boolean,
        clientKey: String? = null,
        clientToken: String? = null,
        mac: String? = null
    ) {
        updateDevice(deviceId) { device ->
            device.copy(
                paired = paired,
                clientKey = clientKey ?: device.clientKey,
                clientToken = clientToken ?: device.clientToken,
                mac = if (!mac.isNullOrBlank()) mac else device.mac
            )
        }
    }

    suspend fun updateActiveInput(deviceId: String, activeInput: String) {
        updateDevice(deviceId) { it.copy(activeInput = activeInput) }
    }

    suspend fun updateAppOrder(deviceId: String, appOrder: List<String>) {
        updateDevice(deviceId) { it.copy(appOrder = appOrder.distinct()) }
    }

    suspend fun toggleFavorite(deviceId: String, appId: String) {
        updateDevice(deviceId) { device ->
            val next = if (appId in device.favorites) {
                device.favorites - appId
            } else {
                device.favorites + appId
            }
            device.copy(favorites = next)
        }
    }

    suspend fun setFavorites(deviceId: String, favorites: List<String>) {
        updateDevice(deviceId) { it.copy(favorites = favorites.distinct()) }
    }

    suspend fun toggleHiddenApp(deviceId: String, appId: String) {
        updateDevice(deviceId) { device ->
            val next = if (appId in device.hiddenApps) {
                device.hiddenApps - appId
            } else {
                device.hiddenApps + appId
            }
            device.copy(hiddenApps = next)
        }
    }

    suspend fun setHiddenApps(deviceId: String, hiddenApps: List<String>) {
        updateDevice(deviceId) { it.copy(hiddenApps = hiddenApps.distinct()) }
    }

    suspend fun setEasyAppsLimit(deviceId: String, limit: Int) {
        updateDevice(deviceId) { it.copy(easyAppsLimit = limit.coerceAtLeast(0)) }
    }

    suspend fun updateDeviceIp(deviceId: String, newIp: String, newMac: String? = null) {
        updateDevice(deviceId) { device ->
            device.copy(
                ip = newIp,
                mac = if (!newMac.isNullOrBlank()) newMac else device.mac
            )
        }
    }

    suspend fun upsertMacro(macro: MacroDefinition) {
        context.multiTvDataStore.edit { prefs ->
            val current = decodeMacros(prefs[Keys.MACROS_JSON]).toMutableList()
            val idx = current.indexOfFirst { it.id == macro.id }
            if (idx >= 0) current[idx] = macro else current.add(0, macro)
            prefs[Keys.MACROS_JSON] = json.encodeToString(current)
        }
    }

    suspend fun deleteMacro(macroId: String) {
        context.multiTvDataStore.edit { prefs ->
            val updated = decodeMacros(prefs[Keys.MACROS_JSON]).filterNot { it.id == macroId }
            prefs[Keys.MACROS_JSON] = json.encodeToString(updated)
        }
    }

    suspend fun resetBuiltInMacros() {
        context.multiTvDataStore.edit { prefs ->
            val custom = decodeMacros(prefs[Keys.MACROS_JSON]).filterNot { it.isBuiltIn }
            val merged = DefaultMacros.seed() + custom
            prefs[Keys.MACROS_JSON] = json.encodeToString(merged)
        }
    }

    private suspend fun updateDevice(
        deviceId: String,
        transform: (TvDevice) -> TvDevice
    ) {
        context.multiTvDataStore.edit { prefs ->
            val current = decodeDevices(prefs[Keys.DEVICES_JSON])
            val updated = current.map { device ->
                if (device.id == deviceId) transform(device) else device
            }
            prefs[Keys.DEVICES_JSON] = encodeDevices(updated)
        }
    }

    private fun decodePreferences(prefs: Preferences): AppPreferences {
        val devices = decodeDevices(prefs[Keys.DEVICES_JSON])
        val activeId = prefs[Keys.ACTIVE_DEVICE_ID]?.takeIf { id ->
            devices.any { it.id == id }
        } ?: devices.firstOrNull()?.id
        return AppPreferences(
            devices = devices,
            activeDeviceId = activeId,
            easyModeEnabled = prefs[Keys.EASY_MODE_ENABLED] ?: false,
            macros = decodeMacros(prefs[Keys.MACROS_JSON]),
            appearance = decodeAppearance(prefs[Keys.APPEARANCE_JSON])
        )
    }

    private fun decodeAppearance(raw: String?): AppearanceSettings {
        if (raw.isNullOrBlank()) return AppearanceSettings()
        return runCatching { json.decodeFromString<AppearanceSettings>(raw) }
            .getOrDefault(AppearanceSettings())
    }

    private fun decodeMacros(raw: String?): List<MacroDefinition> {
        if (raw == null) return DefaultMacros.seed()
        return runCatching { json.decodeFromString<List<MacroDefinition>>(raw) }
            .getOrDefault(DefaultMacros.seed())
    }

    private fun encodeDevices(devices: List<TvDevice>): String {
        val encrypted = devices.map { device ->
            device.copy(
                clientKey = if (device.clientKey.isNotBlank()) {
                    SecretVault.encryptSecret(device.clientKey)
                } else {
                    device.clientKey
                },
                clientToken = if (device.clientToken.isNotBlank()) {
                    SecretVault.encryptSecret(device.clientToken)
                } else {
                    device.clientToken
                }
            )
        }
        return json.encodeToString(encrypted)
    }

    private fun decodeDevices(raw: String?): List<TvDevice> {
        if (raw.isNullOrBlank()) return emptyList()
        return runCatching {
            json.decodeFromString<List<TvDevice>>(raw).map { device ->
                device.copy(
                    clientKey = if (device.clientKey.isNotBlank()) {
                        SecretVault.decryptSecret(device.clientKey)
                    } else {
                        device.clientKey
                    },
                    clientToken = if (device.clientToken.isNotBlank()) {
                        SecretVault.decryptSecret(device.clientToken)
                    } else {
                        device.clientToken
                    }
                )
            }
        }.getOrDefault(emptyList())
    }
}
