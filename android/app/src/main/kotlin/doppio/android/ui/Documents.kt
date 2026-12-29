package doppio.android.ui

import android.content.ContentResolver
import android.net.Uri
import java.io.IOException
import java.io.OutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Only open the content provider chosen in the picker, never a path in our own storage. */
internal suspend fun ContentResolver.writeDocument(uri: Uri, write: (OutputStream) -> Unit): Boolean {
    if (uri.scheme != ContentResolver.SCHEME_CONTENT) return false
    return withContext(Dispatchers.IO) {
        try {
            openOutputStream(uri, "wt")?.use(write) != null
        } catch (_: IOException) {
            false
        } catch (_: SecurityException) {
            false
        } catch (_: IllegalArgumentException) {
            false
        }
    }
}
