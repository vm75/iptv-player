package org.stalker.tv

// Resolved only by the native engine. Never accept a media URL from JavaScript.
internal data class YouTubeMedia(val url: String, val mimeType: String?, val userAgent: String?)
