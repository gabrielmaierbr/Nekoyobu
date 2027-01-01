package io.github.gabrielmaierbr.nekoyobu

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.app.RemoteInput
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlin.concurrent.thread

/**
 * Continua ligado aos amigos e aos servidores com o app fechado, e avisa do que chegar. Não há um serviço
 * do Google no meio: o Android só deixa isso a quem mostra um aviso fixo. Com o app na tela, ele não aparece.
 */
class WatchService : Service() {
    @Volatile
    private var isOn = false
    private val notices by lazy { getSystemService(NotificationManager::class.java) }
    private val stamps by lazy { getSharedPreferences("avisos", MODE_PRIVATE) }

    /** Os que pus na tela, ou que a pessoa já viu, desde que o programa abriu. */
    private val known = ConcurrentHashMap<String, Long>()
    private val ringing = mutableSetOf<String>()

    /** De quem são as chamadas que tocam. */
    private var calls = emptySet<String>()
    private var hasNews = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == REFUSE) {
            val code = intent.getStringExtra(CODE).orEmpty()
            thread { Native.pickUp(code, false) }
        }
        if (intent?.action == REPLY) answer(intent)
        // Quem pediu já com o app fora da tela espera pelo aviso fixo, mesmo que ele tenha acabado de abrir.
        val needsNotice = intent == null || intent.action == REPLY || intent.getBooleanExtra(FIXED, false)
        if ((needsNotice || !isVisible) && !hold()) {
            stopSelf()
            return START_NOT_STICKY
        }
        begin()
        if (isVisible) release()
        return START_STICKY
    }

    override fun onCreate() {
        super.onCreate()
        channels()
        here = this
    }

    /** O que a pessoa escreveu no próprio aviso. Ele some, porque quem responde já leu. */
    private fun answer(intent: Intent) {
        val words = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(WORDS)?.toString().orEmpty()
        val place = intent.getStringExtra(PLACE) ?: return
        val hub = intent.getIntExtra(HUB, -1).takeIf { it >= 0 }
        // Com o celular dormindo, a resposta ainda precisa de um instante para sair.
        holder(this, "resposta").acquire(AWAKE)
        thread {
            // O Android pode ter fechado o app desde o aviso.
            Native.open(this)
            val now = Native.reply(
                words, intent.getStringExtra(CODE).orEmpty(), hub, hub?.let { intent.getLongExtra(CHANNEL, 0) },
            )
            // Enquanto ela não sai dos avisos, o Android mostraria que ainda está enviando.
            known.remove(place)
            notices.cancel(place, ALERT)
            if (!isVisible) follow(now.alerts.filter { it.place != place })
        }
    }

    /** Põe o aviso fixo: sem ele, o Android fecha o app pouco depois de sair da tela. */
    private fun hold(): Boolean {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                startForeground(ID, fixed(), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
            } else {
                startForeground(ID, fixed())
            }
        } catch (error: IllegalStateException) {
            // Reaberto pelo Android em uma hora em que ele mesmo não deixa.
            Log.w("nekoyobu", "sem o aviso fixo", error)
            return false
        }
        return true
    }

    private fun release() = stopForeground(STOP_FOREGROUND_REMOVE)

    private fun begin() {
        if (isOn) return
        isOn = true
        thread(name = "avisos") { watch() }
    }

    private fun watch() {
        // Aberto pelo Android, sem nenhuma tela antes.
        if (Native.open(this).me == null) return stopSelf()
        if (!isVisible) Native.away(true, true)
        val awake = holder(this, "avisos")
        val net = getSystemService(ConnectivityManager::class.java)
        net.registerDefaultNetworkCallback(paths)
        var hasStirred = false
        try {
            while (isOn && isWanted(this)) {
                val now = if (hasStirred) Native.stir() else Native.look()
                hasStirred = false
                if (now.me == null) break
                follow(now.alerts)
                ring(now.rings)
                // Já acordado por outra coisa: aproveita para ver se saiu uma versão nova.
                Renewal.look(this, isVisible)
                renew(now.renewal)
                val rests = now.rests
                if (isVisible || rests == null) {
                    if (!isVisible) awake.acquire(AWAKE)
                    Thread.sleep(PAUSE)
                    continue
                }
                // Nada acontecendo: o celular dorme até algo chegar, ou o despertador tocar.
                Alarm.set(this, rests)
                if (awake.isHeld) awake.release()
                while (isOn && !hasStirred) hasStirred = Native.rest(CHECK)
                awake.acquire(AWAKE)
            }
        } finally {
            if (awake.isHeld) awake.release()
            net.unregisterNetworkCallback(paths)
            Alarm.cancel(this)
        }
        (known.keys + ringing).forEach { notices.cancel(it, ALERT) }
        stopSelf()
    }

    /** Trocar de rede derruba as ligações sem avisar ninguém. */
    private val paths = object : ConnectivityManager.NetworkCallback() {
        private var last: Network? = null

        override fun onAvailable(network: Network) {
            val isOther = last != null && last != network
            last = network
            if (isOther && !isVisible) Alarm.beat(this@WatchService)
        }
    }

    override fun onDestroy() {
        isOn = false
        if (here === this) here = null
        super.onDestroy()
    }

    @Synchronized
    private fun follow(alerts: List<Alert>) {
        for (alert in alerts) {
            if (known[alert.place] == alert.stamp) continue
            val isNew = stamps.getLong(alert.place, 0) != alert.stamp
            // Com o app na tela, o número ao lado da conversa já conta.
            if (isVisible) {
                notices.cancel(alert.place, ALERT)
            } else {
                notices.notify(alert.place, ALERT, notice(alert, isNew))
            }
            known[alert.place] = alert.stamp
            if (isNew) stamps.edit().putLong(alert.place, alert.stamp).apply()
        }
        // Lido, aqui ou em outro dispositivo.
        val places = alerts.map { it.place }.toSet()
        for (place in known.keys - places) {
            notices.cancel(place, ALERT)
            known.remove(place)
        }
    }

    private fun ring(rings: List<Ring>) {
        // No carro, toca lá também, mesmo com o app na tela do celular.
        rings.firstOrNull()?.let { Line.ring(this, it) }
        for (gone in calls - rings.map { it.code }.toSet()) Line.quiet(gone)
        calls = rings.map { it.code }.toSet()
        val all = if (isVisible) emptyList() else rings
        for (ring in all) {
            if (ringing.add("ring:${ring.code}")) notices.notify("ring:${ring.code}", ALERT, notice(ring))
        }
        val now = all.map { "ring:${it.code}" }.toSet()
        for (gone in ringing - now) {
            notices.cancel(gone, ALERT)
            ringing.remove(gone)
        }
    }

    /** Uma versão nova, uma vez só para cada uma, e em silêncio. Tocado, abre o app, que a oferece no alto. */
    private fun renew(newer: Newer?) {
        if (newer == null || isVisible) {
            if (hasNews) notices.cancel(NEWER, ALERT)
            hasNews = false
            return
        }
        if (stamps.getString(NEWER, null) == newer.version) return
        stamps.edit().putString(NEWER, newer.version).apply()
        val notice = Notification.Builder(this, NEWS)
            .setSmallIcon(R.drawable.notice)
            .setContentTitle(getString(R.string.newer, newer.version))
            .setContentIntent(open("versao"))
            .setAutoCancel(true)
            .build()
        notices.notify(NEWER, ALERT, notice)
        hasNews = true
    }

    private fun open(place: String, fill: Intent.() -> Unit = {}): PendingIntent {
        // O endereço só serve para o Android não misturar um aviso com outro.
        val intent = Intent(this, MainActivity::class.java).setData(Uri.fromParts("nekoyobu", place, null)).apply(fill)
        return PendingIntent.getActivity(
            this, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
    }

    private fun fixed() = Notification.Builder(this, FIXED)
        .setSmallIcon(R.drawable.notice)
        .setContentTitle(getString(R.string.watching))
        .setContentIntent(open("inicio"))
        .setOngoing(true)
        .setShowWhen(false)
        .build()

    private fun notice(alert: Alert, isNew: Boolean): Notification {
        val channel = when (alert.about) {
            "hub" -> HUBS
            "wants" -> WANTS
            "mention" -> MENTIONS
            else -> FRIENDS
        }
        val words = if (alert.about == "wants") getString(R.string.friend_wants) else alert.text
        val builder = Notification.Builder(this, channel)
            .setSmallIcon(R.drawable.notice)
            .setContentTitle(alert.title)
            .setContentText(words)
            .setStyle(Notification.BigTextStyle().bigText(words))
            .setCategory(if (alert.about == "wants") Notification.CATEGORY_SOCIAL else Notification.CATEGORY_MESSAGE)
            .setAutoCancel(true)
            // De novo na tela sem nada novo: em silêncio.
            .setOnlyAlertOnce(!isNew)
            .setContentIntent(
                open(alert.place) {
                    putExtra(CODE, alert.code)
                    if (alert.hub != null && alert.channel != null) {
                        putExtra(HUB, alert.hub).putExtra(CHANNEL, alert.channel)
                    }
                },
            )
        if (alert.about != "wants") builder.addAction(reply(alert))
        if (alert.count > 1) builder.setNumber(alert.count).setSubText(getString(R.string.unread_count, alert.count))
        if (!isNew) builder.setGroup("lidos").setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
        alert.face?.let { Pictures.read(this, it) }?.let { builder.setLargeIcon(Icon.createWithBitmap(it)) }
        return builder.build()
    }

    /** Com a tela bloqueada, o Android pede para desbloquear antes. */
    private fun reply(alert: Alert): Notification.Action {
        val intent = Intent(this, WatchService::class.java).setAction(REPLY)
            .setData(Uri.fromParts("nekoyobu", alert.place, null)).putExtra(PLACE, alert.place).putExtra(CODE, alert.code)
        if (alert.hub != null && alert.channel != null) {
            intent.putExtra(HUB, alert.hub).putExtra(CHANNEL, alert.channel)
        }
        // É o Android que põe o texto no pedido, e para isso ele precisa poder mudá-lo.
        val changes = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        val go = PendingIntent.getForegroundService(this, 0, intent, changes or PendingIntent.FLAG_UPDATE_CURRENT)
        val words = RemoteInput.Builder(WORDS).setLabel(getString(R.string.write)).build()
        val action = Notification.Action.Builder(null, getString(R.string.reply), go).addRemoteInput(words)
            .setAllowGeneratedReplies(false)
            .setSemanticAction(Notification.Action.SEMANTIC_ACTION_REPLY)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) action.setAuthenticationRequired(true)
        return action.build()
    }

    private fun notice(ring: Ring): Notification {
        val refuse = PendingIntent.getService(
            this, 0,
            Intent(this, WatchService::class.java).setAction(REFUSE).setData(Uri.fromParts("nekoyobu", ring.code, null))
                .putExtra(CODE, ring.code),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val accept = open("atender:${ring.code}") { putExtra(PICK, ring.code).putExtra(TOKEN, token) }
        val builder = Notification.Builder(this, RINGS)
            .setSmallIcon(R.drawable.notice)
            .setContentTitle(ring.name)
            .setContentText(getString(R.string.calls_you))
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .setContentIntent(open("chamada:${ring.code}"))
        if (Line.isRinging && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Com um carro, o Android só deixa atender com o app fechado a quem mostra um aviso de telefonema.
            val who = Person.Builder().setName(ring.name).setImportant(true).build()
            builder.setStyle(Notification.CallStyle.forIncomingCall(who, refuse, accept))
                .setFullScreenIntent(open("chamada:${ring.code}"), true)
        } else {
            builder.addAction(Notification.Action.Builder(null, getString(R.string.refuse), refuse).build())
                .addAction(Notification.Action.Builder(null, getString(R.string.accept), accept).build())
        }
        return builder.build()
            // Toca até a pessoa responder.
            .apply { this.flags = this.flags or Notification.FLAG_INSISTENT }
    }

    private fun channels() {
        fun channel(id: String, name: Int, importance: Int) = NotificationChannel(id, getString(name), importance)
        val high = NotificationManager.IMPORTANCE_HIGH
        val sound = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()
        val rings = channel(RINGS, R.string.channel_rings, high).apply {
            setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE), sound)
            enableVibration(true)
        }
        val fixed = channel(FIXED, R.string.channel_fixed, NotificationManager.IMPORTANCE_LOW)
            .apply { setShowBadge(false) }
        notices.createNotificationChannels(
            listOf(
                rings,
                channel(FRIENDS, R.string.channel_friends, high),
                channel(MENTIONS, R.string.channel_mentions, high),
                channel(HUBS, R.string.channel_hubs, NotificationManager.IMPORTANCE_DEFAULT),
                channel(WANTS, R.string.channel_wants, NotificationManager.IMPORTANCE_DEFAULT),
                channel(NEWS, R.string.channel_news, NotificationManager.IMPORTANCE_LOW),
                fixed,
            ),
        )
    }

    companion object {
        const val CODE = "amigo"
        const val HUB = "servidor"
        const val CHANNEL = "canal"
        const val PICK = "atender"
        const val TOKEN = "prova"

        /** Só um aviso deste programa atende uma chamada: outro app não conhece esta palavra. */
        val token = UUID.randomUUID().toString()

        /** O app está na tela. */
        @Volatile
        var isVisible = false

        private var here: WatchService? = null

        private const val REFUSE = "recusar"
        private const val REPLY = "responder"
        private const val WORDS = "texto"
        private const val PLACE = "conversa"
        private const val ID = 2
        private const val ALERT = 3
        private const val PAUSE = 1000L
        private const val CHECK = 60_000L
        private const val AWAKE = 60_000L
        private const val RINGS = "chamadas"
        private const val FRIENDS = "amigos"
        private const val MENTIONS = "mencoes"
        private const val HUBS = "servidores"
        private const val WANTS = "pedidos"
        private const val FIXED = "ligado"
        private const val NEWS = "versoes"
        private const val NEWER = "versao"
        private const val WANTED = "avisos"

        /** Segura o processador acordado, por um tempo. */
        fun holder(context: Context, name: String): PowerManager.WakeLock =
            context.getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nekoyobu:$name")
                .apply { setReferenceCounted(false) }

        private fun saved(context: Context) = context.getSharedPreferences("telas", MODE_PRIVATE)

        fun isWanted(context: Context) = saved(context).getBoolean(WANTED, true)

        fun want(context: Context, on: Boolean) {
            saved(context).edit().putBoolean(WANTED, on).apply()
            if (on) start(context)
        }

        /** Já ligado, não muda nada. */
        fun start(context: Context) {
            if (!isWanted(context)) return
            val intent = Intent(context, WatchService::class.java)
            if (isVisible) context.startService(intent) else context.startForegroundService(intent.putExtra(FIXED, true))
        }

        /** O app saiu da tela, ou voltou a ela. Ao sair, logo: o Android só deixa pôr o aviso por um instante. */
        fun leave(on: Boolean) {
            val it = here ?: return
            if (!on) it.release() else if (it.isOn) it.hold()
        }
    }
}

/** O celular acabou de ligar, ou o app foi atualizado. */
class Starter : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED || intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            WatchService.start(context)
        }
    }
}

/** De tempos em tempos, com o celular dormindo, mostra aos servidores que ele ainda está aqui. */
class Alarm : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        next = 0
        if (!WatchService.isVisible) beat(context)
    }

    companion object {
        /** Quanto a resposta dos servidores pode demorar. */
        private const val ANSWER = 8000L

        /** Quando toca, no relógio que não para. */
        @Volatile
        private var next = 0L

        @Volatile
        private var holder: PowerManager.WakeLock? = null

        private fun ring(context: Context) = PendingIntent.getBroadcast(
            context, 0, Intent(context, Alarm::class.java), PendingIntent.FLAG_IMMUTABLE,
        )

        /** Já marcado para antes, fica como está. */
        @Synchronized
        fun set(context: Context, seconds: Long) {
            val now = SystemClock.elapsedRealtime()
            val at = now + seconds * 1000
            if (next in now..at) return
            next = at
            val clock = context.getSystemService(AlarmManager::class.java)
            val kind = AlarmManager.ELAPSED_REALTIME_WAKEUP
            // Quem deixou o app fora da economia de bateria pode marcar a hora certa.
            val isExact = Build.VERSION.SDK_INT < Build.VERSION_CODES.S || clock.canScheduleExactAlarms()
            if (isExact) {
                clock.setExactAndAllowWhileIdle(kind, at, ring(context))
            } else {
                clock.setAndAllowWhileIdle(kind, at, ring(context))
            }
        }

        @Synchronized
        fun cancel(context: Context) {
            next = 0
            context.getSystemService(AlarmManager::class.java).cancel(ring(context))
        }

        fun beat(context: Context) {
            val app = context.applicationContext
            val awake = holder ?: WatchService.holder(app, "sinal").also { holder = it }
            awake.acquire(ANSWER)
            thread { Native.beat().rests?.let { set(app, it) } }
        }
    }
}
