package org.stalker.tv

import android.annotation.SuppressLint
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.PlayerView
import androidx.webkit.WebViewAssetLoader
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import androidx.webkit.WebMessageCompat
import java.io.ByteArrayInputStream

private const val DOMAIN = WebViewAssetLoader.DEFAULT_DOMAIN
private const val ORIGIN = "https://$DOMAIN"
private const val PAGE = "$ORIGIN/assets/ui/index.html"

@UnstableApi
class TvActivity : ComponentActivity() {
    private lateinit var web: WebView
    private lateinit var player: TvPlayer
    private var handlingBack = false

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val root = FrameLayout(this).apply { setBackgroundColor(Color.rgb(15, 18, 24)) }
        setContentView(root)
        hideBars()

        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            setContentView(android.widget.TextView(this).apply {
                setText(R.string.webview_update_required)
                textSize = 24f
            })
            return
        }

        val video = layoutInflater.inflate(R.layout.video, root, false) as PlayerView
        video.visibility = View.INVISIBLE
        root.addView(video, FrameLayout.LayoutParams(1, 1))
        player = TvPlayer(this, video, root)
        val bundled = WebViewAssetLoader.AssetsPathHandler(this)
        val assetName = Regex("assets/[a-zA-Z0-9_.-]+\\.(js|css|ttf)")
        val assets = WebViewAssetLoader.Builder()
            .addPathHandler("/assets/ui/", WebViewAssetLoader.PathHandler { path ->
                if (path == "index.html" || assetName.matches(path)) bundled.handle("ui/$path") else null
            })
            .build()

        web = RemoteWebView(this).apply {
            setBackgroundColor(Color.TRANSPARENT)
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            settings.setSupportMultipleWindows(false)
            isFocusableInTouchMode = true
            // Size the reference 1440px canvas against the actual TV viewport.
            settings.useWideViewPort = true
            settings.loadWithOverviewMode = true
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
                    !request.isForMainFrame || request.url.buildUpon().fragment(null).build().toString() != PAGE

                override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse =
                    assets.shouldInterceptRequest(request.url) ?: WebResourceResponse(
                        "text/plain", "UTF-8", 403, "Forbidden", emptyMap(),
                        ByteArrayInputStream(ByteArray(0))
                    )

                override fun onPageStarted(view: WebView, url: String, favicon: android.graphics.Bitmap?) {
                    player.resetPage()
                }
            }
        }
        if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) WebViewCompat.addWebMessageListener(web, "stalkerTv", setOf(ORIGIN)) { _, message, source, mainFrame, reply ->
            if (mainFrame && source.host == DOMAIN && source.scheme == "https" && message.type == WebMessageCompat.TYPE_STRING) {
                player.receive(message.data, reply)
            }
        }
        root.addView(web, FrameLayout.LayoutParams(-1, -1))
        web.requestFocus()
        web.loadUrl(PAGE)
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = goBack()
        })
    }

    private fun goBack() {
        if (!::web.isInitialized) {
            finish()
            return
        }
        if (handlingBack) return
        handlingBack = true
        web.evaluateJavascript("window.stalkerBack ? window.stalkerBack() : false") { handled ->
            handlingBack = false
            if (handled != "true") finish()
        }
    }

    private fun hideBars() {
        if (Build.VERSION.SDK_INT >= 30) {
            window.insetsController?.apply {
                hide(WindowInsets.Type.systemBars())
                systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) hideBars()
    }

    override fun onResume() {
        super.onResume()
        if (::web.isInitialized) web.onResume()
        if (::player.isInitialized) player.foreground()
    }

    override fun onPause() {
        if (::player.isInitialized) player.background()
        if (::web.isInitialized) web.onPause()
        super.onPause()
    }

    override fun onDestroy() {
        if (::player.isInitialized) player.close()
        if (::web.isInitialized) {
            (web.parent as? FrameLayout)?.removeView(web)
            web.destroy()
        }
        super.onDestroy()
    }
}

private class RemoteWebView(context: android.content.Context) : WebView(context) {
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        // The focused WebView is the only owner of directional input and activation.
        val center = event.keyCode == KeyEvent.KEYCODE_DPAD_CENTER
        val enter = event.keyCode == KeyEvent.KEYCODE_ENTER || event.keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER
        if ((center || enter) && event.repeatCount > 0) return true
        if (!center) return super.dispatchKeyEvent(event)
        return super.dispatchKeyEvent(KeyEvent(
            event.downTime, event.eventTime, event.action, KeyEvent.KEYCODE_ENTER,
            event.repeatCount, event.metaState, event.deviceId, event.scanCode, event.flags, event.source
        ))
    }
}
