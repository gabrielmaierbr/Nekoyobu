package io.github.gabrielmaierbr.nekoyobu

import android.Manifest
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.media.MediaDescription
import android.media.MediaMetadata
import android.media.browse.MediaBrowser.MediaItem
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.service.media.MediaBrowserService
import android.util.Log
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit

/**
 * O Nekoyobu na lista de apps do carro: as salas de voz dos servidores e os amigos online. Um toque entra, e a chamada
 * segue pelo telefone do Android (`Line`).
 *
 * Para o Android Auto, é um app de som: é o tipo que ele mostra também quando o app não veio da loja, com a opção
 * "Fontes desconhecidas" dele ligada. Só ele é atendido: a lista diz com quem a pessoa fala.
 */
class CarScreen : MediaBrowserService() {
    /** Um por vez, e fora da tela: o Rust pode demorar. */
    private val work = Executors.newSingleThreadScheduledExecutor()
    private lateinit var session: MediaSession
    private var isOn = false
    private var last = emptyMap<String, List<Entry>>()
    private var told: Any? = null

    /** Por que o último toque não deu certo, e até quando mostrar. */
    private var wrong: Pair<String, Long>? = null

    /** Uma linha da lista. `id` não diz de quem é: ele passa pelo app do carro. */
    private data class Entry(val id: String, val title: String, val about: String, val picture: String?, val group: String?)

    override fun onCreate() {
        super.onCreate()
        session = MediaSession(this, "nekoyobu")
        session.setCallback(object : MediaSession.Callback() {
            override fun onPlayFromMediaId(mediaId: String, extras: Bundle?) = later { play(mediaId) }

            override fun onCustomAction(action: String, extras: Bundle?) = later {
                when (action) {
                    MUTE -> Native.mute(!Native.look().muted)
                    LEAVE -> Native.leave()
                }
            }
        })
        session.setPlaybackState(PlaybackState.Builder().setActions(ACTIONS).setState(PlaybackState.STATE_NONE, 0, 0f).build())
        sessionToken = session.sessionToken
    }

    override fun onDestroy() {
        work.shutdown()
        session.release()
        super.onDestroy()
    }

    private fun later(what: () -> Unit) {
        try {
            work.execute {
                // Um tropeço aqui não pode derrubar a chamada.
                runCatching {
                    what()
                    follow()
                }.onFailure { Log.w("nekoyobu", "a tela do carro", it) }
            }
        } catch (_: RejectedExecutionException) {
            // O carro já se desligou.
        }
    }

    override fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: Bundle?): BrowserRoot? {
        if (!isCar(clientPackageName, clientUid)) return null
        begin()
        val looks = Bundle().apply {
            putBoolean("android.media.browse.CONTENT_STYLE_SUPPORTED", true)
            putInt("android.media.browse.CONTENT_STYLE_BROWSABLE_HINT", AS_LIST)
            putInt("android.media.browse.CONTENT_STYLE_PLAYABLE_HINT", AS_LIST)
        }
        return BrowserRoot(ROOT, looks)
    }

    /** O Android Auto de verdade: veio com o celular, ou da loja. */
    private fun isCar(name: String, uid: Int): Boolean {
        if (packageManager.getPackagesForUid(uid)?.contains(name) != true) return false
        if (name == "$packageName.prova") return Car.isPretended(this)
        if (name != AUTO) return false
        return runCatching {
            val isBuiltIn = packageManager.getApplicationInfo(name, 0).flags and ApplicationInfo.FLAG_SYSTEM != 0
            @Suppress("DEPRECATION")
            isBuiltIn || packageManager.getInstallerPackageName(name) == "com.android.vending"
        }.getOrDefault(false)
    }

    private fun begin() {
        if (isOn) return
        isOn = true
        later {
            // O carro pode ser o primeiro a abrir o app.
            Native.open(this)
            runCatching { WatchService.start(this) }
        }
        work.scheduleWithFixedDelay({ runCatching(::follow) }, EACH, EACH, TimeUnit.MILLISECONDS)
    }

    override fun onLoadChildren(parentId: String, result: Result<List<MediaItem>>) {
        if (parentId == ROOT) {
            return result.sendResult(
                listOf(tab(ROOMS, R.string.voice, R.drawable.car_rooms), tab(FRIENDS, R.string.friends, R.drawable.car_friends)),
            )
        }
        result.detach()
        try {
            work.execute {
                val all = runCatching { entries(Native.look())[parentId].orEmpty().map(::item) }
                result.sendResult(all.getOrDefault(emptyList()))
            }
        } catch (_: RejectedExecutionException) {
            result.sendResult(emptyList())
        }
    }

    private fun tab(id: String, label: Int, icon: Int) = MediaItem(
        MediaDescription.Builder().setMediaId(id).setTitle(getString(label))
            .setIconUri(Uri.parse("android.resource://$packageName/$icon")).build(),
        MediaItem.FLAG_BROWSABLE,
    )

    private fun item(entry: Entry): MediaItem {
        val about = MediaDescription.Builder().setMediaId(entry.id).setTitle(entry.title).setSubtitle(entry.about)
        entry.picture?.let { Pictures.read(this, it) }?.let { about.setIconBitmap(small(it)) }
        entry.group?.let {
            about.setExtras(Bundle().apply { putString("android.media.browse.CONTENT_STYLE_GROUP_TITLE_HINT", it) })
        }
        return MediaItem(about.build(), MediaItem.FLAG_PLAYABLE)
    }

    private fun small(whole: Bitmap): Bitmap {
        val side = minOf(whole.width, whole.height)
        val middle = Bitmap.createBitmap(whole, (whole.width - side) / 2, (whole.height - side) / 2, side, side)
        return Bitmap.createScaledBitmap(middle, SIDE, SIDE, true)
    }

    private fun Room.isReady() = !isText && !isLocked && !asksAge

    private fun entries(now: Shown): Map<String, List<Entry>> {
        if (now.me == null) return emptyMap()
        val rooms = now.hubs.filter { it.isOpen && it.order == null }.flatMap { hub ->
            hub.groups.flatMap { it.rooms }.filter { it.isReady() }.map { room ->
                val who = room.people.joinToString(", ") { it.name }
                Entry(id(hub, room), room.name, who, hub.image, hub.name.ifEmpty { "Nekoyobu" })
            }
        }
        val friends = now.friends.filter { it.bond == "friends" && it.mood != null }
            .map { Entry(id(it), it.name, getString(R.string.friend_here), it.face, null) }
        return mapOf(ROOMS to rooms, FRIENDS to friends)
    }

    private fun id(hub: Hub, room: Room) = "sala/${Integer.toHexString(hub.id.hashCode())}/${room.id}"

    private fun id(friend: Friend) = "amigo/${Integer.toHexString(friend.code.hashCode())}"

    private fun play(wanted: String) {
        wrong = null
        val now = Native.look()
        val me = now.me ?: return fail(R.string.car_phone)
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            return fail(R.string.car_phone)
        }
        // O aviso sobre a ligação direta se lê no celular, com calma.
        val isWarned = getSharedPreferences("telas", Context.MODE_PRIVATE).getBoolean("avisou", false)
        val friend = now.friends.find { id(it) == wanted }
        // Um canal de texto pode ter o mesmo número de um de voz.
        fun Hub.room() = groups.flatMap { it.rooms }.find { !it.isText && id(this, it) == wanted }
        val hub = now.hubs.find { it.room() != null }
        val room = hub?.room()
        val isIn = !now.isHome
        val started = when {
            friend != null -> {
                if (!isWarned || friend.needsTrust) return fail(R.string.car_phone)
                Native.ring(friend.code, getString(R.string.together, me.name, friend.name))
            }
            hub != null && room != null -> {
                if (room.isHere) return
                if (!room.isReady() || hub.isDirect && !isWarned) return fail(R.string.car_phone)
                Native.sit(now.hubs.indexOf(hub), room.id, muted = false, deafened = false)
            }
            else -> return
        }
        if (started.isHome) return fail(R.string.car_failed)
        // Com a chamada já no telefone do Android, ele deixa o app usar o microfone mesmo fora da tela.
        if (isIn) Line.leave()
        Line.enter(this, friend?.name ?: room?.name.orEmpty())
        val until = SystemClock.elapsedRealtime() + SETTLES
        while (!Line.isHeld && Line.isOn && SystemClock.elapsedRealtime() < until) Thread.sleep(50)
        try {
            CallService.start(this)
        } catch (trouble: IllegalStateException) {
            Log.w("nekoyobu", "o Android não deixou começar do carro", trouble)
            Native.leave()
            Line.leave()
            fail(R.string.car_phone)
        }
    }

    private fun fail(words: Int) {
        wrong = getString(words) to SystemClock.elapsedRealtime() + SHOWS
    }

    /** O que mudou desde a última vez, na lista e na chamada. */
    private fun follow() {
        val now = Native.look()
        val all = entries(now)
        for (place in listOf(ROOMS, FRIENDS)) if (all[place] != last[place]) notifyChildrenChanged(place)
        last = all
        wrong = wrong?.takeIf { it.second > SystemClock.elapsedRealtime() && now.isHome }
        val name = now.calling?.name ?: now.room
        val who = if (now.calling != null) getString(R.string.calling) else now.people.joinToString(", ") { it.name }
        // Com a hora: o mesmo aviso, em outro toque, precisa aparecer de novo.
        val state = listOf(now.isHome, name, who, now.muted, wrong)
        if (state == told) return
        told = state
        session.setMetadata(
            if (now.isHome) null else {
                MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, name.ifEmpty { "Nekoyobu" })
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, who).build()
            },
        )
        session.isActive = !now.isHome
        session.setPlaybackState(state(now))
    }

    private fun state(now: Shown): PlaybackState {
        val state = PlaybackState.Builder().setActions(ACTIONS)
        val trouble = wrong
        when {
            !now.isHome -> {
                val mute = if (now.muted) R.string.unmute to R.drawable.car_mic_off else R.string.mute to R.drawable.car_mic
                state.setState(PlaybackState.STATE_PLAYING, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 1f)
                    .addCustomAction(MUTE, getString(mute.first), mute.second)
                    .addCustomAction(LEAVE, getString(R.string.leave), R.drawable.car_leave)
            }
            trouble != null -> state.setState(PlaybackState.STATE_ERROR, 0, 0f).setErrorMessage(trouble.first)
            else -> state.setState(PlaybackState.STATE_NONE, 0, 0f)
        }
        return state.build()
    }

    private companion object {
        const val AUTO = "com.google.android.projection.gearhead"
        const val ROOT = "nekoyobu"
        const val ROOMS = "salas"
        const val FRIENDS = "amigos"
        const val MUTE = "silenciar"
        const val LEAVE = "sair"
        const val AS_LIST = 1
        const val SIDE = 128
        const val EACH = 2_000L
        const val SETTLES = 3_000L
        const val SHOWS = 8_000L

        // Ligar o carro não pode entrar em uma sala sozinho: só um toque entra.
        const val ACTIONS = PlaybackState.ACTION_PLAY_FROM_MEDIA_ID
    }
}
