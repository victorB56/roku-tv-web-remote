package com.multitv.remote.protocols

import android.content.Context
import android.net.wifi.WifiManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface

class WolSender(private val context: Context) {

    suspend fun sendWakeOnLan(
        mac: String,
        targetIp: String? = null,
        bursts: Int = 3
    ): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            val packetBytes = buildMagicPacket(mac)
            val targets = linkedSetOf("255.255.255.255")

            if (!targetIp.isNullOrBlank() && isPrivateLanIp(targetIp)) {
                subnetBroadcastFor(targetIp)?.let { targets.add(it) }
            }
            findLocalLanBroadcast()?.let { targets.add(it) }

            val wifiManager = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            val lock = runCatching {
                wifiManager?.createMulticastLock("MultiTvRemoteWolLock")?.apply {
                    setReferenceCounted(false)
                    acquire()
                }
            }.getOrNull()

            try {
                DatagramSocket().use { socket ->
                    socket.broadcast = true
                    val ports = intArrayOf(9, 7)
                    val burstCount = bursts.coerceIn(1, 5)
                    for (burst in 0 until burstCount) {
                        for (host in targets) {
                            val addr = InetAddress.getByName(host)
                            for (port in ports) {
                                val dp = DatagramPacket(packetBytes, packetBytes.size, addr, port)
                                runCatching { socket.send(dp) }
                            }
                        }
                        if (burst < burstCount - 1) {
                            delay(60L)
                        }
                    }
                }
            } finally {
                runCatching {
                    if (lock?.isHeld == true) lock.release()
                }
            }
        }
    }

    private fun subnetBroadcastFor(ip: String): String? {
        val parts = ip.trim().split('.')
        if (parts.size != 4) return null
        return "${parts[0]}.${parts[1]}.${parts[2]}.255"
    }

    private fun findLocalLanBroadcast(): String? {
        return runCatching {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return null
            while (interfaces.hasMoreElements()) {
                val nif = interfaces.nextElement()
                if (!nif.isUp || nif.isLoopback) continue
                for (ifa in nif.interfaceAddresses) {
                    val addr = ifa.address as? Inet4Address ?: continue
                    val hostAddr = addr.hostAddress ?: continue
                    if (isPrivateLanIp(hostAddr)) {
                        ifa.broadcast?.hostAddress?.let { return it }
                        return subnetBroadcastFor(hostAddr)
                    }
                }
            }
            null
        }.getOrNull()
    }

    companion object {
        const val MAGIC_PACKET_SIZE = 102

        fun parseMac(mac: String): ByteArray? {
            val hex = mac.trim().replace(":", "").replace("-", "").replace(".", "")
            if (hex.length != 12) return null
            val bytes = ByteArray(6)
            for (i in 0 until 6) {
                val byteVal = hex.substring(i * 2, i * 2 + 2).toIntOrNull(16) ?: return null
                bytes[i] = byteVal.toByte()
            }
            return bytes
        }

        fun buildMagicPacket(mac: String): ByteArray {
            val macBytes = parseMac(mac)
                ?: throw IllegalArgumentException("Invalid MAC address: $mac")
            val packet = ByteArray(MAGIC_PACKET_SIZE)
            for (i in 0 until 6) {
                packet[i] = 0xFF.toByte()
            }
            for (repeat in 0 until 16) {
                System.arraycopy(macBytes, 0, packet, 6 + repeat * 6, 6)
            }
            return packet
        }
    }
}
