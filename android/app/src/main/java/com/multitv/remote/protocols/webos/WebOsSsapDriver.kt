package com.multitv.remote.protocols.webos

import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvApp
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.data.model.VideoInput
import com.multitv.remote.protocols.PairingMode
import com.multitv.remote.protocols.PairingResult
import com.multitv.remote.protocols.TvDriver
import com.multitv.remote.protocols.WolSender
import com.multitv.remote.protocols.createLanOkHttpClient
import com.multitv.remote.protocols.isAllowedDeviceIconUrl
import com.multitv.remote.protocols.isPrivateLanIp
import com.multitv.remote.protocols.requirePrivateLanIp
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.io.IOException
import java.net.ConnectException
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URI
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

class WebOsSsapDriver(
    private val wolSender: WolSender
) : TvDriver {

    override val brand: TvBrand = TvBrand.LG_WEBOS

    private val wsClient = createLanOkHttpClient(
        connectTimeoutMs = 4_000L,
        readTimeoutMs = 0L,
        writeTimeoutMs = 5_000L,
        pingIntervalMs = 20_000L
    )

    private val json = Json { ignoreUnknownKeys = true }
    private val sessions = ConcurrentHashMap<String, LgSession>()
    private val pendingPinSessions = ConcurrentHashMap<String, PendingPinSession>()
    private val sessionMutex = Mutex()
    private val reqCounter = AtomicInteger(1)

    override suspend fun startPairing(device: TvDevice, mode: PairingMode): PairingResult =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                disconnect(device.id)
                pendingPinSessions.remove(device.id)?.close()

                val wsUrl = resolveWebSocketUrl(ip)
                val pairingType = if (mode == PairingMode.PIN) "PIN" else "PROMPT"
                val registeredDeferred = CompletableDeferred<String>()
                val promptReadyDeferred = CompletableDeferred<Unit>()
                val errorDeferred = CompletableDeferred<String>()

                val listener = object : WebSocketListener() {
                    override fun onOpen(webSocket: WebSocket, response: Response) {
                        val reg = buildRegisterPayload(
                            clientKey = device.clientKey.ifBlank { null },
                            pairingType = pairingType
                        )
                        webSocket.send(reg.toString())
                    }

                    override fun onMessage(webSocket: WebSocket, text: String) {
                        val obj = runCatching { json.parseToJsonElement(text).jsonObject }.getOrNull() ?: return
                        val type = obj["type"]?.jsonPrimitive?.contentOrNull.orEmpty()
                        val payload = obj["payload"]?.jsonObject

                        when (type) {
                            "registered" -> {
                                val key = payload?.get("client-key")?.jsonPrimitive?.contentOrNull.orEmpty()
                                registeredDeferred.complete(key)
                            }
                            "response" -> {
                                val pt = payload?.get("pairingType")?.jsonPrimitive?.contentOrNull
                                if (pt != null || payload?.get("returnValue")?.jsonPrimitive?.booleanOrNull == true) {
                                    promptReadyDeferred.complete(Unit)
                                }
                            }
                            "error" -> {
                                val errMsg = obj["error"]?.jsonPrimitive?.contentOrNull ?: "Error de vinculación LG"
                                if (!promptReadyDeferred.isCompleted) promptReadyDeferred.completeExceptionally(IOException(errMsg))
                                if (!registeredDeferred.isCompleted) registeredDeferred.completeExceptionally(IOException(errMsg))
                                errorDeferred.complete(errMsg)
                            }
                        }
                    }

                    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                        val msg = if (code == 1008 || reason.contains("1008") || reason.contains("Try Again Later", true)) {
                            "La TV LG está en Active Standby (1008). Enciéndela e intenta de nuevo."
                        } else {
                            "Conexión cerrada por LG TV ($code $reason)"
                        }
                        if (!promptReadyDeferred.isCompleted) promptReadyDeferred.completeExceptionally(IOException(msg))
                        if (!registeredDeferred.isCompleted) registeredDeferred.completeExceptionally(IOException(msg))
                        errorDeferred.complete(msg)
                    }

                    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                        val msg = formatStandbyError(t)
                        if (!promptReadyDeferred.isCompleted) promptReadyDeferred.completeExceptionally(IOException(msg, t))
                        if (!registeredDeferred.isCompleted) registeredDeferred.completeExceptionally(IOException(msg, t))
                        errorDeferred.complete(msg)
                    }
                }

                val ws = wsClient.newWebSocket(Request.Builder().url(wsUrl).build(), listener)

                if (mode == PairingMode.PIN) {
                    // Wait for TV to display 8-digit PIN, and keep the EXACT WebSocket parked!
                    withTimeout(12_000L) {
                        promptReadyDeferred.await()
                    }
                    pendingPinSessions[device.id] = PendingPinSession(ws, registeredDeferred)
                    PairingResult.PinRequired(
                        length = 8,
                        isHex = false,
                        promptMessage = "Ingresa el PIN de 8 dígitos mostrado en tu TV LG"
                    )
                } else {
                    // PROMPT mode: wait up to 48s for user to tap Allow on TV screen
                    val clientKey = try {
                        withTimeout(48_000L) {
                            registeredDeferred.await()
                        }
                    } finally {
                        ws.close(1000, "Pairing finished")
                    }
                    PairingResult.Paired(clientKey = clientKey)
                }
            }.getOrElse { err ->
                PairingResult.Failed(
                    reason = err.message ?: "Error al vincular con LG webOS",
                    cause = err
                )
            }
        }

    override suspend fun completePairing(device: TvDevice, pin: String): PairingResult =
        withContext(Dispatchers.IO) {
            val pending = pendingPinSessions[device.id]
                ?: return@withContext PairingResult.Failed("No hay sesión PIN activa para LG TV. Inicia la vinculación de nuevo.")

            val cleanPin = pin.trim()
            if (cleanPin.length != 8 || !cleanPin.all { it.isDigit() }) {
                return@withContext PairingResult.Failed("El PIN de LG webOS debe tener exactamente 8 dígitos.")
            }

            runCatching {
                val pinMsg = buildJsonObject {
                    put("id", "pin_${reqCounter.getAndIncrement()}")
                    put("type", "request")
                    put("uri", "ssap://pairing/setPin")
                    put("payload", buildJsonObject {
                        put("pin", cleanPin)
                    })
                }
                pending.webSocket.send(pinMsg.toString())
                val clientKey = withTimeout(15_000L) {
                    pending.registeredDeferred.await()
                }
                pendingPinSessions.remove(device.id)?.close()
                PairingResult.Paired(clientKey = clientKey)
            }.getOrElse { err ->
                PairingResult.Failed(
                    reason = err.message ?: "PIN incorrecto o expirado en LG webOS",
                    cause = err
                )
            }
        }

    override suspend fun sendKey(device: TvDevice, key: RemoteKey): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                if (key == RemoteKey.POWER_ON) {
                    wake(device).getOrThrow()
                    return@runCatching
                }
                val session = getOrConnectSession(device)
                when (key) {
                    RemoteKey.POWER_OFF -> {
                        session.request("ssap://system/turnOff")
                    }
                    RemoteKey.SCREEN_OFF -> {
                        session.request(
                            "ssap://com.webos.service.tvpower/power/turnOffScreen",
                            buildJsonObject { put("standbyMode", "active") }
                        )
                    }
                    RemoteKey.VOL_UP -> session.request("ssap://audio/volumeUp")
                    RemoteKey.VOL_DOWN -> session.request("ssap://audio/volumeDown")
                    RemoteKey.MUTE -> {
                        val nextMuted = !session.liveState.muted
                        session.request(
                            "ssap://audio/setMute",
                            buildJsonObject { put("mute", nextMuted) }
                        )
                    }
                    RemoteKey.CH_UP -> session.request("ssap://tv/channelUp")
                    RemoteKey.CH_DOWN -> session.request("ssap://tv/channelDown")
                    RemoteKey.PLAY -> {
                        // Discrete PLAY: send both pointer hardware button and SSAP media command
                        runCatching { session.sendPointerButton("PLAY") }
                        runCatching { session.request("ssap://media.controls/play") }
                    }
                    RemoteKey.PAUSE -> {
                        // Discrete PAUSE: send both pointer hardware button and SSAP media command
                        runCatching { session.sendPointerButton("PAUSE") }
                        runCatching { session.request("ssap://media.controls/pause") }
                    }
                    RemoteKey.PLAY_PAUSE -> {
                        runCatching { session.sendPointerButton("PLAY") }
                            .onFailure { session.request("ssap://media.controls/play") }
                    }
                    RemoteKey.REW, RemoteKey.REPLAY_10S -> {
                        runCatching { session.sendPointerButton("REWIND") }
                        runCatching { session.request("ssap://media.controls/rewind") }
                    }
                    RemoteKey.FWD -> {
                        runCatching { session.sendPointerButton("FASTFORWARD") }
                        runCatching { session.request("ssap://media.controls/fastForward") }
                    }
                    RemoteKey.MENU, RemoteKey.INFO -> {
                        // Modern webOS ignores QMENU; send MENU button and fall back to com.palm.app.settings
                        val pointerOk = runCatching { session.sendPointerButton("MENU") }.isSuccess
                        if (!pointerOk) {
                            session.request(
                                "ssap://system.launcher/launch",
                                buildJsonObject { put("id", "com.palm.app.settings") }
                            )
                        }
                    }
                    RemoteKey.BACKSPACE -> {
                        session.request(
                            "ssap://com.webos.service.ime/deleteCharacters",
                            buildJsonObject { put("count", 1) }
                        )
                    }
                    RemoteKey.ENTER -> {
                        session.request("ssap://com.webos.service.ime/sendEnterKey")
                    }
                    else -> {
                        val btn = mapKeyToPointerButton(key) ?: return@runCatching
                        session.sendPointerButton(btn)
                    }
                }
            }
        }

    override suspend fun sendText(device: TvDevice, text: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val session = getOrConnectSession(device)
                session.request(
                    "ssap://com.webos.service.ime/insertText",
                    buildJsonObject {
                        put("text", text)
                        put("replace", 0)
                    }
                )
                Unit
            }
        }

    override suspend fun setVolume(device: TvDevice, volume: Int): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val session = getOrConnectSession(device)
                session.request(
                    "ssap://audio/setVolume",
                    buildJsonObject { put("volume", volume.coerceIn(0, 100)) }
                )
                Unit
            }
        }

    override suspend fun getApps(device: TvDevice): Result<List<TvApp>> =
        withContext(Dispatchers.IO) {
            runCatching {
                val deviceIp = requirePrivateLanIp(device.ip)
                val session = getOrConnectSession(device)
                val payload = session.request("ssap://com.webos.applicationManager/listLaunchPoints")
                val points = payload["launchPoints"]?.jsonArray ?: JsonArray(emptyList())
                val seenIds = HashSet<String>()
                points.mapNotNull { elem ->
                    val obj = elem.jsonObject
                    val id = obj["id"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                        ?: return@mapNotNull null
                    val idLower = id.lowercase()
                    if (idLower.startsWith("com.webos.app.hdmi") || idLower == "com.webos.app.home") {
                        return@mapNotNull null
                    }
                    if (!seenIds.add(id)) return@mapNotNull null
                    val title = obj["title"]?.jsonPrimitive?.contentOrNull?.trim()?.ifBlank { id } ?: id
                    val rawLarge = obj["largeIcon"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                    val rawIcon = obj["icon"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                    val pickedIcon = rawLarge.ifBlank { rawIcon }
                    val candidateIconUrl = when {
                        pickedIcon.startsWith("https://") || pickedIcon.startsWith("http://") -> pickedIcon
                        pickedIcon.startsWith("/") -> "https://$deviceIp:3001$pickedIcon"
                        else -> null
                    }
                    val resolvedIconUrl = candidateIconUrl?.takeIf {
                        isAllowedDeviceIconUrl(it, deviceIp, allowAmazonCdn = false)
                    }
                    TvApp(
                        id = id,
                        name = title,
                        iconUrl = resolvedIconUrl,
                        bgHex = lgAppColorHex(id, title),
                        abbr = title.take(2).uppercase()
                    )
                }
            }
        }

    override suspend fun launchApp(device: TvDevice, appId: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val resolvedId = resolveWebOsAppId(appId)
                val session = getOrConnectSession(device)
                session.request(
                    "ssap://system.launcher/launch",
                    buildJsonObject { put("id", resolvedId) }
                )
                Unit
            }
        }

    override suspend fun getInputs(device: TvDevice): Result<List<VideoInput>> =
        withContext(Dispatchers.IO) {
            runCatching {
                val session = getOrConnectSession(device)
                val payload = session.request("ssap://tv/getExternalInputList")
                val devices = payload["devices"]?.jsonArray ?: JsonArray(emptyList())
                val fgApp = session.liveState.activeApp.orEmpty()
                val seenIds = HashSet<String>()
                devices.mapNotNull { elem ->
                    val obj = elem.jsonObject
                    val id = obj["id"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                        ?: return@mapNotNull null
                    if (!seenIds.add(id)) return@mapNotNull null
                    val label = obj["label"]?.jsonPrimitive?.contentOrNull?.trim()?.ifBlank { id } ?: id
                    val appId = obj["appId"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val connected = obj["connected"]?.jsonPrimitive?.booleanOrNull == true
                    VideoInput(
                        id = id,
                        label = label,
                        subtitle = if (connected) "Conectado" else id,
                        isActive = appId.isNotBlank() && appId == fgApp
                    )
                }
            }
        }

    override suspend fun switchInput(device: TvDevice, inputId: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val session = getOrConnectSession(device)
                val trimmed = inputId.trim()
                val lower = trimmed.lowercase()
                if (lower == "live_tv" || lower == "livetv" || lower == "com.webos.app.livetv") {
                    session.request(
                        "ssap://system.launcher/launch",
                        buildJsonObject { put("id", "com.webos.app.livetv") }
                    )
                } else {
                    val normalizedInputId = when {
                        lower.startsWith("com.webos.app.hdmi") ->
                            "HDMI_${lower.removePrefix("com.webos.app.hdmi")}"
                        lower.startsWith("com.webos.app.av") ->
                            "AV_${lower.removePrefix("com.webos.app.av")}"
                        else -> trimmed
                    }
                    session.request(
                        "ssap://tv/switchInput",
                        buildJsonObject { put("inputId", normalizedInputId) }
                    )
                }
                Unit
            }
        }

    override suspend fun getLiveState(device: TvDevice): Result<TvLiveState> =
        withContext(Dispatchers.IO) {
            runCatching {
                val existing = sessions[device.id]
                if (existing != null && existing.isConnected) {
                    return@runCatching existing.liveState
                }
                val session = runCatching { getOrConnectSession(device) }.getOrNull()
                    ?: return@runCatching TvLiveState(online = false, poweredOn = false)
                session.liveState
            }
        }

    override suspend fun wake(device: TvDevice): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                // Never skip WoL just because TCP :3001 connects (Active Standby 1008 trap!)
                if (device.mac.isNotBlank()) {
                    wolSender.sendWakeOnLan(device.mac, ip)
                }
                delay(500L)
                runCatching {
                    val session = getOrConnectSession(device)
                    session.request("ssap://com.webos.service.tvpower/power/turnOnScreen")
                }
                Unit
            }
        }

    override suspend fun movePointer(device: TvDevice, dx: Float, dy: Float): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val session = getOrConnectSession(device)
                session.sendPointerFrame("type:move\ndx:${dx.toInt()}\ndy:${dy.toInt()}\ndown:0\n\n")
            }
        }

    override suspend fun clickPointer(device: TvDevice): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val session = getOrConnectSession(device)
                session.sendPointerFrame("type:click\n\n")
            }
        }

    override suspend fun scrollPointer(device: TvDevice, dx: Float, dy: Float): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val session = getOrConnectSession(device)
                session.sendPointerFrame("type:scroll\ndx:${dx.toInt()}\ndy:${dy.toInt()}\n\n")
            }
        }

    override fun disconnect(deviceId: String) {
        sessions.remove(deviceId)?.close()
        pendingPinSessions.remove(deviceId)?.close()
    }

    override fun close() {
        sessions.values.forEach { it.close() }
        sessions.clear()
        pendingPinSessions.values.forEach { it.close() }
        pendingPinSessions.clear()
        wsClient.dispatcher.executorService.shutdown()
        wsClient.connectionPool.evictAll()
    }

    private suspend fun getOrConnectSession(device: TvDevice): LgSession {
        sessions[device.id]?.let { existing ->
            if (existing.isConnected) return existing
            sessions.remove(device.id)
            existing.close()
        }
        return sessionMutex.withLock {
            sessions[device.id]?.let { existing ->
                if (existing.isConnected) return@withLock existing
            }
            val ip = requirePrivateLanIp(device.ip)
            val wsUrl = resolveWebSocketUrl(ip)
            val session = LgSession(device.id, ip, wsUrl, device.clientKey)
            session.connectAndRegister()
            sessions[device.id] = session
            session
        }
    }

    /**
     * Always attempts wss://<ip>:3001 first; falls back to ws://<ip>:3000 ONLY if
     * TCP :3001 is explicitly refused (pre-2018 webOS 1-3 TVs).
     */
    private fun resolveWebSocketUrl(ip: String): String {
        val port3001Refused = try {
            Socket().use { s ->
                s.connect(InetSocketAddress(ip, 3001), 1_500)
                false
            }
        } catch (_: ConnectException) {
            true
        } catch (_: Exception) {
            false
        }
        return if (port3001Refused) "ws://$ip:3000" else "wss://$ip:3001"
    }

    private fun mapKeyToPointerButton(key: RemoteKey): String? = when (key) {
        RemoteKey.HOME -> "HOME"
        RemoteKey.BACK -> "BACK"
        RemoteKey.UP -> "UP"
        RemoteKey.DOWN -> "DOWN"
        RemoteKey.LEFT -> "LEFT"
        RemoteKey.RIGHT -> "RIGHT"
        RemoteKey.SELECT -> "ENTER"
        RemoteKey.GUIDE -> "GUIDE"
        RemoteKey.DIGIT_0 -> "0"
        RemoteKey.DIGIT_1 -> "1"
        RemoteKey.DIGIT_2 -> "2"
        RemoteKey.DIGIT_3 -> "3"
        RemoteKey.DIGIT_4 -> "4"
        RemoteKey.DIGIT_5 -> "5"
        RemoteKey.DIGIT_6 -> "6"
        RemoteKey.DIGIT_7 -> "7"
        RemoteKey.DIGIT_8 -> "8"
        RemoteKey.DIGIT_9 -> "9"
        else -> null
    }

    private fun formatStandbyError(t: Throwable): String {
        val msg = t.message.orEmpty()
        return if (msg.contains("1008") || msg.contains("Try Again Later", true) || msg.contains("EWS", true)) {
            "TV LG en Active Standby (1008). Enciéndela con el botón Power."
        } else {
            msg.ifBlank { "Error de conexión con LG webOS" }
        }
    }

    private fun lgAppColorHex(id: String, title: String): String {
        val lower = "$id $title".lowercase()
        return when {
            "netflix" in lower -> "#E50914"
            "youtube" in lower -> "#FF0000"
            "amazon" in lower || "prime" in lower -> "#00A8E1"
            "disney" in lower -> "#113CCF"
            "spotify" in lower -> "#1DB954"
            "max" in lower || "hbo" in lower -> "#5822B4"
            else -> "#881337"
        }
    }

    private class PendingPinSession(
        val webSocket: WebSocket,
        val registeredDeferred: CompletableDeferred<String>
    ) {
        fun close() {
            runCatching { webSocket.close(1000, "Closed") }
        }
    }

    private inner class LgSession(
        private val deviceId: String,
        private val deviceIp: String,
        private val wsUrl: String,
        private val clientKey: String
    ) {
        private val isSslSession: Boolean = wsUrl.startsWith("wss://", ignoreCase = true)
        @Volatile
        var isConnected: Boolean = false
            private set

        @Volatile
        var liveState: TvLiveState = TvLiveState(online = false, poweredOn = false)
            private set

        private var mainWs: WebSocket? = null
        private var pointerWs: WebSocket? = null
        private val pointerMutex = Mutex()
        private val pendingRequests = ConcurrentHashMap<String, CompletableDeferred<JsonObject>>()

        suspend fun connectAndRegister() {
            val registered = CompletableDeferred<Unit>()
            val listener = object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    val reg = buildRegisterPayload(
                        clientKey = clientKey.ifBlank { null },
                        pairingType = "PROMPT"
                    )
                    webSocket.send(reg.toString())
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    val obj = runCatching { json.parseToJsonElement(text).jsonObject }.getOrNull() ?: return
                    val type = obj["type"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val id = obj["id"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val payload = obj["payload"]?.jsonObject ?: JsonObject(emptyMap())

                    when (type) {
                        "registered" -> {
                            isConnected = true
                            liveState = liveState.copy(online = true, poweredOn = true)
                            registered.complete(Unit)
                            subscribeTelemetry(webSocket)
                        }
                        "response" -> {
                            handleSubscriptionUpdate(id, payload)
                            pendingRequests.remove(id)?.complete(payload)
                        }
                        "error" -> {
                            val err = obj["error"]?.jsonPrimitive?.contentOrNull ?: "SSAP error"
                            val ex = IOException(err)
                            pendingRequests.remove(id)?.completeExceptionally(ex)
                            if (!registered.isCompleted) registered.completeExceptionally(ex)
                        }
                    }
                }

                override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                    isConnected = false
                    // Quiet Active Standby 1008 handling: mark offline without discarding clientKey
                    liveState = liveState.copy(online = false, poweredOn = false)
                    val ex = IOException(
                        if (code == 1008 || reason.contains("1008") || reason.contains("Try Again Later", true)) {
                            "Active Standby (1008)"
                        } else {
                            "LG WebSocket closed ($code)"
                        }
                    )
                    if (!registered.isCompleted) registered.completeExceptionally(ex)
                    failAllPending(ex)
                    sessions.remove(deviceId)
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    isConnected = false
                    liveState = liveState.copy(online = false, poweredOn = false)
                    val ex = IOException(formatStandbyError(t), t)
                    if (!registered.isCompleted) registered.completeExceptionally(ex)
                    failAllPending(ex)
                    sessions.remove(deviceId)
                }
            }

            mainWs = wsClient.newWebSocket(Request.Builder().url(wsUrl).build(), listener)
            withTimeout(8_000L) {
                registered.await()
            }
        }

        suspend fun request(uri: String, payload: JsonObject? = null): JsonObject {
            val ws = mainWs ?: throw IOException("Sesión LG webOS no conectada")
            val id = "req_${reqCounter.getAndIncrement()}"
            val deferred = CompletableDeferred<JsonObject>()
            pendingRequests[id] = deferred

            val msg = buildJsonObject {
                put("id", id)
                put("type", "request")
                put("uri", uri)
                if (payload != null) put("payload", payload)
            }
            if (!ws.send(msg.toString())) {
                pendingRequests.remove(id)
                throw IOException("No se pudo enviar comando SSAP a LG TV")
            }
            return withTimeout(6_000L) {
                deferred.await()
            }
        }

        suspend fun sendPointerButton(name: String) {
            sendPointerFrame("type:button\nname:$name\n\n")
        }

        suspend fun sendPointerFrame(frame: String) {
            val ws = getOrConnectPointerSocket()
            if (!ws.send(frame)) {
                pointerWs = null
                throw IOException("Falló envío al Magic Remote pointer socket")
            }
        }

        private suspend fun getOrConnectPointerSocket(): WebSocket {
            pointerWs?.let { return it }
            return pointerMutex.withLock {
                pointerWs?.let { return@withLock it }
                val resp = request("ssap://com.webos.service.networkinput/getPointerInputSocket")
                val socketPath = resp["socketPath"]?.jsonPrimitive?.contentOrNull?.trim()
                    ?: throw IOException("LG TV no devolvió socketPath para Magic Remote")
                validatePointerSocketPath(socketPath, deviceIp, isSslSession)

                val opened = CompletableDeferred<WebSocket>()
                val ws = wsClient.newWebSocket(
                    Request.Builder().url(socketPath).build(),
                    object : WebSocketListener() {
                        override fun onOpen(webSocket: WebSocket, response: Response) {
                            opened.complete(webSocket)
                        }

                        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                            pointerWs = null
                        }

                        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                            pointerWs = null
                            if (!opened.isCompleted) opened.completeExceptionally(t)
                        }
                    }
                )
                val ready = withTimeout(5_000L) { opened.await() }
                pointerWs = ready
                ready
            }
        }

        private fun subscribeTelemetry(ws: WebSocket) {
            val subs = listOf(
                "sub_vol" to "ssap://audio/getVolume",
                "sub_app" to "ssap://com.webos.applicationManager/getForegroundAppInfo",
                "sub_pwr" to "ssap://com.webos.service.tvpower/power/getPowerState"
            )
            for ((id, uri) in subs) {
                val msg = buildJsonObject {
                    put("id", id)
                    put("type", "subscribe")
                    put("uri", uri)
                }
                ws.send(msg.toString())
            }
        }

        private fun handleSubscriptionUpdate(id: String, payload: JsonObject) {
            when (id) {
                "sub_vol" -> {
                    val nested = payload["volumeStatus"]?.jsonObject
                    val vol = nested?.get("volume")?.jsonPrimitive?.intOrNull
                        ?: payload["volume"]?.jsonPrimitive?.intOrNull
                    val muted = nested?.get("muteStatus")?.jsonPrimitive?.booleanOrNull
                        ?: payload["muted"]?.jsonPrimitive?.booleanOrNull
                    if (vol != null || muted != null) {
                        liveState = liveState.copy(
                            volume = vol ?: liveState.volume,
                            muted = muted ?: liveState.muted
                        )
                    }
                }
                "sub_app" -> {
                    val appId = payload["appId"]?.jsonPrimitive?.contentOrNull
                    if (!appId.isNullOrBlank()) {
                        val isHdmi = appId.startsWith("com.webos.app.hdmi")
                        liveState = liveState.copy(
                            activeApp = appId,
                            activeInput = if (isHdmi) appId.substringAfterLast('.').uppercase() else liveState.activeInput
                        )
                    }
                }
                "sub_pwr" -> {
                    val state = payload["state"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val on = state.equals("Active", ignoreCase = true) ||
                        state.equals("Screen Off", ignoreCase = true)
                    liveState = liveState.copy(poweredOn = on)
                }
            }
        }

        private fun failAllPending(ex: Throwable) {
            val keys = pendingRequests.keys.toList()
            for (k in keys) {
                pendingRequests.remove(k)?.completeExceptionally(ex)
            }
        }

        fun close() {
            isConnected = false
            runCatching { pointerWs?.close(1000, "Closed") }
            pointerWs = null
            runCatching { mainWs?.close(1000, "Closed") }
            mainWs = null
            failAllPending(IOException("LG session closed"))
        }
    }

    companion object {
        internal fun resolveWebOsAppId(rawId: String): String {
            val trimmed = rawId.trim()
            require(trimmed.isNotEmpty()) { "Invalid webOS appId" }
            return when (trimmed.lowercase()) {
                "youtube" -> "youtube.leanback.v4"
                "prime", "primevideo" -> "amazon"
                "disney", "disneyplus" -> "com.disney.disneyplus-prod"
                "spotify" -> "spotify-beehive"
                "live_tv", "livetv" -> "com.webos.app.livetv"
                else -> trimmed
            }
        }

        internal fun validatePointerSocketPath(
            socketPath: String,
            expectedIp: String,
            requireWss: Boolean
        ) {
            val uri = try {
                URI(socketPath.trim())
            } catch (e: Exception) {
                throw IOException("LG TV devolvió socketPath malformado para Magic Remote", e)
            }
            val scheme = uri.scheme?.lowercase().orEmpty()
            if (scheme != "wss" && scheme != "ws") {
                throw IOException("Esquema inválido en socketPath de LG TV: $scheme")
            }
            if (requireWss && scheme != "wss") {
                throw IOException("LG TV intentó degradar pointer socket a WS sin TLS")
            }
            val host = uri.host.orEmpty()
            if (host != expectedIp.trim() || !isPrivateLanIp(host) || uri.userInfo != null) {
                throw IOException("LG TV devolvió socketPath hacia un host no autorizado")
            }
        }

        private val REQUIRED_PERMISSIONS = listOf(
            "LAUNCH",
            "LAUNCH_WEBAPP",
            "APP_TO_APP",
            "CLOSE",
            "CONTROL_AUDIO",
            "CONTROL_DISPLAY",
            "CONTROL_INPUT_JOYSTICK",
            "CONTROL_INPUT_MEDIA_PLAYBACK",
            "CONTROL_INPUT_TV",
            "CONTROL_POWER",
            "CONTROL_TV_SCREEN",
            "CONTROL_TV_STANDBY",
            "CONTROL_MOUSE_AND_KEYBOARD",
            "READ_APP_STATUS",
            "READ_CURRENT_CHANNEL",
            "READ_INPUT_DEVICE_LIST",
            "READ_RUNNING_APPS",
            "READ_TV_CHANNEL_LIST",
            "WRITE_NOTIFICATION_TOAST",
            "READ_POWER_STATE",
            "READ_INSTALLED_APPS"
        )

        /**
         * Builds the modern LG webOS 2024/2025/2026 signature-less register payload.
         * Deliberately omits `signatures` and `signed` fields to avoid HTTP 403
         * blacklisted Connect SDK certificate rejections.
         */
        fun buildRegisterPayload(
            clientKey: String?,
            pairingType: String = "PROMPT"
        ): JsonObject = buildJsonObject {
            put("id", "reg_1")
            put("type", "register")
            put("payload", buildJsonObject {
                put("forcePairing", false)
                put("pairingType", pairingType)
                if (!clientKey.isNullOrBlank()) {
                    put("client-key", clientKey)
                }
                put("manifest", buildJsonObject {
                    put("manifestVersion", 1)
                    put("permissions", buildJsonArray {
                        REQUIRED_PERMISSIONS.forEach { add(JsonPrimitive(it)) }
                    })
                })
            })
        }
    }
}
