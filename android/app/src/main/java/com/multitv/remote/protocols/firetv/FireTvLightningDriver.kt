package com.multitv.remote.protocols.firetv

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
import com.multitv.remote.protocols.requirePrivateLanIp
import com.multitv.remote.protocols.requireSafePathSegment
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException

class FireTvLightningDriver(
    private val wolSender: WolSender
) : TvDriver {

    override val brand: TvBrand = TvBrand.FIRE_TV

    private val client = createLanOkHttpClient(
        connectTimeoutMs = 4_000L,
        readTimeoutMs = 6_000L,
        writeTimeoutMs = 6_000L,
        protocols = listOf(Protocol.HTTP_1_1)
    )

    private val json = Json { ignoreUnknownKeys = true }
    private val jsonMediaType = "application/json; charset=utf-8".toMediaType()
    // Strictly empty body with no Content-Type header -> OkHttp sends Content-Length: 0 (avoids Fire OS HTTP 500)
    private val emptyBody = ByteArray(0).toRequestBody(null)

    override suspend fun startPairing(device: TvDevice, mode: PairingMode): PairingResult =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                dialWakeBestEffort(ip)

                val body = buildJsonObject {
                    put("friendlyName", "MultiTV Remote")
                }.toString().toRequestBody(jsonMediaType)

                val req = lightningRequestBuilder("https://$ip:8080/v1/FireTV/pin/display", null)
                    .post(body)
                    .build()

                client.newCall(req).execute().use { resp ->
                    if (!resp.isSuccessful) {
                        return@withContext PairingResult.Failed(
                            "Fire TV no pudo mostrar el PIN (HTTP ${resp.code}). Verifica que el Fire TV esté encendido."
                        )
                    }
                }
                PairingResult.PinRequired(
                    length = 4,
                    isHex = false,
                    promptMessage = "Ingresa el PIN de 4 dígitos mostrado en tu Fire TV"
                )
            }.getOrElse { err ->
                PairingResult.Failed(
                    reason = "No se pudo conectar con Fire TV (${device.ip}:8080): ${err.message}",
                    cause = err
                )
            }
        }

    override suspend fun completePairing(device: TvDevice, pin: String): PairingResult =
        withContext(Dispatchers.IO) {
            val cleanPin = pin.trim()
            if (cleanPin.length != 4 || !cleanPin.all { it.isDigit() }) {
                return@withContext PairingResult.Failed("El PIN de Fire TV debe tener 4 dígitos.")
            }
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val body = buildJsonObject {
                    put("pin", cleanPin)
                }.toString().toRequestBody(jsonMediaType)

                val req = lightningRequestBuilder("https://$ip:8080/v1/FireTV/pin/verify", null)
                    .post(body)
                    .build()

                client.newCall(req).execute().use { resp ->
                    val raw = resp.body?.string().orEmpty()
                    if (resp.code in listOf(400, 401, 403)) {
                        return@withContext PairingResult.Failed("PIN incorrecto o expirado en Fire TV.")
                    }
                    if (!resp.isSuccessful) {
                        return@withContext PairingResult.Failed("Error al verificar PIN en Fire TV (HTTP ${resp.code}).")
                    }
                    val obj = runCatching { json.parseToJsonElement(raw).jsonObject }.getOrNull()
                    val token = obj?.get("description")?.jsonPrimitive?.contentOrNull
                        ?: obj?.get("clientToken")?.jsonPrimitive?.contentOrNull
                        ?: raw.trim().trim('"')
                    if (token.isBlank()) {
                        return@withContext PairingResult.Failed("Fire TV no devolvió X-Client-Token.")
                    }
                    PairingResult.Paired(clientToken = token)
                }
            }.getOrElse { err ->
                PairingResult.Failed(
                    reason = "Error al verificar PIN en Fire TV: ${err.message}",
                    cause = err
                )
            }
        }

    override suspend fun sendKey(device: TvDevice, key: RemoteKey): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                if (key == RemoteKey.POWER_ON) {
                    wake(device).getOrThrow()
                    return@runCatching
                }
                val token = requireClientToken(device)

                when (key) {
                    RemoteKey.PLAY_PAUSE, RemoteKey.PLAY, RemoteKey.PAUSE -> {
                        executeEmptyPost("https://$ip:8080/v1/media?action=play", token)
                    }
                    RemoteKey.REW, RemoteKey.REPLAY_10S -> {
                        val scanBody = buildJsonObject {
                            put("direction", "backward")
                            put("durationInSeconds", "10")
                            put("speed", "1")
                        }.toString().toRequestBody(jsonMediaType)
                        executePost("https://$ip:8080/v1/media?action=scan", token, scanBody)
                    }
                    RemoteKey.FWD -> {
                        val scanBody = buildJsonObject {
                            put("direction", "forward")
                            put("durationInSeconds", "10")
                            put("speed", "1")
                        }.toString().toRequestBody(jsonMediaType)
                        executePost("https://$ip:8080/v1/media?action=scan", token, scanBody)
                    }
                    else -> {
                        val action = mapKeyToLightningAction(key) ?: return@runCatching
                        executeEmptyPost("https://$ip:8080/v1/FireTV?action=$action", token)
                    }
                }
            }
        }

    override suspend fun sendText(device: TvDevice, text: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val token = requireClientToken(device)
                val body = buildJsonObject { put("text", text) }.toString().toRequestBody(jsonMediaType)

                val primaryReq = lightningRequestBuilder("https://$ip:8080/v1/FireTV/keyboard", token)
                    .post(body)
                    .build()
                client.newCall(primaryReq).execute().use { resp ->
                    if (resp.isSuccessful) return@runCatching
                    if (resp.code != 404 && resp.code != 405) {
                        throw IOException("Fire TV keyboard error HTTP ${resp.code}")
                    }
                }

                // Fallback endpoint on older Fire OS builds
                val fallbackReq = lightningRequestBuilder("https://$ip:8080/v1/FireTV/text", token)
                    .post(body)
                    .build()
                client.newCall(fallbackReq).execute().use { resp ->
                    if (!resp.isSuccessful) {
                        throw IOException("Fire TV text fallback error HTTP ${resp.code}")
                    }
                }
            }
        }

    override suspend fun setVolume(device: TvDevice, volume: Int): Result<Unit> =
        Result.failure(
            UnsupportedOperationException(
                "Fire TV Stick controla el volumen por infrarrojos (IR). Usa el control de tu TV para ajustar volumen."
            )
        )

    override suspend fun getApps(device: TvDevice): Result<List<TvApp>> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val token = requireClientToken(device)
                val req = lightningRequestBuilder("https://$ip:8080/v1/FireTV/appsV2", token)
                    .get()
                    .build()

                client.newCall(req).execute().use { resp ->
                    if (resp.code == 401 || resp.code == 403) {
                        throw IOException("Token de Fire TV revocado. Vuelve a vincular con PIN de 4 dígitos.")
                    }
                    if (!resp.isSuccessful) {
                        throw IOException("Fire TV appsV2 falló con HTTP ${resp.code}")
                    }
                    val raw = resp.body?.string().orEmpty()
                    parseAppsV2Json(raw, ip)
                }
            }
        }

    override suspend fun launchApp(device: TvDevice, appId: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val token = requireClientToken(device)
                val url = buildLaunchAppUrl(ip, appId)
                executeEmptyPost(url, token)
            }
        }

    override suspend fun getInputs(device: TvDevice): Result<List<VideoInput>> =
        Result.success(emptyList())

    override suspend fun switchInput(device: TvDevice, inputId: String): Result<Unit> =
        Result.failure(UnsupportedOperationException("Fire TV no expone selector de entradas HDMI."))

    override suspend fun getLiveState(device: TvDevice): Result<TvLiveState> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val token = device.clientToken.ifBlank { null }
                val req = lightningRequestBuilder("https://$ip:8080/v1/FireTV/status", token)
                    .get()
                    .build()
                client.newCall(req).execute().use { resp ->
                    if (!resp.isSuccessful) {
                        return@runCatching TvLiveState(online = false, poweredOn = false)
                    }
                    val raw = resp.body?.string().orEmpty()
                    val obj = runCatching { json.parseToJsonElement(raw).jsonObject }.getOrNull()
                    val activeApp = obj?.get("currentApp")?.jsonPrimitive?.contentOrNull
                        ?: obj?.get("appName")?.jsonPrimitive?.contentOrNull
                    TvLiveState(
                        online = true,
                        poweredOn = true,
                        activeApp = activeApp
                    )
                }
            }
        }

    override suspend fun wake(device: TvDevice): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                if (device.mac.isNotBlank()) {
                    wolSender.sendWakeOnLan(device.mac, ip)
                }
                dialWakeBestEffort(ip)
            }
        }

    override fun close() {
        client.dispatcher.executorService.shutdown()
        client.connectionPool.evictAll()
    }

    private fun dialWakeBestEffort(ip: String) {
        runCatching {
            val req = Request.Builder()
                .url("http://$ip:8009/apps/FireTVRemote")
                .post(emptyBody)
                .build()
            client.newCall(req).execute().close()
        }
    }

    private fun lightningRequestBuilder(url: String, clientToken: String?): Request.Builder {
        val builder = Request.Builder()
            .url(url)
            .header("X-Api-Key", LIGHTNING_API_KEY)
            .header("User-Agent", LIGHTNING_USER_AGENT)
        if (!clientToken.isNullOrBlank()) {
            builder.header("X-Client-Token", clientToken)
        }
        return builder
    }

    private fun executeEmptyPost(url: String, token: String) {
        executePost(url, token, emptyBody)
    }

    private fun executePost(url: String, token: String, body: okhttp3.RequestBody) {
        val req = lightningRequestBuilder(url, token).post(body).build()
        client.newCall(req).execute().use { resp ->
            if (resp.code == 401 || resp.code == 403) {
                throw IOException("Token de Fire TV inválido o revocado (HTTP ${resp.code}). Vuelve a vincular.")
            }
            if (!resp.isSuccessful) {
                throw IOException("Fire TV Lightning error HTTP ${resp.code} en $url")
            }
        }
    }

    private fun requireClientToken(device: TvDevice): String =
        device.clientToken.takeIf { it.isNotBlank() }
            ?: throw IOException("Fire TV no vinculado. Completa el PIN de 4 dígitos primero.")

    private fun mapKeyToLightningAction(key: RemoteKey): String? = when (key) {
        RemoteKey.UP -> "dpad_up"
        RemoteKey.DOWN -> "dpad_down"
        RemoteKey.LEFT -> "dpad_left"
        RemoteKey.RIGHT -> "dpad_right"
        RemoteKey.SELECT, RemoteKey.ENTER -> "select"
        RemoteKey.BACK, RemoteKey.BACKSPACE -> "back"
        RemoteKey.HOME -> "home"
        RemoteKey.MENU, RemoteKey.INFO, RemoteKey.GUIDE -> "menu"
        RemoteKey.POWER_OFF, RemoteKey.SCREEN_OFF -> "sleep"
        else -> null
    }

    companion object {
        const val LIGHTNING_API_KEY = "0987654321"
        const val LIGHTNING_USER_AGENT = "okhttp/4.10.0"

        private val parserJson = Json { ignoreUnknownKeys = true }

        internal fun resolveFireTvPackage(rawId: String): String {
            val trimmed = rawId.trim()
            val mapped = when (trimmed.lowercase()) {
                "netflix" -> "com.netflix.ninja"
                "youtube" -> "com.amazon.firetv.youtube"
                "prime", "primevideo" -> "com.amazon.amazonvideo.livingroom"
                "disney", "disneyplus" -> "com.disney.disneyplus"
                "spotify" -> "com.spotify.tv.android"
                "crunchyroll" -> "com.crunchyroll.crunchyroid"
                else -> trimmed
            }
            return requireSafePathSegment(mapped, "packageName")
        }

        internal fun buildLaunchAppUrl(deviceIp: String, appId: String): String {
            val ip = requirePrivateLanIp(deviceIp)
            val safePkg = resolveFireTvPackage(appId)
            return HttpUrl.Builder()
                .scheme("https")
                .host(ip)
                .port(8080)
                .addPathSegments("v1/FireTV/app")
                .addPathSegment(safePkg)
                .build()
                .toString()
        }

        internal fun parseAppsV2Json(raw: String, deviceIp: String): List<TvApp> {
            val ip = requirePrivateLanIp(deviceIp)
            val root = runCatching { parserJson.parseToJsonElement(raw) }.getOrNull() ?: return emptyList()
            val array: JsonArray = when (root) {
                is JsonArray -> root
                else -> root.jsonObject["apps"]?.jsonArray
                    ?: root.jsonObject["applications"]?.jsonArray
                    ?: JsonArray(emptyList())
            }
            val seenIds = HashSet<String>()
            return array.mapNotNull { elem ->
                val obj = runCatching { elem.jsonObject }.getOrNull() ?: return@mapNotNull null
                val pkg = obj["packageName"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["appId"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["id"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: return@mapNotNull null
                if (!seenIds.add(pkg)) return@mapNotNull null
                val name = obj["appName"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["name"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["label"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: pkg
                // Fire OS 7/8 trap: check tvIconArt FIRST, then iconArtUri / iconArt / iconUrl / iconUri / icon
                val rawIcon = obj["tvIconArt"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["iconArtUri"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["iconArt"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["iconUrl"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["iconUri"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                    ?: obj["icon"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
                val candidateIcon = when {
                    rawIcon == null -> null
                    rawIcon.startsWith("https://") || rawIcon.startsWith("http://") -> rawIcon
                    rawIcon.startsWith("/") -> "https://$ip:8080$rawIcon"
                    else -> null
                }
                val iconUrl = candidateIcon?.takeIf {
                    isAllowedDeviceIconUrl(it, ip, allowAmazonCdn = true)
                }

                val lower = "$pkg $name".lowercase()
                val bgHex = when {
                    "netflix" in lower -> "#E50914"
                    "youtube" in lower -> "#FF0000"
                    "amazon" in lower || "prime" in lower -> "#00A8E1"
                    "disney" in lower -> "#113CCF"
                    "spotify" in lower -> "#1DB954"
                    "max" in lower || "hbo" in lower -> "#5822B4"
                    else -> "#9A3412"
                }

                TvApp(
                    id = pkg,
                    name = name,
                    iconUrl = iconUrl,
                    bgHex = bgHex,
                    abbr = name.take(2).uppercase()
                )
            }
        }
    }
}
