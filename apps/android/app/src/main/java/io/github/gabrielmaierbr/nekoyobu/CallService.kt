package io.github.gabrielmaierbr.nekoyobu

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import kotlin.concurrent.thread

/**
 * Segura a chamada enquanto ela dura. O Android só deixa o microfone aberto com a tela apagada para quem
 * mostra um aviso fixo, e é daqui que ele sai.
 */
class CallService : Service() {
    private lateinit var awake: PowerManager.WakeLock
    private lateinit var focus: AudioFocusRequest

    /** Apaga a tela com o celular no ouvido, como em uma ligação. Nem todo aparelho sabe fazer isso. */
    private var ear: PowerManager.WakeLock? = null
    private var since = 0L
    private val sound by lazy { getSystemService(AudioManager::class.java) }

    @Volatile
    private var isOn = false

    /** O som da chamada está comigo, e não com o telefone do Android. */
    private var hasSound = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            MUTE -> show(Native.mute(!Native.look().muted))
            LEAVE -> thread { Native.leave() }
            else -> begin()
        }
        return START_NOT_STICKY
    }

    private fun begin() {
        if (isOn) return
        isOn = true
        since = System.currentTimeMillis()
        val channel = NotificationChannel(
            CHANNEL, getString(R.string.call_channel), NotificationManager.IMPORTANCE_LOW,
        )
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val start = Native.look()
        // Antes de tudo: com um carro, a chamada é do telefone do Android.
        if (!start.isHome) Line.enter(this, name(start))
        front(notice(start))
        val power = getSystemService(PowerManager::class.java)
        awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nekoyobu:chamada")
        // O prazo é só para o caso de algo aqui falhar: a chamada o renova.
        awake.setReferenceCounted(false)
        if (power.isWakeLockLevelSupported(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK)) {
            ear = power.newWakeLock(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK, "nekoyobu:ouvido")
                .apply { setReferenceCounted(false) }
        }
        val voice = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
            .build()
        focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(voice)
            .build()
        sound.requestAudioFocus(focus)
        followSound()
        thread(name = "chamada") {
            var last: Shown? = null
            while (isOn) {
                val now = Native.look()
                if (now.isHome) break
                awake.acquire(AWAKE)
                Line.enter(this, name(now))
                followSound()
                // Quem fala muda o tempo todo, e o aviso não mostra isso.
                val plain = now.copy(people = now.people.map { it.copy(speaking = false, delay = 0) })
                if (plain != last) show(now)
                last = plain
                Thread.sleep(700)
            }
            stopSelf()
        }
    }

    override fun onDestroy() {
        if (isOn) {
            isOn = false
            if (awake.isHeld) awake.release()
            letGoOfEar()
            Line.leave()
            if (hasSound) Hearing.end(sound)
            sound.abandonAudioFocusRequest(focus)
        }
        super.onDestroy()
    }

    private fun name(shown: Shown) = shown.calling?.name ?: shown.room

    /** Atendida pelo carro com o app fechado, o Android pode não dar o microfone a este aviso: dá ao telefone dele. */
    private fun front(notice: Notification) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return startForeground(ID, notice)
        val voice = ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
        val phone = ServiceInfo.FOREGROUND_SERVICE_TYPE_PHONE_CALL
        if (!Line.isOn) return startForeground(ID, notice, voice)
        try {
            startForeground(ID, notice, voice or phone)
        } catch (trouble: SecurityException) {
            Log.w("nekoyobu", "só como telefonema", trouble)
            startForeground(ID, notice, phone)
        }
    }

    @Synchronized
    private fun followSound() {
        when {
            Line.isOn -> if (hasSound) {
                Hearing.letGo(sound)
                hasSound = false
            }
            hasSound -> Hearing.follow(sound)
            else -> {
                Hearing.begin(sound)
                hasSound = true
            }
        }
        if (Hearing.out == Out.Ear) ear?.acquire(AWAKE) else letGoOfEar()
    }

    /** A tela só volta a acender quando o celular sai do ouvido. */
    private fun letGoOfEar() {
        ear?.let { if (it.isHeld) it.release(PowerManager.RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY) }
    }

    private fun show(shown: Shown) {
        if (isOn && !shown.isHome) {
            getSystemService(NotificationManager::class.java).notify(ID, notice(shown))
        }
    }

    private fun notice(shown: Shown): Notification {
        val open = PendingIntent.getActivity(
            this, 0,
            Intent(this, MainActivity::class.java).setData(Uri.fromParts("nekoyobu", "na-chamada", null))
                .putExtra(HERE, true),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        fun go(action: String) = PendingIntent.getService(
            this, 0, Intent(this, CallService::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE,
        )
        fun act(action: String, label: Int) = Notification.Action.Builder(null, getString(label), go(action)).build()
        val room = shown.room.ifEmpty { getString(R.string.entering) }
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.notice)
            .setContentTitle(room)
            .setContentText(
                if (shown.calling != null) getString(R.string.calling) else getString(R.string.in_call, shown.people.size),
            )
            .setContentIntent(open)
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            // Há quanto tempo estou nela.
            .setWhen(since)
            .setShowWhen(true)
            .setUsesChronometer(true)
            .addAction(act(MUTE, if (shown.muted) R.string.unmute else R.string.mute))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Como a de um telefonema: no alto da lista, na hora, e um deslize não a tira de lá.
            val who = Person.Builder().setName(room).setImportant(true).build()
            builder.setStyle(Notification.CallStyle.forOngoingCall(who, go(LEAVE)))
                .setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        } else {
            builder.addAction(act(LEAVE, R.string.leave))
        }
        return builder.build()
    }

    companion object {
        /** O aviso da chamada foi tocado. */
        const val HERE = "na-chamada"
        private const val CHANNEL = "chamada"
        private const val ID = 1
        private const val MUTE = "silenciar"
        private const val LEAVE = "sair"
        private const val AWAKE = 60_000L

        fun start(context: Context) {
            context.startForegroundService(Intent(context, CallService::class.java))
        }
    }
}
