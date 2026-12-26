package com.multitv.remote.protocols.roku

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
import com.multitv.remote.protocols.isSafePathSegment
import com.multitv.remote.protocols.requirePrivateLanIp
import com.multitv.remote.protocols.requireSafePathSegment
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.nio.charset.StandardCharsets
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap

class RokuEcpDriver(
    private val wolSender: WolSender
) : TvDriver {

    override val brand: TvBrand = TvBrand.ROKU

    private val client = createLanOkHttpClient(
        connectTimeoutMs = 3_500L,
        readTimeoutMs = 5_000L,
        writeTimeoutMs = 5_000L,
        protocols = listOf(Protocol.HTTP_1_1)
    )

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val volumeJobs = ConcurrentHashMap<String, Job>()
    private val emptyBody = ByteArray(0).toRequestBody(null)

    override suspend fun startPairing(device: TvDevice, mode: PairingMode): PairingResult =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val xml = httpGet("http://$ip:8060/query/device-info")
                val ecpMode = extractXmlTag(xml, "ecp-setting-mode")?.lowercase().orEmpty()
                if (ecpMode == "limited" || ecpMode == "disabled") {
                    return@withContext PairingResult.Failed(
                        reason = "Roku ECP está en modo '$ecpMode'. En tu TV ve a Configuración → Sistema → Configuración avanzada del sistema → Control por aplicaciones móviles → Permisivo."
                    )
                }
                val mac = extractXmlTag(xml, "wifi-mac")?.ifBlank { null }
                    ?: extractXmlTag(xml, "ethernet-mac").orEmpty()
                PairingResult.Paired(mac = mac.uppercase())
            }.getOrElse { err ->
                PairingResult.Failed(
                    reason = "No se pudo conectar con Roku TV (${device.ip}:8060): ${err.message}",
                    cause = err
                )
            }
        }

    override suspend fun completePairing(device: TvDevice, pin: String): PairingResult =
        startPairing(device, PairingMode.PROMPT)

    override suspend fun sendKey(device: TvDevice, key: RemoteKey): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                if (key == RemoteKey.VOL_UP || key == RemoteKey.VOL_DOWN || key == RemoteKey.MUTE) {
                    volumeJobs.remove(device.id)?.cancel()
                }
                if (key == RemoteKey.POWER_ON) {
                    wake(device).getOrThrow()
                    return@runCatching
                }
                val ecpKey = mapKeyToEcp(key) ?: return@runCatching
                httpPost("http://$ip:8060/keypress/$ecpKey")
            }
        }

    override suspend fun sendText(device: TvDevice, text: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                var index = 0
                while (index < text.length) {
                    val cp = text.codePointAt(index)
                    val charStr = String(Character.toChars(cp))
                    index += Character.charCount(cp)
                    val encoded = encodeRokuLiteral(charStr)
                    httpPost("http://$ip:8060/keypress/Lit_$encoded")
                    if (index < text.length) {
                        delay(70L)
                    }
                }
            }
        }

    override suspend fun setVolume(device: TvDevice, volume: Int): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val target = volume.coerceIn(0, 100)
                volumeJobs.remove(device.id)?.cancel()

                val audio = fetchAudioState(ip)
                    ?: throw IOException("No se pudo leer el volumen actual de Roku TV")
                val delta = target - audio.volume
                if (delta == 0) return@runCatching

                val key = if (delta > 0) "VolumeUp" else "VolumeDown"
                val steps = kotlin.math.abs(delta).coerceAtMost(50)

                val job = scope.launch {
                    for (i in 0 until steps) {
                        httpPost("http://$ip:8060/keypress/$key")
                        if (i < steps - 1) delay(80L)
                    }
                }
                volumeJobs[device.id] = job
                try {
                    job.join()
                } catch (_: CancellationException) {
                    // Superseded by newer volume change
                }
            }
        }

    override suspend fun getApps(device: TvDevice): Result<List<TvApp>> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val xml = httpGet("http://$ip:8060/query/apps")
                parseRokuAppsCatalog(xml, ip)
            }
        }

    override suspend fun launchApp(device: TvDevice, appId: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val url = buildRokuLaunchUrl(device.ip, appId)
                httpPost(url)
            }
        }

    override suspend fun getInputs(device: TvDevice): Result<List<VideoInput>> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val xml = httpGet("http://$ip:8060/query/apps")
                val activeId = runCatching {
                    val activeXml = httpGet("http://$ip:8060/query/active-app")
                    extractActiveAppId(activeXml)
                }.getOrNull()
                parseRokuInputsCatalog(xml, activeId)
            }
        }

    override suspend fun switchInput(device: TvDevice, inputId: String): Result<Unit> =
        launchApp(device, inputId)

    override suspend fun getLiveState(device: TvDevice): Result<TvLiveState> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                val infoXml = httpGet("http://$ip:8060/query/device-info")
                val powerMode = extractXmlTag(infoXml, "power-mode").orEmpty()
                val poweredOn = powerMode.equals("PowerOn", ignoreCase = true)

                val audio = fetchAudioState(ip)
                val activeXml = runCatching { httpGet("http://$ip:8060/query/active-app") }.getOrNull()
                val parsedActive = parseRokuActiveAppXml(activeXml)

                TvLiveState(
                    online = true,
                    poweredOn = poweredOn,
                    volume = audio?.volume,
                    volumeMax = 100,
                    muted = audio?.muted ?: false,
                    activeApp = parsedActive.activeApp,
                    activeInput = parsedActive.activeInput,
                    isHomeScreen = parsedActive.isHomeScreen
                )
            }
        }

    override suspend fun wake(device: TvDevice): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                if (device.mac.isNotBlank()) {
                    wolSender.sendWakeOnLan(device.mac, ip)
                }
                // Poll briefly for device-info reachability, then send discrete PowerOn
                var reachable = false
                for (attempt in 0 until 5) {
                    val ok = runCatching {
                        httpGet("http://$ip:8060/query/device-info")
                        true
                    }.getOrDefault(false)
                    if (ok) {
                        reachable = true
                        break
                    }
                    delay(400L)
                }
                if (reachable) {
                    httpPost("http://$ip:8060/keypress/PowerOn")
                }
            }
        }

    override fun disconnect(deviceId: String) {
        volumeJobs.remove(deviceId)?.cancel()
    }

    override fun close() {
        volumeJobs.values.forEach { it.cancel() }
        volumeJobs.clear()
        scope.cancel()
        client.dispatcher.executorService.shutdown()
        client.connectionPool.evictAll()
    }

    private data class AudioState(val volume: Int, val muted: Boolean)

    private fun fetchAudioState(ip: String): AudioState? {
        return runCatching {
            val xml = httpGet("http://$ip:8060/query/audio-device")
            val vol = extractXmlTag(xml, "volume")?.toIntOrNull()
                ?: Regex("volume=\"(\\d+)\"").find(xml)?.groupValues?.get(1)?.toIntOrNull()
                ?: return null
            val muted = extractXmlTag(xml, "muted")?.equals("true", ignoreCase = true)
                ?: Regex("muted=\"(true|false)\"", RegexOption.IGNORE_CASE)
                    .find(xml)?.groupValues?.get(1)?.equals("true", ignoreCase = true)
                ?: false
            AudioState(vol.coerceIn(0, 100), muted)
        }.getOrNull()
    }

    private class HttpStatusException(val code: Int, message: String) : IOException(message)

    private fun httpGet(url: String): String {
        val req = Request.Builder().url(url).get().build()
        client.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) {
                throw HttpStatusException(resp.code, "Roku ECP GET $url failed with HTTP ${resp.code}")
            }
            return resp.body?.string().orEmpty()
        }
    }

    private fun httpPost(url: String) {
        var lastTransient: IOException? = null
        for (attempt in 0..1) {
            val builder = Request.Builder().url(url).post(emptyBody)
            if (attempt > 0) {
                builder.header("Connection", "close")
            }
            try {
                client.newCall(builder.build()).execute().use { resp ->
                    if (resp.code == 403) {
                        throw HttpStatusException(
                            403,
                            "HTTP 403 Forbidden en Roku ECP. Activa Control por aplicaciones móviles → Permisivo en tu Roku TV."
                        )
                    }
                    if (!resp.isSuccessful) {
                        throw HttpStatusException(
                            resp.code,
                            "Roku ECP POST $url failed with HTTP ${resp.code}"
                        )
                    }
                }
                return
            } catch (e: HttpStatusException) {
                throw e
            } catch (e: IOException) {
                lastTransient = e
                if (attempt == 1) throw e
            }
        }
        if (lastTransient != null) throw lastTransient
    }

    private fun mapKeyToEcp(key: RemoteKey): String? = when (key) {
        RemoteKey.HOME -> "Home"
        RemoteKey.BACK -> "Back"
        RemoteKey.UP -> "Up"
        RemoteKey.DOWN -> "Down"
        RemoteKey.LEFT -> "Left"
        RemoteKey.RIGHT -> "Right"
        RemoteKey.SELECT -> "Select"
        RemoteKey.MENU, RemoteKey.INFO, RemoteKey.GUIDE -> "Info"
        RemoteKey.PLAY_PAUSE, RemoteKey.PLAY, RemoteKey.PAUSE -> "Play"
        RemoteKey.REW -> "Rev"
        RemoteKey.FWD -> "Fwd"
        RemoteKey.REPLAY_10S -> "InstantReplay"
        RemoteKey.VOL_UP -> "VolumeUp"
        RemoteKey.VOL_DOWN -> "VolumeDown"
        RemoteKey.MUTE -> "VolumeMute"
        RemoteKey.CH_UP -> "ChannelUp"
        RemoteKey.CH_DOWN -> "ChannelDown"
        RemoteKey.POWER_ON -> "PowerOn"
        RemoteKey.POWER_OFF, RemoteKey.SCREEN_OFF -> "PowerOff"
        RemoteKey.BACKSPACE -> "Backspace"
        RemoteKey.ENTER -> "Enter"
        RemoteKey.DIGIT_0 -> "Lit_0"
        RemoteKey.DIGIT_1 -> "Lit_1"
        RemoteKey.DIGIT_2 -> "Lit_2"
        RemoteKey.DIGIT_3 -> "Lit_3"
        RemoteKey.DIGIT_4 -> "Lit_4"
        RemoteKey.DIGIT_5 -> "Lit_5"
        RemoteKey.DIGIT_6 -> "Lit_6"
        RemoteKey.DIGIT_7 -> "Lit_7"
        RemoteKey.DIGIT_8 -> "Lit_8"
        RemoteKey.DIGIT_9 -> "Lit_9"
    }

    private fun encodeRokuLiteral(charStr: String): String {
        val bytes = charStr.toByteArray(StandardCharsets.UTF_8)
        val sb = StringBuilder()
        for (b in bytes) {
            val u = b.toInt() and 0xFF
            val isUnreserved = (u in 'A'.code..'Z'.code) ||
                (u in 'a'.code..'z'.code) ||
                (u in '0'.code..'9'.code) ||
                u == '-'.code || u == '_'.code || u == '.'.code || u == '~'.code
            if (isUnreserved) {
                sb.append(u.toChar())
            } else {
                sb.append(String.format("%%%02X", u))
            }
        }
        return sb.toString()
    }

    private fun extractXmlTag(xml: String, tag: String): String? =
        Regex("<$tag[^>]*>(.*?)</$tag>", setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL))
            .find(xml)?.groupValues?.get(1)?.trim()

    internal data class RawRokuApp(val id: String, val type: String, val name: String)

    internal data class ParsedRokuActiveApp(
        val activeApp: String?,
        val activeInput: String?,
        val isHomeScreen: Boolean
    )

    companion object {
        private val APP_ELEMENT_REGEX = Regex(
            "<app\\b([^>]*?)(?:/>|>(.*?)</app>)",
            setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL)
        )
        private val ATTR_ID_REGEX = Regex(
            "\\bid\\s*=\\s*[\"']([^\"']+)[\"']",
            RegexOption.IGNORE_CASE
        )
        private val ATTR_TYPE_REGEX = Regex(
            "\\btype\\s*=\\s*[\"']([^\"']+)[\"']",
            RegexOption.IGNORE_CASE
        )
        private val ATTR_UI_LOC_REGEX = Regex(
            "\\bui-location\\s*=\\s*[\"']([^\"']+)[\"']",
            RegexOption.IGNORE_CASE
        )

        private fun normalizeRokuLabel(raw: String): String =
            raw.replace('\u00A0', ' ')
                .replace("&#160;", " ")
                .replace("&nbsp;", " ", ignoreCase = true)
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace(Regex("\\s+"), " ")
                .trim()

        private fun appColorHex(id: String, name: String): String {
            val lower = name.lowercase(Locale.US)
            return when {
                id == "12" || "netflix" in lower -> "#E50914"
                id == "837" || "youtube" in lower -> "#FF0000"
                id == "13" || "prime" in lower -> "#00A8E1"
                id == "291097" || "disney" in lower -> "#113CCF"
                id == "22297" || "spotify" in lower -> "#1DB954"
                "max" in lower || "hbo" in lower -> "#5822B4"
                "vix" in lower -> "#FF5A00"
                else -> "#3B1D5E"
            }
        }

        internal fun parseRokuAppsXml(xml: String): List<RawRokuApp> {
            return APP_ELEMENT_REGEX.findAll(xml).mapNotNull { match ->
                val attrs = match.groupValues[1]
                val name = match.groupValues[2]
                val id = ATTR_ID_REGEX.find(attrs)?.groupValues?.get(1)?.trim()
                    ?.takeIf { it.isNotEmpty() } ?: return@mapNotNull null
                val type = ATTR_TYPE_REGEX.find(attrs)?.groupValues?.get(1)?.trim()
                    ?.takeIf { it.isNotEmpty() }
                    ?: if (id.startsWith("tvinput.", ignoreCase = true)) "tvin" else "appl"
                RawRokuApp(id, type, name)
            }.toList()
        }

        internal fun isRokuInputEntry(id: String, type: String): Boolean =
            type.equals("tvin", ignoreCase = true) || id.startsWith("tvinput.", ignoreCase = true)

        internal fun formatRokuInputLabel(id: String, rawName: String): String {
            val cleaned = normalizeRokuLabel(rawName)
            val idLower = id.trim().lowercase(Locale.US)
            if (idLower.startsWith("tvinput.hdmi")) {
                val portNum = idLower.removePrefix("tvinput.hdmi").trim()
                val portLabel = if (portNum.isNotEmpty()) "HDMI $portNum" else "HDMI"
                if (cleaned.isEmpty() || cleaned.equals(portLabel, ignoreCase = true)) {
                    return portLabel
                }
                if (cleaned.lowercase(Locale.US).startsWith(portLabel.lowercase(Locale.US))) {
                    return cleaned
                }
                return "$portLabel · $cleaned"
            }
            return when (idLower) {
                "tvinput.cvbs", "tvinput.av1" -> {
                    if (cleaned.isEmpty() || cleaned.equals("AV", ignoreCase = true)) {
                        "AV"
                    } else {
                        "AV · $cleaned"
                    }
                }
                "tvinput.dtv" -> cleaned.ifEmpty { "TV en vivo" }
                else -> cleaned.ifEmpty { id.substringAfter("tvinput.", id).uppercase(Locale.US) }
            }
        }

        internal fun parseRokuAppsCatalog(xml: String, deviceIp: String): List<TvApp> {
            val ip = requirePrivateLanIp(deviceIp)
            val seenIds = HashSet<String>()
            return parseRokuAppsXml(xml)
                .filter { entry ->
                    !isRokuInputEntry(entry.id, entry.type) &&
                        (entry.type.equals("appl", ignoreCase = true) || entry.type.isBlank())
                }
                .mapNotNull { entry ->
                    if (!seenIds.add(entry.id)) return@mapNotNull null
                    val cleanName = normalizeRokuLabel(entry.name).ifBlank { entry.id }
                    val iconUrl = if (isSafePathSegment(entry.id)) {
                        HttpUrl.Builder()
                            .scheme("http")
                            .host(ip)
                            .port(8060)
                            .addPathSegments("query/icon")
                            .addPathSegment(entry.id)
                            .build()
                            .toString()
                    } else {
                        null
                    }
                    TvApp(
                        id = entry.id,
                        name = cleanName,
                        iconUrl = iconUrl,
                        bgHex = appColorHex(entry.id, cleanName),
                        abbr = cleanName.take(2).uppercase(Locale.US)
                    )
                }
        }

        internal fun parseRokuInputsCatalog(xml: String, activeId: String? = null): List<VideoInput> {
            val seenIds = HashSet<String>()
            return parseRokuAppsXml(xml)
                .filter { isRokuInputEntry(it.id, it.type) }
                .mapNotNull { entry ->
                    val dedupeKey = entry.id.lowercase(Locale.US)
                    if (!seenIds.add(dedupeKey)) return@mapNotNull null
                    val suffix = entry.id.substringAfter("tvinput.", "").uppercase(Locale.US)
                    val label = formatRokuInputLabel(entry.id, entry.name)
                    VideoInput(
                        id = entry.id,
                        label = label,
                        subtitle = suffix,
                        isActive = activeId != null && entry.id.equals(activeId, ignoreCase = true)
                    )
                }
        }

        internal fun resolveRokuLaunchId(rawId: String): String {
            val trimmed = rawId.trim()
            val mapped = when (trimmed.lowercase(Locale.US)) {
                "hdmi_1", "hdmi1" -> "tvinput.hdmi1"
                "hdmi_2", "hdmi2" -> "tvinput.hdmi2"
                "hdmi_3", "hdmi3" -> "tvinput.hdmi3"
                "hdmi_4", "hdmi4" -> "tvinput.hdmi4"
                "av_1", "av1", "av" -> "tvinput.cvbs"
                "live_tv", "livetv", "dtv" -> "tvinput.dtv"
                "netflix" -> "12"
                "youtube" -> "837"
                "prime", "primevideo" -> "13"
                "disney", "disneyplus" -> "291097"
                "spotify" -> "22297"
                "crunchyroll" -> "2595"
                else -> trimmed
            }
            return requireSafePathSegment(mapped, "appId")
        }

        internal fun buildRokuLaunchUrl(deviceIp: String, appId: String): String {
            val ip = requirePrivateLanIp(deviceIp)
            val safeAppId = resolveRokuLaunchId(appId)
            return HttpUrl.Builder()
                .scheme("http")
                .host(ip)
                .port(8060)
                .addPathSegment("launch")
                .addPathSegment(safeAppId)
                .build()
                .toString()
        }

        private fun extractActiveAppId(xml: String?): String? {
            if (xml.isNullOrBlank()) return null
            val activeMatch = APP_ELEMENT_REGEX.find(xml) ?: return null
            return ATTR_ID_REGEX.find(activeMatch.groupValues[1])?.groupValues?.get(1)?.trim()
                ?.takeIf { it.isNotEmpty() }
        }

        internal fun parseRokuActiveAppXml(xml: String?): ParsedRokuActiveApp {
            if (xml.isNullOrBlank()) {
                return ParsedRokuActiveApp(activeApp = null, activeInput = null, isHomeScreen = true)
            }
            val activeMatch = APP_ELEMENT_REGEX.find(xml)
                ?: return ParsedRokuActiveApp(activeApp = null, activeInput = null, isHomeScreen = true)

            val attrs = activeMatch.groupValues[1]
            val activeName = normalizeRokuLabel(activeMatch.groupValues[2])
            val activeId = ATTR_ID_REGEX.find(attrs)?.groupValues?.get(1)?.trim().orEmpty()
            val activeType = ATTR_TYPE_REGEX.find(attrs)?.groupValues?.get(1)?.trim().orEmpty()
            val uiLocation = ATTR_UI_LOC_REGEX.find(attrs)?.groupValues?.get(1)?.trim().orEmpty()

            val isInput = isRokuInputEntry(activeId, activeType)
            val isHome = activeId.isBlank() ||
                activeType.equals("home", ignoreCase = true) ||
                uiLocation.equals("home", ignoreCase = true) ||
                activeName.equals("Roku", ignoreCase = true) ||
                activeName.equals("Roku Home", ignoreCase = true) ||
                activeName.equals("Roku Dynamic Menu", ignoreCase = true)

            return ParsedRokuActiveApp(
                activeApp = if (!isInput) activeName.ifBlank { null } else null,
                activeInput = if (isInput) formatRokuInputLabel(activeId, activeName) else null,
                isHomeScreen = isHome
            )
        }
    }
}
