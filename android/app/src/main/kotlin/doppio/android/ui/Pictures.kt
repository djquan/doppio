package doppio.android.ui

import android.content.Context
import coil3.ImageLoader
import coil3.decode.DataSource
import coil3.decode.ImageSource
import coil3.disk.DiskCache
import coil3.fetch.FetchResult
import coil3.fetch.Fetcher
import coil3.fetch.SourceFetchResult
import coil3.key.Keyer
import coil3.request.crossfade
import doppio.android.api.Api
import doppio.android.api.Reply
import doppio.android.session.Session
import java.io.IOException
import okio.Buffer
import okio.FileSystem
import okio.Path.Companion.toOkioPath

/** A picture that Doppio keeps, by its address on the server. No other address is ever asked for. */
@JvmInline
value class Picture(val path: String)

private const val ROOM = 100L * 1024 * 1024

fun pictureLoader(context: Context, session: Session): ImageLoader =
    ImageLoader.Builder(context)
        .components {
            add(Keyer<Picture> { data, _ -> data.path })
            add(Fetcher.Factory<Picture> { data, _, loader -> PictureFetcher(data.path, session.api, loader.diskCache!!) })
        }
        .diskCache(DiskCache.Builder().directory(session.pictures.toOkioPath()).maxSizeBytes(ROOM).build())
        .crossfade(true)
        .build()

private class PictureFetcher(private val path: String, private val api: Api, private val cache: DiskCache) : Fetcher {
    override suspend fun fetch(): FetchResult {
        cache.openSnapshot(path)?.let {
            return SourceFetchResult(ImageSource(it.data, cache.fileSystem, path, it), null, DataSource.DISK)
        }
        val bytes = when (val reply = api.image(path)) {
            is Reply.Ok -> reply.data
            is Reply.Failed -> throw IOException("no picture: ${reply.failure}")
        }
        cache.openEditor(path)?.let { editor ->
            try {
                cache.fileSystem.write(editor.data) { write(bytes) }
                editor.commit()
            } catch (e: IOException) {
                editor.abort()
            }
        }
        return SourceFetchResult(ImageSource(Buffer().write(bytes), FileSystem.SYSTEM), null, DataSource.NETWORK)
    }
}
