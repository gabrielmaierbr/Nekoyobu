package io.github.gabrielmaierbr.nekoyobu

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.io.File
import java.io.IOException
import java.net.URL
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/**
 * Uma versão nova do app, direto do GitHub. O Android baixa, o Rust confere a assinatura do dono do projeto
 * (`crates/mobile/src/renewal.rs`), e o próprio Android instala por cima. Nada vem sem a pessoa tocar.
 */
object Renewal {
    enum class Step { Idle, Loading, Installing, Failed }

    var step by mutableStateOf(Step.Idle)
        private set
    var percent by mutableStateOf(0)
        private set

    /** A pessoa foi deixar este app instalar outros: ao voltar, continua sozinho. */
    @Volatile
    private var isAllowing = false

    @Volatile
    private var looked = 0L
    private val isBusy = AtomicBoolean()

    private fun folder(context: Context) = File(context.cacheDir, "atualizacao").apply { mkdirs() }

    /**
     * Pergunta se há uma nova, de tempos em tempos: são poucos milhares de letras. Com o app na tela, mais vezes, e
     * sem precisar fechá-lo.
     */
    fun look(context: Context, isVisible: Boolean = true) {
        // O relógio que a pessoa não muda, e que conta também com o celular dormindo.
        val now = SystemClock.elapsedRealtime()
        val wait = if (isVisible) OFTEN else EVERY
        if ((looked != 0L && now - looked < wait) || !isBusy.compareAndSet(false, true)) return
        looked = now
        val app = context.applicationContext
        thread(name = "versao") {
            try {
                val (text, signature) = File(folder(app), "versao") to File(folder(app), "versao.sig")
                bring(Native.news(), text, MOST_NEWS) {}
                bring("${Native.news()}.sig", signature, MOST_NEWS) {}
                // O que sobrou de uma já instalada não fica ocupando lugar.
                if (Native.news(text, signature).renewal == null) File(folder(app), APP).delete()
            } catch (trouble: IOException) {
                // Sem internet: pergunta de novo daqui a pouco.
                looked = now - (wait - SOON)
                Log.i("nekoyobu", "sem notícia de versão nova", trouble)
            } finally {
                isBusy.set(false)
            }
        }
    }

    /** Baixa, confere e instala. */
    fun go(context: Context, newer: Newer) {
        val app = context.applicationContext
        if (!app.packageManager.canRequestPackageInstalls()) {
            isAllowing = true
            val ask = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", app.packageName, null))
            if (runCatching { context.startActivity(ask) }.isFailure) step = Step.Failed
            return
        }
        if (!isBusy.compareAndSet(false, true)) return
        step = Step.Loading
        percent = 0
        thread(name = "atualizacao") {
            try {
                val file = File(folder(app), APP)
                if (Native.fresh(file).renewal?.isReady != true) {
                    bring(newer.place, file, newer.size) { percent = (it * 100 / newer.size).toInt() }
                    if (Native.fresh(file).renewal?.isReady != true) throw IOException("não é o que foi assinado")
                }
                step = Step.Installing
                install(app, file)
            } catch (trouble: IOException) {
                fail(trouble)
            } catch (trouble: SecurityException) {
                fail(trouble)
            } finally {
                isBusy.set(false)
            }
        }
    }

    /** De volta ao app. */
    fun resume(context: Context, newer: Newer?) {
        val isAllowed = context.packageManager.canRequestPackageInstalls()
        if (isAllowing && newer != null && isAllowed) go(context, newer)
        isAllowing = false
    }

    internal fun fail(trouble: Throwable?) {
        Log.w("nekoyobu", "a atualização não foi", trouble)
        step = Step.Failed
    }

    /** A pessoa desistiu na pergunta do Android. */
    internal fun rest() {
        step = Step.Idle
    }

    /** O que passar de `most` não é o que se espera. O GitHub leva a outro endereço, sempre por HTTPS. */
    private fun bring(from: String, to: File, most: Long, onStep: (Long) -> Unit) {
        val way = URL(from).openConnection().apply {
            connectTimeout = PATIENCE
            readTimeout = PATIENCE
            useCaches = false
            setRequestProperty("User-Agent", "Nekoyobu")
        }
        way.getInputStream().use { input ->
            to.outputStream().use { output ->
                val buffer = ByteArray(64 * 1024)
                var done = 0L
                while (true) {
                    val count = input.read(buffer)
                    if (count < 0) break
                    done += count
                    if (done > most) throw IOException("grande demais")
                    output.write(buffer, 0, count)
                    onStep(done)
                }
            }
        }
    }

    private fun install(app: Context, file: File) {
        val installer = app.packageManager.packageInstaller
        val about = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(app.packageName)
            setSize(file.length())
            // Da segunda vez em diante, o Android pode trocar sem perguntar de novo: ela já tocou em Atualizar.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
        }
        val id = installer.createSession(about)
        installer.openSession(id).use { session ->
            session.openWrite(APP, 0, file.length()).use { output ->
                file.inputStream().use { it.copyTo(output) }
                session.fsync(output)
            }
            // É o Android que põe a resposta no aviso.
            val changes = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
            val told = Intent(app, Renewed::class.java).setPackage(app.packageName)
            val answer = PendingIntent.getBroadcast(app, id, told, changes or PendingIntent.FLAG_UPDATE_CURRENT)
            session.commit(answer.intentSender)
        }
    }

    private const val APP = "novo.apk"
    private const val PATIENCE = 20_000
    private const val MOST_NEWS = 8L * 1024
    private const val EVERY = 6L * 60 * 60 * 1000
    private const val OFTEN = 15L * 60 * 1000
    private const val SOON = 2L * 60 * 1000
}

/** O que o Android respondeu sobre a instalação. */
class Renewed : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                runCatching { context.startActivity(ask) }.onFailure { Renewal.fail(it) }
            }
            // O app novo já tomou o lugar deste.
            PackageInstaller.STATUS_SUCCESS -> Unit
            PackageInstaller.STATUS_FAILURE_ABORTED -> Renewal.rest()
            else -> Renewal.fail(IOException(intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)))
        }
    }
}

/** No alto do app, fora das chamadas. */
@Composable
fun NewerBar(newer: Newer, onGo: () -> Unit) = Row(
    Modifier.fillMaxWidth().background(Dark.surface).padding(horizontal = 14.dp, vertical = 9.dp),
    Arrangement.spacedBy(11.dp),
    Alignment.CenterVertically,
) {
    Icon(Icons.refresh, null, Modifier.size(20.dp), Dark.accent)
    Column(Modifier.weight(1f)) {
        Words(stringResource(R.string.newer, newer.version), size = 14, weight = FontWeight.SemiBold, lines = 1)
        val (words, color) = when (Renewal.step) {
            Renewal.Step.Idle -> "${newer.size / 1_000_000} MB" to Dark.muted
            Renewal.Step.Loading -> "${stringResource(R.string.getting)} ${Renewal.percent}%" to Dark.secondary
            Renewal.Step.Installing -> stringResource(R.string.installing) to Dark.secondary
            Renewal.Step.Failed -> stringResource(R.string.newer_failed) to Dark.danger
        }
        Words(words, size = 12, color = color, lines = 1)
    }
    val isIdle = Renewal.step == Renewal.Step.Idle || Renewal.step == Renewal.Step.Failed
    Press(stringResource(if (Renewal.step == Renewal.Step.Failed) R.string.again else R.string.update), kind = Kind.Main, enabled = isIdle, onPress = onGo)
}
