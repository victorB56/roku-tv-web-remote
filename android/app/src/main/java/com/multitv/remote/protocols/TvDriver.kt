package com.multitv.remote.protocols

import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvApp
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.data.model.VideoInput

enum class PairingMode {
    PROMPT,
    PIN
}

sealed class PairingResult {
    data class Paired(
        val clientKey: String = "",
        val clientToken: String = "",
        val mac: String = ""
    ) : PairingResult()

    data class PinRequired(
        val length: Int,
        val isHex: Boolean = false,
        val promptMessage: String = ""
    ) : PairingResult()

    data class PromptPending(
        val message: String = ""
    ) : PairingResult()

    data class Failed(
        val reason: String,
        val cause: Throwable? = null
    ) : PairingResult()
}

interface TvDriver {
    val brand: TvBrand

    suspend fun startPairing(
        device: TvDevice,
        mode: PairingMode = PairingMode.PIN
    ): PairingResult

    suspend fun completePairing(
        device: TvDevice,
        pin: String
    ): PairingResult

    suspend fun sendKey(device: TvDevice, key: RemoteKey): Result<Unit>

    suspend fun sendText(device: TvDevice, text: String): Result<Unit>

    suspend fun setVolume(device: TvDevice, volume: Int): Result<Unit>

    suspend fun getApps(device: TvDevice): Result<List<TvApp>>

    suspend fun launchApp(device: TvDevice, appId: String): Result<Unit>

    suspend fun getInputs(device: TvDevice): Result<List<VideoInput>>

    suspend fun switchInput(device: TvDevice, inputId: String): Result<Unit>

    suspend fun getLiveState(device: TvDevice): Result<TvLiveState>

    suspend fun wake(device: TvDevice): Result<Unit>

    suspend fun movePointer(device: TvDevice, dx: Float, dy: Float): Result<Unit> =
        Result.success(Unit)

    suspend fun clickPointer(device: TvDevice): Result<Unit> =
        Result.success(Unit)

    suspend fun scrollPointer(device: TvDevice, dx: Float, dy: Float): Result<Unit> =
        Result.success(Unit)

    fun disconnect(deviceId: String) {}

    fun close() {}
}

interface TvDriverDispatcher {
    fun driverFor(brand: TvBrand): TvDriver

    suspend fun startPairing(
        device: TvDevice,
        mode: PairingMode = PairingMode.PIN
    ): PairingResult = driverFor(device.brand).startPairing(device, mode)

    suspend fun completePairing(
        device: TvDevice,
        pin: String
    ): PairingResult = driverFor(device.brand).completePairing(device, pin)

    suspend fun sendKey(device: TvDevice, key: RemoteKey): Result<Unit> =
        driverFor(device.brand).sendKey(device, key)

    suspend fun sendText(device: TvDevice, text: String): Result<Unit> =
        driverFor(device.brand).sendText(device, text)

    suspend fun setVolume(device: TvDevice, volume: Int): Result<Unit> =
        driverFor(device.brand).setVolume(device, volume)

    suspend fun getApps(device: TvDevice): Result<List<TvApp>> =
        driverFor(device.brand).getApps(device)

    suspend fun launchApp(device: TvDevice, appId: String): Result<Unit> =
        driverFor(device.brand).launchApp(device, appId)

    suspend fun getInputs(device: TvDevice): Result<List<VideoInput>> =
        driverFor(device.brand).getInputs(device)

    suspend fun switchInput(device: TvDevice, inputId: String): Result<Unit> =
        driverFor(device.brand).switchInput(device, inputId)

    suspend fun getLiveState(device: TvDevice): Result<TvLiveState> =
        driverFor(device.brand).getLiveState(device)

    suspend fun wake(device: TvDevice): Result<Unit> =
        driverFor(device.brand).wake(device)

    suspend fun movePointer(device: TvDevice, dx: Float, dy: Float): Result<Unit> =
        driverFor(device.brand).movePointer(device, dx, dy)

    suspend fun clickPointer(device: TvDevice): Result<Unit> =
        driverFor(device.brand).clickPointer(device)

    suspend fun scrollPointer(device: TvDevice, dx: Float, dy: Float): Result<Unit> =
        driverFor(device.brand).scrollPointer(device, dx, dy)

    fun disconnect(deviceId: String)

    fun close()
}
