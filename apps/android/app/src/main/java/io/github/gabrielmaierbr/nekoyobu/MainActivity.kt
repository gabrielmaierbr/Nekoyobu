package io.github.gabrielmaierbr.nekoyobu

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationManager
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import java.io.File
import java.io.OutputStream
import kotlin.concurrent.thread
import kotlinx.coroutines.delay

private enum class Page { Start, Bring, Invite, Create, Recover }

private class Goal(val code: String = "", val hub: Int = -1, val text: Long = 0)

/** Muito acima de qualquer perfil. */
private const val MOST_PROFILE = 32L * 1024 * 1024

/** Quanto alguém pode demorar escolhendo um arquivo, em milésimos. */
private const val PICKING = 60_000L

/** O que se mostra na conversa com um amigo, e em mais nenhum lugar. */
private val TALKING = listOf("not_sent", "declined", "no_answer")
/** O que se mostra na aba Você, ou fora da conta. */
private val KEEPING = listOf("pin_wait", "pin_size", "wrong_recovery", "bad_file", "too_many_devices", "one_a_day")
private val ELSEWHERE = TALKING + KEEPING + "bad_server"
/** Não é um erro: a pergunta aparece por cima. */
private const val NEEDS_TRUST = "needs_trust"
private val ADDING = listOf("bad_id", "own_id", "already")
private val BRINGING = listOf("bad_code", "not_for_linking", "offline", "not_saved")

class MainActivity : ComponentActivity() {
    private var shown by mutableStateOf(Shown())

    /** Sem o microfone, a chamada não ganha o aviso fixo, e cairia com a tela apagada. */
    private var lacksMicrophone by mutableStateOf(false)
    /** O que fazer com o microfone na mão. */
    private var waiting: (() -> Shown)? = null

    private val permissions =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            if (hasMicrophone()) enter() else lacksMicrophone = true
        }

    /** Só para ler o código do computador. */
    private var sees by mutableStateOf(false)
    private val camera =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { sees = it }

    /** Para os outros me verem na chamada. */
    private val lens =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { if (it) Lens.open(this, this) }

    /** O que o Android ainda não deixou, para os avisos. */
    private var lacks by mutableStateOf<Int?>(null)
    private val alerts =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) {
            if (!it) saved.edit().putBoolean("negou", true).apply()
            lacks = lacking()
            askBattery()
        }

    /** O arquivo de um perfil, à espera do código dele. */
    private var packed by mutableStateOf<Picked?>(null)
    private val pickProfile = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@registerForActivityResult
        thread {
            val came = runCatching { Outbox.copy(applicationContext, uri, MOST_PROFILE) }.getOrNull()
            runOnUiThread {
                dropPacked()
                packed = came
                if (came == null) shown = shown.copy(trouble = "bad_file")
            }
        }
    }

    private fun dropPacked() {
        packed?.let(Outbox::drop)
        packed = null
    }

    private val saveProfile = registerForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        uri ?: return@registerForActivityResult
        thread {
            val draft = File(noBackupFilesDir, "perfil")
            val now = Native.export(draft.path)
            val isSaved = now.paper != null && write(uri) { draft.inputStream().use { from -> from.copyTo(it) } }
            draft.delete()
            // Sem o arquivo, o código dele não serve para nada.
            val then = if (isSaved) now else Native.fold()
            runOnUiThread {
                shown = then
                if (!isSaved) Toast.makeText(this, R.string.not_saved, Toast.LENGTH_LONG).show()
            }
        }
    }

    /** O código que vai para um arquivo de texto. */
    private var writes = ""
    private val saveCode = registerForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        val code = writes
        writes = ""
        if (uri == null || code.isEmpty()) return@registerForActivityResult
        val words = "Nekoyobu · ${getString(R.string.recovery_code)}: $code\r\n"
        thread {
            val isSaved = write(uri) { it.write(words.toByteArray()) }
            val news = if (isSaved) R.string.code_saved else R.string.not_saved
            runOnUiThread { Toast.makeText(this, news, Toast.LENGTH_LONG).show() }
        }
    }

    private fun write(uri: Uri, fill: (OutputStream) -> Unit) = runCatching {
        checkNotNull(contentResolver.openOutputStream(uri, "wt")).use(fill)
    }.isSuccess

    /** A chamada que espera a pessoa dizer que pode sair da outra. */
    private var switching by mutableStateOf<(() -> Shown)?>(null)

    /** A sala em que tentei entrar, para tentar de novo com o PIN dela. */
    private var again by mutableStateOf<((String) -> Shown)?>(null)

    /** Aonde um aviso leva. */
    private var goes by mutableStateOf<Goal?>(null)

    /** A chamada toma a tela. Senão, é uma barra embaixo das outras. */
    private var isLarge by mutableStateOf(true)

    /** Uma amizade nova que espera eu dizer se confio na pessoa, e como ela se chama. */
    private var vouches by mutableStateOf<Pair<String, () -> Shown>?>(null)

    /** Os termos já foram aceitos neste celular. */
    private var agreed by mutableStateOf(false)

    private val saved by lazy { getSharedPreferences("telas", MODE_PRIVATE) }

    /** O máximo que quero receber das telas: linhas e quadros por segundo. Zero: como vier. */
    private var taste by mutableStateOf(0 to 0)

    private fun want(height: Int, fps: Int) {
        taste = height to fps
        saved.edit().putInt("linhas", height).putInt("quadros", fps).apply()
        shown = Native.taste(height, fps)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val clear = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(clear, clear)
        Pictures.measure(this)
        thread { Outbox.clean(applicationContext) }
        Native.open(this)
        taste = saved.getInt("linhas", 0) to saved.getInt("quadros", 0)
        shown = Native.taste(taste.first, taste.second)
        agreed = saved.getInt("termos", 0) >= TERMS
        heed(intent)
        setContent {
            CompositionLocalProvider(LocalFont provides remember { figtree(this) }) {
                val life = LocalLifecycleOwner.current
                LaunchedEffect(life) {
                    // Com a tela apagada, quem acompanha é o serviço.
                    life.repeatOnLifecycle(Lifecycle.State.STARTED) {
                        while (true) {
                            Native.glance()?.let { shown = it }
                            Renewal.look(this@MainActivity)
                            // A conversa por cima da chamada não precisa de tanta pressa.
                            val wait = if (shown.isHome) 500L else if (shown.talk != null || !isLarge) 250 else 100
                            delay(if (Pictures.isSmall) wait * 3 / 2 else wait)
                        }
                    }
                }
                Box(Modifier.fillMaxSize().background(Dark.background).systemBarsPadding()) {
                    if (!agreed) {
                        Terms(onLeave = ::finish, onOpen = ::browse) {
                            saved.edit().putInt("termos", TERMS).apply()
                            agreed = true
                        }
                        return@Box
                    }
                    // A chamada toma a tela, e ao sair dela tudo está onde estava.
                    val places = rememberSaveableStateHolder()
                    LaunchedEffect(shown.isHome) { if (shown.isHome) Lens.close() }
                    // A chamada pode ficar só em uma barra, para se ver o resto.
                    val isSmall = !shown.isHome && !isLarge
                    LaunchedEffect(isSmall) { Native.small(isSmall) }
                    val isOut = shown.isHome || isSmall
                    if (Native.isLost) {
                        Shut(null, false, {}, onAgain = { shown = Native.open(this@MainActivity) }) {
                            shown = Native.wipe(this@MainActivity)
                        }
                        return@Box
                    }
                    val place = if (!isOut) "chamada" else if (shown.isLocked) "fechada" else "fora"
                    Stage(Scene(place, if (isOut) 0 else 1, shown), Modifier.fillMaxSize(), isTall = true) { scene ->
                        when (scene.key) {
                            "chamada" -> InCall(scene.now)
                            "fechada" -> Column {
                                Box(Modifier.weight(1f)) { Locked() }
                                SmallCall()
                            }
                            else -> places.SaveableStateProvider("fora") { Outside() }
                        }
                    }
                    // O Android só pergunta dos avisos depois de o código de recuperação sair da tela.
                    val isReady = shown.me != null && shown.paper == null
                    LaunchedEffect(shown.me?.id, isReady) { if (isReady) watch() }
                    LaunchedEffect(shown.me?.hasPin, shown.isLocked) {
                        // Com PIN, a conversa não aparece entre os apps recentes.
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                            setRecentsScreenshotEnabled(!shown.isLocked && shown.me?.hasPin != true)
                        }
                    }
                    Unfold(shown.rings.firstOrNull()) { ring ->
                        Ringing(ring) { yes ->
                            if (yes) switchTo { Native.pickUp(ring.code, true) } else shown = Native.pickUp(ring.code, false)
                        }
                    }
                    val asksPin = shown.isHome && (shown.trouble == "room_pin" || shown.trouble == "wrong_pin")
                    again?.takeIf { asksPin }?.let { go ->
                        val wrong = if (shown.trouble == "wrong_pin") stringResource(R.string.wrong_pin) else null
                        Pin(stringResource(R.string.room_pin), wrong, onNo = { again = null }) { pin ->
                            // Até a resposta, a pergunta sai da tela.
                            shown = shown.copy(trouble = null)
                            switchTo { go(pin) }
                        }
                    }
                    switching?.let { go ->
                        Switching(onNo = { switching = null }) {
                            switching = null
                            call(go)
                        }
                    }
                }
            }
        }
    }

    private fun browse(page: String) {
        runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(page))) }
    }

    override fun onStart() {
        super.onStart()
        hand.removeCallbacks(goAway)
        Outbox.isPicking = false
        WatchService.isVisible = true
        WatchService.leave(false)
        lacks = lacking()
        // Antes de a tela aparecer: o PIN pode ser pedido de novo.
        shown = Native.look()
        thread { Native.away(false, false) }
        Renewal.look(this)
        Renewal.resume(this, shown.renewal)
    }

    override fun onStop() {
        super.onStop()
        WatchService.leave(true)
        Lens.rest()
        // Quem sai no meio da escolha também sai da conversa, só que depois.
        if (Outbox.isPicking) hand.postDelayed(goAway, PICKING) else goAway.run()
    }

    private val hand = Handler(Looper.getMainLooper())
    private val goAway = Runnable {
        WatchService.isVisible = false
        val listens = WatchService.isWanted(applicationContext)
        thread { Native.away(true, listens) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        heed(intent)
    }

    /** Um aviso foi tocado: abre a conversa dele, ou atende a chamada. */
    private fun heed(intent: Intent?) {
        intent ?: return
        // Refeita a tela, o mesmo pedido não vale de novo.
        setIntent(Intent())
        if (intent.getBooleanExtra(CallService.HERE, false)) isLarge = true
        val pick = intent.getStringExtra(WatchService.PICK)
        if (pick != null && intent.getStringExtra(WatchService.TOKEN) == WatchService.token) {
            switchTo { Native.pickUp(pick, true) }
            return
        }
        val code = intent.getStringExtra(WatchService.CODE).orEmpty()
        val hub = intent.getIntExtra(WatchService.HUB, -1)
        if (hub >= 0) {
            isLarge = false
            goes = Goal(hub = hub, text = intent.getLongExtra(WatchService.CHANNEL, 0))
        } else if (code.isNotEmpty()) {
            isLarge = false
            goes = Goal(code = code)
        }
    }

    /** O que ainda falta para os avisos funcionarem com o app fechado. */
    private fun lacking(): Int? {
        val notices = getSystemService(NotificationManager::class.java)
        val power = getSystemService(PowerManager::class.java)
        return when {
            !notices.areNotificationsEnabled() -> R.string.needs_notices
            !power.isIgnoringBatteryOptimizations(packageName) -> R.string.needs_battery
            else -> null
        }
    }

    /** Com uma conta aqui, avisa do que chegar. O Android pergunta uma vez se pode. */
    private fun watch() {
        WatchService.start(this)
        lacks = lacking()
        if (lacks == null || !WatchService.isWanted(this) || saved.getBoolean("pediu", false)) return
        saved.edit().putBoolean("pediu", true).apply()
        allow()
    }

    private fun allow() {
        if (lacking() != R.string.needs_notices) return askBattery()
        val permission = Manifest.permission.POST_NOTIFICATIONS
        val canAsk = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            (!saved.getBoolean("negou", false) || shouldShowRequestPermissionRationale(permission))
        if (canAsk) {
            alerts.launch(permission)
        } else {
            startActivity(
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName),
            )
        }
    }

    // Sem isto, o Android corta a rede do app com a tela apagada, e nada chegaria.
    @SuppressLint("BatteryLife")
    private fun askBattery() {
        if (lacking() != R.string.needs_battery) return
        val ask = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.fromParts("package", packageName, null))
        runCatching { startActivity(ask) }
    }

    private fun hasMicrophone() =
        checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun join(invite: String, name: String) {
        saved.edit().putString("nome", name).apply()
        attempt { pin -> Native.join(invite, name, pin) }
    }

    /** Entra em uma sala, que ainda pode pedir um PIN. */
    private fun attempt(enter: (String) -> Shown) {
        again = enter
        switchTo { enter("") }
    }

    /** Em uma chamada por outro dispositivo, pergunta antes de tirá-la de lá. */
    private fun switchTo(start: () -> Shown) {
        if (shown.elsewhere != null) switching = start else call(start)
    }

    private fun call(start: () -> Shown) {
        waiting = start
        lacksMicrophone = false
        val wanted = buildList {
            add(Manifest.permission.RECORD_AUDIO)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                add(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        // Sem os avisos, a chamada não apareceria fora do app. Só se pede uma vez: negar também vale.
        val shows = getSystemService(NotificationManager::class.java).areNotificationsEnabled()
        val asks = !shows && !saved.getBoolean("pediu na chamada", false)
        if (asks) saved.edit().putBoolean("pediu na chamada", true).apply()
        if (hasMicrophone() && !asks) enter() else permissions.launch(wanted.toTypedArray())
    }

    private fun enter() {
        val start = waiting ?: return
        waiting = null
        shown = start()
        if (!shown.isHome) {
            isLarge = true
            CallService.start(this)
        }
    }

    /** Fora de uma chamada. */
    @Composable
    private fun Outside() {
        var page by rememberSaveable { mutableStateOf(Page.Start) }
        val me = shown.me
        val leave = {
            page = Page.Start
            dropPacked()
        }
        BackHandler(page != Page.Start && me == null) { leave() }
        LaunchedEffect(me == null) { if (me != null) leave() }
        // Um código toma a tela, e ao sair dele a aba é a mesma.
        val inside = rememberSaveableStateHolder()
        val paper = shown.paper
        val wrong = shown.trouble?.takeIf { it in BRINGING || it in KEEPING }?.let(::trouble)?.let { stringResource(it) }
        val door = when {
            shown.banned != null -> Scene("banido", 1, null)
            me != null && paper != null -> Scene("código", 1, me to paper)
            me != null -> Scene("dentro ${me.id}", 0, me to null, 1)
            page == Page.Start -> Scene("Start", 0, null)
            else -> Scene(page.name, 1, null)
        }
        Stage(door, Modifier.fillMaxSize()) { scene ->
            val (who, code) = scene.now ?: (null to null)
            Doors(scene.key, who, code, wrong, leave, inside) { page = it }
        }
    }

    /** Uma das telas de fora de uma chamada. */
    @Composable
    private fun Doors(
        key: String,
        me: Me?,
        paper: Paper?,
        wrong: String?,
        leave: () -> Unit,
        inside: SaveableStateHolder,
        onGo: (Page) -> Unit,
    ) {
        when {
            key == "banido" -> shown.banned?.let { banned ->
                Outcast(banned, { shown = Native.appeal(it) }, onForget = { shown = Native.forget() }) { finishAndRemoveTask() }
            }
            me != null && paper != null -> PaperPage(
                paper,
                wrong,
                onSave = {
                    writes = it
                    Outbox.isPicking = true
                    saveCode.launch(getString(R.string.code_file))
                },
                onConfirm = { shown = Native.protect(it) },
            ) { shown = Native.fold() }
            me != null -> inside.SaveableStateProvider(me.id) { Inside(me) }
            key == Page.Create.name -> Create(wrong, { shown = Native.create(it, Build.MODEL) }, leave)
            key == Page.Recover.name -> Recover(
                shown.isBringing,
                packed?.name,
                wrong,
                onPick = {
                    Outbox.isPicking = true
                    pickProfile.launch(arrayOf("*/*"))
                },
                onDrop = ::dropPacked,
                onCode = { code -> shown = packed?.let { Native.unpack(it.path, code) } ?: Native.bring(code, true) },
                onBack = leave,
            )
            key == Page.Bring.name -> {
                // O de uma chamada de antes não é daqui.
                val words = shown.trouble?.takeIf { it in BRINGING }?.let(::trouble)?.let { stringResource(it) }
                Bring(shown.isBringing, sees, words, { shown = Native.bring(it, false) }) { onGo(Page.Start) }
            }
            key == Page.Invite.name -> Column {
                Box(Modifier.weight(1f)) { Invited() }
                SmallCall()
            }
            else -> Column {
                // A conta saiu daqui sem ninguém pedir.
                if (shown.trouble == "unlinked" || shown.trouble == "departed") {
                    val words = if (shown.trouble == "departed") R.string.departed else R.string.unlinked
                    Words(stringResource(words), Modifier.padding(20.dp), color = Dark.danger)
                }
                Welcome(
                    onBring = {
                        camera.launch(Manifest.permission.CAMERA)
                        onGo(Page.Bring)
                    },
                    onCreate = { onGo(Page.Create) },
                    onRecover = { onGo(Page.Recover) },
                ) { onGo(Page.Invite) }
            }
        }
    }

    /** A conta, fechada por um PIN. */
    @Composable
    private fun Locked() {
        val wait = shown.pinWait
        val words = when {
            wait != null -> stringResource(R.string.pin_wait, wait)
            shown.trouble == "wrong_pin" -> stringResource(R.string.wrong_pin)
            else -> null
        }
        Shut(words, wait != null, onAgain = null, onPin = {
            again = null
            shown = Native.unseal(it)
        }) { shown = Native.forget() }
    }

    /** O que deu errado no que acabei de pedir, para a pergunta que está aberta. */
    private fun tried(now: Shown): String? {
        shown = now
        val wait = now.pinWait
        return if (wait != null) getString(R.string.pin_wait, wait) else trouble(now.trouble)?.let(::getString)
    }

    /** O que uma das telas de dentro mostra: se troca só por inteiro. */
    private data class Sight(val shown: Shown, val me: Me, val tab: Tab, val open: Int?, val talk: String?, val text: Long?)

    /** Com uma conta: as três abas. */
    @Composable
    private fun Inside(me: Me) {
        var tab by rememberSaveable { mutableStateOf(Tab.Start) }
        var open by rememberSaveable { mutableStateOf<Int?>(null) }
        var talk by rememberSaveable { mutableStateOf<String?>(null) }
        val friend = shown.friends.find { it.code == talk }
        // O canal de voz em que penso em entrar.
        var peek by rememberSaveable { mutableStateOf<Long?>(null) }
        // O canal de texto aberto no servidor.
        var text by rememberSaveable { mutableStateOf<Long?>(null) }
        // Gerenciar, do servidor aberto. Quem deixa de cuidar dele volta aos canais.
        var manages by rememberSaveable { mutableStateOf(false) }
        LaunchedEffect(open, manages) { shown = Native.manage(open?.takeIf { manages }) }
        var hadDesk by remember { mutableStateOf(false) }
        LaunchedEffect(shown.desk == null) {
            if (shown.desk == null && hadDesk) manages = false
            hadDesk = shown.desk != null
        }
        // A ordem pode mudar em outro dispositivo: o que está na tela continua o mesmo.
        var openId by rememberSaveable { mutableStateOf<String?>(null) }
        val ids = shown.hubs.map { it.id }
        LaunchedEffect(open) { openId = open?.let(ids::getOrNull) }
        LaunchedEffect(ids) { if (open != null && openId != null) open = ids.indexOf(openId).takeIf { it >= 0 } }
        // O meu perfil, aberto para mudar.
        var edits by rememberSaveable { mutableStateOf(false) }
        val hub = open?.let(shown.hubs::getOrNull)
        LaunchedEffect(goes) {
            val goal = goes ?: return@LaunchedEffect
            goes = null
            if (goal.hub >= 0) {
                tab = Tab.Start
                open = goal.hub
                text = goal.text
            } else {
                tab = Tab.Friends
                talk = goal.code.takeIf { code -> shown.friends.any { it.code == code && it.bond == "friends" } }
            }
        }
        val page = if (tab == Tab.Start) open else null
        LaunchedEffect(page, text) { shown = Native.page(page, text) }
        // Acabei de entrar em um servidor: é para lá que se vai.
        LaunchedEffect(shown.entered) {
            val entered = shown.entered ?: return@LaunchedEffect
            text = null
            open = entered
            shown = Native.page(entered, null)
        }
        // O amigo que quero chamar, até a pessoa saber que a ligação é direta.
        var rings by rememberSaveable { mutableStateOf<String?>(null) }
        val ring = { friend: Friend ->
            val room = getString(R.string.together, me.name, friend.name)
            switchTo { Native.ring(friend.code, room) }
        }
        val leaveTalk = {
            talk = null
            shown = Native.talk("")
        }
        BackHandler(tab != Tab.Start || hub != null) {
            when {
                tab == Tab.Friends && friend != null -> leaveTalk()
                tab == Tab.Start && text != null -> text = null
                tab == Tab.Start -> open = null
                else -> tab = Tab.Start
            }
        }
        // Com o teclado aberto, as abas dão o lugar delas à conversa.
        val isTyping = WindowInsets.ime.getBottom(LocalDensity.current) > 0
        Column(Modifier.fillMaxSize().imePadding()) {
            val onTalk = { code: String -> talk = code }
            val onOpen = { at: Int? -> open = at }
            val (key, depth) = when {
                tab == Tab.Friends && friend != null -> "amigo ${friend.code}" to 1
                tab == Tab.Me && edits -> "perfil" to 1
                tab != Tab.Start || hub == null -> tab.name to 0
                manages && shown.desk != null -> "gerenciar" to 2
                text != null && shown.talk != null -> "canal $text" to 2
                else -> "servidor ${hub?.id}" to 1
            }
            // Trocar o app no meio de uma chamada a derrubaria.
            Unfold(shown.renewal?.takeIf { depth == 0 && shown.isHome }) { NewerBar(it) { Renewal.go(this@MainActivity, it) } }
            // O que sai da tela mostra tudo como estava, até acabar de sair.
            val sight = Sight(shown, me, tab, open, talk, text)
            Stage(Scene(key, depth, sight, tab.ordinal), Modifier.weight(1f)) { scene ->
                val (seen, me, tab, open, talk, channel) = scene.now
                val hub = open?.let(seen.hubs::getOrNull)
                val friend = seen.friends.find { it.code == talk }
                when (tab) {
                    Tab.Rooms -> Rooms(
                        seen.rooms,
                        (if (lacksMicrophone) R.string.needs_microphone else trouble(seen.trouble?.takeIf { it !in ELSEWHERE }))?.let { stringResource(it) },
                        onPaste = ::pasted,
                        onJoin = { join(it, me.name) },
                        onOpen = { place -> attempt { pin -> Native.reopen(place, pin) } },
                        onKeep = { place, on -> shown = Native.keep(place, on) },
                        onDrop = { shown = Native.drop(it) },
                    )
                    Tab.Friends -> if (friend == null) {
                        val wrong = seen.trouble?.takeIf { it in ADDING }?.let(::trouble)?.let { stringResource(it) }
                        FriendList(
                            seen.friends,
                            wrong,
                            onTalk = {
                                onTalk(it.code)
                                shown = Native.talk(it.code)
                            },
                            onAdd = { code ->
                                shown = Native.befriend(code, false)
                                if (shown.trouble == NEEDS_TRUST) vouches = code.trim() to { Native.befriend(code, true) }
                            },
                            onAnswer = { one, yes ->
                                shown = Native.answer(one.code, yes)
                                if (shown.trouble == NEEDS_TRUST) vouches = one.name to { Native.answer(one.code, true, true) }
                            },
                        )
                    } else {
                        // Refeita a tela, a conversa continua aberta.
                        LaunchedEffect(friend.code) { shown = Native.talk(friend.code) }
                        Talk(
                            friend,
                            seen.friends.indexOf(friend),
                            seen.lines,
                            (if (lacksMicrophone) R.string.needs_microphone else trouble(seen.trouble?.takeIf { it in TALKING }))
                                ?.let { stringResource(it) },
                            onSay = { words, files -> shown = Native.say(words, files) },
                            onTake = { shown = Native.take(it) },
                            onCall = { if (saved.getBoolean("avisou", false)) ring(friend) else rings = friend.code },
                            onTrust = { shown = Native.trust(friend.code, it) },
                            onRemove = {
                                shown = Native.answer(friend.code, false)
                                leaveTalk()
                            },
                            onBlock = {
                                shown = Native.block(friend.key, friend.name, true)
                                leaveTalk()
                            },
                            onAccuse = { marked: Set<Long>, reason: String -> shown = Native.accuseFriend(friend.key, marked, reason) }
                                .takeIf { shown.hasCrew },
                            onBack = leaveTalk,
                        )
                    }
                    Tab.Me -> {
                        var isOn by remember { mutableStateOf(WatchService.isWanted(this@MainActivity)) }
                        val watch = Watch(
                            isOn,
                            lacks,
                            onTurn = {
                                isOn = it
                                WatchService.want(this@MainActivity, it)
                                if (it) allow()
                            },
                            onAllow = ::allow,
                        )
                        val care = Care(
                            canChange = seen.isHome,
                            isLending = seen.isLending,
                            trouble = seen.trouble?.takeIf { it == "offline" || it == "not_saved" }?.let(::trouble)?.let { stringResource(it) },
                            onLink = { name, code -> tried(Native.lend(name, code)) },
                            onUnlink = { key, code -> tried(Native.unlink(key, code)) },
                            onPin = { old, new ->
                                again = null
                                tried(Native.pin(old, new))
                            },
                            onDepart = { code, erases -> tried(Native.depart(code, erases)) },
                            onStay = { shown = Native.stay() },
                            onCode = { shown = Native.code() },
                            onExport = {
                                Outbox.isPicking = true
                                saveProfile.launch("perfil.nekoyobu")
                            },
                        )
                        if (scene.key == "perfil") {
                            ProfilePage(
                                me,
                                if (seen.trouble == "not_saved") stringResource(R.string.not_saved) else null,
                                onSave = { name, phrase -> shown = Native.wear(name, phrase) },
                                onMood = { shown = Native.wear(mood = it) },
                                onPhoto = { shown = Native.photo(it) },
                            ) { edits = false }
                        } else {
                            AccountPage(
                                me,
                                care,
                                watch,
                                seen.blocked,
                                onUnblock = { shown = Native.block(it.key, it.name, false) },
                                onEdit = { edits = true },
                            ) { shown = Native.forget() }
                        }
                    }
                    Tab.Start -> if (hub == null) {
                        val wrong = if (seen.trouble == "bad_server") stringResource(R.string.bad_server) else null
                        HubList(seen.hubs, wrong, ::pasted, onEnter = { shown = Native.enter(it) }) {
                            text = null
                            onOpen(it)
                        }
                    } else {
                        val at = open ?: 0
                        val wrong = (if (lacksMicrophone) R.string.needs_microphone else trouble(hub.trouble ?: seen.trouble?.takeIf { it !in ELSEWHERE }))
                            ?.let { stringResource(it) }
                        val written = seen.talk
                        val desk = seen.desk
                        if (scene.key == "gerenciar" && desk != null) {
                            ManagePage(desk, wrong, onDo = { shown = Native.deed(at, it) }) { manages = false }
                        } else if (scene.key.startsWith("canal") && written != null) {
                            HubTalk(
                                written,
                                hub.shout,
                                wrong,
                                onHeard = { shown = Native.heard(at, it) },
                                onSay = { words, files, reply -> shown = Native.post(words, files, reply) },
                                onOrder = { words, reply ->
                                    shown = Native.post(words, emptyList(), reply)
                                    shown.talk?.wrong != null
                                },
                                onSettle = { shown = Native.settle(it) },
                                onRewrite = { id, words -> shown = Native.rewrite(id, words) },
                                onErase = { shown = Native.erase(it) },
                                onBlock = { shown = Native.block(it.by, it.name, true) },
                                onAccuse = { marked, reason -> shown = Native.accuse(marked, reason) },
                                onOlder = { shown = Native.older() },
                                onTake = { shown = Native.take(it) },
                                onRetry = { shown = Native.retry(it) },
                                onGrow = { shown = Native.grow(at, channel ?: 0, true) },
                                onPins = { shown = Native.pins(it) },
                                onUnpin = { id, isStaff -> shown = Native.unpin(id, isStaff) },
                            ) { text = null }
                        } else {
                            HubPage(
                                hub,
                                wrong,
                                onRoom = { room ->
                                    when {
                                        room.isText -> text = room.id
                                        // Já estou nele.
                                        room.isHere -> isLarge = true
                                        else -> peek = room.id
                                    }
                                },
                                onUnlock = { room, pin ->
                                    again = null
                                    shown = Native.unlock(at, room, pin)
                                },
                                onProve = { shown = Native.prove(at, it) },
                                onAgree = { shown = Native.agree(at) },
                                onQuit = {
                                    onOpen(null)
                                    shown = Native.quit(at)
                                },
                                onManage = { manages = true },
                                onMake = { name, pin -> shown = Native.openRoom(at, name, pin) },
                            ) { onOpen(null) }
                        }
                    }
                }
            }
            val unread = mapOf(
                Tab.Friends to shown.friends.sumOf { it.unread + if (it.bond == "wants") 1 else 0 },
                Tab.Start to shown.hubs.sumOf { it.unread },
            )
            Unfold(shown.takeIf { !isTyping && !it.isHome }) { SmallBar(it) }
            if (!isTyping) Tabs(tab, unread) {
                if (it == tab) {
                    open = null
                    text = null
                    edits = false
                }
                if (talk != null) leaveTalk()
                tab = it
            }
        }
        val room = hub?.groups?.firstNotNullOfOrNull { group -> group.rooms.find { it.id == peek && !it.isText } }
        vouches?.let { (name, go) ->
            Trusting(name, { vouches = null }) {
                vouches = null
                shown = go()
            }
        }
        rings?.let { code ->
            Caution(onNo = { rings = null }) {
                rings = null
                saved.edit().putBoolean("avisou", true).apply()
                shown.friends.find { it.code == code }?.let(ring)
            }
        }
        if (hub != null && room != null && text == null && tab == Tab.Start && room.asksAge) {
            Sheet({ peek = null }) { Grown { shown = Native.grow(open ?: 0, room.id, false) } }
        } else if (hub != null && room != null && text == null && tab == Tab.Start) {
            val wrong = if (lacksMicrophone) stringResource(R.string.needs_microphone) else null
            Lobby(room, hub.isDirect, shown.elsewhere != null, wrong, onClose = { peek = null }, onChat = { text = room.talk }, onDrop = {
                peek = null
                shown = Native.closeRoom(open ?: 0, room.id)
            }) { muted, deafened ->
                val at = open ?: 0
                call {
                    peek = null
                    Native.sit(at, room.id, muted, deafened)
                }
            }
        }
    }

    private fun pasted(): String? {
        val clip = getSystemService(ClipboardManager::class.java).primaryClip
        return clip?.getItemAt(0)?.coerceToText(this)?.toString()?.trim()
    }

    /** Sem conta, só com o convite de uma sala. */
    @Composable
    private fun Invited() {
        var name by rememberSaveable { mutableStateOf(saved.getString("nome", "").orEmpty()) }
        var invite by rememberSaveable { mutableStateOf("") }
        var asks by rememberSaveable { mutableStateOf(false) }
        Column(
            Modifier.fillMaxSize().imePadding().verticalScroll(rememberScrollState()).padding(20.dp),
            Arrangement.spacedBy(14.dp, Alignment.CenterVertically),
            Alignment.CenterHorizontally,
        ) {
            Image(painterResource(R.drawable.symbol), null, Modifier.size(104.dp))
            Words("Nekoyobu", size = 24, weight = FontWeight.Bold)
            Spacer(Modifier.height(10.dp))
            Field(stringResource(R.string.name), name) { name = it.take(32) }
            Field(stringResource(R.string.invite), invite) { invite = it }
            val trouble = if (lacksMicrophone) R.string.needs_microphone else trouble(shown.trouble)
            if (trouble != null) Words(stringResource(trouble), color = Dark.danger, size = 14)
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp)) {
                Press(stringResource(R.string.paste), Modifier.weight(1f)) {
                    pasted()?.let { invite = it }
                }
                val isReady = name.isNotBlank() && invite.isNotBlank()
                Press(stringResource(R.string.join), Modifier.weight(1f), Icons.enter, Kind.Main, isReady) {
                    asks = true
                }
            }
        }
        if (asks) {
            Caution(onNo = { asks = false }) {
                asks = false
                join(invite, name.trim())
            }
        }
    }

    @Composable
    private fun Switching(onNo: () -> Unit, onYes: () -> Unit) = AlertDialog(
        onDismissRequest = onNo,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.switch_title), size = 19, weight = FontWeight.Bold) },
        text = { Words(stringResource(R.string.leaves_other), color = Dark.secondary) },
        dismissButton = { Press(stringResource(R.string.cancel), onPress = onNo) },
        confirmButton = { Press(stringResource(R.string.switch_go), kind = Kind.Main, onPress = onYes) },
    )

    @Composable
    private fun InCall(call: Shown) {
        LaunchedEffect(call.camera) { Lens.wish = call.camera ?: Wish(false, 0, 0) }
        // A conversa do canal de voz, por cima da chamada.
        var chats by rememberSaveable { mutableStateOf(false) }
        val here = call.here
        LaunchedEffect(chats, here?.hub, here?.talk) {
            shown = if (chats && here?.talk != null) Native.page(here.hub, here.talk) else Native.page(null, null)
        }
        // Voltar deixa a chamada seguindo, embaixo das outras telas.
        BackHandler { if (chats) chats = false else isLarge = false }
        val talk = call.talk
        val key = if (chats && here?.talk != null && talk != null) "conversa" else if (chats && call.chat != null) "sala" else "chamada"
        val roomTalk = call.chat
        LaunchedEffect(chats, roomTalk != null) { shown = Native.chat(chats && roomTalk != null) }
        Stage(Scene(key, if (key == "chamada") 0 else 1, call)) { scene -> CallPart(scene.key, scene.now) { chats = it } }
    }

    /** A chamada, ou a conversa dela. */
    @Composable
    private fun CallPart(key: String, call: Shown, onChat: (Boolean) -> Unit) {
        var picksOut by rememberSaveable { mutableStateOf(false) }
        val here = call.here
        val talk = call.talk
        if (key == "conversa" && here?.talk != null && talk != null) {
            HubTalk(
                talk,
                call.hubs.getOrNull(here.hub)?.shout,
                trouble(call.hubs.getOrNull(here.hub)?.trouble)?.let { stringResource(it) },
                onHeard = { shown = Native.heard(here.hub, it) },
                onSay = { words, files, reply -> shown = Native.post(words, files, reply) },
                onOrder = { words, reply ->
                    shown = Native.post(words, emptyList(), reply)
                    shown.talk?.wrong != null
                },
                onSettle = { shown = Native.settle(it) },
                onRewrite = { id, words -> shown = Native.rewrite(id, words) },
                onErase = { shown = Native.erase(it) },
                onBlock = { shown = Native.block(it.by, it.name, true) },
                onAccuse = { marked, reason -> shown = Native.accuse(marked, reason) },
                onOlder = { shown = Native.older() },
                onTake = { shown = Native.take(it) },
                onRetry = { shown = Native.retry(it) },
                onGrow = { shown = Native.grow(here.hub, here.talk, true) },
                onPins = { shown = Native.pins(it) },
                onUnpin = { id, isStaff -> shown = Native.unpin(id, isStaff) },
            ) { onChat(false) }
            return
        }
        // A de uma sala por convite não passa por servidor nenhum.
        val roomTalk = call.chat
        if (key == "sala" && roomTalk != null) {
            RoomChat(
                call.room,
                roomTalk.lines,
                canAttach = call.people.any { !it.isMe && it.connected },
                canBlock = call.me != null,
                trouble(call.trouble?.takeIf { it in TALKING })?.let { stringResource(it) },
                onSay = { words, files -> shown = Native.tell(words, files) },
                onTake = { shown = Native.take(it) },
                onBlock = { key, name -> shown = Native.block(key, name, true) },
            ) { onChat(false) }
            return
        }
        var person by rememberSaveable { mutableStateOf<Long?>(null) }
        var tunes by rememberSaveable { mutableStateOf(false) }
        var plays by rememberSaveable { mutableStateOf(false) }
        var blocks by remember { mutableStateOf<Face?>(null) }
        if (picksOut) Outs { picksOut = false }
        // A tela a que assisto, e se ela toma o celular inteiro, deitado.
        val watched = call.people.find { it.isWatched && it.screen != null }
        var isWide by rememberSaveable { mutableStateOf(false) }
        var hears by rememberSaveable { mutableStateOf(false) }
        LaunchedEffect(watched == null) { if (watched == null) isWide = false }
        val screen = watched?.screen
        if (watched != null && screen != null && hears) {
            Dialog({ hears = false }) {
                Softly()
                Box(Modifier.background(Dark.surface, RoundedCornerShape(16.dp)).padding(18.dp)) {
                    Column(Modifier, Arrangement.spacedBy(14.dp)) {
                        Loudness(stringResource(R.string.screen_volume), watched.screenVolume, 200) {
                            shown = Native.loudness(watched.id, it, true)
                        }
                        Quality(watched, taste, ::want)
                    }
                }
            }
        }
        if (isWide && watched != null && screen != null) {
            BackHandler { isWide = false }
            Turned(screen.width >= screen.height)
            Wide(call, watched, screen, { isWide = false }, { hears = true }) {
                CallTools(call, Modifier.size(54.dp)) { picksOut = true }
            }
            return
        }
        if (Lens.isOpen && !Lens.isOnAir || Lens.hasFailed) {
            BackHandler { Lens.close() }
        }
        Column(Modifier.fillMaxSize()) {
            Row(Modifier.padding(start = 4.dp, end = 8.dp, top = 7.dp, bottom = 7.dp), verticalAlignment = Alignment.CenterVertically) {
                Mark(Icons.back, stringResource(R.string.back)) { isLarge = false }
                Column(Modifier.weight(1f)) {
                    Words(call.room.ifEmpty { "Nekoyobu" }, size = 18, weight = FontWeight.Bold, lines = 1)
                    val about = when (call.stage) {
                        "in_call" -> stringResource(R.string.in_call, call.people.size)
                        "waiting" -> stringResource(R.string.waiting)
                        else -> stringResource(R.string.entering)
                    }
                    Words(about, size = 13, color = Dark.muted, lines = 1)
                    if (call.stage == "in_call" && !call.hasMicrophone) {
                        Words(stringResource(R.string.no_microphone), size = 13, color = Dark.danger)
                    }
                }
                if (!here?.sounds.isNullOrEmpty()) Mark(Icons.note, stringResource(R.string.sounds)) { plays = true }
                val waiting = here?.unread ?: roomTalk?.unread
                if (here?.talk != null || roomTalk != null) {
                    if (waiting != null && waiting > 0) Unread(waiting)
                    Mark(Icons.chat, stringResource(R.string.chat)) { onChat(true) }
                }
            }
            Line()
            Unfold(here?.let { at -> call.hubs.getOrNull(at.hub)?.shout }) { Band(it) { shown = Native.heard(here?.hub ?: 0, it.id) } }
            if (watched != null && screen != null) {
                Watched(watched, screen, { isWide = true }) { shown = Native.watch(watched.id, false) }
            }
            LazyVerticalGrid(
                GridCells.Fixed(2),
                Modifier.weight(1f),
                contentPadding = PaddingValues(12.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                itemsIndexed(call.people, key = { at, it -> if (call.people.indexOfFirst { other -> other.id == it.id } == at) it.id else "outra $at" }) { index, face ->
                    Tile(face, index, Modifier.animateItem()) { if (call.me != null || face.screen != null || face.camera != null) person = face.id }
                }
                // Cada tela tem o próprio quadrado, como no computador.
                val showing = call.people.filter { it.screen != null && !it.isWatched && !it.isMe }
                items(showing, key = { "tela ${it.id}" }, span = { GridItemSpan(maxLineSpan) }) { face ->
                    Showing(face, Modifier.animateItem())
                }
                call.calling?.let { item { Awaited(it) } }
            }
            Line()
            Unfold(call.tune) {
                Column {
                    TuneBar(it, { shown = Native.skipMusic() }) { tunes = call.me != null }
                    Line()
                }
            }
            Row(
                Modifier.fillMaxWidth().background(Dark.subtle).padding(14.dp),
                Arrangement.spacedBy(9.dp),
            ) { CallTools(call, Modifier.weight(1f)) { picksOut = true } }
        }
        call.people.withIndex().find { (_, it) -> !it.isMe && it.id == person }?.let { (index, face) ->
            PersonSheet(
                face,
                index,
                canChange = call.me != null,
                taste = taste,
                onTaste = ::want,
                onClose = { person = null },
                onVolume = { shown = Native.loudness(face.id, it) },
                onWatch = {
                    person = null
                    shown = Native.watch(face.id, !face.isWatched)
                },
                onSee = {
                    person = null
                    shown = Native.see(face.id, !face.isSeen)
                },
            ) {
                person = null
                blocks = face
            }
        }
        call.tune?.takeIf { tunes }?.let { tune ->
            TuneSheet(tune, { tunes = false }, { shown = Native.skipMusic() }) { shown = Native.musicVolume(it) }
        }
        here?.sounds?.takeIf { plays && it.isNotEmpty() }?.let { sounds ->
            Sounds(sounds, { plays = false }) { shown = Native.playSound(it.id) }
        }
        if (Lens.isOpen && !Lens.isOnAir || Lens.hasFailed) {
            LensSheet({ Lens.close() }, { Lens.flip(this@MainActivity) }) { Lens.goOnAir() }
        }
        blocks?.let { face ->
            Blocking(face.name, { blocks = null }) {
                blocks = null
                shown = Native.block(face.key.orEmpty(), face.name, true)
            }
        }
    }

    /** O resto continua: é para a tela de antes que se volta. */
    private fun hangUp() {
        Lens.close()
        shown = shown.copy(stage = "home", people = emptyList())
        thread { Native.leave() }
    }

    @Composable
    private fun SmallCall() = Unfold(shown.takeIf { !it.isHome }) { SmallBar(it) }

    @Composable
    private fun SmallBar(call: Shown) {
        CallBar(
            call,
            onOpen = { isLarge = true },
            onMute = { shown = Native.mute(!shown.muted) },
            onDeafen = { shown = Native.deafen(!shown.deafened) },
            onLeave = ::hangUp,
        )
    }

    /** Os botões da chamada: os mesmos com a tela de alguém no celular inteiro. */
    @Composable
    private fun CallTools(call: Shown, each: Modifier, onOut: () -> Unit) {
        Tool(
            if (call.muted) Icons.micOff else Icons.mic,
            stringResource(if (call.muted) R.string.unmute else R.string.mute),
            each,
            if (call.muted) Kind.Hushed else Kind.Plain,
        ) { shown = Native.mute(!call.muted) }
        Tool(
            if (call.deafened) Icons.headphonesOff else Icons.headphones,
            stringResource(R.string.deafen),
            each,
            if (call.deafened) Kind.Danger else Kind.Plain,
        ) { shown = Native.deafen(!call.deafened) }
        Tool(
            Icons.sound,
            stringResource(R.string.speaker),
            each,
            if (Hearing.out == Out.Speaker) Kind.Main else Kind.Plain,
        ) {
            // Só dois lugares: troca de um para o outro.
            when {
                Hearing.others.isNotEmpty() -> onOut()
                Hearing.out == Out.Speaker -> hearBy(Out.Ear)
                else -> hearBy(Out.Speaker)
            }
        }
        Tool(Icons.camera, stringResource(R.string.camera), each, if (Lens.isOnAir) Kind.Main else Kind.Plain) {
            if (Lens.isOnAir) {
                Lens.close()
            } else if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                Lens.open(this@MainActivity, this@MainActivity)
            } else {
                lens.launch(Manifest.permission.CAMERA)
            }
        }
        Tool(Icons.exit, stringResource(R.string.leave), each, Kind.Danger) {
            hangUp()
        }
    }

    private fun hearBy(out: Out) = Hearing.choose(getSystemService(AudioManager::class.java), out)

    /** Por onde ouvir, com algo mais ligado ao celular. */
    @Composable
    private fun Outs(onDone: () -> Unit) = AlertDialog(
        onDismissRequest = onDone,
        containerColor = Dark.surface,
        shape = RoundedCornerShape(16.dp),
        title = { Words(stringResource(R.string.hear_by), size = 19, weight = FontWeight.Bold) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                (listOf(Out.Speaker, Out.Ear) + Hearing.others).forEach { out ->
                    val label = outName(out)
                    val kind = if (out == Hearing.out) Kind.Main else Kind.Plain
                    Press(label, Modifier.fillMaxWidth(), kind = kind) {
                        hearBy(out)
                        onDone()
                    }
                }
            }
        },
        confirmButton = {},
    )

    @Composable
    private fun Tile(face: Face, index: Int, modifier: Modifier, onPress: () -> Unit) {
        val shape = RoundedCornerShape(14.dp)
        val edge = when {
            face.deafened -> Dark.danger
            face.muted -> Dark.hushed
            face.speaking -> Dark.success
            else -> Dark.edge
        }
        Box(
            modifier
                .fillMaxWidth()
                .height(172.dp)
                .clip(shape)
                .clickable(!face.isMe, role = Role.Button, onClick = onPress)
                .background(Dark.surface, shape)
                .border(BorderStroke(2.dp, edge), shape),
        ) {
            val camera = face.camera?.takeIf { face.isSeen }
            if (face.isMe && Lens.isOnAir) {
                Mirror(Modifier.fillMaxSize().padding(2.dp).clip(shape))
            } else if (camera != null) {
                Live(face.id, true, camera, fills = true, Modifier.fillMaxSize().padding(2.dp).clip(shape))
            }
            About(face, index, camera != null || face.isMe && Lens.isOnAir)
        }
    }

    /** O que se lê por cima do quadrado de alguém. */
    @Composable
    private fun About(face: Face, index: Int, hasPicture: Boolean) {
        val edge = if (face.deafened) Dark.danger else Dark.hushed
        Box(Modifier.fillMaxSize().padding(11.dp)) {
            val about = when {
                face.isMe -> stringResource(R.string.you)
                face.connected -> "${face.delay} ms"
                else -> stringResource(R.string.connecting)
            }
            // Por cima de uma imagem qualquer, as letras precisam de um fundo.
            val back = if (hasPicture) Modifier.background(Color.Black.copy(alpha = .55f), RoundedCornerShape(6.dp)) else Modifier
            val pad = if (hasPicture) Modifier.padding(horizontal = 6.dp, vertical = 2.dp) else Modifier
            Words(about, back.then(pad), size = 12, weight = FontWeight.SemiBold, color = delayColor(face))
            if (!hasPicture) Box(Modifier.align(Alignment.Center)) {
                Moving(face.motion, face.speaking, 60.dp) { Portrait(face.name, index, 60.dp, face.face) }
            }
            Words(
                face.name,
                Modifier.align(Alignment.BottomStart).padding(end = 24.dp).then(back).then(pad),
                weight = FontWeight.SemiBold,
                size = 14,
                lines = 1,
            )
            val sign = when {
                face.deafened -> Icons.headphonesOff
                face.muted -> Icons.micOff
                else -> null
            }
            if (sign != null) Icon(sign, null, Modifier.align(Alignment.BottomEnd).size(18.dp), edge)
            if (face.isMe && Lens.isOnAir) {
                Box(Modifier.align(Alignment.TopEnd).offset(11.dp, (-11).dp)) {
                    Mark(Icons.flip, stringResource(R.string.flip_camera), Color.White) { Lens.flip(this@MainActivity) }
                }
            }
        }
    }

    /** A tela que alguém mostra, em um quadrado só dela, desfocada. Tocar nela é assistir. */
    @Composable
    private fun Showing(face: Face, modifier: Modifier) {
        val shape = RoundedCornerShape(14.dp)
        Box(
            modifier.fillMaxWidth().height(190.dp).clip(shape)
                .clickable(onClickLabel = stringResource(R.string.watch), role = Role.Button) { shown = Native.watch(face.id, true) }
                .background(Dark.surface, shape).border(BorderStroke(2.dp, Dark.edge), shape),
        ) {
            val picture = veiled(face.glimpse)
            if (picture != null) {
                Image(picture, null, Modifier.fillMaxSize().padding(2.dp).clip(shape), contentScale = ContentScale.Crop)
            }
            Column(Modifier.align(Alignment.Center), Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally) {
                Icon(Icons.eye, null, Modifier.size(28.dp), Color.White)
                Words(stringResource(R.string.watch), size = 14, weight = FontWeight.SemiBold, color = Color.White, lines = 1)
            }
            Words(
                stringResource(R.string.screen_of, face.name),
                Modifier.align(Alignment.BottomStart).padding(9.dp)
                    .background(Color.Black.copy(alpha = .55f), RoundedCornerShape(6.dp)).padding(horizontal = 7.dp, vertical = 3.dp),
                weight = FontWeight.SemiBold,
                size = 13,
                lines = 1,
            )
        }
    }

    /** O amigo que ainda não atendeu. */
    @Composable
    private fun Awaited(calling: Calling) {
        val shape = RoundedCornerShape(14.dp)
        Box(
            Modifier.fillMaxWidth().height(172.dp).background(Dark.surface, shape)
                .border(BorderStroke(2.dp, Dark.edge), shape).padding(11.dp),
        ) {
            val about = if (calling.isRinging) R.string.ringing else R.string.calling
            Words(stringResource(about), size = 12, weight = FontWeight.SemiBold, color = Dark.accent, lines = 1)
            Box(Modifier.align(Alignment.Center)) { Portrait(calling.name, 1, 60.dp, calling.face) }
            Words(calling.name, Modifier.align(Alignment.BottomStart), weight = FontWeight.SemiBold, size = 14, lines = 1)
        }
    }

    /** Deita o celular e esconde as barras do Android, enquanto isto está na tela. */
    @Composable
    private fun Turned(isWide: Boolean) = DisposableEffect(isWide) {
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars.hide(WindowInsetsCompat.Type.systemBars())
        requestedOrientation =
            if (isWide) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
        onDispose {
            requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            bars.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    private fun delayColor(face: Face): Color = when {
        !face.connected -> Dark.muted
        face.delay > 150 -> Dark.danger
        else -> Dark.success
    }

    private fun trouble(name: String?) = when (name) {
        null -> null
        "bad_invite" -> R.string.bad_invite
        "no_room" -> R.string.no_room
        "refused" -> R.string.refused
        "no_path" -> R.string.no_path
        "closed" -> R.string.closed
        "no_sound" -> R.string.no_sound
        "bad_code" -> R.string.bad_code
        "not_for_linking" -> R.string.not_for_linking
        "offline" -> R.string.offline
        "not_saved" -> R.string.not_saved
        "room_pin" -> R.string.room_pin
        "wrong_pin" -> R.string.wrong_pin
        "pin_size" -> R.string.pin_size
        "one_a_day" -> R.string.one_a_day
        "has_room" -> R.string.has_room
        "wrong_recovery" -> R.string.wrong_recovery
        "bad_file" -> R.string.bad_file
        "too_many_devices" -> R.string.too_many_devices
        "wrong_code" -> R.string.wrong_code
        "not_allowed" -> R.string.not_allowed
        "elsewhere" -> R.string.elsewhere
        "expelled" -> R.string.expelled
        "unlinked" -> R.string.unlinked
        "departed" -> R.string.departed
        "bad_server" -> R.string.bad_server
        "too_big" -> R.string.too_big
        "too_fast" -> R.string.too_fast
        "not_sent" -> R.string.not_sent
        "declined" -> R.string.declined
        "no_answer" -> R.string.no_answer
        "bad_id" -> R.string.bad_id
        "own_id" -> R.string.own_id
        "already" -> R.string.already
        else -> R.string.lost
    }
}
