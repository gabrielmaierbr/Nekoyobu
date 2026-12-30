package io.github.gabrielmaierbr.nekoyobu

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import androidx.annotation.RequiresApi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlin.concurrent.thread

/**
 * Segura a chamada enquanto ela dura. O Android só deixa o microfone aberto com a tela apagada para quem
 * mostra um aviso fixo, e é daqui que ele sai.
 */
class CallService : Service() {
    private lateinit var awake: PowerManager.WakeLock
    private lateinit var focus: AudioFocusRequest

    private var ear: Ear? = null
    private var hadHeadset = false
    private val sound by lazy { getSystemService(AudioManager::class.java) }

    @Volatile
    private var isOn = false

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
        val channel = NotificationChannel(
            CHANNEL, getString(R.string.call_channel), NotificationManager.IMPORTANCE_LOW,
        )
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        val notice = notice(Native.look())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            startForeground(ID, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(ID, notice)
        }
        val power = getSystemService(PowerManager::class.java)
        awake = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nekoyobu:chamada")
        // O prazo é só para o caso de algo aqui falhar: a chamada o renova.
        awake.setReferenceCounted(false)
        ear = Ear(this)
        val voice = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
            .build()
        focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(voice)
            .build()
        sound.requestAudioFocus(focus)
        sound.mode = AudioManager.MODE_IN_COMMUNICATION
        hadHeadset = hasHeadset(sound)
        loud(this, !hadHeadset)
        thread(name = "chamada") {
            var last: Shown? = null
            while (isOn) {
                val now = Native.look()
                if (now.isHome) break
                awake.acquire(AWAKE)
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
            ear?.letGo()
            quiet(sound)
            sound.mode = AudioManager.MODE_NORMAL
            sound.abandonAudioFocusRequest(focus)
        }
        super.onDestroy()
    }

    /**
     * O fone pode entrar ou sair no meio da chamada, e o Android esquece de quem ela é quando o som para por
     * alguns segundos. Aqui as duas coisas voltam ao lugar.
     */
    private fun followSound() {
        val hasHeadset = hasHeadset(sound)
        // Quem põe o fone quer ouvir por ele.
        if (hasHeadset && !hadHeadset) isLoud = false
        val isForgotten = sound.mode == AudioManager.MODE_NORMAL
        if (isForgotten) sound.mode = AudioManager.MODE_IN_COMMUNICATION
        if (isForgotten || hasHeadset != hadHeadset || isAstray(sound)) loud(this, isLoud)
        hadHeadset = hasHeadset
        // Quem decide é a escolha no botão: o que o aparelho diz sobre a saída nem sempre é verdade.
        if (!isLoud && !isHeadsetOn(sound, hasHeadset)) ear?.hold(AWAKE) else ear?.letGo()
        trace(hasHeadset)
    }

    private var traced = ""

    /** Só no app de teste: por onde o Android diz que o som sai, quando isso muda. */
    private fun trace(hasHeadset: Boolean) {
        if (!BuildConfig.TRIAL) return
        val out = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            "${sound.communicationDevice?.type} de ${sound.availableCommunicationDevices.map { it.type }}"
        } else {
            "?"
        }
        val now = "botão $isLoud, fone $hasHeadset, saída $out, modo ${sound.mode}"
        if (now != traced) Ear.note(now)
        traced = now
    }

    private fun show(shown: Shown) {
        if (isOn && !shown.isHome) {
            getSystemService(NotificationManager::class.java).notify(ID, notice(shown))
        }
    }

    private fun notice(shown: Shown): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        fun act(action: String, label: Int) = Notification.Action.Builder(
            null,
            getString(label),
            PendingIntent.getService(
                this, 0, Intent(this, CallService::class.java).setAction(action),
                PendingIntent.FLAG_IMMUTABLE,
            ),
        ).build()
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.notice)
            .setContentTitle(shown.room.ifEmpty { getString(R.string.entering) })
            .setContentText(getString(R.string.in_call, shown.people.size))
            .setContentIntent(open)
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .addAction(act(MUTE, if (shown.muted) R.string.unmute else R.string.mute))
            .addAction(act(LEAVE, R.string.leave))
            .build()
    }

    companion object {
        private const val CHANNEL = "chamada"
        private const val ID = 1
        private const val MUTE = "silenciar"
        private const val LEAVE = "sair"
        private const val AWAKE = 60_000L
        private const val INSIST = 5_000L

        fun start(context: Context) {
            context.startForegroundService(Intent(context, CallService::class.java))
        }

        /** O som sai pelo alto-falante. */
        var isLoud by mutableStateOf(true)
            private set

        private val HEADSETS = listOf(
            AudioDeviceInfo.TYPE_WIRED_HEADSET,
            AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
            AudioDeviceInfo.TYPE_USB_HEADSET,
            AudioDeviceInfo.TYPE_BLE_HEADSET,
            AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        )

        private fun hasHeadset(sound: AudioManager) =
            sound.getDevices(AudioManager.GET_DEVICES_OUTPUTS).any { it.type in HEADSETS }

        /** Um relógio também se apresenta como fone. O que vale é o som sair por ele. */
        private fun isHeadsetOn(sound: AudioManager, hasHeadset: Boolean) =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                sound.communicationDevice?.type in HEADSETS
            } else {
                hasHeadset
            }

        private var chosenAt = 0L

        /** Por onde deve sair, do que existe agora. O de ouvido é pedido pelo nome: sem isso, varia. */
        @RequiresApi(Build.VERSION_CODES.S)
        private fun wanted(sound: AudioManager): AudioDeviceInfo? {
            val all = sound.availableCommunicationDevices
            fun one(type: Int) = all.find { it.type == type }
            if (isLoud) return one(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER)
            return all.find { it.type in HEADSETS } ?: one(AudioDeviceInfo.TYPE_BUILTIN_EARPIECE)
        }

        /** Sai por outro lugar. Trocar interrompe o som um instante, e por isso não se insiste sem parar. */
        private fun isAstray(sound: AudioManager): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return false
            if (SystemClock.elapsedRealtime() - chosenAt < INSIST) return false
            val wanted = wanted(sound) ?: return false
            return sound.communicationDevice?.type != wanted.type
        }

        @Suppress("DEPRECATION")
        private fun quiet(sound: AudioManager) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                sound.clearCommunicationDevice()
            } else {
                sound.isSpeakerphoneOn = false
            }
        }

        /** Alto-falante, ou o fone; sem fone, o de ouvido. */
        @Suppress("DEPRECATION")
        fun loud(context: Context, on: Boolean) {
            val sound = context.getSystemService(AudioManager::class.java)
            isLoud = on
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
                sound.isSpeakerphoneOn = on
                return
            }
            chosenAt = SystemClock.elapsedRealtime()
            val out = wanted(sound)
            if (out != null) sound.setCommunicationDevice(out) else sound.clearCommunicationDevice()
        }
    }
}
