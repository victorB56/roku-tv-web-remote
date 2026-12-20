package com.multitv.remote.protocols

import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Protocol
import java.io.IOException
import java.security.SecureRandom
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.KeyManager
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager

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
 * validated RFC-1918 private LAN hosts, rejecting any outbound request to non-LAN hosts.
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
        .addInterceptor(lanGuardInterceptor)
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
