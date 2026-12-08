package org.stalker.tv

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.webkit.JavaScriptReplyProxy
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener
import java.security.KeyStore
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Authenticated API transport for the bundled, origin-checked UI only. */
internal class TvServer(context: Context) {
    private val prefs = context.getSharedPreferences("server-grants-v1", Context.MODE_PRIVATE)
    private val main = Handler(Looper.getMainLooper())
    private val executor = Executors.newSingleThreadExecutor()
    private val http = OkHttpClient.Builder()
        .followRedirects(false).followSslRedirects(false)
        .connectTimeout(10, TimeUnit.SECONDS).readTimeout(90, TimeUnit.SECONDS)
        .pingInterval(20, TimeUnit.SECONDS).build()
    @Volatile private var closed = false
    private data class Lease(val grant: JSONObject, val media: JSONObject)
    private val leases = java.util.concurrent.ConcurrentHashMap<String, Lease>()
    private var socket: WebSocket? = null
    private var socketGeneration = 0
    private var reconnect: Runnable? = null
    private var delay = 1000L

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey("stalker-tv-grants-v1", null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder("stalker-tv-grants-v1",
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        }.generateKey()
    }

    private fun encode(value: JSONObject): String {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key())
        check(cipher.iv.size == 12)
        return Base64.encodeToString(cipher.iv + cipher.doFinal(value.toString().toByteArray(Charsets.UTF_8)), Base64.NO_WRAP)
    }

    private fun grants(): JSONObject {
        val saved = prefs.getString("grants", null) ?: return JSONObject()
        val bytes = Base64.decode(saved, Base64.NO_WRAP)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes.copyOfRange(0, 12)))
        return JSONObject(String(cipher.doFinal(bytes.copyOfRange(12, bytes.size)), Charsets.UTF_8))
    }

    private fun save(grants: JSONObject) {
        check(prefs.edit().putString("grants", encode(grants)).commit())
    }

    private fun publicGrants(grants: JSONObject): JSONArray = JSONArray().apply {
        grants.keys().forEach { id ->
            val g = grants.getJSONObject(id)
            put(JSONObject().put("id", id).put("url", g.getString("url"))
                .put("label", g.getString("label")).put("allowHttpMedia", g.optBoolean("allowHttpMedia")))
        }
    }

    private fun origin(value: String): String {
        val url = requireNotNull(value.toHttpUrlOrNull())
        require(url.isHttps && url.username.isEmpty() && url.password.isEmpty() &&
            url.encodedPath == "/" && url.query == null && url.fragment == null)
        return url.toString().removeSuffix("/")
    }

    private fun request(grant: JSONObject, path: String): Request.Builder {
        require(path.length <= 4096 && path.startsWith("/api/v1/") &&
            !path.contains('#') && !path.contains('\\'))
        val base = requireNotNull(grant.getString("url").toHttpUrlOrNull())
        val target = requireNotNull(base.resolve(path))
        require(target.scheme == base.scheme && target.host == base.host &&
            target.port == base.port && target.encodedPath.startsWith("/api/v1/"))
        return Request.Builder().url(target)
            .header("Authorization", "Bearer " + grant.getString("token"))
            .header("Accept", "application/json")
    }

    private fun send(reply: JavaScriptReplyProxy, payload: JSONObject) {
        main.post {
            if (!closed) {
                try { reply.postMessage(payload.toString()) } catch (_: IllegalStateException) { }
            }
        }
    }

    fun receive(command: JSONObject, reply: JavaScriptReplyProxy) {
        if (closed) return
        val id = command.optString("requestId")
        if (id.isEmpty() || id.length > 100) return
        executor.execute {
            try {
                val value: Any = when (command.getString("type")) {
                    "list" -> publicGrants(grants())
                    "save" -> {
                        val label = command.getString("label").trim()
                        val token = command.getString("token").trim()
                        val url = origin(command.getString("url").trim())
                        require(label.isNotEmpty() && label.length <= 100 && token.matches(Regex("[0-9a-fA-F]{64}")))
                        val all = grants()
                        val key = java.util.UUID.randomUUID().toString()
                        all.put(key, JSONObject().put("label", label).put("url", url).put("token", token).put("allowHttpMedia", command.optBoolean("allowHttpMedia")))
                        save(all)
                        publicGrants(all)
                    }
                    "remove" -> {
                        val all = grants()
                        val removing = command.getString("grantId")
                        val target = all.optJSONObject(removing)
                        require(target == null || leases.values.none { it.grant.getString("token") == target.getString("token") })
                        all.remove(removing)
                        save(all)
                        publicGrants(all)
                    }
                    "request" -> {
                        val grant = grants().getJSONObject(command.getString("grantId"))
                        val path = command.getString("path")
                        val builder = request(grant, path)
                        val method = command.getString("method")
                        require(method in setOf("GET", "POST", "PUT", "DELETE"))
                        val body = if (method == "POST" || method == "PUT")
                            command.getJSONObject("body").toString().toRequestBody("application/json".toMediaType()) else null
                        val idem = command.optString("idempotencyKey")
                        if (idem.isNotEmpty()) {
                            require(idem.matches(Regex("[a-zA-Z0-9_-]{1,128}")))
                            builder.header("Idempotency-Key", idem)
                        }
                        http.newCall(builder.method(method, body).build()).execute().use { response ->
                            val raw = response.body?.string().orEmpty()
                            val parsed = try { JSONTokener(raw).nextValue() } catch (_: Exception) { JSONObject.NULL }
                            if (response.isSuccessful && method == "POST" && path == "/api/v1/playback" && parsed is JSONObject) {
                                leases[parsed.getString("id")] = Lease(grant, parsed)
                            }
                            if (method == "DELETE" && path.startsWith("/api/v1/playback/") && (response.isSuccessful || response.code == 404)) {
                                leases.remove(path.substringAfterLast('/'))
                            }
                            JSONObject().put("status", response.code).put("data", parsed)
                        }
                    }
                    "events" -> {
                        val grant = grants().getJSONObject(command.getString("grantId"))
                        main.post {
                            if (!closed) {
                                disconnect()
                                delay = 1000
                                connectEvents(grant, reply, socketGeneration)
                            }
                        }
                        JSONObject()
                    }
                    "disconnect" -> {
                        main.post { disconnect() }
                        JSONObject()
                    }
                    else -> throw IllegalArgumentException()
                }
                send(reply, JSONObject().put("requestId", id).put("value", value))
            } catch (_: Exception) {
                // Exception text may contain a URL, credentials or request contents.
                send(reply, JSONObject().put("requestId", id).put("error", "Server operation failed"))
            }
        }
    }

    private fun connectEvents(grant: JSONObject, reply: JavaScriptReplyProxy, generation: Int) {
        if (closed || generation != socketGeneration) return
        socket = http.newWebSocket(request(grant, "/api/v1/events").build(), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                main.post {
                    if (generation != socketGeneration || closed) return@post
                    delay = 1000
                    send(reply, JSONObject().put("event", JSONObject().put("topic", "resync")))
                }
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                main.post {
                    if (generation == socketGeneration && !closed) {
                        try { send(reply, JSONObject().put("event", JSONObject(text))) } catch (_: Exception) { }
                    }
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                val unauthorized = response?.code in setOf(401, 403)
                response?.close()
                retry(grant, reply, generation, unauthorized)
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                retry(grant, reply, generation, false)
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                webSocket.close(code, null)
            }
        })
    }

    private fun retry(grant: JSONObject, reply: JavaScriptReplyProxy, generation: Int, unauthorized: Boolean) {
        main.post {
            if (closed || generation != socketGeneration) return@post
            send(reply, JSONObject().put("event", JSONObject().put("topic", if (unauthorized) "unauthorized" else "offline")))
            if (!unauthorized) {
                reconnect?.let { main.removeCallbacks(it) }
                reconnect = Runnable { connectEvents(grant, reply, generation) }.also { main.postDelayed(it, delay) }
                delay = (delay * 2).coerceAtMost(30_000)
            }
        }
    }

    fun disconnect() {
        socketGeneration++
        reconnect?.let { main.removeCallbacks(it) }
        reconnect = null
        socket?.cancel()
        socket = null
    }

    fun authorizedMedia(id: String, url: String, userAgent: String): Boolean {
        val lease = leases[id] ?: return false
        val target = url.toHttpUrlOrNull() ?: return false
        return (target.isHttps || lease.grant.optBoolean("allowHttpMedia")) && target.username.isEmpty() && target.password.isEmpty() &&
            lease.media.getString("url") == url && lease.media.getString("user_agent") == userAgent
    }

    // Queued behind any in-flight creation so a lost renderer cannot strand a lease.
    fun releaseAll() {
        if (executor.isShutdown) return
        executor.execute {
            for ((id, lease) in leases.entries) {
                try {
                    http.newCall(request(lease.grant, "/api/v1/playback/$id").delete().build()).execute().use { response ->
                        if (response.isSuccessful || response.code == 404) leases.remove(id, lease)
                    }
                } catch (_: Exception) {
                    // The server's inactivity timeout is the fallback.
                }
            }
        }
    }

    fun close() {
        closed = true
        disconnect()
        releaseAll()
        executor.shutdown()
    }
}
