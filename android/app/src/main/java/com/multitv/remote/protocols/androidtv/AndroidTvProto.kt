package com.multitv.remote.protocols.androidtv

import com.multitv.remote.data.model.RemoteKey
import com.multitv.remote.data.model.TvApp
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.EOFException
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.math.BigInteger
import java.nio.charset.StandardCharsets
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.Signature
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.interfaces.RSAPublicKey
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * Pure-Kotlin Protobuf varint/field codec, self-signed RSA-2048 X.509 v3 DER builder,
 * RSA modulus/exponent extractor, SHA-256 6-char hex PIN secret verifier, and
 * Android TV Remote Protocol v2 message builders/parsers.
 */
object AndroidTvProto {

    const val PAIRING_PORT = 6467
    const val CONTROL_PORT = 6466
    const val REMOTE_ACTIVE_CODE = 622

    const val DIRECTION_START_LONG = 1
    const val DIRECTION_END_LONG = 2
    const val DIRECTION_SHORT = 3

    // --- Base-128 Varint & Length-Delimited Framing ---

    fun encodeVarint(value: Long): ByteArray {
        val out = ByteArrayOutputStream(10)
        var v = value
        while (true) {
            if ((v and 0x7FL.inv()) == 0L) {
                out.write(v.toInt())
                return out.toByteArray()
            }
            out.write(((v and 0x7FL) or 0x80L).toInt())
            v = v ushr 7
        }
    }

    fun decodeVarint(bytes: ByteArray, offset: Int = 0): Pair<Long, Int> {
        var result = 0L
        var shift = 0
        var idx = offset
        while (idx < bytes.size && shift < 64) {
            val b = bytes[idx].toInt() and 0xFF
            idx++
            result = result or ((b and 0x7F).toLong() shl shift)
            if ((b and 0x80) == 0) {
                return result to idx
            }
            shift += 7
        }
        throw IOException("Malformed or truncated Protobuf varint at offset $offset")
    }

    fun readDelimitedFrame(input: InputStream): ByteArray? {
        var length = 0
        var shift = 0
        var firstByte = true
        while (shift < 35) {
            val b = input.read()
            if (b == -1) {
                if (firstByte) return null
                throw EOFException("Unexpected EOF while reading Protobuf frame length")
            }
            firstByte = false
            length = length or ((b and 0x7F) shl shift)
            if ((b and 0x80) == 0) {
                break
            }
            shift += 7
        }
        if (length < 0 || length > 1_048_576) {
            throw IOException("Invalid Android TV frame length: $length")
        }
        val payload = ByteArray(length)
        var readTotal = 0
        while (readTotal < length) {
            val n = input.read(payload, readTotal, length - readTotal)
            if (n < 0) throw EOFException("Truncated Android TV frame ($readTotal/$length)")
            readTotal += n
        }
        return payload
    }

    fun writeDelimitedFrame(output: OutputStream, payload: ByteArray) {
        output.write(encodeVarint(payload.size.toLong()))
        output.write(payload)
        output.flush()
    }

    // --- Generic Protobuf Writer & Reader ---

    class ProtoWriter {
        private val out = ByteArrayOutputStream()

        fun writeVarintField(fieldNumber: Int, value: Long) {
            val tag = (fieldNumber.toLong() shl 3) or 0L
            out.write(encodeVarint(tag))
            out.write(encodeVarint(value))
        }

        fun writeBoolField(fieldNumber: Int, value: Boolean) {
            writeVarintField(fieldNumber, if (value) 1L else 0L)
        }

        fun writeBytesField(fieldNumber: Int, value: ByteArray) {
            val tag = (fieldNumber.toLong() shl 3) or 2L
            out.write(encodeVarint(tag))
            out.write(encodeVarint(value.size.toLong()))
            out.write(value)
        }

        fun writeStringField(fieldNumber: Int, value: String) {
            writeBytesField(fieldNumber, value.toByteArray(StandardCharsets.UTF_8))
        }

        fun toByteArray(): ByteArray = out.toByteArray()
    }

    data class ProtoField(
        val fieldNumber: Int,
        val wireType: Int,
        val varint: Long = 0L,
        val bytes: ByteArray = ByteArray(0)
    )

    fun parseFields(data: ByteArray): List<ProtoField> {
        val fields = mutableListOf<ProtoField>()
        var idx = 0
        while (idx < data.size) {
            val (tag, nextIdx) = decodeVarint(data, idx)
            idx = nextIdx
            val fieldNumber = (tag ushr 3).toInt()
            val wireType = (tag and 0x07L).toInt()
            when (wireType) {
                0 -> {
                    val (v, afterVal) = decodeVarint(data, idx)
                    idx = afterVal
                    fields.add(ProtoField(fieldNumber, wireType, varint = v))
                }
                1 -> {
                    if (idx + 8 > data.size) throw IOException("Truncated 64-bit field $fieldNumber")
                    val slice = data.copyOfRange(idx, idx + 8)
                    idx += 8
                    fields.add(ProtoField(fieldNumber, wireType, bytes = slice))
                }
                2 -> {
                    val (lenLong, afterLen) = decodeVarint(data, idx)
                    val len = lenLong.toInt()
                    if (len < 0 || afterLen + len > data.size) {
                        throw IOException("Invalid length-delimited field $fieldNumber: $len")
                    }
                    val slice = data.copyOfRange(afterLen, afterLen + len)
                    idx = afterLen + len
                    fields.add(ProtoField(fieldNumber, wireType, bytes = slice))
                }
                5 -> {
                    if (idx + 4 > data.size) throw IOException("Truncated 32-bit field $fieldNumber")
                    val slice = data.copyOfRange(idx, idx + 4)
                    idx += 4
                    fields.add(ProtoField(fieldNumber, wireType, bytes = slice))
                }
                else -> throw IOException("Unsupported Protobuf wireType $wireType for field $fieldNumber")
            }
        }
        return fields
    }

    // --- Pairing Messages (:6467) ---

    fun buildPairingRequest(
        serviceName: String = "com.multitv.remote",
        clientName: String = "MultiTV Remote"
    ): ByteArray {
        val req = ProtoWriter().apply {
            writeStringField(1, serviceName)
            writeStringField(2, clientName)
        }.toByteArray()

        return ProtoWriter().apply {
            writeVarintField(1, 2) // protocol_version = 2
            writeVarintField(2, 200) // status = STATUS_OK
            writeBytesField(10, req) // pairing_request
        }.toByteArray()
    }

    fun buildPairingOption(): ByteArray {
        val encoding = ProtoWriter().apply {
            writeVarintField(1, 3) // ENCODING_TYPE_HEXADECIMAL
            writeVarintField(2, 6) // symbol_length = 6
        }.toByteArray()

        val option = ProtoWriter().apply {
            writeBytesField(1, encoding) // input_encodings
            writeVarintField(3, 1) // preferred_role = ROLE_TYPE_INPUT
        }.toByteArray()

        return ProtoWriter().apply {
            writeVarintField(1, 2)
            writeVarintField(2, 200)
            writeBytesField(20, option) // pairing_option
        }.toByteArray()
    }

    fun buildPairingConfiguration(): ByteArray {
        val encoding = ProtoWriter().apply {
            writeVarintField(1, 3) // HEX
            writeVarintField(2, 6) // 6 hex chars
        }.toByteArray()

        val config = ProtoWriter().apply {
            writeBytesField(1, encoding)
            writeVarintField(2, 1) // client_role = ROLE_TYPE_INPUT
        }.toByteArray()

        return ProtoWriter().apply {
            writeVarintField(1, 2)
            writeVarintField(2, 200)
            writeBytesField(30, config) // pairing_configuration
        }.toByteArray()
    }

    fun buildPairingSecret(secret: ByteArray): ByteArray {
        val secretMsg = ProtoWriter().apply {
            writeBytesField(1, secret)
        }.toByteArray()

        return ProtoWriter().apply {
            writeVarintField(1, 2)
            writeVarintField(2, 200)
            writeBytesField(40, secretMsg) // pairing_secret
        }.toByteArray()
    }

    data class ParsedPairingMessage(
        val status: Int,
        val fields: Set<Int>
    )

    fun parsePairingMessage(frame: ByteArray): ParsedPairingMessage {
        val parsed = parseFields(frame)
        val status = parsed.firstOrNull { it.fieldNumber == 2 }?.varint?.toInt() ?: 0
        return ParsedPairingMessage(status, parsed.map { it.fieldNumber }.toSet())
    }

    // --- Control Messages (:6466) ---

    fun buildRemoteConfigure(
        code1: Int = REMOTE_ACTIVE_CODE,
        model: String = "MultiTV Remote",
        vendor: String = "MultiTV",
        packageName: String = "com.multitv.remote",
        appVersion: String = "1.0.0"
    ): ByteArray {
        val deviceInfo = ProtoWriter().apply {
            writeStringField(1, model)
            writeStringField(2, vendor)
            writeVarintField(3, 1)
            writeStringField(4, "1")
            writeStringField(5, packageName)
            writeStringField(6, appVersion)
        }.toByteArray()

        val configure = ProtoWriter().apply {
            writeVarintField(1, code1.toLong())
            writeBytesField(2, deviceInfo)
        }.toByteArray()

        return ProtoWriter().apply {
            writeBytesField(1, configure) // RemoteConfigure = field 1
        }.toByteArray()
    }

    fun buildRemoteSetActive(active: Int = REMOTE_ACTIVE_CODE): ByteArray {
        val setActive = ProtoWriter().apply {
            writeVarintField(1, active.toLong())
        }.toByteArray()

        return ProtoWriter().apply {
            writeBytesField(2, setActive) // RemoteSetActive = field 2
        }.toByteArray()
    }

    fun buildRemotePingResponse(val1: Int): ByteArray {
        val pingResp = ProtoWriter().apply {
            writeVarintField(1, val1.toLong())
        }.toByteArray()

        return ProtoWriter().apply {
            writeBytesField(9, pingResp) // RemotePingResponse = field 9
        }.toByteArray()
    }

    fun buildRemoteKeyInject(keyCode: Int, direction: Int = DIRECTION_SHORT): ByteArray {
        val keyInject = ProtoWriter().apply {
            writeVarintField(1, keyCode.toLong())
            writeVarintField(2, direction.toLong())
        }.toByteArray()

        return ProtoWriter().apply {
            writeBytesField(10, keyInject) // RemoteKeyInject = field 10
        }.toByteArray()
    }

    fun buildRemoteAppLinkLaunch(appLink: String): ByteArray {
        val launch = ProtoWriter().apply {
            writeStringField(1, appLink)
        }.toByteArray()

        return ProtoWriter().apply {
            writeBytesField(90, launch) // RemoteAppLinkLaunchRequest = field 90
        }.toByteArray()
    }

    data class RemoteVolumeState(
        val volumeMax: Int,
        val volumeLevel: Int,
        val volumeMuted: Boolean
    )

    data class RemoteAppInfo(
        val label: String?,
        val appPackage: String?
    )

    data class ParsedRemoteMessage(
        val hasRemoteConfigure: Boolean = false,
        val hasRemoteSetActive: Boolean = false,
        val hasRemoteError: Boolean = false,
        val pingRequestVal1: Int? = null,
        val started: Boolean? = null,
        val volumeState: RemoteVolumeState? = null,
        val appInfo: RemoteAppInfo? = null
    )

    fun parseRemoteMessage(frame: ByteArray): ParsedRemoteMessage {
        val topFields = parseFields(frame)
        var hasConfigure = false
        var hasSetActive = false
        var hasError = false
        var pingVal1: Int? = null
        var started: Boolean? = null
        var volumeState: RemoteVolumeState? = null
        var appInfo: RemoteAppInfo? = null

        for (field in topFields) {
            when (field.fieldNumber) {
                1 -> hasConfigure = true
                2 -> hasSetActive = true
                3 -> hasError = true
                8 -> {
                    // RemotePingRequest: val1 = field 1
                    val inner = parseFields(field.bytes)
                    pingVal1 = inner.firstOrNull { it.fieldNumber == 1 }?.varint?.toInt() ?: 0
                }
                20 -> {
                    // RemoteImeKeyInject -> app_info (field 1) -> label = 10, app_package = 12
                    val imeFields = parseFields(field.bytes)
                    val appInfoBytes = imeFields.firstOrNull { it.fieldNumber == 1 }?.bytes
                    if (appInfoBytes != null) {
                        val infoFields = parseFields(appInfoBytes)
                        val label = infoFields.firstOrNull { it.fieldNumber == 10 }
                            ?.bytes?.toString(StandardCharsets.UTF_8)?.takeIf { it.isNotBlank() }
                        val pkg = infoFields.firstOrNull { it.fieldNumber == 12 }
                            ?.bytes?.toString(StandardCharsets.UTF_8)?.takeIf { it.isNotBlank() }
                        if (label != null || pkg != null) {
                            appInfo = RemoteAppInfo(label = label, appPackage = pkg)
                        }
                    }
                }
                40 -> {
                    // RemoteStart: started = field 1
                    val startFields = parseFields(field.bytes)
                    started = (startFields.firstOrNull { it.fieldNumber == 1 }?.varint ?: 0L) != 0L
                }
                50 -> {
                    // RemoteSetVolumeLevel: volume_max = 6, volume_level = 7, volume_muted = 8
                    val volFields = parseFields(field.bytes)
                    val max = volFields.firstOrNull { it.fieldNumber == 6 }?.varint?.toInt() ?: 100
                    val level = volFields.firstOrNull { it.fieldNumber == 7 }?.varint?.toInt() ?: 0
                    val muted = (volFields.firstOrNull { it.fieldNumber == 8 }?.varint ?: 0L) != 0L
                    volumeState = RemoteVolumeState(
                        volumeMax = if (max > 0) max else 100,
                        volumeLevel = level,
                        volumeMuted = muted
                    )
                }
            }
        }

        return ParsedRemoteMessage(
            hasRemoteConfigure = hasConfigure,
            hasRemoteSetActive = hasSetActive,
            hasRemoteError = hasError,
            pingRequestVal1 = pingVal1,
            started = started,
            volumeState = volumeState,
            appInfo = appInfo
        )
    }

    // --- Self-Signed RSA-2048 X.509 v3 DER Certificate Builder ---

    data class GeneratedIdentity(
        val certDer: ByteArray,
        val privateKeyPkcs8Der: ByteArray
    )

    fun generateSelfSignedIdentity(commonName: String = "MultiTV Remote"): GeneratedIdentity {
        val kpg = KeyPairGenerator.getInstance("RSA")
        kpg.initialize(2048, SecureRandom())
        val keyPair = kpg.generateKeyPair()

        // OID 1.2.840.113549.1.1.11 (sha256WithRSAEncryption)
        val sha256WithRsaOid = derOid(byteArrayOf(0x2A, 0x86.toByte(), 0x48, 0x86.toByte(), 0xF7.toByte(), 0x0D, 0x01, 0x01, 0x0B))
        val sigAlgId = derSequence(sha256WithRsaOid, derNull())

        // OID 2.5.4.3 (commonName)
        val cnOid = derOid(byteArrayOf(0x55, 0x04, 0x03))
        val nameAttr = derSequence(cnOid, derUtf8String(commonName))
        val rdn = derSet(nameAttr)
        val dn = derSequence(rdn)

        val nowMs = System.currentTimeMillis()
        val notBefore = Date(nowMs - 86_400_000L) // -1 day
        val notAfter = Date(nowMs + 10L * 365L * 86_400_000L) // +10 years
        val validity = derSequence(derUtcTime(notBefore), derUtcTime(notAfter))

        val serialBytes = ByteArray(16).also { SecureRandom().nextBytes(it) }
        val serialInt = BigInteger(1, serialBytes)

        // Version v3 = [0] EXPLICIT INTEGER 2
        val version = derExplicitContext(0, derInteger(BigInteger.valueOf(2)))
        val serial = derInteger(serialInt)
        val spki = keyPair.public.encoded // Already valid X.509 SubjectPublicKeyInfo DER

        val tbsCert = derSequence(version, serial, sigAlgId, dn, validity, dn, spki)

        val signer = Signature.getInstance("SHA256withRSA")
        signer.initSign(keyPair.private)
        signer.update(tbsCert)
        val sigBytes = signer.sign()

        val certDer = derSequence(tbsCert, sigAlgId, derBitString(sigBytes))
        return GeneratedIdentity(
            certDer = certDer,
            privateKeyPkcs8Der = keyPair.private.encoded
        )
    }

    /**
     * Extracts unsigned big-endian RSA (modulus, exponent) bytes from an X.509 DER certificate,
     * stripping any leading 0x00 ASN.1 sign byte as required by Android TV Remote v2 pairing.
     */
    fun extractRsaModExpFromCertDer(certDer: ByteArray): Pair<ByteArray, ByteArray> {
        val cf = CertificateFactory.getInstance("X.509")
        val cert = cf.generateCertificate(ByteArrayInputStream(certDer)) as X509Certificate
        val rsaPub = cert.publicKey as? RSAPublicKey
            ?: throw IllegalArgumentException("Certificate public key is not RSA")
        val mod = stripLeadingZero(rsaPub.modulus.toByteArray())
        val exp = stripLeadingZero(rsaPub.publicExponent.toByteArray())
        return mod to exp
    }

    /**
     * Verifies a 6-character hex PIN locally and computes the 32-byte SHA-256 PairingSecret:
     * digest = SHA256(clientMod || clientExp || serverMod || serverExp || pinBytes[1..2])
     * Valid iff digest[0] == pinBytes[0].
     */
    fun computePairingSecret(
        clientMod: ByteArray,
        clientExp: ByteArray,
        serverMod: ByteArray,
        serverExp: ByteArray,
        hexPin: String
    ): Result<ByteArray> {
        val clean = hexPin.trim().uppercase(Locale.US)
        if (clean.length != 6 || !clean.all { it in '0'..'9' || it in 'A'..'F' }) {
            return Result.failure(IllegalArgumentException("El código debe tener exactamente 6 caracteres hexadecimales (0-9, A-F)."))
        }
        val b0 = clean.substring(0, 2).toInt(16).toByte()
        val b1 = clean.substring(2, 4).toInt(16).toByte()
        val b2 = clean.substring(4, 6).toInt(16).toByte()

        val md = MessageDigest.getInstance("SHA-256")
        md.update(clientMod)
        md.update(clientExp)
        md.update(serverMod)
        md.update(serverExp)
        md.update(byteArrayOf(b1, b2))
        val digest = md.digest()

        if (digest[0] != b0) {
            return Result.failure(IllegalArgumentException("Código de 6 caracteres inválido. Verifica el código mostrado en tu TV."))
        }
        return Result.success(digest)
    }

    // --- Android KeyEvent Mapping & Curated Apps ---

    fun remoteKeyToAndroidKeyCode(key: RemoteKey): Int? = when (key) {
        RemoteKey.HOME -> 3
        RemoteKey.BACK -> 4
        RemoteKey.UP -> 19
        RemoteKey.DOWN -> 20
        RemoteKey.LEFT -> 21
        RemoteKey.RIGHT -> 22
        RemoteKey.SELECT -> 23
        RemoteKey.MENU -> 82
        RemoteKey.GUIDE -> 172
        RemoteKey.INFO -> 165
        RemoteKey.PLAY_PAUSE -> 85
        RemoteKey.PLAY -> 126
        RemoteKey.PAUSE -> 127
        RemoteKey.REW, RemoteKey.REPLAY_10S -> 89
        RemoteKey.FWD -> 90
        RemoteKey.VOL_UP -> 24
        RemoteKey.VOL_DOWN -> 25
        RemoteKey.MUTE -> 164
        RemoteKey.CH_UP -> 166
        RemoteKey.CH_DOWN -> 167
        RemoteKey.POWER_ON -> 224
        RemoteKey.POWER_OFF, RemoteKey.SCREEN_OFF -> 26
        RemoteKey.BACKSPACE -> 67
        RemoteKey.ENTER -> 66
        RemoteKey.DIGIT_0 -> 7
        RemoteKey.DIGIT_1 -> 8
        RemoteKey.DIGIT_2 -> 9
        RemoteKey.DIGIT_3 -> 10
        RemoteKey.DIGIT_4 -> 11
        RemoteKey.DIGIT_5 -> 12
        RemoteKey.DIGIT_6 -> 13
        RemoteKey.DIGIT_7 -> 14
        RemoteKey.DIGIT_8 -> 15
        RemoteKey.DIGIT_9 -> 16
    }

    fun resolveLaunchTarget(rawAppId: String): String {
        val trimmed = rawAppId.trim()
        require(trimmed.isNotEmpty()) { "Invalid Android TV app target" }
        if (trimmed.startsWith("https://", ignoreCase = true) ||
            trimmed.startsWith("http://", ignoreCase = true) ||
            trimmed.contains("://")
        ) {
            return trimmed
        }
        return when (trimmed.lowercase(Locale.US)) {
            "youtube", "com.google.android.youtube.tv" -> "https://www.youtube.com"
            "netflix", "com.netflix.ninja" -> "https://www.netflix.com/title"
            "prime", "com.amazon.amazonvideo.livingroom" -> "https://www.primevideo.com"
            "disney", "com.disney.disneyplus" -> "https://www.disneyplus.com"
            "max", "com.hbo.hbonow", "com.wbd.stream" -> "https://play.max.com"
            "spotify", "com.spotify.tv.android" -> "https://open.spotify.com"
            "vix", "com.univision.prendetv" -> "https://vix.com"
            "pluto", "tv.pluto.android" -> "https://pluto.tv"
            "crunchyroll", "com.crunchyroll.crunchyroid" -> "https://www.crunchyroll.com"
            else -> trimmed
        }
    }

    val curatedAndroidTvApps: List<TvApp> = listOf(
        TvApp(
            id = "https://www.youtube.com",
            name = "YouTube",
            bgHex = "#FF0000",
            abbr = "YT"
        ),
        TvApp(
            id = "https://www.netflix.com/title",
            name = "Netflix",
            bgHex = "#E50914",
            abbr = "NF"
        ),
        TvApp(
            id = "https://www.primevideo.com",
            name = "Prime Video",
            bgHex = "#00A8E1",
            abbr = "PV"
        ),
        TvApp(
            id = "https://www.disneyplus.com",
            name = "Disney+",
            bgHex = "#113CCF",
            abbr = "D+"
        ),
        TvApp(
            id = "https://play.max.com",
            name = "Max",
            bgHex = "#5822B4",
            abbr = "MX"
        ),
        TvApp(
            id = "https://open.spotify.com",
            name = "Spotify",
            bgHex = "#1DB954",
            abbr = "SP"
        ),
        TvApp(
            id = "https://vix.com",
            name = "ViX",
            bgHex = "#FF5A00",
            abbr = "VX"
        ),
        TvApp(
            id = "https://pluto.tv",
            name = "Pluto TV",
            bgHex = "#18181B",
            abbr = "PL"
        ),
        TvApp(
            id = "https://play.google.com/store",
            name = "Play Store",
            bgHex = "#0F9D58",
            abbr = "PS"
        )
    )

    // --- Minimal ASN.1 DER Helpers ---

    private fun stripLeadingZero(bytes: ByteArray): ByteArray {
        var offset = 0
        while (offset < bytes.size - 1 && bytes[offset] == 0.toByte()) {
            offset++
        }
        return if (offset == 0) bytes else bytes.copyOfRange(offset, bytes.size)
    }

    private fun derLength(len: Int): ByteArray {
        if (len < 0x80) return byteArrayOf(len.toByte())
        val lenBytes = ByteArrayOutputStream()
        var rem = len
        val stack = ArrayList<Byte>(4)
        while (rem > 0) {
            stack.add((rem and 0xFF).toByte())
            rem = rem ushr 8
        }
        lenBytes.write(0x80 or stack.size)
        for (i in stack.size - 1 downTo 0) {
            lenBytes.write(stack[i].toInt())
        }
        return lenBytes.toByteArray()
    }

    private fun derWrap(tag: Int, content: ByteArray): ByteArray {
        val out = ByteArrayOutputStream()
        out.write(tag)
        out.write(derLength(content.size))
        out.write(content)
        return out.toByteArray()
    }

    private fun derSequence(vararg elements: ByteArray): ByteArray {
        val body = ByteArrayOutputStream()
        for (el in elements) body.write(el)
        return derWrap(0x30, body.toByteArray())
    }

    private fun derSet(vararg elements: ByteArray): ByteArray {
        val body = ByteArrayOutputStream()
        for (el in elements) body.write(el)
        return derWrap(0x31, body.toByteArray())
    }

    private fun derExplicitContext(tagNum: Int, inner: ByteArray): ByteArray =
        derWrap(0xA0 or tagNum, inner)

    private fun derInteger(value: BigInteger): ByteArray =
        derWrap(0x02, value.toByteArray())

    private fun derBitString(bytes: ByteArray): ByteArray {
        val body = ByteArray(bytes.size + 1)
        body[0] = 0x00 // 0 unused bits
        System.arraycopy(bytes, 0, body, 1, bytes.size)
        return derWrap(0x03, body)
    }

    private fun derNull(): ByteArray = byteArrayOf(0x05, 0x00)

    private fun derOid(encodedOidBytes: ByteArray): ByteArray = derWrap(0x06, encodedOidBytes)

    private fun derUtf8String(value: String): ByteArray =
        derWrap(0x0C, value.toByteArray(StandardCharsets.UTF_8))

    private fun derUtcTime(date: Date): ByteArray {
        val fmt = SimpleDateFormat("yyMMddHHmmss'Z'", Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
        }
        return derWrap(0x17, fmt.format(date).toByteArray(StandardCharsets.US_ASCII))
    }
}
