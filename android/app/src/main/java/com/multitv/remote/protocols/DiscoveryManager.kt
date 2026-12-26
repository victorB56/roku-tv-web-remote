package com.multitv.remote.protocols

import android.content.Context
import android.net.wifi.WifiManager
import com.multitv.remote.data.model.DiscoveredTv
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URLDecoder
import java.nio.charset.StandardCharsets
import java.util.concurrent.ConcurrentHashMap

class DiscoveryManager(private val context: Context) {

    private val httpClient = createLanOkHttpClient(
        connectTimeoutMs = 1_200L,
        readTimeoutMs = 1_500L,
        writeTimeoutMs = 1_200L
    )

    private val json = Json { ignoreUnknownKeys = true }

    suspend fun discoverAll(manualIp: String? = null): List<DiscoveredTv> = withContext(Dispatchers.IO) {
        if (!manualIp.isNullOrBlank()) {
            val ip = manualIp.trim()
            if (!isPrivateLanIp(ip)) return@withContext emptyList()
            return@withContext probeSingleHost(ip)
        }

        val wifiManager = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        val multicastLock = runCatching {
            wifiManager?.createMulticastLock("MultiTvRemoteDiscoveryLock")?.apply {
                setReferenceCounted(false)
                acquire()
            }
        }.getOrNull()

        try {
            coroutineScope {
                val ssdpDeferred = async { runSsdpDiscovery() }
                val subnetDeferred = async { runSubnetPortScan() }

                val ssdpHits = ssdpDeferred.await()
                val portScanHits = subnetDeferred.await()

                classifyCandidates(ssdpHits, portScanHits)
            }
        } finally {
            runCatching {
                if (multicastLock?.isHeld == true) multicastLock.release()
            }
        }
    }

    private suspend fun probeSingleHost(ip: String): List<DiscoveredTv> {
        // 1. Roku TV (:8060)
        if (isTcpPortOpen(ip, 8060, 500)) {
            val roku = fetchRokuInfo(ip)
            return listOf(
                DiscoveredTv(
                    brand = TvBrand.ROKU,
                    ip = ip,
                    mac = roku?.mac.orEmpty(),
                    name = roku?.name ?: "Roku TV",
                    model = roku?.model ?: "Roku ECP",
                    requiresPairing = false,
                    protocolHint = "ECP :8060"
                )
            )
        }

        // 2. LG webOS (:3001 / :3000) — MUST be checked before :8008 because modern webOS TVs have Chromecast Built-in!
        if (isTcpPortOpen(ip, 3001, 500) || isTcpPortOpen(ip, 3000, 400)) {
            val castName = fetchEurekaInfo(ip)?.name?.takeIf { it != "Android TV" }
            return listOf(
                DiscoveredTv(
                    brand = TvBrand.LG_WEBOS,
                    ip = ip,
                    name = castName ?: "LG webOS TV",
                    model = "webOS SSAP",
                    requiresPairing = true,
                    protocolHint = "WSS :3001"
                )
            )
        }

        // 3. Android TV / Google TV / Izzi TV — strictly requires Remote v2 port :6466 (never :8008 alone!)
        if (isTcpPortOpen(ip, 6466, 500)) {
            val eureka = fetchEurekaInfo(ip)
            return listOf(
                DiscoveredTv(
                    brand = TvBrand.ANDROID_TV,
                    ip = ip,
                    name = eureka?.name ?: "Android TV",
                    model = eureka?.model ?: "Android TV Remote v2",
                    requiresPairing = true,
                    protocolHint = "mTLS :6466/:6467"
                )
            )
        }

        // 4. Amazon Fire TV (:8080 / :8009)
        if (isTcpPortOpen(ip, 8080, 500) || isTcpPortOpen(ip, 8009, 500)) {
            return listOf(
                DiscoveredTv(
                    brand = TvBrand.FIRE_TV,
                    ip = ip,
                    name = "Amazon Fire TV",
                    model = "Fire TV Lightning",
                    requiresPairing = true,
                    protocolHint = "Lightning :8080"
                )
            )
        }

        return emptyList()
    }

    private data class SsdpHit(
        val ip: String,
        val st: String,
        val location: String,
        val mac: String,
        val friendlyNameHeader: String
    )

    private data class PortScanResult(
        val rokuIps: Set<String>,
        val webOsIps: Set<String>,
        val androidTvIps: Set<String>,
        val fireTvIps: Set<String>
    )

    private fun runSsdpDiscovery(): List<SsdpHit> {
        val targets = listOf(
            "roku:ecp",
            "urn:lge-com:service:webos-second-screen:1",
            "urn:dial-multiscreen-org:service:dial:1"
        )
        val hits = mutableListOf<SsdpHit>()
        val multicastAddr = InetAddress.getByName("239.255.255.250")

        runCatching {
            DatagramSocket().use { socket ->
                socket.soTimeout = 400
                for (st in targets) {
                    val query = buildString {
                        append("M-SEARCH * HTTP/1.1\r\n")
                        append("HOST: 239.255.255.250:1900\r\n")
                        append("MAN: \"ssdp:discover\"\r\n")
                        append("MX: 2\r\n")
                        append("ST: $st\r\n\r\n")
                    }.toByteArray(StandardCharsets.UTF_8)
                    val packet = DatagramPacket(query, query.size, multicastAddr, 1900)
                    runCatching { socket.send(packet) }
                }

                val deadline = System.currentTimeMillis() + 1_800L
                val buffer = ByteArray(4096)
                while (System.currentTimeMillis() < deadline) {
                    val response = DatagramPacket(buffer, buffer.size)
                    try {
                        socket.receive(response)
                        val senderIp = response.address?.hostAddress ?: continue
                        if (!isPrivateLanIp(senderIp)) continue
                        val payload = String(response.data, 0, response.length, StandardCharsets.UTF_8)
                        parseSsdpResponse(senderIp, payload)?.let { hits.add(it) }
                    } catch (_: SocketTimeoutException) {
                        // Continue waiting until deadline
                    }
                }
            }
        }
        return hits
    }

    private fun parseSsdpResponse(senderIp: String, raw: String): SsdpHit? {
        val headers = mutableMapOf<String, String>()
        raw.lineSequence().drop(1).forEach { line ->
            val idx = line.indexOf(':')
            if (idx > 0) {
                val key = line.substring(0, idx).trim().lowercase()
                val value = line.substring(idx + 1).trim()
                headers[key] = value
            }
        }
        val st = headers["st"] ?: headers["nt"] ?: ""
        val location = headers["location"] ?: ""
        val wakeup = headers["wakeup"] ?: ""
        val mac = Regex("MAC=([0-9A-Fa-f:]{17})", RegexOption.IGNORE_CASE)
            .find(wakeup)?.groupValues?.get(1)?.uppercase().orEmpty()
        val rawName = headers["dlnadevicename.lge.com"] ?: headers["lglink-name"] ?: ""
        val decodedName = runCatching {
            URLDecoder.decode(rawName, "UTF-8")
        }.getOrDefault(rawName)

        return SsdpHit(
            ip = senderIp,
            st = st,
            location = location,
            mac = mac,
            friendlyNameHeader = decodedName
        )
    }

    private suspend fun runSubnetPortScan(): PortScanResult = coroutineScope {
        val localIp = findLocalLanIp() ?: return@coroutineScope PortScanResult(
            emptySet(), emptySet(), emptySet(), emptySet()
        )
        val prefix = localIp.substringBeforeLast('.')
        val rokuIps = ConcurrentHashMap.newKeySet<String>()
        val webOsIps = ConcurrentHashMap.newKeySet<String>()
        val androidTvIps = ConcurrentHashMap.newKeySet<String>()
        val fireTvIps = ConcurrentHashMap.newKeySet<String>()
        val semaphore = Semaphore(48)

        (1..254).map { host ->
            val ip = "$prefix.$host"
            async(Dispatchers.IO) {
                if (ip == localIp) return@async
                semaphore.withPermit {
                    // Probe Android TV :6466 first!
                    if (isTcpPortOpen(ip, 6466, 260)) {
                        androidTvIps.add(ip)
                        return@withPermit
                    }
                    if (isTcpPortOpen(ip, 8060, 220)) {
                        rokuIps.add(ip)
                        return@withPermit
                    }
                    if (isTcpPortOpen(ip, 3001, 220)) {
                        webOsIps.add(ip)
                        return@withPermit
                    }
                    if (isTcpPortOpen(ip, 8080, 220)) {
                        fireTvIps.add(ip)
                    }
                }
            }
        }.awaitAll()

        PortScanResult(rokuIps, webOsIps, androidTvIps, fireTvIps)
    }

    private suspend fun classifyCandidates(
        ssdpHits: List<SsdpHit>,
        scan: PortScanResult
    ): List<DiscoveredTv> = coroutineScope {
        val results = linkedMapOf<String, DiscoveredTv>()
        val macByIp = mutableMapOf<String, String>()
        val lgNameByIp = mutableMapOf<String, String>()

        for (hit in ssdpHits) {
            if (hit.mac.isNotBlank()) macByIp[hit.ip] = hit.mac
            if (hit.friendlyNameHeader.isNotBlank()) lgNameByIp[hit.ip] = hit.friendlyNameHeader
        }

        // 1. Roku TV (:8060 / roku:ecp)
        val rokuCandidates = linkedSetOf<String>()
        rokuCandidates.addAll(scan.rokuIps)
        ssdpHits.filter { it.st.contains("roku:ecp", ignoreCase = true) }
            .forEach { rokuCandidates.add(it.ip) }

        val rokuTvs = rokuCandidates.filter { it !in results }.map { ip ->
            async(Dispatchers.IO) {
                val info = fetchRokuInfo(ip)
                DiscoveredTv(
                    brand = TvBrand.ROKU,
                    ip = ip,
                    mac = info?.mac?.ifBlank { macByIp[ip].orEmpty() } ?: macByIp[ip].orEmpty(),
                    name = info?.name ?: "Roku TV",
                    model = info?.model ?: "Roku ECP",
                    requiresPairing = false,
                    protocolHint = "ECP :8060"
                )
            }
        }.awaitAll()
        rokuTvs.forEach { results[it.ip] = it }

        // 2. LG webOS (:3001 / webos-second-screen) — MUST come before Android TV because modern webOS TVs expose :8008 Chromecast Built-in!
        val webOsCandidates = linkedSetOf<String>()
        webOsCandidates.addAll(scan.webOsIps)
        ssdpHits.filter { it.st.contains("webos-second-screen", ignoreCase = true) }
            .forEach { webOsCandidates.add(it.ip) }

        val webOsTvs = webOsCandidates.filter { it !in results }.map { ip ->
            async(Dispatchers.IO) {
                val friendly = lgNameByIp[ip]?.takeIf { it.isNotBlank() }
                    ?: fetchEurekaInfo(ip)?.name?.takeIf { it != "Android TV" }
                    ?: "LG webOS TV"
                DiscoveredTv(
                    brand = TvBrand.LG_WEBOS,
                    ip = ip,
                    mac = macByIp[ip].orEmpty(),
                    name = friendly,
                    model = "webOS SSAP",
                    requiresPairing = true,
                    protocolHint = "WSS :3001"
                )
            }
        }.awaitAll()
        webOsTvs.forEach { results[it.ip] = it }

        // 3. Android TV / Google TV / Izzi TV — strictly requires Remote v2 port :6466 (never :8008 alone!)
        val androidCandidates = linkedSetOf<String>()
        androidCandidates.addAll(scan.androidTvIps.filter { it !in results })
        val dialHits = ssdpHits.filter {
            it.st.contains("dial", ignoreCase = true) || it.location.contains(":8009")
        }
        val dialAndroidChecks = dialHits.map { it.ip }.distinct().filter { it !in results && it !in androidCandidates }.map { ip ->
            async(Dispatchers.IO) {
                if (isTcpPortOpen(ip, 6466, 300)) ip else null
            }
        }.awaitAll().filterNotNull()
        androidCandidates.addAll(dialAndroidChecks)

        val androidTvs = androidCandidates.filter { it !in results }.map { ip ->
            async(Dispatchers.IO) {
                val eureka = fetchEurekaInfo(ip)
                DiscoveredTv(
                    brand = TvBrand.ANDROID_TV,
                    ip = ip,
                    mac = macByIp[ip].orEmpty(),
                    name = eureka?.name ?: "Android TV",
                    model = eureka?.model ?: "Android TV Remote v2",
                    requiresPairing = true,
                    protocolHint = "mTLS :6466/:6467"
                )
            }
        }.awaitAll()
        androidTvs.forEach { results[it.ip] = it }

        // 4. Amazon Fire TV (:8080 or Amazon-filtered DIAL :8009), strictly excluding Android TVs!
        val fireCandidates = linkedSetOf<String>()
        fireCandidates.addAll(scan.fireTvIps)
        val dialLocationByIp = dialHits
            .filter { isValidSsdpLocation(it.location, it.ip) }
            .associate { it.ip to it.location }
        dialHits.forEach { fireCandidates.add(it.ip) }

        val fireTvs = fireCandidates.filter { it !in results }.map { ip ->
            async(Dispatchers.IO) {
                val hasLightning = ip in scan.fireTvIps || isTcpPortOpen(ip, 8080, 300)
                val dialInfo = dialLocationByIp[ip]?.let { fetchDialDeviceXml(it, ip) }
                val isAmazon = dialInfo?.isAmazonFireTv == true || hasLightning
                if (!isAmazon) return@async null
                DiscoveredTv(
                    brand = TvBrand.FIRE_TV,
                    ip = ip,
                    mac = macByIp[ip].orEmpty(),
                    name = dialInfo?.friendlyName?.ifBlank { "Amazon Fire TV" } ?: "Amazon Fire TV",
                    model = dialInfo?.modelName?.ifBlank { "Fire TV Lightning" } ?: "Fire TV Lightning",
                    requiresPairing = true,
                    protocolHint = "Lightning :8080"
                )
            }
        }.awaitAll().filterNotNull()
        fireTvs.forEach { results[it.ip] = it }

        results.values.sortedWith(compareBy({ it.brand.ordinal }, { it.name }))
    }

    private data class EurekaInfo(val name: String, val model: String)

    private fun fetchEurekaInfo(ip: String): EurekaInfo? {
        if (!isPrivateLanIp(ip)) return null
        return runCatching {
            val req = Request.Builder()
                .url("http://$ip:8008/setup/eureka_info?options=detail")
                .get()
                .build()
            httpClient.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return null
                val body = resp.body?.string().orEmpty()
                val obj = json.parseToJsonElement(body).jsonObject
                val name = obj["name"]?.jsonPrimitive?.content?.takeIf { it.isNotBlank() } ?: "Android TV"
                val build = obj["cast_build_revision"]?.jsonPrimitive?.content.orEmpty()
                val model = if (build.isNotBlank()) "Android TV ($build)" else "Android TV"
                EurekaInfo(name, model)
            }
        }.getOrNull()
    }

    private data class RokuInfo(val name: String, val model: String, val mac: String)

    private fun fetchRokuInfo(ip: String): RokuInfo? {
        if (!isPrivateLanIp(ip)) return null
        return runCatching {
            val req = Request.Builder()
                .url("http://$ip:8060/query/device-info")
                .get()
                .build()
            httpClient.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return null
                val xml = resp.body?.string().orEmpty()
                val name = extractXmlTag(xml, "user-device-name")
                    ?.ifBlank { null }
                    ?: extractXmlTag(xml, "friendly-device-name")?.ifBlank { null }
                    ?: extractXmlTag(xml, "friendly-model-name")?.ifBlank { null }
                    ?: "Roku TV"
                val model = extractXmlTag(xml, "model-name").orEmpty()
                val mac = extractXmlTag(xml, "wifi-mac")?.ifBlank { null }
                    ?: extractXmlTag(xml, "ethernet-mac").orEmpty()
                RokuInfo(name, model, mac.uppercase())
            }
        }.getOrNull()
    }

    private data class DialInfo(
        val friendlyName: String,
        val manufacturer: String,
        val modelName: String
    ) {
        val isAmazonFireTv: Boolean
            get() = manufacturer.contains("Amazon", ignoreCase = true) ||
                modelName.startsWith("AFT", ignoreCase = true) ||
                friendlyName.contains("Fire TV", ignoreCase = true)
    }

    private fun fetchDialDeviceXml(locationUrl: String, expectedSenderIp: String): DialInfo? {
        if (!isValidSsdpLocation(locationUrl, expectedSenderIp)) return null
        return runCatching {
            val req = Request.Builder().url(locationUrl.trim()).get().build()
            httpClient.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return null
                val xml = resp.body?.string().orEmpty()
                DialInfo(
                    friendlyName = extractXmlTag(xml, "friendlyName").orEmpty(),
                    manufacturer = extractXmlTag(xml, "manufacturer").orEmpty(),
                    modelName = extractXmlTag(xml, "modelName").orEmpty()
                )
            }
        }.getOrNull()
    }

    private fun extractXmlTag(xml: String, tag: String): String? {
        val match = Regex("<$tag[^>]*>(.*?)</$tag>", setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL))
            .find(xml)
        return match?.groupValues?.get(1)?.trim()
    }

    private fun isTcpPortOpen(ip: String, port: Int, timeoutMs: Int): Boolean {
        return runCatching {
            Socket().use { socket ->
                socket.connect(InetSocketAddress(ip, port), timeoutMs)
                true
            }
        }.getOrDefault(false)
    }

    private fun findLocalLanIp(): String? {
        return runCatching {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return null
            while (interfaces.hasMoreElements()) {
                val nif = interfaces.nextElement()
                if (!nif.isUp || nif.isLoopback) continue
                val addrs = nif.inetAddresses
                while (addrs.hasMoreElements()) {
                    val addr = addrs.nextElement()
                    if (addr is Inet4Address) {
                        val host = addr.hostAddress ?: continue
                        if (isPrivateLanIp(host)) return host
                    }
                }
            }
            null
        }.getOrNull()
    }
}

fun normalizeMacAddress(mac: String): String =
    mac.trim().replace(":", "").replace("-", "").uppercase()

internal fun isValidSsdpLocation(locationUrl: String, senderIp: String): Boolean {
    val parsed = locationUrl.trim().toHttpUrlOrNull() ?: return false
    val expectedIp = senderIp.trim()
    return parsed.scheme in listOf("http", "https") &&
        parsed.host == expectedIp &&
        isPrivateLanIp(parsed.host)
}

fun filterAlreadyAddedTvs(
    discovered: List<DiscoveredTv>,
    saved: List<TvDevice>
): List<DiscoveredTv> {
    if (discovered.isEmpty() || saved.isEmpty()) return discovered
    val savedIps = saved.mapNotNull { it.ip.trim().takeIf { ip -> ip.isNotEmpty() } }.toSet()
    val savedMacs = saved.mapNotNull { normalizeMacAddress(it.mac).takeIf { mac -> mac.isNotEmpty() } }.toSet()
    return discovered.filterNot { tv ->
        val ip = tv.ip.trim()
        val mac = normalizeMacAddress(tv.mac)
        (ip.isNotEmpty() && ip in savedIps) || (mac.isNotEmpty() && mac in savedMacs)
    }
}
