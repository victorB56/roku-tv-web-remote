package com.multitv.remote.widget

import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import com.multitv.remote.data.DeviceStore
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.protocols.TvDriverRegistry
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

class TvQuickTileService : TileService() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onStartListening() {
        super.onStartListening()
        serviceScope.launch {
            val device = DeviceStore(applicationContext).getPreferences().activeDevice
            val tile = qsTile ?: return@launch
            if (device == null) {
                tile.label = "Control TV"
                tile.subtitle = "Sin TV"
                tile.state = Tile.STATE_UNAVAILABLE
            } else {
                val registry = TvDriverRegistry(applicationContext)
                val poweredOn = try {
                    registry.getLiveState(device).getOrNull()?.poweredOn ?: false
                } finally {
                    registry.close()
                }
                tile.label = "TV ${device.room}"
                tile.subtitle = if (poweredOn) "Encendida" else "En reposo"
                tile.state = if (poweredOn) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            }
            tile.updateTile()
        }
    }

    override fun onClick() {
        super.onClick()
        if (isLocked) {
            unlockAndRun { toggleActiveTvPower() }
        } else {
            toggleActiveTvPower()
        }
    }

    private fun toggleActiveTvPower() {
        serviceScope.launch {
            val device = DeviceStore(applicationContext).getPreferences().activeDevice ?: return@launch
            val tile = qsTile
            val wasActive = tile?.state == Tile.STATE_ACTIVE
            val registry = TvDriverRegistry(applicationContext)
            try {
                if (wasActive) {
                    registry.sendKey(device, RemoteKey.POWER_OFF)
                    tile?.state = Tile.STATE_INACTIVE
                    tile?.subtitle = "Apagando..."
                } else {
                    registry.wake(device)
                    registry.sendKey(device, RemoteKey.POWER_ON)
                    tile?.state = Tile.STATE_ACTIVE
                    tile?.subtitle = "Encendiendo..."
                }
                tile?.label = "TV ${device.room}"
                tile?.updateTile()
            } finally {
                registry.close()
            }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        serviceScope.cancel()
    }
}
