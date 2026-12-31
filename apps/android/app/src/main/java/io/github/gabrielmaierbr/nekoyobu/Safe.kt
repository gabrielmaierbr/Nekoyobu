package io.github.gabrielmaierbr.nekoyobu

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Log
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * A chave que tranca a conta, fechada por outra que mora no cofre do Android e não sai dele. Quem copiar a pasta do
 * app para outro lugar não abre nada.
 */
object Safe {
    private const val NAME = "conta"
    private const val STORE = "AndroidKeyStore"
    private const val WAY = "AES/GCM/NoPadding"
    private const val SIZE = 32
    private const val TAG = 128
    private const val NONCE = 12

    private fun sealed(home: File) = File(home, "chave")

    /** Onde o Rust a punha antes, e ainda põe onde não há cofre. */
    private fun plain(home: File) =
        File(home, ".config").listFiles().orEmpty().map { File(it, "key") }.firstOrNull { it.length() == SIZE.toLong() }

    /**
     * Em hexadecimal. Vazia: este aparelho não tem um cofre que funcione, e a do arquivo continua valendo. `null`: a
     * chave está aqui, e o cofre não a abre.
     */
    @Synchronized
    fun open(home: File): String? {
        val place = sealed(home)
        if (place.exists()) {
            // O cofre às vezes demora a responder logo depois de o celular ligar.
            repeat(3) {
                attempt { unseal(place.readBytes()) }?.let { key ->
                    clean(home, key)
                    return hex(key)
                }
                Thread.sleep(150)
            }
            return null
        }
        val key = plain(home)?.readBytes() ?: ByteArray(SIZE).also(SecureRandom()::nextBytes)
        val isKept = attempt {
            val draft = File(home, "chave.novo")
            draft.outputStream().use {
                it.write(seal(key))
                it.fd.sync()
            }
            // Só vale depois de se saber que ela volta.
            unseal(draft.readBytes()).contentEquals(key) && draft.renameTo(place)
        }
        if (isKept != true) return ""
        clean(home, key)
        return hex(key)
    }

    /** Depois de tirar a conta: a próxima começa com uma chave nova. */
    @Synchronized
    fun forget(home: File) {
        sealed(home).delete()
        attempt { KeyStore.getInstance(STORE).apply { load(null) }.deleteEntry(NAME) }
    }

    private fun clean(home: File, key: ByteArray) {
        plain(home)?.takeIf { it.readBytes().contentEquals(key) }?.delete()
    }

    private fun <T> attempt(work: () -> T): T? = try {
        work()
    } catch (trouble: GeneralSecurityException) {
        failed(trouble)
    } catch (trouble: ProviderException) {
        failed(trouble)
    } catch (trouble: IOException) {
        failed(trouble)
    } catch (trouble: IllegalArgumentException) {
        failed(trouble)
    }

    private fun failed(trouble: Exception): Nothing? {
        Log.w("nekoyobu", "o cofre do Android falhou", trouble)
        return null
    }

    private fun secret(makes: Boolean): SecretKey {
        val store = KeyStore.getInstance(STORE).apply { load(null) }
        (store.getKey(NAME, null) as? SecretKey)?.let { return it }
        if (!makes) throw GeneralSecurityException("sem a chave do cofre")
        val spec = KeyGenParameterSpec.Builder(NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).apply { init(spec) }.generateKey()
    }

    private fun seal(key: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(WAY).apply { init(Cipher.ENCRYPT_MODE, secret(true)) }
        return cipher.iv + cipher.doFinal(key)
    }

    private fun unseal(data: ByteArray): ByteArray {
        val nonce = GCMParameterSpec(TAG, data, 0, NONCE)
        val cipher = Cipher.getInstance(WAY).apply { init(Cipher.DECRYPT_MODE, secret(false), nonce) }
        return cipher.doFinal(data, NONCE, data.size - NONCE)
    }

    private fun hex(key: ByteArray) = key.joinToString("") { "%02x".format(it) }
}
