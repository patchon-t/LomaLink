package dev.loma.android

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** เข้ารหัสข้อมูลลับก่อนลงไฟล์ */
interface Vault {
    fun seal(plain: ByteArray): ByteArray
    fun open(sealed: ByteArray): ByteArray
}

/** กุญแจ AES อยู่ใน Android Keystore ดึงออกจากเครื่องไม่ได้ */
class KeystoreVault : Vault {
    private fun key(): SecretKey {
        val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
        (store.getKey(ALIAS, null) as SecretKey?)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER).run { init(spec); generateKey() }
    }

    override fun seal(plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key()) }
        return cipher.iv + cipher.doFinal(plain)
    }

    override fun open(sealed: ByteArray): ByteArray {
        val iv = GCMParameterSpec(128, sealed, 0, IV_BYTES)
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.DECRYPT_MODE, key(), iv) }
        return cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
    }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val ALIAS = "loma-identity"
        const val CIPHER = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
    }
}

/** เก็บกุญแจประจำเครื่องและรายชื่อ Pod ห้ามเก็บเนื้อหาคลิปบอร์ด */
class Store(dir: File, private val vault: Vault) {
    private val identityFile = AtomicFile(File(dir, "identity"))
    private val podFile = AtomicFile(File(dir, "pod"))

    fun identity(generate: () -> ByteArray): ByteArray {
        identityFile.read()?.let { return vault.open(it) }
        return generate().also { identityFile.write(vault.seal(it)) }
    }

    var pod: ByteArray
        get() = podFile.read() ?: ByteArray(0)
        set(value) = podFile.write(value)

    private fun AtomicFile.read(): ByteArray? = if (baseFile.exists()) readFully() else null

    private fun AtomicFile.write(bytes: ByteArray) {
        val out = startWrite()
        try {
            out.write(bytes)
            finishWrite(out)
        } catch (e: Exception) {
            failWrite(out)
            throw e
        }
    }
}
