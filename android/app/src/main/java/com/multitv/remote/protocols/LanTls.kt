package com.multitv.remote.protocols

import okhttp3.Call
import okhttp3.Dns
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Request
import java.io.IOException
import java.net.InetAddress
import java.net.UnknownHostException
import java.security.SecureRandom
import java.security.cert.X509Certificate
import java.util.Locale
import java.util.concurrent.TimeUnit
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.KeyManager
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager

private val ALLOWED_AMAZON_CDN_DOMAINS = listOf(
    "media-amazon.com",
    "ssl-images-amazon.com",
    "images-amazon.com"
)

private val SAFE_PATH_SEGMENT_REGEX = Regex("^[A-Za-z0-9._-]+$")

/**
 * Validates that [ip] is a unicast RFC-1918 private IPv4 address.
 * Rejects public IPs, loopback (127/8), link-local (169.254/16), multicast,
 * broadcast, network zero addresses, and malformed strings.
 */
fun isPrivateLanIp(ip: String): Boolean {
    val trimmed = ip.trim()
    if (trimmed.isEmpty()) return false
    val parts = trimmed.split('.')
    if (parts.size != 4) return false

    val octets = IntArray(4)
    for (i in 0..3) {
        val part = parts[i]
        if (part.isEmpty() || part.length > 3) return false
        if (part.length > 1 && part[0] == '0') return false
        val value = part.toIntOrNull() ?: return false
        if (value !in 0..255) return false
        octets[i] = value
    }

    val a = octets[0]
    val b = octets[1]
    val c = octets[2]
    val d = octets[3]

    return when {
        // 10.0.0.0/8 (exclude network 10.0.0.0 and broadcast 10.255.255.255)
        a == 10 -> !(b == 0 && c == 0 && d == 0) && !(b == 255 && c == 255 && d == 255)
        // 172.16.0.0/12 (exclude network 172.16.0.0 and broadcast 172.31.255.255)
        a == 172 && b in 16..31 -> !(b == 16 && c == 0 && d == 0) && !(b == 31 && c == 255 && d == 255)
        // 192.168.0.0/16 (exclude /24 network .0 and broadcast .255)
        a == 192 && b == 168 -> d in 1..254
        else -> false
    }
}

fun requirePrivateLanIp(ip: String): String {
    val trimmed = ip.trim()
    require(isPrivateLanIp(trimmed)) {
        "IP '$trimmed' is not a valid RFC-1918 private LAN IPv4 address"
    }
    return trimmed
}

/**
 * Validates that [host] is an allowed Amazon Fire TV app-art CDN domain or subdomain.
 */
fun isAllowedAmazonCdnHost(host: String): Boolean {
    val normalized = host.trim().lowercase(Locale.US)
    if (normalized.isEmpty() || normalized.endsWith(".")) return false
    return ALLOWED_AMAZON_CDN_DOMAINS.any { domain ->
        normalized == domain || normalized.endsWith(".$domain")
    }
}

/**
 * Validates that [url] is an HTTPS URL targeting an allowed Amazon CDN domain.
 */
fun isAllowedAmazonCdnUrl(url: String): Boolean {
    val parsed = url.trim().toHttpUrlOrNull() ?: return false
    return parsed.scheme == "https" && isAllowedAmazonCdnHost(parsed.host)
}

/**
 * Validates that an icon URL returned by a TV driver points strictly to [deviceIp]
 * (http/https on the same RFC-1918 TV) or, when [allowAmazonCdn] is true, an HTTPS
 * Amazon CDN host.
 */
fun isAllowedDeviceIconUrl(
    url: String,
    deviceIp: String,
    allowAmazonCdn: Boolean = false
): Boolean {
    val parsed = url.trim().toHttpUrlOrNull() ?: return false
    val host = parsed.host
    val expectedIp = deviceIp.trim()
    if (host == expectedIp && isPrivateLanIp(host) && (parsed.scheme == "http" || parsed.scheme == "https")) {
        return true
    }
    if (allowAmazonCdn && parsed.scheme == "https" && isAllowedAmazonCdnHost(host)) {
        return true
    }
    return false
}

/**
 * Validates an app ID / package name path segment against `^[A-Za-z0-9._-]+$`
 * while rejecting path traversal (`..`).
 */
fun isSafePathSegment(value: String): Boolean {
    val trimmed = value.trim()
    return trimmed.isNotEmpty() && !trimmed.contains("..") && SAFE_PATH_SEGMENT_REGEX.matches(trimmed)
}

fun requireSafePathSegment(value: String, label: String = "appId"): String {
    val trimmed = value.trim()
    require(isSafePathSegment(trimmed)) {
        "Invalid $label path segment"
    }
    return trimmed
}

/**
 * Custom DNS resolver for LAN-only clients: rejects hostnames and only parses
 * literal RFC-1918 IPv4 addresses without performing external DNS lookups.
 */
private val lanOnlyDns = object : Dns {
    override fun lookup(hostname: String): List<InetAddress> {
        if (!isPrivateLanIp(hostname)) {
            throw UnknownHostException("Blocked DNS lookup for non-private LAN host: $hostname")
        }
        return listOf(InetAddress.getByName(hostname))
    }
}

/**
 * TrustManager accepting self-signed device certificates strictly for local LAN TVs.
 * Must always be paired with [createLanHostnameVerifier] and [isPrivateLanIp] checks.
 */
fun createLanTrustManager(): X509TrustManager = object : X509TrustManager {
    override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) = Unit
    override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) = Unit
    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
}

/**
 * HostnameVerifier that permits self-signed certificates ONLY when connecting to
 * a validated RFC-1918 private LAN IPv4 address.
 */
fun createLanHostnameVerifier(): HostnameVerifier = HostnameVerifier { hostname, _ ->
    hostname != null && isPrivateLanIp(hostname)
}

fun createLanSslSocketFactory(
    keyManagers: Array<KeyManager>? = null,
    trustManager: X509TrustManager = createLanTrustManager()
): SSLSocketFactory {
    val sslContext = SSLContext.getInstance("TLS")
    sslContext.init(keyManagers, arrayOf(trustManager), SecureRandom())
    return sslContext.socketFactory
}

/**
 * Builds an [OkHttpClient] that accepts self-signed TLS certificates ONLY for
 * validated RFC-1918 private LAN hosts, rejecting redirects, DNS hostnames,
 * and any outbound request to non-LAN hosts.
 */
fun createLanOkHttpClient(
    connectTimeoutMs: Long = 5_000L,
    readTimeoutMs: Long = 10_000L,
    writeTimeoutMs: Long = 10_000L,
    pingIntervalMs: Long = 0L,
    protocols: List<Protocol>? = null
): OkHttpClient {
    val trustManager = createLanTrustManager()
    val sslSocketFactory = createLanSslSocketFactory(null, trustManager)
    val lanGuardInterceptor = Interceptor { chain ->
        val host = chain.request().url.host
        if (!isPrivateLanIp(host)) {
            throw IOException("Blocked outbound LAN client request to non-private host: $host")
        }
        chain.proceed(chain.request())
    }

    val builder = OkHttpClient.Builder()
        .sslSocketFactory(sslSocketFactory, trustManager)
        .hostnameVerifier(createLanHostnameVerifier())
        .followRedirects(false)
        .followSslRedirects(false)
        .dns(lanOnlyDns)
        .addInterceptor(lanGuardInterceptor)
        .addNetworkInterceptor(lanGuardInterceptor)
        .connectTimeout(connectTimeoutMs, TimeUnit.MILLISECONDS)
        .readTimeout(readTimeoutMs, TimeUnit.MILLISECONDS)
        .writeTimeout(writeTimeoutMs, TimeUnit.MILLISECONDS)

    if (pingIntervalMs > 0L) {
        builder.pingInterval(pingIntervalMs, TimeUnit.MILLISECONDS)
    }
    if (protocols != null) {
        builder.protocols(protocols)
    }
    return builder.build()
}

/**
 * Dual-routing [Call.Factory] for Coil app-icon loading:
 * - RFC-1918 private LAN IPs -> [createLanOkHttpClient] (self-signed LAN TLS, no redirects).
 * - HTTPS Amazon CDN domains (`media-amazon.com`, `ssl-images-amazon.com`, `images-amazon.com`) ->
 *   standard CA-verified HTTPS-only [OkHttpClient] (no redirects, DNS rebinding guard).
 * - Everything else -> rejected immediately without network I/O (prevents SSRF).
 */
fun createCoilRoutingOkHttpClient(
    connectTimeoutMs: Long = 3_000L,
    readTimeoutMs: Long = 5_000L,
    writeTimeoutMs: Long = 3_000L
): Call.Factory {
    val lanClient = createLanOkHttpClient(
        connectTimeoutMs = connectTimeoutMs,
        readTimeoutMs = readTimeoutMs,
        writeTimeoutMs = writeTimeoutMs
    )

    val amazonCdnGuard = Interceptor { chain ->
        val url = chain.request().url
        if (url.scheme != "https" || !isAllowedAmazonCdnHost(url.host)) {
            throw IOException("Blocked outbound Coil request to disallowed host: ${url.scheme}://${url.host}")
        }
        chain.proceed(chain.request())
    }

    val amazonCdnDns = object : Dns {
        override fun lookup(hostname: String): List<InetAddress> {
            if (!isAllowedAmazonCdnHost(hostname)) {
                throw UnknownHostException("Blocked DNS lookup for non-Amazon CDN host: $hostname")
            }
            val filtered = Dns.SYSTEM.lookup(hostname).filter { addr ->
                !addr.isLoopbackAddress &&
                    !addr.isLinkLocalAddress &&
                    !addr.isSiteLocalAddress &&
                    !addr.isAnyLocalAddress &&
                    !addr.isMulticastAddress
            }
            if (filtered.isEmpty()) {
                throw UnknownHostException("Blocked DNS rebinding to non-public address for $hostname")
            }
            return filtered
        }
    }

    val amazonCdnClient = OkHttpClient.Builder()
        .followRedirects(false)
        .followSslRedirects(false)
        .dns(amazonCdnDns)
        .addInterceptor(amazonCdnGuard)
        .addNetworkInterceptor(amazonCdnGuard)
        .connectTimeout(connectTimeoutMs, TimeUnit.MILLISECONDS)
        .readTimeout(readTimeoutMs, TimeUnit.MILLISECONDS)
        .writeTimeout(writeTimeoutMs, TimeUnit.MILLISECONDS)
        .build()

    val rejectClient = OkHttpClient.Builder()
        .followRedirects(false)
        .followSslRedirects(false)
        .addInterceptor { chain ->
            val url = chain.request().url
            throw IOException("Blocked disallowed Coil URL: ${url.scheme}://${url.host}")
        }
        .build()

    return object : Call.Factory {
        override fun newCall(request: Request): Call {
            val url = request.url
            val host = url.host
            return when {
                isPrivateLanIp(host) && (url.scheme == "http" || url.scheme == "https") ->
                    lanClient.newCall(request)
                url.scheme == "https" && isAllowedAmazonCdnHost(host) ->
                    amazonCdnClient.newCall(request)
                else ->
                    rejectClient.newCall(request)
            }
        }
    }
}

object LanTls {
    fun createCoilRoutingOkHttpClient(
        connectTimeoutMs: Long = 3_000L,
        readTimeoutMs: Long = 5_000L,
        writeTimeoutMs: Long = 3_000L
    ): Call.Factory = com.multitv.remote.protocols.createCoilRoutingOkHttpClient(
        connectTimeoutMs = connectTimeoutMs,
        readTimeoutMs = readTimeoutMs,
        writeTimeoutMs = writeTimeoutMs
    )
}
