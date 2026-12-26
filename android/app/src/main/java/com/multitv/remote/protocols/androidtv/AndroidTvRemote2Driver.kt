package com.multitv.remote.protocols.androidtv

import android.content.Context
import com.multitv.remote.data.SecretVault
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
import com.multitv.remote.protocols.createLanSslSocketFactory
import com.multitv.remote.protocols.requirePrivateLanIp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.nio.charset.StandardCharsets
import java.security.KeyFactory
import java.security.MessageDigest
import java.security.Principal
import java.security.PrivateKey
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.spec.PKCS8EncodedKeySpec
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509KeyManager

class AndroidTvRemote2Driver(
    private val context: Context,
    private val wolSender: WolSender
) : TvDriver {

    override val brand: TvBrand = TvBrand.ANDROID_TV

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val identityLock = Any()
    @Volatile
    private var cachedIdentity: ClientIdentity? = null

    private val pendingPairings = ConcurrentHashMap<String, PendingPairingSession>()
    private val controlSessions = ConcurrentHashMap<String, ControlSession>()
    private val connectMutex = Mutex()
    private val volumeJobs = ConcurrentHashMap<String, Job>()

    private data class ClientIdentity(
        val certDer: ByteArray,
        val cert: X509Certificate,
        val privateKey: PrivateKey,
        val modulus: ByteArray,
        val exponent: ByteArray
    )

    private class PendingPairingSession(
        val socket: SSLSocket,
        val ip: String,
        val serverMod: ByteArray,
        val serverExp: ByteArray,
        val serverCertSha256: String
    ) {
        fun close() {
            runCatching { socket.close() }
        }
    }

    private fun loadOrCreateIdentity(): ClientIdentity {
        cachedIdentity?.let { return it }
        synchronized(identityLock) {
            cachedIdentity?.let { return it }
            val certFile = File(context.filesDir, CERT_FILE_NAME)
            val keyFile = File(context.filesDir, KEY_FILE_NAME)

            val loaded = if (certFile.exists() && keyFile.exists()) {
                runCatching {
                    val certDer = certFile.readBytes()
                    val keyDer = readAndMigrateKeyFile(keyFile)
                    buildClientIdentity(certDer, keyDer)
                }.getOrNull()
            } else {
                null
            }

            val identity = loaded ?: run {
                val generated = AndroidTvProto.generateSelfSignedIdentity("MultiTV Remote")
                certFile.writeBytes(generated.certDer)
                writeEncryptedKeyFile(keyFile, generated.privateKeyPkcs8Der)
                buildClientIdentity(generated.certDer, generated.privateKeyPkcs8Der)
            }

            cachedIdentity = identity
            return identity
        }
    }

    private fun buildClientIdentity(certDer: ByteArray, keyDer: ByteArray): ClientIdentity {
        val cf = CertificateFactory.getInstance("X.509")
        val cert = cf.generateCertificate(ByteArrayInputStream(certDer)) as X509Certificate
        val keySpec = PKCS8EncodedKeySpec(keyDer)
        val privateKey = KeyFactory.getInstance("RSA").generatePrivate(keySpec)
        val (mod, exp) = AndroidTvProto.extractRsaModExpFromCertDer(certDer)
        return ClientIdentity(certDer, cert, privateKey, mod, exp)
    }

    private fun readAndMigrateKeyFile(keyFile: File): ByteArray {
        val raw = keyFile.readBytes()
        val prefixBytes = SecretVault.PREFIX.toByteArray(StandardCharsets.UTF_8)
        val isEncrypted = raw.size >= prefixBytes.size &&
            prefixBytes.indices.all { raw[it] == prefixBytes[it] }
        return if (isEncrypted) {
            val decryptedB64 = SecretVault.decryptSecret(String(raw, StandardCharsets.UTF_8))
            if (decryptedB64.isBlank()) {
                throw IOException("No se pudo descifrar androidtv_key.der desde SecretVault")
            }
            Base64.getDecoder().decode(decryptedB64)
        } else {
            // Transparently migrate legacy plaintext DER key to AndroidKeyStore-encrypted storage
            KeyFactory.getInstance("RSA").generatePrivate(PKCS8EncodedKeySpec(raw))
            runCatching { writeEncryptedKeyFile(keyFile, raw) }
            raw
        }
    }

    private fun writeEncryptedKeyFile(keyFile: File, keyDer: ByteArray) {
        val b64 = Base64.getEncoder().encodeToString(keyDer)
        val encrypted = SecretVault.encryptSecret(b64)
        if (encrypted.startsWith(SecretVault.PREFIX)) {
            keyFile.writeText(encrypted, StandardCharsets.UTF_8)
        } else {
            keyFile.writeBytes(keyDer)
        }
    }

    private fun tofuFileFor(ip: String): File {
        val safeIp = requirePrivateLanIp(ip)
        return File(context.filesDir, "androidtv_tofu_$safeIp.sha256")
    }

    private fun certSha256Hex(certDer: ByteArray): String =
        MessageDigest.getInstance("SHA-256")
            .digest(certDer)
            .joinToString("") { "%02x".format(it) }

    private fun openMtlsSocket(
        ip: String,
        port: Int,
        readTimeoutMs: Int,
        verifyTofu: Boolean = false
    ): SSLSocket {
        val identity = loadOrCreateIdentity()
        val keyManager = object : X509KeyManager {
            override fun getClientAliases(keyType: String?, issuers: Array<out Principal>?): Array<String> =
                arrayOf(CLIENT_ALIAS)

            override fun chooseClientAlias(
                keyType: Array<out String>?,
                issuers: Array<out Principal>?,
                socket: Socket?
            ): String = CLIENT_ALIAS

            override fun getServerAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? = null

            override fun chooseServerAlias(
                keyType: String?,
                issuers: Array<out Principal>?,
                socket: Socket?
            ): String? = null

            override fun getCertificateChain(alias: String?): Array<X509Certificate> =
                arrayOf(identity.cert)

            override fun getPrivateKey(alias: String?): PrivateKey = identity.privateKey
        }

        val factory = createLanSslSocketFactory(arrayOf(keyManager))
        val sslSocket = factory.createSocket() as SSLSocket
        sslSocket.keepAlive = true
        sslSocket.connect(InetSocketAddress(ip, port), 5_000)
        sslSocket.soTimeout = readTimeoutMs
        sslSocket.startHandshake()

        if (verifyTofu) {
            val tofuFile = tofuFileFor(ip)
            if (tofuFile.exists()) {
                val pinned = runCatching { tofuFile.readText(StandardCharsets.UTF_8).trim() }
                    .getOrDefault("")
                if (pinned.isNotEmpty()) {
                    val peerCert = sslSocket.session.peerCertificates.firstOrNull()
                    val actual = peerCert?.encoded?.let { certSha256Hex(it) }
                    if (actual == null || !actual.equals(pinned, ignoreCase = true)) {
                        runCatching { sslSocket.close() }
                        throw IOException(
                            "El certificado TLS de Android TV ($ip) no coincide con la huella vinculada (TOFU). Re-vincula la TV."
                        )
                    }
                }
            }
        }
        return sslSocket
    }

    // --- :6467 mTLS Pairing ---

    override suspend fun startPairing(device: TvDevice, mode: PairingMode): PairingResult =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                disconnect(device.id)
                pendingPairings.remove(device.id)?.close()

                val socket = openMtlsSocket(ip, AndroidTvProto.PAIRING_PORT, 15_000, verifyTofu = false)
                try {
                    val peerCert = socket.session.peerCertificates.firstOrNull()
                        ?: throw IOException("Android TV no presentó certificado TLS en :6467")
                    val peerDer = peerCert.encoded
                    val (serverMod, serverExp) = AndroidTvProto.extractRsaModExpFromCertDer(peerDer)
                    val serverCertSha256 = certSha256Hex(peerDer)

                    val input = socket.inputStream
                    val output = socket.outputStream

                    // 1. PairingRequest -> PairingRequestAck (field 11)
                    AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildPairingRequest())
                    val reqAck = AndroidTvProto.readDelimitedFrame(input)
                        ?: throw IOException("Sin respuesta PairingRequestAck de Android TV")
                    val parsedReqAck = AndroidTvProto.parsePairingMessage(reqAck)
                    if (parsedReqAck.status != 200) {
                        throw IOException("PairingRequest rechazado (status=${parsedReqAck.status})")
                    }

                    // 2. PairingOption -> PairingOption (field 20)
                    AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildPairingOption())
                    val optAck = AndroidTvProto.readDelimitedFrame(input)
                        ?: throw IOException("Sin respuesta PairingOption de Android TV")
                    val parsedOptAck = AndroidTvProto.parsePairingMessage(optAck)
                    if (parsedOptAck.status != 200) {
                        throw IOException("PairingOption rechazado (status=${parsedOptAck.status})")
                    }

                    // 3. PairingConfiguration -> PairingConfigurationAck (field 31)
                    AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildPairingConfiguration())
                    val cfgAck = AndroidTvProto.readDelimitedFrame(input)
                        ?: throw IOException("Sin respuesta PairingConfigurationAck de Android TV")
                    val parsedCfgAck = AndroidTvProto.parsePairingMessage(cfgAck)
                    if (parsedCfgAck.status != 200) {
                        throw IOException("PairingConfiguration rechazado (status=${parsedCfgAck.status})")
                    }

                    // Keep :6467 socket open for completePairing(device, hexPin)!
                    socket.soTimeout = 120_000
                    pendingPairings[device.id] = PendingPairingSession(
                        socket = socket,
                        ip = ip,
                        serverMod = serverMod,
                        serverExp = serverExp,
                        serverCertSha256 = serverCertSha256
                    )

                    PairingResult.PinRequired(
                        length = 6,
                        isHex = true,
                        promptMessage = "Ingresa el código hexadecimal de 6 caracteres (0-9, A-F) mostrado en tu TV"
                    )
                } catch (e: Throwable) {
                    runCatching { socket.close() }
                    throw e
                }
            }.getOrElse { err ->
                PairingResult.Failed(
                    reason = err.message ?: "Error al iniciar vinculación mTLS con Android TV",
                    cause = err
                )
            }
        }

    override suspend fun completePairing(device: TvDevice, pin: String): PairingResult =
        withContext(Dispatchers.IO) {
            val pending = pendingPairings[device.id]
                ?: return@withContext PairingResult.Failed(
                    "No hay sesión de vinculación activa en :6467. Solicita un nuevo código."
                )

            val identity = loadOrCreateIdentity()
            val secretResult = AndroidTvProto.computePairingSecret(
                clientMod = identity.modulus,
                clientExp = identity.exponent,
                serverMod = pending.serverMod,
                serverExp = pending.serverExp,
                hexPin = pin
            )

            // Local SHA-256 verification fails fast WITHOUT closing the open :6467 socket!
            val secretBytes = secretResult.getOrElse { err ->
                return@withContext PairingResult.Failed(err.message ?: "Código inválido", err)
            }

            runCatching {
                val output = pending.socket.outputStream
                val input = pending.socket.inputStream

                AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildPairingSecret(secretBytes))
                val secretAck = AndroidTvProto.readDelimitedFrame(input)
                    ?: throw IOException("Android TV cerró la conexión antes de confirmar PairingSecretAck")
                val parsed = AndroidTvProto.parsePairingMessage(secretAck)
                if (parsed.status != 200) {
                    throw IOException("Android TV rechazó el secreto de vinculación (status=${parsed.status})")
                }
                // Persist / update server TLS certificate SHA-256 fingerprint (TOFU) after verified pairing
                tofuFileFor(pending.ip).writeText(pending.serverCertSha256, StandardCharsets.UTF_8)
                pendingPairings.remove(device.id)?.close()
                PairingResult.Paired()
            }.getOrElse { err ->
                pendingPairings.remove(device.id)?.close()
                PairingResult.Failed(
                    reason = err.message ?: "Error al completar vinculación con Android TV",
                    cause = err
                )
            }
        }

    // --- :6466 Persistent mTLS Control Session ---

    private inner class ControlSession(
        private val deviceId: String,
        private val socket: SSLSocket
    ) {
        @Volatile
        var isAlive: Boolean = true
            private set

        @Volatile
        var liveState: TvLiveState = TvLiveState(online = true, poweredOn = true)
            private set

        private val writeMutex = Mutex()
        private var readerJob: Job? = null

        /**
         * STRICT 2-step handshake required by Android TV Remote Protocol v2:
         * 1. Read server's RemoteConfigure -> Write client RemoteConfigure(622)
         * 2. Read server's RemoteSetActive -> Write client RemoteSetActive(622)
         * ONLY after both steps complete do we spawn the reader coroutine.
         */
        fun performStrictHandshakeAndStart() {
            val input = socket.inputStream
            val output = socket.outputStream
            socket.soTimeout = 8_000

            // Step 1: Read RemoteConfigure -> Write RemoteConfigure(622)
            var gotConfigure = false
            for (attempt in 0 until 6) {
                val frame = AndroidTvProto.readDelimitedFrame(input)
                    ?: throw IOException("Android TV cerró :6466 esperando RemoteConfigure")
                val msg = AndroidTvProto.parseRemoteMessage(frame)
                applyStateUpdate(msg)
                if (msg.pingRequestVal1 != null) {
                    AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildRemotePingResponse(msg.pingRequestVal1))
                }
                if (msg.hasRemoteConfigure) {
                    gotConfigure = true
                    break
                }
            }
            if (!gotConfigure) {
                throw IOException("Android TV no envió RemoteConfigure en :6466")
            }
            AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildRemoteConfigure(AndroidTvProto.REMOTE_ACTIVE_CODE))

            // Step 2: Read RemoteSetActive -> Write RemoteSetActive(622)
            var gotSetActive = false
            for (attempt in 0 until 6) {
                val frame = AndroidTvProto.readDelimitedFrame(input)
                    ?: throw IOException("Android TV cerró :6466 esperando RemoteSetActive")
                val msg = AndroidTvProto.parseRemoteMessage(frame)
                applyStateUpdate(msg)
                if (msg.pingRequestVal1 != null) {
                    AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildRemotePingResponse(msg.pingRequestVal1))
                }
                if (msg.hasRemoteSetActive) {
                    gotSetActive = true
                    break
                }
            }
            if (!gotSetActive) {
                throw IOException("Android TV no envió RemoteSetActive en :6466")
            }
            AndroidTvProto.writeDelimitedFrame(output, AndroidTvProto.buildRemoteSetActive(AndroidTvProto.REMOTE_ACTIVE_CODE))

            // Handshake complete! Use periodic read timeout so closed/half-open sockets are detected cleanly
            socket.soTimeout = 30_000

            // Reader coroutine handles server push updates and RemotePingRequest(8) -> RemotePingResponse(9)
            readerJob = scope.launch {
                try {
                    while (isAlive && !socket.isClosed) {
                        val frame = try {
                            AndroidTvProto.readDelimitedFrame(input)
                        } catch (_: SocketTimeoutException) {
                            continue
                        } ?: break
                        val msg = AndroidTvProto.parseRemoteMessage(frame)
                        applyStateUpdate(msg)
                        if (msg.pingRequestVal1 != null) {
                            val pong = AndroidTvProto.buildRemotePingResponse(msg.pingRequestVal1)
                            if (runCatching { sendFrameSync(pong) }.isFailure) break
                        }
                    }
                } catch (_: Throwable) {
                    // Stream ended or closed; cleanup below
                } finally {
                    shutdown()
                }
            }
        }

        suspend fun sendFrameSync(frame: ByteArray) {
            if (!isAlive || socket.isClosed || socket.isOutputShutdown) {
                shutdown()
                throw IOException("Sesión Android TV desconectada")
            }
            writeMutex.withLock {
                if (!isAlive || socket.isClosed) {
                    shutdown()
                    throw IOException("Sesión Android TV desconectada")
                }
                try {
                    AndroidTvProto.writeDelimitedFrame(socket.outputStream, frame)
                } catch (e: Throwable) {
                    shutdown()
                    throw IOException("Error escribiendo hacia Android TV: ${e.message}", e)
                }
            }
        }

        fun markPoweredOff() {
            liveState = liveState.copy(poweredOn = false)
        }

        private fun applyStateUpdate(msg: AndroidTvProto.ParsedRemoteMessage) {
            var state = liveState
            msg.started?.let { state = state.copy(poweredOn = it) }
            msg.volumeState?.let { v ->
                state = state.copy(
                    volume = v.volumeLevel,
                    volumeMax = v.volumeMax,
                    muted = v.volumeMuted
                )
            }
            msg.appInfo?.let { info ->
                val activeLabel = info.label ?: info.appPackage
                if (!activeLabel.isNullOrBlank()) {
                    state = state.copy(activeApp = activeLabel)
                }
            }
            liveState = state
        }

        fun shutdown() {
            if (!isAlive) return
            isAlive = false
            liveState = liveState.copy(online = false)
            controlSessions.remove(deviceId, this)
            runCatching { socket.close() }
            readerJob?.cancel()
        }
    }

    private suspend fun getOrConnectControl(device: TvDevice, forceFresh: Boolean = false): ControlSession {
        if (forceFresh) {
            controlSessions.remove(device.id)?.shutdown()
        } else {
            controlSessions[device.id]?.let { existing ->
                if (existing.isAlive) return existing
                existing.shutdown()
            }
        }
        return connectMutex.withLock {
            if (forceFresh) {
                controlSessions.remove(device.id)?.shutdown()
            } else {
                controlSessions[device.id]?.let { existing ->
                    if (existing.isAlive) return@withLock existing
                }
            }
            val ip = requirePrivateLanIp(device.ip)
            val socket = openMtlsSocket(ip, AndroidTvProto.CONTROL_PORT, 8_000, verifyTofu = true)
            val session = ControlSession(device.id, socket)
            try {
                session.performStrictHandshakeAndStart()
                controlSessions[device.id] = session
                session
            } catch (e: Throwable) {
                session.shutdown()
                throw e
            }
        }
    }

    /**
     * Writes [frame] to the active `:6466` control session; if the TV silently closed the
     * TCP/TLS stream during standby/sleep, tears down the dead session and reconnects ONCE
     * automatically using the persisted mTLS client identity (no re-pairing required).
     */
    private suspend fun sendWithAutoReconnect(device: TvDevice, frame: ByteArray): ControlSession {
        val firstSession = getOrConnectControl(device)
        return try {
            firstSession.sendFrameSync(frame)
            firstSession
        } catch (_: IOException) {
            firstSession.shutdown()
            val freshSession = getOrConnectControl(device, forceFresh = true)
            freshSession.sendFrameSync(frame)
            freshSession
        }
    }

    override suspend fun sendKey(device: TvDevice, key: RemoteKey): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                if (key == RemoteKey.VOL_UP || key == RemoteKey.VOL_DOWN || key == RemoteKey.MUTE) {
                    volumeJobs.remove(device.id)?.cancel()
                }
                if (key == RemoteKey.POWER_ON) {
                    wake(device).getOrThrow()
                    return@runCatching
                }
                val keyCode = AndroidTvProto.remoteKeyToAndroidKeyCode(key) ?: return@runCatching
                val frame = AndroidTvProto.buildRemoteKeyInject(keyCode, AndroidTvProto.DIRECTION_SHORT)
                val session = sendWithAutoReconnect(device, frame)
                if (key == RemoteKey.POWER_OFF) {
                    session.markPoweredOff()
                }
            }
        }

    override suspend fun sendText(device: TvDevice, text: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                for (ch in text) {
                    val code = charToAndroidKeyCode(ch) ?: continue
                    val frame = AndroidTvProto.buildRemoteKeyInject(code, AndroidTvProto.DIRECTION_SHORT)
                    sendWithAutoReconnect(device, frame)
                    delay(45L)
                }
            }
        }

    override suspend fun setVolume(device: TvDevice, volume: Int): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                volumeJobs.remove(device.id)?.cancel()
                val session = getOrConnectControl(device)
                val current = session.liveState.volume ?: return@runCatching
                val max = session.liveState.volumeMax.coerceAtLeast(1)
                val target = volume.coerceIn(0, max)
                val delta = target - current
                if (delta == 0) return@runCatching

                val keyCode = if (delta > 0) 24 else 25
                val steps = kotlin.math.abs(delta).coerceAtMost(max)

                val job = scope.launch {
                    for (i in 0 until steps) {
                        val frame = AndroidTvProto.buildRemoteKeyInject(keyCode, AndroidTvProto.DIRECTION_SHORT)
                        sendWithAutoReconnect(device, frame)
                        if (i < steps - 1) delay(70L)
                    }
                }
                volumeJobs[device.id] = job
                try {
                    job.join()
                } catch (_: CancellationException) {
                    // Superseded by newer volume move
                }
            }
        }

    override suspend fun getApps(device: TvDevice): Result<List<TvApp>> =
        Result.success(AndroidTvProto.curatedAndroidTvApps)

    override suspend fun launchApp(device: TvDevice, appId: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val targetLink = AndroidTvProto.resolveLaunchTarget(appId)
                sendWithAutoReconnect(device, AndroidTvProto.buildRemoteAppLinkLaunch(targetLink))
                Unit
            }
        }

    override suspend fun getInputs(device: TvDevice): Result<List<VideoInput>> =
        Result.success(emptyList())

    override suspend fun switchInput(device: TvDevice, inputId: String): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                // Send KEYCODE_TV_INPUT (178)
                sendWithAutoReconnect(
                    device,
                    AndroidTvProto.buildRemoteKeyInject(178, AndroidTvProto.DIRECTION_SHORT)
                )
                Unit
            }
        }

    override suspend fun getLiveState(device: TvDevice): Result<TvLiveState> =
        withContext(Dispatchers.IO) {
            runCatching {
                val existing = controlSessions[device.id]
                if (existing != null && existing.isAlive) {
                    return@runCatching existing.liveState
                }
                val session = runCatching { getOrConnectControl(device) }.getOrNull()
                    ?: return@runCatching TvLiveState(online = false, poweredOn = false)
                session.liveState
            }
        }

    override suspend fun wake(device: TvDevice): Result<Unit> =
        withContext(Dispatchers.IO) {
            runCatching {
                val ip = requirePrivateLanIp(device.ip)
                // Always drop any stale half-open session from before standby
                controlSessions.remove(device.id)?.shutdown()
                if (device.mac.isNotBlank()) {
                    runCatching { wolSender.sendWakeOnLan(device.mac, ip) }
                }

                // Retry opening a fresh :6466 mTLS session while the TV/STB wakes its network stack
                var session: ControlSession? = null
                var lastErr: Throwable? = null
                for (attempt in 0 until 3) {
                    if (attempt > 0) delay(500L) else delay(250L)
                    val res = runCatching { getOrConnectControl(device, forceFresh = true) }
                    if (res.isSuccess) {
                        session = res.getOrThrow()
                        break
                    } else {
                        lastErr = res.exceptionOrNull()
                    }
                }
                val activeSession = session
                    ?: throw (lastErr ?: IOException("Android TV ($ip) no respondió en :6466 al despertar"))

                // Send discrete KEYCODE_WAKEUP (224); if still reported off after 400ms, fallback to KEYCODE_POWER (26)
                activeSession.sendFrameSync(
                    AndroidTvProto.buildRemoteKeyInject(224, AndroidTvProto.DIRECTION_SHORT)
                )
                delay(400L)
                if (!activeSession.liveState.poweredOn) {
                    runCatching {
                        activeSession.sendFrameSync(
                            AndroidTvProto.buildRemoteKeyInject(26, AndroidTvProto.DIRECTION_SHORT)
                        )
                    }
                }
            }
        }

    override fun disconnect(deviceId: String) {
        volumeJobs.remove(deviceId)?.cancel()
        controlSessions.remove(deviceId)?.shutdown()
        pendingPairings.remove(deviceId)?.close()
    }

    override fun close() {
        volumeJobs.values.forEach { it.cancel() }
        volumeJobs.clear()
        controlSessions.values.forEach { it.shutdown() }
        controlSessions.clear()
        pendingPairings.values.forEach { it.close() }
        pendingPairings.clear()
        scope.cancel()
    }

    private fun charToAndroidKeyCode(ch: Char): Int? = when (ch.lowercaseChar()) {
        in '0'..'9' -> 7 + (ch - '0')
        in 'a'..'z' -> 29 + (ch.lowercaseChar() - 'a')
        'á' -> 29
        'é' -> 33
        'í' -> 37
        'ó' -> 43
        'ú' -> 49
        'ñ' -> 42
        ' ' -> 62
        '\n' -> 66
        '.' -> 56
        ',' -> 55
        '-' -> 69
        else -> null
    }

    companion object {
        private const val CERT_FILE_NAME = "androidtv_cert.der"
        private const val KEY_FILE_NAME = "androidtv_key.der"
        private const val CLIENT_ALIAS = "multitv-androidtv-client"
    }
}
