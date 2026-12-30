package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.view.Display
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.time.LocalTime
import java.time.temporal.ChronoUnit

/**
 * Apaga a tela com o celular no ouvido, como em uma ligação. Quem a desliga é o Android. Em aparelhos onde ele
 * não atende, o sensor é lido aqui, e a tela do app fica toda preta e sem responder ao toque.
 */
class Ear(private val context: Context) : SensorEventListener {
    private val power = context.getSystemService(PowerManager::class.java)
    private val sensors = context.getSystemService(SensorManager::class.java)
    private val sensor: Sensor? = sensors.getDefaultSensor(Sensor.TYPE_PROXIMITY)
    private val main = Handler(Looper.getMainLooper())
    private var isOn = false

    /** Nem todo aparelho sabe fazer isso. */
    private val lock = PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK
        .takeIf(power::isWakeLockLevelSupported)
        ?.let { power.newWakeLock(it, "nekoyobu:ouvido") }
        ?.apply { setReferenceCounted(false) }

    /** Chamar de tempos em tempos enquanto valer: o prazo é só para o caso de algo falhar. */
    fun hold(limit: Long) {
        lock?.acquire(limit)
        if (isOn) return
        isOn = true
        note("começa: trava ${lock != null}, sensor ${sensor?.name}, até ${sensor?.maximumRange}")
        sensor?.let { sensors.registerListener(this, it, SensorManager.SENSOR_DELAY_NORMAL, main) }
    }

    /** A tela só volta a acender quando o celular sai do ouvido. */
    fun letGo() {
        if (lock?.isHeld == true) lock.release(PowerManager.RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY)
        if (!isOn) return
        isOn = false
        sensors.unregisterListener(this)
        main.removeCallbacksAndMessages(null)
        isNear = false
        note("para")
    }

    override fun onSensorChanged(event: SensorEvent) {
        if (!isOn) return
        val distance = event.values[0]
        isNear = distance < minOf(event.sensor.maximumRange, CLOSE)
        note(if (isNear) "perto ($distance)" else "longe ($distance)")
        if (isNear) main.postDelayed({ note("tela ${if (isScreenOff()) "apagada" else "ACESA"}") }, SETTLED)
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    private fun isScreenOff() = context.getSystemService(DisplayManager::class.java)
        .getDisplay(Display.DEFAULT_DISPLAY).state != Display.STATE_ON

    companion object {
        /** Em centímetros. Muitos sensores só dizem perto ou longe. */
        private const val CLOSE = 5f
        private const val SETTLED = 1_000L

        /** O celular está no ouvido, e o som sai por ele. */
        var isNear by mutableStateOf(false)
            private set

        /** O que o sensor contou por último. Só aparece no app de teste. */
        val story = mutableStateListOf<String>()

        fun note(words: String) {
            if (!BuildConfig.TRIAL) return
            val line = "${LocalTime.now().truncatedTo(ChronoUnit.SECONDS)} $words"
            Handler(Looper.getMainLooper()).post {
                story.add(line)
                if (story.size > 9) story.removeAt(0)
            }
        }
    }
}
