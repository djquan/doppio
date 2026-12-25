package doppio.android.session

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Keeps secrets encrypted with a key that Android holds and never hands out. */
class Vault(context: Context) {
    private val prefs = context.getSharedPreferences("vault", Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(STORE).apply { load(null) }
        (store.getKey(ALIAS, null) as SecretKey?)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).apply { init(spec) }.generateKey()
    }

    /** Returns whether it is stored. */
    fun put(name: String, secret: String): Boolean {
        val sealed = seal(secret) ?: run {
            // Android lost the key, or cannot use it any more. A new one reads nothing of before.
            KeyStore.getInstance(STORE).apply { load(null) }.deleteEntry(ALIAS)
            seal(secret)
        }
        return sealed != null && prefs.commitChanges { putString(name, sealed) }
    }

    private fun seal(secret: String): String? = try {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key()) }
        Base64.encodeToString(cipher.iv + cipher.doFinal(secret.toByteArray()), Base64.NO_WRAP)
    } catch (_: GeneralSecurityException) {
        null
    } catch (_: ProviderException) {
        null
    }

    fun has(name: String) = name in prefs

    /**
     * Null if there is none, or if it cannot be read, and then the person signs in again. What was sealed
     * with a lost key is deleted. It stays if Android only failed to answer.
     */
    fun get(name: String): String? {
        val encoded = prefs.getString(name, null) ?: return null
        val sealed = try {
            Base64.decode(encoded, Base64.NO_WRAP)
        } catch (_: IllegalArgumentException) {
            null
        }
        if (sealed == null || sealed.size < IV_BYTES + TAG_BITS / Byte.SIZE_BITS) {
            remove(name)
            return null
        }
        return try {
            val cipher = Cipher.getInstance(CIPHER)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
            String(cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES))
        } catch (_: GeneralSecurityException) {
            remove(name)
            null
        } catch (_: ProviderException) {
            null
        }
    }

    fun remove(name: String) = prefs.edit(commit = true) { remove(name) }

    fun keepOnly(names: Set<String>) = prefs.edit { for (name in prefs.all.keys - names) remove(name) }

    private companion object {
        const val STORE = "AndroidKeyStore"
        const val ALIAS = "doppio"
        const val CIPHER = "AES/GCM/NoPadding"
        const val TAG_BITS = 128
        const val IV_BYTES = 12
    }
}
