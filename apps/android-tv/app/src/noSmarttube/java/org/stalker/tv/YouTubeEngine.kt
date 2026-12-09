package org.stalker.tv

import android.content.Context

internal object YouTubeEngine {
    const val available = false
    fun resolve(context: Context, id: String): YouTubeMedia =
        throw IllegalStateException("Experimental YouTube engine is not installed")
}
