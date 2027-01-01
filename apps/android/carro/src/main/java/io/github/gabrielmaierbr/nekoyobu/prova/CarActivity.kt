package io.github.gabrielmaierbr.nekoyobu.prova

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.media.browse.MediaBrowser
import android.media.browse.MediaBrowser.MediaItem
import android.media.session.MediaController
import android.media.session.PlaybackState
import android.os.Bundle
import android.util.Log

/** Escreve no registro o que o carro mostraria. `toca` é o título a tocar, e `faz` o botão da chamada. */
class CarActivity : Activity() {
    private val ids = mutableMapOf<String, String>()
    private lateinit var browser: MediaBrowser
    private var controller: MediaController? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = "io.github.gabrielmaierbr.nekoyobu"
        browser = MediaBrowser(this, ComponentName(app, "$app.CarScreen"), joined, null)
        browser.connect()
    }

    override fun onDestroy() {
        browser.disconnect()
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        val taps = controller?.transportControls ?: return tell("sem ligação")
        intent.getStringExtra("toca")?.let { title ->
            ids[title]?.let { taps.playFromMediaId(it, null) } ?: tell("não está na lista: $title")
        }
        intent.getStringExtra("faz")?.let { taps.sendCustomAction(it, null) }
    }

    private fun tell(words: String) {
        Log.i("carro", words)
    }

    private val joined = object : MediaBrowser.ConnectionCallback() {
        override fun onConnected() {
            tell("ligado")
            controller = MediaController(this@CarActivity, browser.sessionToken).also { it.registerCallback(watch) }
            browser.subscribe(browser.root, list)
        }

        override fun onConnectionFailed() = tell("recusado")
    }

    private val list = object : MediaBrowser.SubscriptionCallback() {
        override fun onChildrenLoaded(parentId: String, children: List<MediaItem>) {
            tell("lista $parentId: ${children.size}")
            for (one in children) {
                val title = one.description.title.toString()
                tell("item $parentId: $title | ${one.description.subtitle}")
                if (one.isBrowsable) browser.subscribe(one.mediaId!!, this) else ids[title] = one.mediaId!!
            }
        }
    }

    private val watch = object : MediaController.Callback() {
        override fun onPlaybackStateChanged(state: PlaybackState?) =
            tell("estado ${state?.state} ${state?.errorMessage ?: ""} ${state?.customActions?.map { it.action }}")
    }
}
