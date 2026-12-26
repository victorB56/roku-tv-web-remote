package com.multitv.remote.protocols

import com.multitv.remote.data.RcaRecorder
import com.multitv.remote.data.model.DefaultMacros
import com.multitv.remote.data.model.DiscoveredTv
import com.multitv.remote.data.model.HomeScreenGuard
import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvBrand
import com.multitv.remote.data.model.TvDevice
import com.multitv.remote.data.model.TvLiveState
import com.multitv.remote.protocols.androidtv.AndroidTvProto
import com.multitv.remote.protocols.webos.WebOsSsapDriver
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.interfaces.RSAPublicKey

class ProtocolTests {

    @Test
    fun rfc1918Guard_acceptsPrivateLanAndRejectsNonPrivate() {
        // Valid RFC-1918 unicast addresses
        assertTrue(isPrivateLanIp("10.0.0.1"))
        assertTrue(isPrivateLanIp("10.254.12.34"))
        assertTrue(isPrivateLanIp("172.16.0.1"))
        assertTrue(isPrivateLanIp("172.31.255.254"))
        assertTrue(isPrivateLanIp("192.168.0.1"))
        assertTrue(isPrivateLanIp("192.168.1.42"))

        // Rejected: public, loopback, link-local, broadcast, network, malformed
        assertFalse(isPrivateLanIp("8.8.8.8"))
        assertFalse(isPrivateLanIp("1.1.1.1"))
        assertFalse(isPrivateLanIp("192.0.2.10"))
        assertFalse(isPrivateLanIp("127.0.0.1"))
        assertFalse(isPrivateLanIp("169.254.1.10"))
        assertFalse(isPrivateLanIp("172.15.0.1"))
        assertFalse(isPrivateLanIp("172.32.0.1"))
        assertFalse(isPrivateLanIp("255.255.255.255"))
        assertFalse(isPrivateLanIp("192.168.1.255"))
        assertFalse(isPrivateLanIp("192.168.1.0"))
        assertFalse(isPrivateLanIp("0.0.0.0"))
        assertFalse(isPrivateLanIp("not-an-ip"))
        assertFalse(isPrivateLanIp(""))
    }

    @Test
    fun wolMagicPacket_builds102BytePayloadWith6xFFAnd16xMac() {
        val packet = WolSender.buildMagicPacket("AA:BB:CC:DD:EE:FF")
        assertEquals(102, packet.size)

        for (i in 0 until 6) {
            assertEquals(0xFF.toByte(), packet[i])
        }

        val expectedMac = byteArrayOf(
            0xAA.toByte(),
            0xBB.toByte(),
            0xCC.toByte(),
            0xDD.toByte(),
            0xEE.toByte(),
            0xFF.toByte()
        )
        for (repeat in 0 until 16) {
            val slice = packet.copyOfRange(6 + repeat * 6, 6 + (repeat + 1) * 6)
            assertArrayEquals("Mismatch at repeat $repeat", expectedMac, slice)
        }
    }

    @Test(expected = IllegalArgumentException::class)
    fun wolMagicPacket_rejectsInvalidMac() {
        WolSender.buildMagicPacket("ZZ:11:22:33")
    }

    @Test
    fun androidTvProto_varintAndDelimitedFrameRoundtrip() {
        val samples = longArrayOf(0L, 1L, 127L, 128L, 622L, 16384L, 1_048_575L)
        for (value in samples) {
            val encoded = AndroidTvProto.encodeVarint(value)
            val (decoded, nextOffset) = AndroidTvProto.decodeVarint(encoded, 0)
            assertEquals(value, decoded)
            assertEquals(encoded.size, nextOffset)
        }

        val payload = AndroidTvProto.buildRemoteSetActive(622)
        val out = ByteArrayOutputStream()
        AndroidTvProto.writeDelimitedFrame(out, payload)
        val readBack = AndroidTvProto.readDelimitedFrame(ByteArrayInputStream(out.toByteArray()))
        assertNotNull(readBack)
        assertArrayEquals(payload, readBack)
    }

    @Test
    fun androidTvProto_parsesRemoteSetVolumeLevelFields6_7_8AndAppInfo10_12() {
        // Build RemoteSetVolumeLevel (field 50) with noise in fields 1..5 and real values in 6, 7, 8
        val volBody = AndroidTvProto.ProtoWriter().apply {
            writeVarintField(1, 999) // metadata noise
            writeVarintField(3, 888) // metadata noise
            writeVarintField(6, 25)  // volume_max = 6
            writeVarintField(7, 14)  // volume_level = 7
            writeBoolField(8, true)  // volume_muted = 8
        }.toByteArray()

        // Build RemoteImeKeyInject (field 20) -> app_info (field 1) -> label = 10, app_package = 12
        val appInfoBody = AndroidTvProto.ProtoWriter().apply {
            writeStringField(10, "YouTube")
            writeStringField(12, "com.google.android.youtube.tv")
        }.toByteArray()
        val imeBody = AndroidTvProto.ProtoWriter().apply {
            writeBytesField(1, appInfoBody)
        }.toByteArray()

        // Build RemotePingRequest (field 8 -> val1 = 42) and RemoteStart (field 40 -> started = true)
        val pingBody = AndroidTvProto.ProtoWriter().apply {
            writeVarintField(1, 42)
        }.toByteArray()
        val startBody = AndroidTvProto.ProtoWriter().apply {
            writeBoolField(1, true)
        }.toByteArray()

        val combinedFrame = AndroidTvProto.ProtoWriter().apply {
            writeBytesField(8, pingBody)
            writeBytesField(20, imeBody)
            writeBytesField(40, startBody)
            writeBytesField(50, volBody)
        }.toByteArray()

        val parsed = AndroidTvProto.parseRemoteMessage(combinedFrame)
        assertEquals(42, parsed.pingRequestVal1)
        assertEquals(true, parsed.started)
        assertNotNull(parsed.volumeState)
        assertEquals(25, parsed.volumeState!!.volumeMax)
        assertEquals(14, parsed.volumeState!!.volumeLevel)
        assertTrue(parsed.volumeState!!.volumeMuted)
        assertNotNull(parsed.appInfo)
        assertEquals("YouTube", parsed.appInfo!!.label)
        assertEquals("com.google.android.youtube.tv", parsed.appInfo!!.appPackage)

        // Verify Izzi / Android TV keycode mapping
        assertEquals(166, AndroidTvProto.remoteKeyToAndroidKeyCode(RemoteKey.CH_UP))
        assertEquals(167, AndroidTvProto.remoteKeyToAndroidKeyCode(RemoteKey.CH_DOWN))
        assertEquals(172, AndroidTvProto.remoteKeyToAndroidKeyCode(RemoteKey.GUIDE))
        assertEquals(7, AndroidTvProto.remoteKeyToAndroidKeyCode(RemoteKey.DIGIT_0))
        assertEquals(16, AndroidTvProto.remoteKeyToAndroidKeyCode(RemoteKey.DIGIT_9))
    }

    @Test
    fun androidTvProto_selfSignedCertRsaModExpRoundtripAndSha256PinVerify() {
        val clientIdentity = AndroidTvProto.generateSelfSignedIdentity("MultiTV Test Client")
        val serverIdentity = AndroidTvProto.generateSelfSignedIdentity("MultiTV Test Server")

        // Verify valid X.509 parsing via standard JDK CertificateFactory
        val cf = CertificateFactory.getInstance("X.509")
        val x509 = cf.generateCertificate(ByteArrayInputStream(clientIdentity.certDer)) as X509Certificate
        assertEquals(3, x509.version)
        val rsaPub = x509.publicKey as RSAPublicKey
        assertEquals(2048, rsaPub.modulus.bitLength())

        // Extract unsigned big-endian modulus & exponent (no leading 0x00 sign byte)
        val (clientMod, clientExp) = AndroidTvProto.extractRsaModExpFromCertDer(clientIdentity.certDer)
        val (serverMod, serverExp) = AndroidTvProto.extractRsaModExpFromCertDer(serverIdentity.certDer)
        assertEquals(256, clientMod.size)
        assertTrue(clientMod[0] != 0.toByte())
        assertTrue(clientExp.isNotEmpty() && clientExp[0] != 0.toByte())

        // Compute a valid 6-char hex PIN using nonce [b1, b2] = [0x4F, 0x2C]
        val b1 = 0x4F.toByte()
        val b2 = 0x2C.toByte()
        val md = MessageDigest.getInstance("SHA-256")
        md.update(clientMod)
        md.update(clientExp)
        md.update(serverMod)
        md.update(serverExp)
        md.update(byteArrayOf(b1, b2))
        val expectedDigest = md.digest()
        val validPin = String.format("%02X%02X%02X", expectedDigest[0], b1, b2)

        val verified = AndroidTvProto.computePairingSecret(clientMod, clientExp, serverMod, serverExp, validPin)
        assertTrue(verified.isSuccess)
        assertArrayEquals(expectedDigest, verified.getOrThrow())

        // Tampered first byte must fail local verification
        val badB0 = (expectedDigest[0].toInt() xor 0xFF).toByte()
        val badPin = String.format("%02X%02X%02X", badB0, b1, b2)
        val rejected = AndroidTvProto.computePairingSecret(clientMod, clientExp, serverMod, serverExp, badPin)
        assertTrue(rejected.isFailure)
    }

    @Test
    fun webOsRegisterManifest_isStrictlySignatureLess() {
        val reg = WebOsSsapDriver.buildRegisterPayload(clientKey = null, pairingType = "PIN")
        assertEquals("register", reg["type"]?.jsonPrimitive?.content)

        val payload = reg["payload"]!!.jsonObject
        assertEquals("PIN", payload["pairingType"]?.jsonPrimitive?.content)
        assertFalse(payload.containsKey("client-key"))

        val manifest = payload["manifest"]!!.jsonObject
        assertEquals(1, manifest["manifestVersion"]?.jsonPrimitive?.int)
        assertTrue(manifest["permissions"]!!.jsonArray.isNotEmpty())

        // CRITICAL: Never include signatures or signed fields (2024-2026 firmware 403 blacklist trap)
        assertFalse(manifest.containsKey("signatures"))
        assertFalse(manifest.containsKey("signed"))
        assertFalse(payload.containsKey("signatures"))
        assertFalse(payload.containsKey("signed"))
    }

    @Test
    fun homeScreenGuard_blocksInfoMacroOnlyOnRokuHome() {
        val rokuDevice = TvDevice(id = "r1", room = "Sala", name = "Roku TV", brand = TvBrand.ROKU, ip = "192.168.1.10")
        val lgDevice = TvDevice(id = "l1", room = "Sala", name = "LG TV", brand = TvBrand.LG_WEBOS, ip = "192.168.1.11")
        val nightMacro = DefaultMacros.seed().first { it.id == "builtin-roku-night" }
        val muteMacro = DefaultMacros.seed().first { it.id == "builtin-mute-pause" }

        assertTrue(HomeScreenGuard.shouldBlock(rokuDevice, TvLiveState(activeApp = "Roku"), nightMacro))
        assertTrue(HomeScreenGuard.shouldBlock(rokuDevice, TvLiveState(activeApp = "Roku Home"), nightMacro))
        assertFalse(HomeScreenGuard.shouldBlock(rokuDevice, TvLiveState(activeApp = "Netflix"), nightMacro))
        assertFalse(HomeScreenGuard.shouldBlock(rokuDevice, TvLiveState(activeApp = "Roku"), muteMacro))
        assertFalse(HomeScreenGuard.shouldBlock(lgDevice, TvLiveState(activeApp = "Roku"), nightMacro))
    }

    @Test
    fun rcaRecorder_keepsBoundedRingBufferAndFormatsSanitizedReport() {
        val recorder = RcaRecorder(maxEntries = 3)
        repeat(5) { idx ->
            recorder.record(RcaRecorder.discoveryOk("Sala", TvBrand.ROKU, (idx + 1) * 10L))
        }
        assertEquals(3, recorder.incidents.value.size)

        recorder.record(RcaRecorder.commandFailed(TvBrand.ROKU, "Sala", "Info", "HTTP 403 Forbidden"))
        assertEquals("ROKU_ECP_LIMITED", recorder.incidents.value.first().code)
        val report = recorder.formatSanitizedReport()
        assertTrue(report.contains("ROKU_ECP_LIMITED"))

        recorder.clear()
        assertTrue(recorder.incidents.value.isEmpty())
    }

    @Test
    fun filterAlreadyAddedTvs_excludesMatchingIpAndMacAndKeepsNewTvs() {
        val saved = listOf(
            TvDevice(
                id = "saved-1",
                room = "Sala",
                name = "Roku Sala",
                brand = TvBrand.ROKU,
                ip = "192.168.10.11",
                mac = "aa:bb:cc:dd:ee:01"
            ),
            TvDevice(
                id = "saved-2",
                room = "Recámara",
                name = "LG Recámara",
                brand = TvBrand.LG_WEBOS,
                ip = "192.168.10.12",
                mac = "11-22-33-44-55-66"
            ),
            TvDevice(
                id = "saved-3",
                room = "Estudio",
                name = "Android TV Sin MAC",
                brand = TvBrand.ANDROID_TV,
                ip = "192.168.10.13",
                mac = ""
            )
        )

        val discovered = listOf(
            // Duplicate by normalized IP (with surrounding whitespace)
            DiscoveredTv(
                brand = TvBrand.ROKU,
                ip = " 192.168.10.11 ",
                mac = "",
                name = "Roku Sala"
            ),
            // Duplicate by MAC (different IP after DHCP lease change, different case & separator)
            DiscoveredTv(
                brand = TvBrand.LG_WEBOS,
                ip = "192.168.10.99",
                mac = "11:22:33:44:55:66",
                name = "LG Recámara"
            ),
            // Duplicate by MAC case-insensitively with hyphen separator
            DiscoveredTv(
                brand = TvBrand.ROKU,
                ip = "192.168.10.98",
                mac = "AA-BB-CC-DD-EE-01",
                name = "Roku DHCP"
            ),
            // Genuinely new TV (blank MAC must not match saved-3's blank MAC)
            DiscoveredTv(
                brand = TvBrand.ANDROID_TV,
                ip = "192.168.10.20",
                mac = "",
                name = "Android TV Nueva"
            ),
            // Genuinely new TV with distinct IP and MAC
            DiscoveredTv(
                brand = TvBrand.FIRE_TV,
                ip = "192.168.10.21",
                mac = "FE:DC:BA:98:76:54",
                name = "Fire TV Cocina"
            )
        )

        val filtered = filterAlreadyAddedTvs(discovered, saved)
        assertEquals(2, filtered.size)
        assertEquals(listOf("192.168.10.20", "192.168.10.21"), filtered.map { it.ip })

        // Empty saved list keeps all discovered TVs
        assertEquals(discovered, filterAlreadyAddedTvs(discovered, emptyList()))
        // Empty discovered list returns empty
        assertTrue(filterAlreadyAddedTvs(emptyList(), saved).isEmpty())
    }
}
