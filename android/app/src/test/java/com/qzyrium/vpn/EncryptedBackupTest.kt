package com.qzyrium.vpn

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EncryptedBackupTest {

    @Test
    fun encryptAndDecryptBackupRoundTripAndRejectWrongPassword() {
        val plain = """{"format":"qzyrium-backup","version":1,"settings":{},"profiles":[]}"""
        assertFalse(NativeCore.isEncryptedBackupJson(plain))

        val encrypted = NativeCore.safeEncryptBackupJson(plain, "strong-passphrase").getOrThrow()
        assertTrue(NativeCore.isEncryptedBackupJson(encrypted))
        assertFalse(encrypted.contains(""""format":"qzyrium-backup""""))

        val decrypted = NativeCore.safeDecryptBackupJson(encrypted, "strong-passphrase").getOrThrow()
        assertEquals(plain, decrypted)

        val wrong = NativeCore.safeDecryptBackupJson(encrypted, "wrong-passphrase")
        assertTrue(wrong.isFailure)
        assertTrue(wrong.exceptionOrNull()?.message?.contains("Incorrect backup password") == true)

        val empty = NativeCore.safeDecryptBackupJson(encrypted, "")
        assertTrue(empty.isFailure)
        assertTrue(empty.exceptionOrNull()?.message?.contains("requires a password") == true)
    }

    @Test
    fun encryptedBackupErrorsLocalizeToRussian() {
        assertEquals(
            "Эта резервная копия зашифрована. Введите пароль перед восстановлением.",
            NativeCore.localizeCoreError("Encrypted backup requires a password", isRu = true),
        )
        assertEquals(
            "Неверный пароль резервной копии или файл повреждён.",
            NativeCore.localizeCoreError("Incorrect backup password or corrupted encrypted backup", isRu = true),
        )
    }
}
