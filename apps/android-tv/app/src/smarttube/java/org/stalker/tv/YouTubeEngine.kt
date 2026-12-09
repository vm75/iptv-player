package org.stalker.tv

import android.content.Context
import android.util.Log
import androidx.media3.common.MimeTypes
import com.liskovsoft.sharedutils.prefs.GlobalPreferences
import com.liskovsoft.youtubeapi.service.YouTubeServiceManager
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** Thin adapter to the pinned upstream engine. No Google OAuth tokens or protocol code here. */
internal object YouTubeEngine {
    const val available = true

    fun resolve(context: Context, id: String): YouTubeMedia {
        require(id.matches(Regex("[A-Za-z0-9_-]{11}")))
        Log.i("IptvYouTube", "Resolving video")
        GlobalPreferences.instance(context.applicationContext)
        val info = YouTubeServiceManager.instance().mediaItemService.getFormatInfo(id)
            ?: error("YT_NO_RESPONSE")
        val hls = info.containsHlsUrl()
        val dash = info.containsDashUrl()
        val adaptiveDash = info.containsDashFormats()
        val sabr = info.containsSabrFormats()
        val combined = info.containsUrlFormats()
        Log.i("IptvYouTube", "Formats: unplayable=${info.isUnplayable} hls=$hls dashManifest=$dash adaptiveDash=$adaptiveDash sabr=$sabr combined=$combined")
        if (info.isUnplayable) error("YT_UNPLAYABLE")
        // Qualification scope: standard HLS/DASH manifest or combined A/V stream.
        // SABR-only streams require SmartTube's modified player and are not supported yet.
        val candidates = buildList<Pair<String?, String?>> {
            if (info.containsHlsUrl()) add(info.hlsManifestUrl to MimeTypes.APPLICATION_M3U8)
            if (info.containsDashUrl()) add(info.dashManifestUrl to MimeTypes.APPLICATION_MPD)
            if (info.containsUrlFormats()) info.createUrlList()?.forEach { add(it to null) }
        }
        val (url, mime) = candidates.firstOrNull { (value, _) ->
            val parsed = value?.toHttpUrlOrNull()
            parsed != null && parsed.isHttps && parsed.port == 443 &&
                parsed.username.isEmpty() && parsed.password.isEmpty() &&
                (parsed.host == "googlevideo.com" || parsed.host.endsWith(".googlevideo.com"))
        } ?: error(when {
            candidates.isNotEmpty() -> "YT_NO_ALLOWED_URL"
            adaptiveDash -> "YT_ADAPTIVE_DASH_UNSUPPORTED"
            sabr -> "YT_SABR_UNSUPPORTED"
            else -> "YT_NO_COMPATIBLE_STREAM"
        })
        Log.i("IptvYouTube", "Selected media: ${mime ?: "progressive"}")
        return YouTubeMedia(requireNotNull(url), mime, info.clientInfo?.userAgent)
    }
}
