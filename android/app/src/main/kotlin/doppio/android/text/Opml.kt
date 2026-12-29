package doppio.android.text

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream

private const val MAX_BYTES = 5 * 1024 * 1024

class OpmlTooLarge : IOException("OPML files can be up to 5 MiB.")

/** A cloud provider need not tell the picker how large the file is. */
fun InputStream.readOpml(): String {
    val bytes = ByteArrayOutputStream()
    val chunk = ByteArray(DEFAULT_BUFFER_SIZE)
    while (true) {
        val left = MAX_BYTES - bytes.size()
        val n = read(chunk, 0, minOf(chunk.size, left + 1))
        if (n < 0) return bytes.toString(Charsets.UTF_8.name())
        if (n > left) throw OpmlTooLarge()
        bytes.write(chunk, 0, n)
    }
}
