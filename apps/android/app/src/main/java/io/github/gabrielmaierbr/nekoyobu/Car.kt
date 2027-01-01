package io.github.gabrielmaierbr.nekoyobu

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.telecom.DisconnectCause
import android.util.Log
import androidx.core.telecom.CallAttributesCompat
import androidx.core.telecom.CallControlScope
import androidx.core.telecom.CallEndpointCompat
import androidx.core.telecom.CallException
import androidx.core.telecom.CallsManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** O celular está ligado a um carro com o Android Auto. */
object Car {
    private const val PLACE = "content://androidx.car.app.connection"
    private const val STATE = "CarConnectionState"
    private const val AGAIN = 3_000L
    private var askedAt = 0L
    private var wasHere = false

    /** Quem responde é o próprio Android Auto. Sem ele, não há a quem perguntar. */
    @Synchronized
    fun isHere(context: Context): Boolean {
        val now = SystemClock.elapsedRealtime()
        if (askedAt != 0L && now - askedAt < AGAIN) return wasHere
        askedAt = now
        wasHere = isPretended(context) || runCatching {
            context.contentResolver.query(Uri.parse(PLACE), arrayOf(STATE), null, null, null)?.use {
                it.moveToFirst() && it.getInt(it.getColumnIndexOrThrow(STATE)) != 0
            }
        }.getOrNull() == true
        return wasHere
    }

    /** Só no celular simulado das provas, que não tem carro. */
    fun isPretended(context: Context) = Build.SUPPORTED_ABIS.first() == "x86_64" &&
        runCatching { Settings.Global.getInt(context.contentResolver, "nekoyobu_carro", 0) == 1 }.getOrDefault(false)
}

/**
 * A chamada entregue ao telefone do Android: é assim que o carro a mostra, com os botões de atender, recusar e
 * desligar. Só com um carro ligado: fora dele, quem cuida do som é o app (`Hearing`), e nada muda.
 *
 * Ela fica fora do histórico de ligações do celular.
 */
object Line {
    private class Call(val code: String?) {
        var control: CallControlScope? = null

        /** Já se fala nela, ou é minha. */
        var isTaken = code == null
        var isMuted = false
        var wasDeaf = false
    }

    private const val PAUSE = 60_000L
    private const val SETTLES = 2_500L
    private const val CREATED = 700L
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var manager: CallsManager? = null
    private var endpoints = emptyList<CallEndpointCompat>()

    @Volatile
    private var failedAt = 0L

    @Volatile
    private var now: Call? = null

    /** A chamada que já se resolveu, mas que o amigo ainda faz tocar por um instante. */
    @Volatile
    private var past: String? = null

    /** Quem escolhe por onde se ouve a chamada é o telefone do Android. */
    val isOn get() = now?.isTaken == true

    /** E ele já a tem. */
    val isHeld get() = now?.control != null

    /** Toca no carro. */
    val isRinging get() = now?.isTaken == false

    /** Um amigo me chama. */
    @Synchronized
    fun ring(context: Context, ring: Ring) {
        if (now == null && ring.code != past && isReady(context)) open(context.applicationContext, Call(ring.code), ring.name)
    }

    /** Parou de tocar: ele desistiu, recusei no celular ou atendi em outro dispositivo. Atendida aqui, continua. */
    fun quiet(code: String) {
        if (past == code) past = null
        val call = now?.takeIf { it.code == code && !it.isTaken } ?: return
        scope.launch {
            delay(SETTLES)
            if (!call.isTaken && Native.look().isHome) close(call, DisconnectCause.MISSED)
        }
    }

    /** Estou em uma chamada. Se o carro chegou depois dela, passa a mostrá-la. */
    @Synchronized
    fun enter(context: Context, name: String) {
        val call = now
        when {
            call == null -> if (isReady(context)) open(context.applicationContext, Call(null), name)
            !call.isTaken -> {
                // Atendida pelo celular.
                call.isTaken = true
                call.control?.let { it.launch { it.answer(CallAttributesCompat.CALL_TYPE_AUDIO_CALL) } }
            }
        }
    }

    /** Saí dela. */
    fun leave() {
        now?.let { close(it, DisconnectCause.LOCAL) }
    }

    /** A pessoa escolheu, no celular, por onde ouvir. */
    fun choose(out: Out) {
        val control = now?.control ?: return
        val to = endpoints.find { read(it) == out } ?: return
        control.launch { control.requestEndpointChange(to) }
    }

    private fun isReady(context: Context) =
        (failedAt == 0L || SystemClock.elapsedRealtime() - failedAt > PAUSE) && Car.isHere(context)

    private fun close(call: Call, cause: Int) {
        val control = call.control
        if (now === call) now = null
        control?.launch { control.disconnect(DisconnectCause(cause)) }
    }

    private fun open(app: Context, call: Call, name: String) {
        now = call
        val isMine = call.code == null
        val about = CallAttributesCompat(
            displayName = name.ifEmpty { app.getString(R.string.in_a_call) },
            address = Uri.fromParts("nekoyobu", call.code ?: "sala", null),
            direction = if (isMine) CallAttributesCompat.DIRECTION_OUTGOING else CallAttributesCompat.DIRECTION_INCOMING,
            callType = CallAttributesCompat.CALL_TYPE_AUDIO_CALL,
            callCapabilities = CallAttributesCompat.SUPPORTS_SET_INACTIVE,
            isLogExcluded = true,
        )
        scope.launch {
            try {
                val manager = manager ?: CallsManager(app).also {
                    it.registerAppWithTelecom(CallsManager.CAPABILITY_BASELINE)
                    manager = it
                }
                manager.addCall(
                    about,
                    onAnswer = { take(app, call) },
                    onDisconnect = { drop(call) },
                    onSetActive = { rest(call, false) },
                    // Atendi um telefonema: esta espera, sem eu falar nem ouvir.
                    onSetInactive = { rest(call, true) },
                ) { begin(call) }
            } catch (trouble: CallException) {
                fail(trouble)
            } catch (trouble: SecurityException) {
                fail(trouble)
            } catch (trouble: RuntimeException) {
                // Cada fabricante muda um pouco o telefone do Android. Sem ele, a chamada segue como fora do carro.
                fail(trouble)
            } finally {
                past = call.code
                if (now === call) now = null
            }
        }
    }

    private fun fail(trouble: Exception) {
        failedAt = SystemClock.elapsedRealtime()
        Log.w("nekoyobu", "a chamada não foi ao telefone do Android", trouble)
    }

    private fun CallControlScope.begin(call: Call) {
        call.control = this
        // Acabou enquanto o Android a preparava.
        if (now !== call) {
            launch { disconnect(DisconnectCause(DisconnectCause.LOCAL)) }
            return
        }
        when {
            call.code == null -> launch {
                // O Android ainda acaba de criá-la: cedo demais, ele a deixaria como se estivesse chamando.
                delay(CREATED)
                if (now === call) setActive()
            }
            call.isTaken -> launch { answer(CallAttributesCompat.CALL_TYPE_AUDIO_CALL) }
        }
        launch {
            isMuted.collect {
                // Só o que mudou pelo carro: ao começar, vale o que já estava no app.
                if (it != call.isMuted) Native.mute(it)
                call.isMuted = it
            }
        }
        launch {
            availableEndpoints.collect { all ->
                endpoints = all
                Hearing.offer(all.mapNotNull(::read))
                Hearing.wanted?.let { if (call.isTaken) choose(it) }
            }
        }
        launch { currentCallEndpoint.collect { read(it)?.let(Hearing::told) } }
    }

    /** Atendida no carro, ou pelo fone. O Android espera até cinco segundos. */
    private fun take(app: Context, call: Call) {
        val code = call.code ?: return
        // Sem o microfone, ninguém me ouviria, e só dá para o pedir no celular.
        check(app.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
        call.isTaken = true
        Native.pickUp(code, true)
        CallService.start(app)
    }

    /** Recusada ou desligada no carro. */
    private fun drop(call: Call) {
        val wasTaken = call.isTaken
        past = call.code
        if (now === call) now = null
        // A despedida pode levar mais que os cinco segundos do Android.
        scope.launch {
            val code = call.code
            if (wasTaken) Native.leave() else if (code != null) Native.pickUp(code, false)
        }
    }

    private fun rest(call: Call, on: Boolean) {
        if (on) call.wasDeaf = Native.look().deafened
        if (!call.wasDeaf) Native.deafen(on)
    }

    private fun read(one: CallEndpointCompat): Out? = when (one.type) {
        CallEndpointCompat.TYPE_SPEAKER -> Out.Speaker
        CallEndpointCompat.TYPE_EARPIECE -> Out.Ear
        CallEndpointCompat.TYPE_WIRED_HEADSET -> Out.Other(android.media.AudioDeviceInfo.TYPE_WIRED_HEADSET, "")
        CallEndpointCompat.TYPE_BLUETOOTH ->
            Out.Other(android.media.AudioDeviceInfo.TYPE_BLUETOOTH_SCO, one.name.toString())
        else -> null
    }
}
