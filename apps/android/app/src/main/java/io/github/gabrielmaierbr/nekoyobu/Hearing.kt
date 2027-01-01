package io.github.gabrielmaierbr.nekoyobu

import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import androidx.annotation.RequiresApi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Por onde se ouve a chamada. */
sealed interface Out {
    data object Speaker : Out

    /** O alto-falante de cima, com o celular no ouvido. */
    data object Ear : Out

    /** Fone, relógio, carro. `name` é vazio nos de fio, que não dizem o deles. */
    data class Other(val type: Int, val name: String) : Out
}

object Hearing {
    /** O que a pessoa escolheu, ou o que o app escolheu por ela ao entrar. */
    var out by mutableStateOf<Out>(Out.Speaker)
        private set

    /** O que está ligado ao celular e também serve. */
    var others by mutableStateOf<List<Out.Other>>(emptyList())
        private set

    /** Escolhido antes de entrar, para a próxima chamada. */
    var wanted by mutableStateOf<Out?>(null)

    private const val INSIST = 5_000L
    private var chosenAt = 0L

    private val WIRELESS = listOf(AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLE_HEADSET)
    private val WIRED = listOf(
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_USB_HEADSET,
    )

    /** O que o telefone do Android oferece, no carro. */
    fun offer(all: List<Out>) {
        others = all.filterIsInstance<Out.Other>()
    }

    /** Por onde ele leva a chamada agora. */
    fun told(new: Out) {
        out = new
    }

    fun begin(sound: AudioManager) {
        sound.mode = AudioManager.MODE_IN_COMMUNICATION
        others = found(sound)
        choose(sound, usual(sound))
        wanted = null
    }

    /** Por onde a chamada vai sair: o que a pessoa escolheu, o fone, se houver, ou o alto-falante. */
    private fun usual(sound: AudioManager) =
        wanted?.takeIf { it !is Out.Other || it in others } ?: others.find { isHeadset(sound, it) } ?: Out.Speaker

    /** Antes de entrar: o que está ligado, e por onde sairia. */
    fun look(sound: AudioManager) {
        others = found(sound)
        out = usual(sound)
    }

    /**
     * O fone pode entrar ou sair no meio da chamada, e o Android esquece de quem ela é quando o som para por
     * alguns segundos. Aqui as duas coisas voltam ao lugar.
     */
    fun follow(sound: AudioManager) {
        val before = others
        others = found(sound)
        // Quem põe o fone quer ouvir por ele. Quem o tira não quer a conversa em voz alta.
        val new = others.find { it !in before && isHeadset(sound, it) }
        val isGone = out is Out.Other && out !in others
        val isForgotten = sound.mode == AudioManager.MODE_NORMAL
        if (isForgotten) sound.mode = AudioManager.MODE_IN_COMMUNICATION
        when {
            new != null -> choose(sound, new)
            isGone -> choose(sound, Out.Ear)
            isForgotten || isAstray(sound) -> choose(sound, out)
        }
    }

    fun end(sound: AudioManager) {
        letGo(sound)
        sound.mode = AudioManager.MODE_NORMAL
    }

    /** A chamada continua, e outro cuida do som dela. */
    @Suppress("DEPRECATION")
    fun letGo(sound: AudioManager) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            sound.clearCommunicationDevice()
        } else {
            if (isWireless(out)) sound.stopBluetoothSco()
            sound.isSpeakerphoneOn = false
        }
    }

    @Suppress("DEPRECATION")
    fun choose(sound: AudioManager, new: Out) {
        // No carro, quem troca é o telefone do Android, e ele conta quando trocou.
        if (Line.isOn) return Line.choose(new)
        val old = out
        out = new
        chosenAt = SystemClock.elapsedRealtime()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val device = device(sound, new)
            if (device != null) sound.setCommunicationDevice(device) else sound.clearCommunicationDevice()
            return
        }
        sound.isSpeakerphoneOn = new == Out.Speaker
        if (isWireless(new)) sound.startBluetoothSco() else if (isWireless(old)) sound.stopBluetoothSco()
    }

    private fun isWireless(out: Out) = out is Out.Other && out.type in WIRELESS

    private fun name(device: AudioDeviceInfo) =
        if (device.type in WIRELESS) device.productName?.toString().orEmpty() else ""

    private fun found(sound: AudioManager): List<Out.Other> {
        val all = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            sound.availableCommunicationDevices
        } else {
            sound.getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList()
        }
        return all.filter { it.type in WIRELESS || it.type in WIRED }
            .map { Out.Other(it.type, name(it)) }.distinct()
    }

    /**
     * Um relógio também se apresenta como fone, só para ligações. Fone de verdade toca música: aparece uma
     * segunda vez, com o mesmo nome. Os outros só entram se a pessoa os escolher.
     */
    private fun isHeadset(sound: AudioManager, other: Out.Other) =
        other.type != AudioDeviceInfo.TYPE_BLUETOOTH_SCO ||
            sound.getDevices(AudioManager.GET_DEVICES_OUTPUTS).any {
                it.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP && it.productName?.toString() == other.name
            }

    /** O de ouvido é pedido pelo nome: sem isso, o Android pode mandar o som para o relógio. */
    @RequiresApi(Build.VERSION_CODES.S)
    private fun device(sound: AudioManager, out: Out) = sound.availableCommunicationDevices.find {
        when (out) {
            Out.Speaker -> it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER
            Out.Ear -> it.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE
            is Out.Other -> it.type == out.type && name(it) == out.name
        }
    }

    /** Sai por outro lugar. Trocar interrompe o som um instante, e por isso não se insiste sem parar. */
    private fun isAstray(sound: AudioManager): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return false
        if (SystemClock.elapsedRealtime() - chosenAt < INSIST) return false
        val wanted = device(sound, out) ?: return false
        return sound.communicationDevice?.type != wanted.type
    }
}
