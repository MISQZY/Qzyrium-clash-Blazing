package com.qzyrium.vpn

import com.qzyrium.vpn.core.JsonFormats
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import okio.ByteString.Companion.decodeBase64
import okio.ByteString.Companion.toByteString
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

@Serializable
private data class EncryptedBackupEnvelope(
    val format: String,
    val version: Int,
    val kdf: String,
    val iterations: Int,
    val cipher: String,
    val salt: String,
    val nonce: String,
    val ciphertext: String,
)

/**
 * Pure-JVM encrypted backup fallback used when `libqzyrium_mobile.so` is unavailable
 * (e.g., JVM unit tests or older prebuilt binaries). Wire-compatible with Rust
 * `qzyrium_core::backup` AES-256-GCM + PBKDF2-HMAC-SHA256 v1 envelopes.
 */
internal object BackupCryptoFallback {
    internal const val MAX_BACKUP_BYTES = 100 * 1024 * 1024
    internal const val BACKUP_ENC_FORMAT = "qzyrium-backup-encrypted"
    private const val BACKUP_ENC_AAD = "qzyrium-backup-encrypted:v1"
    private const val BACKUP_PBKDF2_ITERS = 600_000

    private val json get() = JsonFormats.Default

    internal fun utf8ByteLength(s: String): Long {
        var bytes = 0L
        var i = 0
        val len = s.length
        while (i < len) {
            val ch = s[i]
            when {
                ch.code < 0x80 -> bytes += 1L
                ch.code < 0x800 -> bytes += 2L
                Character.isHighSurrogate(ch) && i + 1 < len && Character.isLowSurrogate(s[i + 1]) -> {
                    bytes += 4L
                    i++
                }
                else -> bytes += 3L
            }
            i++
        }
        return bytes
    }

    internal fun maxEncryptedPlaintextBytes(maxTotalBytes: Int = MAX_BACKUP_BYTES): Int {
        val overhead = 512
        val maxCiphertext = ((maxTotalBytes - overhead).coerceAtLeast(0).toLong() * 3L / 4L).toInt()
        return (maxCiphertext - 16).coerceAtLeast(0)
    }

    /**
     * Pure-JVM RFC 2898 / RFC 6070 PBKDF2-HMAC-SHA256 using `HmacSHA256` (available since API 1),
     * avoiding `SecretKeyFactory("PBKDF2WithHmacSHA256")` which is missing on Android 7.0–7.1 (API 24–25)
     * and matching Rust `ring::pbkdf2` UTF-8 password byte encoding.
     */
    internal fun pbkdf2HmacSha256(
        passwordBytes: ByteArray,
        salt: ByteArray,
        iterations: Int,
        keyLenBytes: Int = 32,
    ): ByteArray {
        require(iterations > 0) { "Invalid PBKDF2 iteration count in encrypted backup" }
        require(keyLenBytes > 0) { "Invalid PBKDF2 key length" }
        val mac = Mac.getInstance("HmacSHA256")
        val keyMaterial = if (passwordBytes.isEmpty()) ByteArray(1) else passwordBytes
        mac.init(SecretKeySpec(keyMaterial, "HmacSHA256"))
        val hashLen = mac.macLength
        val blockCount = (keyLenBytes + hashLen - 1) / hashLen
        val derived = ByteArray(keyLenBytes)
        val intBlock = ByteArray(4)
        val u = ByteArray(hashLen)
        val t = ByteArray(hashLen)
        var offset = 0
        try {
            for (blockIndex in 1..blockCount) {
                intBlock[0] = ((blockIndex ushr 24) and 0xFF).toByte()
                intBlock[1] = ((blockIndex ushr 16) and 0xFF).toByte()
                intBlock[2] = ((blockIndex ushr 8) and 0xFF).toByte()
                intBlock[3] = (blockIndex and 0xFF).toByte()
                mac.update(salt)
                mac.update(intBlock)
                mac.doFinal(u, 0)
                System.arraycopy(u, 0, t, 0, hashLen)
                for (iter in 2..iterations) {
                    mac.update(u)
                    mac.doFinal(u, 0)
                    for (i in 0 until hashLen) {
                        t[i] = (t[i].toInt() xor u[i].toInt()).toByte()
                    }
                }
                val toCopy = minOf(hashLen, keyLenBytes - offset)
                System.arraycopy(t, 0, derived, offset, toCopy)
                offset += toCopy
            }
        } finally {
            u.fill(0)
            t.fill(0)
        }
        return derived
    }

    private fun deriveAesKey(password: String, salt: ByteArray, iterations: Int): SecretKeySpec {
        val pwBytes = password.toByteArray(Charsets.UTF_8)
        val keyBytes = try {
            pbkdf2HmacSha256(pwBytes, salt, iterations, 32)
        } finally {
            pwBytes.fill(0)
        }
        return try {
            SecretKeySpec(keyBytes, "AES")
        } finally {
            keyBytes.fill(0)
        }
    }

    private fun decodeUtf8Strict(bytes: ByteArray): String {
        val decoder = Charsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
        return runCatching { decoder.decode(ByteBuffer.wrap(bytes)).toString() }
            .getOrElse { error("Decrypted backup is not valid UTF-8") }
    }

    internal fun encryptBackupJson(plaintextJson: String, password: String): String {
        require(password.isNotEmpty()) { "Backup encryption password must not be empty" }
        val maxPlain = maxEncryptedPlaintextBytes(MAX_BACKUP_BYTES)
        if (utf8ByteLength(plaintextJson) > maxPlain.toLong()) {
            error("Backup JSON exceeds 100 MiB size limit")
        }
        val plaintextBytes = plaintextJson.toByteArray(Charsets.UTF_8)
        if (plaintextBytes.size > maxPlain) {
            error("Backup JSON exceeds 100 MiB size limit")
        }
        val rng = SecureRandom()
        val salt = ByteArray(16).also { rng.nextBytes(it) }
        val nonce = ByteArray(12).also { rng.nextBytes(it) }
        val key = deriveAesKey(password, salt, BACKUP_PBKDF2_ITERS)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key, GCMParameterSpec(128, nonce))
        cipher.updateAAD(BACKUP_ENC_AAD.toByteArray(Charsets.UTF_8))
        val sealed = try {
            cipher.doFinal(plaintextBytes)
        } finally {
            plaintextBytes.fill(0)
        }
        return json.encodeToString(
            EncryptedBackupEnvelope(
                format = BACKUP_ENC_FORMAT,
                version = 1,
                kdf = "pbkdf2-hmac-sha256",
                iterations = BACKUP_PBKDF2_ITERS,
                cipher = "aes-256-gcm",
                salt = salt.toByteString().base64(),
                nonce = nonce.toByteString().base64(),
                ciphertext = sealed.toByteString().base64(),
            ),
        )
    }

    internal fun decryptBackupJson(rawJson: String, password: String): String {
        if (utf8ByteLength(rawJson) > MAX_BACKUP_BYTES.toLong()) {
            error("Backup JSON exceeds 100 MiB size limit")
        }
        val env = runCatching { json.decodeFromString<EncryptedBackupEnvelope>(rawJson) }
            .getOrElse { error("Invalid encrypted Qzyrium backup format") }
        if (env.format != BACKUP_ENC_FORMAT || env.version != 1) {
            error("Unsupported encrypted backup format or version")
        }
        if (env.kdf != "pbkdf2-hmac-sha256" || env.cipher != "aes-256-gcm") {
            error("Unsupported encrypted backup cipher or KDF")
        }
        if (env.iterations !in 100_000..2_000_000) {
            error("Invalid PBKDF2 iteration count in encrypted backup")
        }
        val salt = env.salt.trim().decodeBase64()?.toByteArray()
            ?.takeIf { it.size == 16 }
            ?: error("Invalid salt length in encrypted backup")
        val nonce = env.nonce.trim().decodeBase64()?.toByteArray()
            ?.takeIf { it.size == 12 }
            ?: error("Invalid nonce length in encrypted backup")
        val sealed = env.ciphertext.trim().decodeBase64()?.toByteArray()
            ?: error("Invalid base64 ciphertext in encrypted backup")
        if (sealed.size > MAX_BACKUP_BYTES) {
            error("Encrypted backup payload exceeds 100 MiB size limit")
        }
        val key = deriveAesKey(password, salt, env.iterations)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, nonce))
        cipher.updateAAD(BACKUP_ENC_AAD.toByteArray(Charsets.UTF_8))
        val plain = runCatching { cipher.doFinal(sealed) }
            .getOrElse { error("Incorrect backup password or corrupted encrypted backup") }
        return try {
            decodeUtf8Strict(plain)
        } finally {
            plain.fill(0)
        }
    }
}
