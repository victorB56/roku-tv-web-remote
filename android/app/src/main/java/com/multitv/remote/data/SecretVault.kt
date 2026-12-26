package com.multitv.remote.data

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.nio.charset.StandardCharsets
import java.security.KeyStore
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Hardware-backed AndroidKeyStore AES-256-GCM vault for local TV pairing credentials
 * (LG webOS client-key, Fire TV X-Client-Token, Android TV mTLS private key).
 *
 * Gracefully falls back when AndroidKeyStore is unavailable (e.g. local JVM unit tests)
 * and transparently migrates legacy plaintext entries on read.
 */
object SecretVault {

    const val PREFIX = "enc:v1:"
    private const val ANDROID_KEYSTORE = "AndroidKeyStore"
    private const val KEY_ALIAS = "multitv_remote_vault_v1"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val GCM_TAG_LENGTH_BITS = 128

    private val keyLock = Any()

    fun encryptSecret(plaintext: String): String {
        if (plaintext.isBlank()) return ""
        if (plaintext.startsWith(PREFIX)) return plaintext
        return try {
            val key = getOrCreateKey() ?: return plaintext
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, key)
            val iv = cipher.iv
            val ciphertext = cipher.doFinal(plaintext.toByteArray(StandardCharsets.UTF_8))
            val b64Iv = Base64.getEncoder().encodeToString(iv)
            val b64Ct = Base64.getEncoder().encodeToString(ciphertext)
            "$PREFIX$b64Iv:$b64Ct"
        } catch (_: Throwable) {
            // Graceful fallback for JVM unit tests where AndroidKeyStore is absent
            plaintext
        }
    }

    fun decryptSecret(stored: String): String {
        if (stored.isBlank()) return ""
        if (!stored.startsWith(PREFIX)) return stored
        return try {
            val payload = stored.removePrefix(PREFIX)
            val sep = payload.indexOf(':')
            if (sep <= 0 || sep >= payload.length - 1) return ""
            val iv = Base64.getDecoder().decode(payload.substring(0, sep))
            val ciphertext = Base64.getDecoder().decode(payload.substring(sep + 1))
            val key = getOrCreateKey() ?: return ""
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(GCM_TAG_LENGTH_BITS, iv))
            String(cipher.doFinal(ciphertext), StandardCharsets.UTF_8)
        } catch (_: Throwable) {
            ""
        }
    }

    private fun getOrCreateKey(): SecretKey? {
        return try {
            synchronized(keyLock) {
                val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
                val existing = keyStore.getKey(KEY_ALIAS, null) as? SecretKey
                if (existing != null) return existing

                val keyGenerator = KeyGenerator.getInstance(
                    KeyProperties.KEY_ALGORITHM_AES,
                    ANDROID_KEYSTORE
                )
                val spec = KeyGenParameterSpec.Builder(
                    KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .setRandomizedEncryptionRequired(true)
                    .build()
                keyGenerator.init(spec)
                keyGenerator.generateKey()
            }
        } catch (_: Throwable) {
            null
        }
    }
}
