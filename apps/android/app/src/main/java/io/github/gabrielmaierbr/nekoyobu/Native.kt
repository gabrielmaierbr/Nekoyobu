package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import android.system.Os
import android.view.Surface
import java.io.File
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** O resto do programa, em Rust. Um pedido em JSON vai, e volta como tudo está. Ver `crates/mobile`. */
object Native {
    init {
        System.loadLibrary("nekoyobu_mobile")
    }

    @JvmStatic
    private external fun call(words: String): String

    /** Onde o Rust desenha a tela ou a câmera de alguém. Com `on` falso, ele larga o lugar antes de voltar. */
    @JvmStatic
    private external fun surface(person: Long, isCamera: Boolean, surface: Surface, on: Boolean)

    /** Um quadro da minha câmera, em H.264. */
    @JvmStatic
    private external fun frame(data: ByteArray)

    /** Onde está a descrição da versão mais nova. */
    @JvmStatic
    external fun news(): String

    fun window(person: Long, isCamera: Boolean, place: Surface, on: Boolean) = surface(person, isCamera, place, on)

    fun picture(data: ByteArray) = frame(data)

    private fun ask(what: String, fill: JSONObject.() -> Unit = {}): Shown {
        val words = call(JSONObject().put("do", what).apply(fill).toString())
        turns.incrementAndGet()
        // Parado, quase sempre volta o mesmo: não há o que montar nem desenhar.
        last?.let { (old, shown) -> if (old == words) return shown }
        return Shown.read(words).also { last = words to it }
    }

    /** O último que veio, como veio. */
    @Volatile
    private var last: Pair<String, Shown>? = null

    /** Quantos pedidos já voltaram: um retrato mais velho que o de um toque não pode ficar por cima dele. */
    private val turns = AtomicInteger()

    /** Olha sem segurar a tela. Nada, se alguém pediu algo enquanto isso. */
    suspend fun glance(): Shown? = withContext(Dispatchers.Default) {
        val before = turns.get()
        look().takeIf { turns.get() == before + 1 }
    }

    fun look() = ask("look")

    /** Espera algo chegar pela rede, até tantos milésimos. O celular pode dormir enquanto isso. */
    @JvmStatic
    external fun rest(limit: Long): Boolean

    /** Chegou algo enquanto ele dormia. */
    fun stir() = ask("stir")

    /** Dá sinal de vida aos servidores. */
    fun beat() = ask("beat")

    /** A conta fica na pasta do app, fora das cópias de segurança. */
    fun open(context: Context): Shown {
        val home = context.noBackupFilesDir
        // Onde o Rust põe a chave que tranca o resto.
        Os.setenv("HOME", home.path, true)
        val key = Safe.open(home)
        isLost = key == null
        // Sem a chave, uma conta nova ficaria por cima da que está aqui.
        if (key == null) return Shown()
        reach()?.let { (long, short, rate) -> ask("reach") { put("long", long).put("short", short).put("rate", rate) } }
        return ask("open") {
            put("folder", File(home, "Data").path).put("plays", JSONArray(plays())).put("key", key)
                .put("language", Locale.getDefault().language)
        }
    }

    /** A conta está aqui, e o cofre do Android não a abriu. */
    @Volatile
    var isLost = false
        private set

    /** Tira de vez a conta que não abre mais. */
    fun wipe(context: Context): Shown {
        val home = context.noBackupFilesDir
        File(home, "Data").deleteRecursively()
        Safe.forget(home)
        return open(context)
    }

    /** `recovers`: aceita também o código de recuperação. */
    fun bring(code: String, recovers: Boolean) = ask("bring") { put("code", code).put("recovers", recovers) }

    fun create(name: String, device: String) = ask("create") { put("name", name).put("device", device) }

    fun unpack(path: String, code: String) = ask("unpack") { put("path", path).put("code", code) }

    fun export(path: String) = ask("export") { put("path", path) }

    /** Um código de recuperação na tela, e a prova de que a pessoa o salvou. */
    fun code() = ask("code")

    fun protect(code: String) = ask("protect") { put("code", code) }

    fun fold() = ask("fold")

    fun lend(name: String, code: String) = ask("lend") { put("name", name).put("code", code) }

    fun unlink(key: String, code: String) = ask("unlink") { put("key", key).put("code", code) }

    fun depart(code: String, erases: Boolean) = ask("depart") { put("code", code).put("erases", erases) }

    fun stay() = ask("stay")

    fun unseal(pin: String) = ask("unseal") { put("pin", pin) }

    /** Com `new` vazio, tira o PIN. */
    fun pin(old: String, new: String) = ask("pin") { put("old", old).put("new", new) }

    fun forget() = ask("forget")

    /** Muda o que não for nulo no meu perfil, em todos os dispositivos da conta. */
    fun wear(name: String? = null, phrase: String? = null, mood: String? = null) = ask("wear") {
        put("name", name ?: JSONObject.NULL).put("phrase", phrase ?: JSONObject.NULL).put("mood", mood ?: JSONObject.NULL)
    }

    /** A minha foto, já recortada. Vazio, tira a que há. */
    fun photo(path: String) = ask("photo") { put("path", path) }

    /** Fora da tela. Sem `listens`, só fica ligado ao servidor da chamada. */
    fun away(on: Boolean, listens: Boolean) = ask("away") { put("on", on).put("listens", listens) }

    fun sit(hub: Int, channel: Long, muted: Boolean, deafened: Boolean) = ask("sit") {
        put("hub", hub).put("channel", channel).put("muted", muted).put("deafened", deafened)
    }

    fun unlock(hub: Int, room: Room, pin: String) = ask("unlock") {
        put("hub", hub).put("channel", room.id).put("is_text", room.isText).put("pin", pin)
    }

    /** O servidor que está na tela, e o canal de texto aberto nele. */
    fun page(hub: Int?, text: Long?) = ask("page") {
        put("hub", hub ?: JSONObject.NULL).put("text", text ?: JSONObject.NULL)
    }

    /** As mensagens antes das que já vieram. */
    fun older() = ask("older")

    private fun list(files: List<Picked>) = JSONArray().apply {
        for (file in files) put(JSONObject().put("path", file.path).put("small", file.small ?: JSONObject.NULL))
    }

    /** Escreve no canal de texto aberto. */
    fun post(text: String, files: List<Picked>, reply: Long?) = ask("post") {
        put("text", text).put("files", list(files)).put("reply", reply ?: JSONObject.NULL)
    }

    /** A descrição da versão mais nova, e a assinatura: o Rust confere. */
    fun news(text: File, signature: File) = ask("news") { put("text", text.path).put("signature", signature.path) }

    fun fresh(app: File) = ask("fresh") { put("path", app.path) }

    /** Respondi ao que um comando perguntou, ou li o que ele mostrou. */
    fun openRoom(hub: Int, name: String, pin: String) = ask("open_room") { put("hub", hub).put("name", name).put("pin", pin) }

    fun closeRoom(hub: Int, channel: Long) = ask("close_room") { put("hub", hub).put("channel", channel) }

    fun pins(on: Boolean) = ask("pins") { put("on", on) }

    fun unpin(id: Long, isStaff: Boolean) = ask("unpin") { put("id", id).put("is_staff", isStaff) }

    fun settle(yes: Boolean) = ask("settle") { put("yes", yes) }

    /** Responde de um aviso, sem abrir a conversa. */
    fun reply(text: String, code: String, hub: Int?, channel: Long?) = ask("reply") {
        put("text", text).put("code", code).put("hub", hub ?: JSONObject.NULL).put("channel", channel ?: JSONObject.NULL)
    }

    /** Troca o texto de uma mensagem minha do canal aberto. */
    fun rewrite(id: Long, text: String) = ask("rewrite") { put("id", id).put("text", text) }

    fun erase(id: Long) = ask("erase") { put("id", id) }

    /** Denuncia mensagens do canal aberto, todas da mesma pessoa. */
    fun accuse(marked: Collection<Long>, reason: String) =
        ask("accuse") { put("marked", JSONArray(marked)).put("reason", reason) }

    /** Denuncia o que um amigo me escreveu, pelas horas das mensagens. */
    fun accuseFriend(key: String, marked: Collection<Long>, reason: String) =
        ask("accuse_friend") { put("key", key).put("marked", JSONArray(marked)).put("reason", reason) }

    /** Recorre do banimento da minha conta. */
    fun appeal(text: String) = ask("appeal") { put("text", text) }

    /** Bloqueia quem tem esta chave, ou desfaz. Vale em todos os aparelhos da conta. */
    fun block(key: String, name: String, on: Boolean) = ask("block") { put("key", key).put("name", name).put("on", on) }

    /** O volume de alguém da chamada, só para mim. */
    fun loudness(person: Long, percent: Int, isScreen: Boolean = false) = ask("loudness") {
        put("person", person).put("percent", percent).put("is_screen", isScreen)
    }

    /** O máximo que quero receber das telas, em linhas e em quadros por segundo. Zero: como vier. */
    fun taste(height: Int, fps: Int) = ask("taste") {
        put("height", if (height > 0) height else JSONObject.NULL).put("fps", if (fps > 0) fps else JSONObject.NULL)
    }

    /** Assiste à tela desta pessoa, ou para. Uma por vez. */
    fun watch(person: Long, on: Boolean) = ask("watch") { put("person", person).put("on", on) }

    /** Vê a câmera desta pessoa, ou não. */
    fun see(person: Long, on: Boolean) = ask("see") { put("person", person).put("on", on) }

    /** A minha câmera está no ar, com este tamanho. Zero, desligou. */
    fun camera(width: Int, height: Int, fps: Int) = ask("camera") {
        put("width", width).put("height", height).put("fps", fps)
    }

    fun musicVolume(percent: Int) = ask("music_volume") { put("percent", percent) }

    /** A letra toda apareceu na tela, ou saiu dela. */
    fun lyrics(on: Boolean) = ask("lyrics") { put("on", on) }

    /** A próxima música, ou o meu voto por ela. */
    fun skipMusic() = ask("skip_music")

    /** Toca um som do grupo para todos do canal de voz. */
    /** Dispensa o aviso do megafone deste servidor. */
    fun manage(hub: Int?) = ask("manage") { put("hub", hub ?: JSONObject.NULL) }

    /** Faz algo por um servidor de que cuido. */
    fun deed(hub: Int, deed: Deed) = ask("deed") { put("hub", hub).put("what", deed.write()) }

    fun heard(hub: Int, id: Long) = ask("heard") { put("hub", hub).put("id", id) }

    fun playSound(id: Long) = ask("play_sound") { put("id", id) }

    /** A chamada virou a barra embaixo das outras telas, ou voltou a tomar a tela. */
    fun small(on: Boolean) = ask("small") { put("on", on) }

    /** A conversa da sala em que estou está na tela, ou saiu dela. */
    fun chat(on: Boolean) = ask("chat") { put("on", on) }

    /** Escreve na sala em que estou. */
    fun tell(text: String, files: List<Picked>) = ask("tell") { put("text", text).put("files", list(files)) }

    /** Manda de novo os arquivos que não foram, ou desiste deles. */
    fun retry(yes: Boolean) = ask("retry") { put("yes", yes) }

    /** Traz um arquivo da conversa aberta. */
    fun take(key: String) = ask("take") { put("key", key) }

    /** Entra em um servidor, pelo endereço ou código dele. */
    fun enter(place: String) = ask("enter") { put("place", place) }

    fun quit(hub: Int) = ask("quit") { put("hub", hub) }

    /** Aceita as regras de um servidor. */
    fun agree(hub: Int) = ask("agree") { put("hub", hub) }

    /** Tenho 18 anos ou mais: posso ver este canal. */
    fun grow(hub: Int, channel: Long, isText: Boolean) = ask("grow") {
        put("hub", hub).put("channel", channel).put("is_text", isText)
    }

    /** Chama um amigo, para uma sala com este nome. */
    fun ring(code: String, room: String) = ask("ring") { put("code", code).put("room", room) }

    /** Abre a conversa com este amigo. Vazio, fecha. */
    fun talk(code: String) = ask("talk") { put("code", code) }

    fun say(text: String, files: List<Picked>) = ask("say") { put("text", text).put("files", list(files)) }

    /** Com `trusts`, a pessoa já disse que confia: a conversa pode ir direto. */
    fun befriend(code: String, trusts: Boolean) = ask("befriend") { put("code", code).put("trusts", trusts) }

    fun trust(code: String, on: Boolean) = ask("trust") { put("code", code).put("on", on) }

    /** Responde a um pedido. Com `yes` falso, também desfaz a amizade. */
    fun answer(code: String, yes: Boolean, trusts: Boolean = false) =
        ask("answer") { put("code", code).put("yes", yes).put("trusts", trusts) }

    /** Atende a chamada de um amigo, ou não. */
    fun pickUp(code: String, yes: Boolean) = ask("pick_up") { put("code", code).put("yes", yes) }

    fun prove(hub: Int, code: String) = ask("prove") { put("hub", hub).put("code", code) }

    fun join(invite: String, name: String, pin: String) = ask("join") {
        put("invite", invite).put("name", name).put("pin", pin)
    }

    /** Volta a uma sala da lista. */
    fun reopen(place: Place, pin: String) = ask("reopen") { put("room", place.id).put("pin", pin) }

    /** Salva a sala, ou a tira das salvas. */
    fun keep(place: Place, on: Boolean) = ask("keep") { put("room", place.id).put("on", on) }

    /** Tira a sala da lista. */
    fun drop(place: Place) = ask("drop") { put("room", place.id) }

    fun mute(on: Boolean) = ask("mute") { put("on", on) }

    fun deafen(on: Boolean) = ask("deafen") { put("on", on) }

    /** Espera a despedida chegar aos outros: não chamar da tela. */
    fun leave() = ask("leave")
}

data class Face(
    val name: String,
    val face: String?,
    val motion: String?,
    val isMe: Boolean,
    val connected: Boolean,
    val speaking: Boolean,
    val muted: Boolean,
    val deafened: Boolean,
    val delay: Int,
    /** O número da pessoa nesta chamada, e a chave que ela provou ter. */
    val id: Long,
    val key: String?,
    val volume: Int,
    /** A tela e a câmera que ela manda. */
    val screen: Feed?,
    val camera: Feed?,
    val isWatched: Boolean,
    val isSeen: Boolean,
    val screenVolume: Int,
    /** `null`: o programa dela manda a mesma tela a todos. */
    val screenFps: Int?,
    /** O arquivo de uma imagem parada da tela dela. */
    val glimpse: String?,
    /** Assisto a ela, e este celular não consegue abrir nem a menor. */
    val isDark: Boolean,
)

/** O tamanho de uma imagem que chega. */
data class Feed(val width: Int, val height: Int)

private fun JSONObject.feed(name: String) = optJSONArray(name)?.let { Feed(it.getInt(0), it.getInt(1)) }

data class Device(val name: String, val isHere: Boolean, val key: String)

/** Um código para salvar ou levar a outro dispositivo. `kind`: `recovery`, `file` ou `link`. */
data class Paper(val kind: String, val code: String, val squares: String?)

/** A minha conta neste celular. */
data class Me(
    val name: String,
    val id: String,
    val face: String?,
    val motion: String?,
    val devices: List<Device>,
    /** Este celular vincula e tira os outros. */
    val canManage: Boolean,
    /** Ou quando vai poder, em segundos desde 1970. */
    val managesFrom: Long?,
    /** Ainda sem o código de recuperação. */
    val needsCode: Boolean,
    val hasPin: Boolean,
    /** Quando a conta some, em segundos desde 1970, se pediram a exclusão. */
    val leavesAt: Long?,
    val phrase: String,
    /** O status que escolhi, como o Rust o chama. */
    val mood: String,
    val medals: List<Medal>,
)

/** Uma insígnia, pelo tipo e o número dela. */
data class Medal(val kind: Int, val number: Int)

/** Alguém em um canal de voz. `face` é o resumo da foto, como em todo lugar. */
data class Talker(
    val name: String,
    val face: String?,
    val muted: Boolean,
    val deafened: Boolean,
    val shares: Boolean,
    val isMe: Boolean,
    val onPhone: Boolean,
)

/** Um bot, e o que ele toca. */
data class Player(val name: String, val face: String?, val title: String)

/** Um canal, de texto ou de voz. */
data class Room(
    val id: Long,
    val isText: Boolean,
    val name: String,
    val banner: String?,
    val unread: Int,
    val player: Player?,
    val people: List<Talker>,
    /** A conversa de um canal de voz. */
    val talk: Long?,
    val isLocked: Boolean,
    val asksAge: Boolean,
    val isHere: Boolean,
    /** A sala de um membro, que fecha sozinha. */
    val isPassing: Boolean,
    val canClose: Boolean,
)

/** Uma categoria, ou os canais soltos de um tipo. */
data class Group(val name: String?, val isText: Boolean, val rooms: List<Room>)

/** Um arquivo de uma conversa. `path`: onde está, inteiro. `percent`: quanto já foi, ou veio. */
data class Attachment(
    val key: String,
    val name: String,
    val size: Long,
    val isPicture: Boolean,
    val picture: String?,
    val path: String?,
    val percent: Int?,
    val isGone: Boolean,
)

/** Arquivos a caminho de um canal. */
data class Sending(val text: String, val count: Int, val percent: Int, val hasFailed: Boolean)

/** O canal de voz em que estou. */
data class Here(val hub: Int, val talk: Long?, val unread: Int, val sounds: List<Jingle>)

/** Um som do grupo. */
data class Jingle(val id: Long, val name: String)

/** O que toca na chamada, e em que volume o ouço. */
data class Tune(
    val title: String,
    val by: String,
    val face: String?,
    val volume: Int,
    val skips: Boolean,
    /** O verso de agora. */
    val verse: String?,
    /** A letra toda, só com ela aberta. */
    val lyrics: Lyrics?,
)

/** `start`: quando a música começou, no relógio deste celular. */
data class Lyrics(val start: Long, val lines: List<Verse>)

/** Um verso: quando começa, e os pedaços dele, cada um com a sua hora desde o começo da música. */
data class Verse(val at: Long, val pieces: List<Pair<Long, String>>)

private fun readLyrics(it: JSONObject) = Lyrics(
    it.getLong("start"),
    it.getJSONArray("lines").let { all ->
        List(all.length()) { at ->
            val one = all.getJSONArray(at)
            val pieces = one.getJSONArray(2)
            Verse(one.getLong(0), List(pieces.length()) { pieces.getJSONArray(it).let { piece -> piece.getLong(0) to piece.getString(1) } })
        }
    },
)

/** A conversa de uma sala por convite. */
data class RoomTalk(val lines: List<Said>, val unread: Int)

data class Blocked(val key: String, val name: String)

/** O começo da mensagem a que outra responde. */
data class Quote(val name: String, val text: String)

/** O amigo que estou chamando. */
data class Calling(val name: String, val face: String?, val isRinging: Boolean)

data class Message(
    val id: Long,
    val name: String,
    val face: String?,
    val isMine: Boolean,
    val text: String,
    val at: Long,
    val files: List<Attachment>,
    val isWaiting: Boolean,
    /** A chave de quem escreveu. */
    val by: String,
    val quote: Quote?,
    val isEdited: Boolean,
    /** O texto como foi escrito, das que posso mudar. */
    val draft: String?,
    val canAnswer: Boolean,
    val canErase: Boolean,
    /** Onde há alguém marcado no texto. */
    val marks: List<IntRange>,
    val callsMe: Boolean,
)

/** Por quanto tempo, em segundos, e por quê. `left` nulo é para sempre. */
data class Banned(
    val left: Long?,
    val why: Int,
    val hasAppealed: Boolean,
    val isSending: Boolean,
    val hasFailed: Boolean,
)

/** O canal de texto aberto. */
data class TextTalk(
    val name: String,
    val messages: List<Message>,
    val canWrite: Boolean,
    val isReady: Boolean,
    val hasMore: Boolean,
    val asksAge: Boolean,
    /** O maior arquivo que o servidor aceita. Zero, não disse. */
    val most: Long,
    val sending: Sending?,
    /** Os comandos que posso dar aqui. */
    val orders: List<Order>,
    /** Por que o último não foi. */
    val wrong: String?,
    /** Banir esta pessoa, e apagar o que ela escreveu? */
    val asks: String?,
    val about: Someone?,
    /** O que está fixado, com a lista aberta. */
    val pins: Pins?,
)

/** `staff`: os lembretes que só a administração lê. */
data class Pins(val staff: List<Note>, val here: List<Note>, val canDrop: Boolean)

data class Note(val id: Long, val name: String, val text: String, val at: Long)

/** Uma versão nova do app. `isReady`: já está aqui, inteira e conferida. */
data class Newer(val version: String, val place: String, val size: Long, val isReady: Boolean)

class Order(val name: String, val parts: String, val about: String)

/** O que se quis saber de alguém do servidor. `since` em segundos, e nada para quem não está mais nele. */
class Someone(
    val name: String,
    val only: Boolean,
    val isWaiting: Boolean,
    val since: Long?,
    val grades: List<String>,
    val past: List<Pair<String, Long>>,
)

/** O aviso da administração. */
data class Shout(val id: Long, val text: String, val by: String)

data class Hub(
    /** Continua o mesmo quando a ordem muda. */
    val id: String,
    val name: String,
    val standing: String,
    val online: Int,
    val image: String?,
    val banner: String?,
    val unread: Int,
    val isDirect: Boolean,
    val groups: List<Group>,
    /** As regras, enquanto não as aceito. */
    val order: String?,
    val shout: Shout?,
    val isMine: Boolean,
    /** Cuido de algo nele. */
    val canManage: Boolean,
    val canOpenRoom: Boolean,
    val trouble: String?,
) {
    val isOpen get() = standing == "open"
}

/** O que se pede em Gerenciar, como em `crates/mobile/src/hubs/manage.rs`. */
class Deed(private val name: String, private vararg val fields: Pair<String, Any?>) {
    fun write() = JSONObject().put("deed", name).apply {
        for ((field, value) in fields) {
            when (value) {
                null -> put(field, JSONObject.NULL)
                is List<*> -> put(field, JSONArray(value))
                else -> put(field, value)
            }
        }
    }
}

data class Way(val id: Long, val name: String)

/** Alguém na lista de membros, ou à porta. */
data class Human(
    val key: String,
    val name: String,
    val face: String?,
    val role: String,
    val isOnline: Boolean,
    val grades: List<Long>,
    val canRule: Boolean,
    val canGrant: Boolean,
    val canRaise: Boolean,
    val isPunished: Boolean,
    val isHushed: Boolean,
    val voice: String?,
    val ways: List<Way>,
)

/** O máximo das telas. Zero, sem limite. */
data class Ceiling(val height: Int, val fps: Int)

private fun readCeiling(it: JSONObject) = Ceiling(it.getInt("height"), it.getInt("fps"))

data class Badge(val id: Long, val name: String, val color: Int, val powers: List<String>)

data class Pass(val code: String, val link: String, val until: Long?, val left: Int?, val grade: String?)

data class Spot(val id: Long, val isText: Boolean, val name: String)

data class Complaint(
    val id: Long,
    val at: Long,
    val by: String,
    val about: String,
    val place: String,
    val text: String,
    val reason: String,
)

/** A tela de Gerenciar de um servidor. */
data class Desk(
    val name: String,
    val image: String?,
    val canChannels: Boolean,
    val isAdmin: Boolean,
    val waiting: List<Human>,
    val members: List<Human>,
    val grades: List<Badge>,
    val banned: List<Human>,
    val invites: List<Pass>,
    val hasInvites: Boolean,
    /** `null` quando não cabe a mim. */
    val approval: Boolean?,
    val channels: List<Spot>,
    /** Os membros podem abrir salas de voz. `null` quando não cabe a mim. */
    val rooms: Boolean?,
    /** O que o servidor confere por si. `null` quando não cabe a mim, ou não vale nele. */
    val adultFor: List<Long>?,
    val arrivals: Int?,
    val age: Int?,
    val share: Int?,
    val previews: Boolean?,
    val screens: Ceiling?,
    val ceilings: List<Ceiling>,
    val rules: String?,
    val shout: String?,
    val hasMegaphone: Boolean,
    val reports: List<Complaint>,
)

private fun readHuman(it: JSONObject) = Human(
    key = it.getString("key"),
    name = it.getString("name"),
    face = it.word("face"),
    role = it.getString("role"),
    isOnline = it.getBoolean("is_online"),
    grades = it.getJSONArray("grades").let { all -> List(all.length(), all::getLong) },
    canRule = it.getBoolean("can_rule"),
    canGrant = it.getBoolean("can_grant"),
    canRaise = it.getBoolean("can_raise"),
    isPunished = it.getBoolean("is_punished"),
    isHushed = it.getBoolean("is_hushed"),
    voice = it.word("voice"),
    ways = it.getJSONArray("ways").each { way -> Way(way.getLong("id"), way.getString("name")) },
)

private fun readDesk(it: JSONObject) = Desk(
    name = it.getString("name"),
    image = it.word("image"),
    canChannels = it.getBoolean("can_channels"),
    isAdmin = it.getBoolean("is_admin"),
    waiting = it.getJSONArray("waiting").each(::readHuman),
    members = it.getJSONArray("members").each(::readHuman),
    grades = it.getJSONArray("grades").each { one ->
        val powers = one.getJSONArray("powers")
        Badge(one.getLong("id"), one.getString("name"), one.getInt("color"), List(powers.length(), powers::getString))
    },
    banned = it.getJSONArray("banned").each(::readHuman),
    invites = it.getJSONArray("invites").each { one ->
        Pass(one.getString("code"), one.getString("link"), one.number("until"), one.number("left")?.toInt(), one.word("grade"))
    },
    hasInvites = it.getBoolean("has_invites"),
    approval = if (it.isNull("approval")) null else it.getBoolean("approval"),
    rooms = if (it.isNull("rooms")) null else it.getBoolean("rooms"),
    adultFor = it.optJSONArray("adult_for")?.let { all -> List(all.length()) { at -> all.getLong(at) } },
    arrivals = it.number("arrivals")?.toInt(),
    age = it.number("age")?.toInt(),
    share = it.number("share")?.toInt(),
    previews = if (it.isNull("previews")) null else it.getBoolean("previews"),
    screens = it.optJSONObject("screens")?.let(::readCeiling),
    ceilings = it.getJSONArray("ceilings").each(::readCeiling),
    channels = it.getJSONArray("channels").each { one ->
        Spot(one.getLong("id"), one.getBoolean("is_text"), one.getString("name"))
    },
    rules = it.word("rules"),
    shout = it.word("shout"),
    hasMegaphone = it.getBoolean("has_megaphone"),
    reports = it.getJSONArray("reports").each { one ->
        Complaint(
            id = one.getLong("id"),
            at = one.getLong("at"),
            by = one.getString("by"),
            about = one.getString("about"),
            place = one.getString("place"),
            text = one.getString("text"),
            reason = one.getString("reason"),
        )
    },
)

private fun <T> JSONArray.each(read: (JSONObject) -> T) = List(length()) { read(getJSONObject(it)) }

private fun JSONObject.word(name: String) = if (isNull(name)) null else getString(name)

private fun JSONObject.number(name: String) = if (isNull(name)) null else getLong(name)

private fun readHub(it: JSONObject) = Hub(
    id = it.getString("id"),
    name = it.getString("name"),
    standing = it.getString("standing"),
    online = it.getInt("online"),
    image = it.word("image"),
    banner = it.word("banner"),
    unread = it.getInt("unread"),
    isDirect = it.getBoolean("is_direct"),
    groups = it.getJSONArray("groups").each { group ->
        Group(
            name = group.word("name"),
            isText = group.word("kind") == "text",
            rooms = group.getJSONArray("rooms").each { room ->
                Room(
                    id = room.getLong("id"),
                    isText = room.getString("kind") == "text",
                    name = room.getString("name"),
                    banner = room.word("banner"),
                    unread = room.getInt("unread"),
                    player = room.optJSONObject("player")?.let {
                        Player(it.getString("name"), it.word("face"), it.getString("title"))
                    },
                    people = room.getJSONArray("people").each { one ->
                        Talker(
                            name = one.getString("name"),
                            face = one.word("face"),
                            muted = one.getBoolean("muted"),
                            deafened = one.getBoolean("deafened"),
                            shares = one.getBoolean("shares"),
                            isMe = one.getBoolean("is_me"),
                            onPhone = one.getBoolean("on_phone"),
                        )
                    },
                    talk = room.number("talk"),
                    isLocked = room.getBoolean("is_locked"),
                    asksAge = room.getBoolean("asks_age"),
                    isHere = room.getBoolean("is_here"),
                    isPassing = room.getBoolean("is_passing"),
                    canClose = room.getBoolean("can_close"),
                )
            },
        )
    },
    order = it.word("order"),
    shout = it.optJSONObject("shout")?.let { Shout(it.getLong("id"), it.getString("text"), it.getString("by")) },
    isMine = it.getBoolean("is_mine"),
    canManage = it.getBoolean("can_manage"),
    canOpenRoom = it.getBoolean("can_open_room"),
    trouble = it.word("trouble"),
)

private fun readFile(it: JSONObject) = Attachment(
    key = it.getString("key"),
    name = it.getString("name"),
    size = it.getLong("size"),
    isPicture = it.getBoolean("is_picture"),
    picture = it.word("picture"),
    path = it.word("path"),
    percent = it.number("percent")?.toInt(),
    isGone = it.getBoolean("is_gone"),
)

private fun readTalk(it: JSONObject) = TextTalk(
    name = it.getString("name"),
    messages = it.getJSONArray("messages").each { one ->
        Message(
            id = one.getLong("id"),
            name = one.getString("name"),
            face = one.word("face"),
            isMine = one.getBoolean("is_mine"),
            text = one.getString("text"),
            at = one.getLong("at"),
            files = one.getJSONArray("files").each(::readFile),
            isWaiting = one.getBoolean("is_waiting"),
            by = one.getString("by"),
            quote = one.optJSONObject("quote")?.let { Quote(it.getString("name"), it.getString("text")) },
            isEdited = one.getBoolean("is_edited"),
            draft = one.word("draft"),
            canAnswer = one.getBoolean("can_answer"),
            canErase = one.getBoolean("can_erase"),
            marks = one.getJSONArray("marks").let { all ->
                List(all.length()) { all.getJSONArray(it).let { mark -> mark.getInt(0) until mark.getInt(1) } }
            },
            callsMe = one.getBoolean("calls_me"),
        )
    },
    canWrite = it.getBoolean("can_write"),
    isReady = it.getBoolean("is_ready"),
    hasMore = it.getBoolean("has_more"),
    asksAge = it.getBoolean("asks_age"),
    most = it.getLong("most"),
    sending = it.optJSONObject("sending")?.let { one ->
        Sending(one.getString("text"), one.getInt("count"), one.getInt("percent"), one.getBoolean("has_failed"))
    },
    orders = it.getJSONArray("orders").each { one ->
        Order(one.getString("name"), one.getString("parts"), one.getString("about"))
    },
    wrong = it.getJSONObject("slip").word("wrong"),
    asks = it.getJSONObject("slip").word("asks"),
    about = it.getJSONObject("slip").optJSONObject("about")?.let { one ->
        Someone(
            name = one.getString("name"),
            only = one.getBoolean("only"),
            isWaiting = one.getBoolean("is_waiting"),
            since = if (one.isNull("since")) null else one.getLong("since"),
            grades = one.getJSONArray("grades").let { all -> List(all.length()) { all.getString(it) } },
            past = one.getJSONArray("past").let { all ->
                List(all.length()) { all.getJSONArray(it).let { told -> told.getString(0) to told.getLong(1) } }
            },
        )
    },
    pins = it.optJSONObject("pins")?.let { one -> Pins(one.notes("staff"), one.notes("here"), one.getBoolean("can_drop")) },
)

private fun JSONObject.notes(name: String) = getJSONArray(name).each {
    Note(it.getLong("id"), it.getString("name"), it.getString("text"), it.getLong("at"))
}

/** O que há por ler. `stamp` muda a cada mensagem nova. */
data class Alert(
    val place: String,
    val about: String,
    val title: String,
    val text: String,
    val face: String?,
    val count: Int,
    val stamp: Long,
    val code: String,
    val hub: Int?,
    val channel: Long?,
)

private fun readAlert(it: JSONObject) = Alert(
    place = it.getString("place"),
    about = it.getString("about"),
    title = it.getString("title"),
    text = it.getString("text"),
    face = it.word("face"),
    count = it.getInt("count"),
    stamp = it.getLong("stamp"),
    code = it.getString("code"),
    hub = if (it.isNull("hub")) null else it.getInt("hub"),
    channel = if (it.isNull("channel")) null else it.getLong("channel"),
)

/** `mood` é vazio para quem está fora. */
data class Friend(
    val code: String,
    val id: String,
    val key: String,
    val name: String,
    val bond: String,
    val face: String?,
    val mood: String?,
    val onPhone: Boolean,
    val about: String,
    val unread: Int,
    val isTrusted: Boolean,
    /** Só falta confiar nela para conversar. */
    val needsTrust: Boolean,
)

/** Uma mensagem. `at` em segundos desde 1970. */
data class Said(
    val isMine: Boolean,
    val text: String,
    val at: Long,
    val isWaiting: Boolean,
    val file: Attachment?,
    /** Em uma sala, quem escreveu. */
    val name: String,
    val face: String?,
    val by: String?,
    val isPrivate: Boolean,
)

private fun readSaid(one: JSONObject) = Said(
    isMine = one.getBoolean("is_mine"),
    text = one.getString("text"),
    at = one.getLong("at"),
    isWaiting = one.getBoolean("is_waiting"),
    file = one.optJSONObject("file")?.let(::readFile),
    name = one.getString("name"),
    face = one.word("face"),
    by = one.word("by"),
    isPrivate = one.getBoolean("is_private"),
)

/** Uma sala em que já estive. */
data class Place(
    val id: String,
    val name: String,
    val people: List<String>,
    val last: Long,
    val isSaved: Boolean,
    val isDirect: Boolean,
)

private fun readPlace(it: JSONObject) = Place(
    id = it.getString("id"),
    name = it.getString("name"),
    people = it.getJSONArray("people").let { all -> List(all.length(), all::getString) },
    last = it.getLong("last"),
    isSaved = it.getBoolean("is_saved"),
    isDirect = it.getBoolean("is_direct"),
)

/** Um amigo me chama para uma sala. */
data class Ring(val code: String, val name: String, val room: String)

data class Shown(
    val stage: String = "home",
    val room: String = "",
    val people: List<Face> = emptyList(),
    val muted: Boolean = false,
    val deafened: Boolean = false,
    val hasMicrophone: Boolean = false,
    val trouble: String? = null,
    val me: Me? = null,
    val isBringing: Boolean = false,
    /** Falta o PIN da conta. */
    val isLocked: Boolean = false,
    /** Quantos segundos esperar para tentar o PIN de novo. */
    val pinWait: Int? = null,
    /** O celular pode dormir: o próximo sinal de vida é daqui a tantos segundos. */
    val rests: Long? = null,
    val paper: Paper? = null,
    val isLending: Boolean = false,
    val hubs: List<Hub> = emptyList(),
    val talk: TextTalk? = null,
    /** A tela de Gerenciar, enquanto está aberta. */
    val desk: Desk? = null,
    val friends: List<Friend> = emptyList(),
    val lines: List<Said> = emptyList(),
    val rings: List<Ring> = emptyList(),
    val alerts: List<Alert> = emptyList(),
    /** A sala em que estou por outro dispositivo. */
    val elsewhere: String? = null,
    /** As salvas, e depois as recentes. */
    val rooms: List<Place> = emptyList(),
    /** O servidor em que acabei de pedir para entrar. */
    val entered: Int? = null,
    val here: Here? = null,
    val calling: Calling? = null,
    val chat: RoomTalk? = null,
    val tune: Tune? = null,
    val blocked: List<Blocked> = emptyList(),
    /** O que os outros pedem da minha câmera, com ela no ar. */
    val camera: Wish? = null,
    val renewal: Newer? = null,
    /** A minha conta está banida do programa. */
    val banned: Banned? = null,
    /** Há uma equipe do Nekoyobu para receber denúncias. */
    val hasCrew: Boolean = false,
) {
    val isHome get() = stage == "home"

    companion object {
        fun read(words: String): Shown {
            val it = JSONObject(words)
            val people = it.getJSONArray("people")
            return Shown(
                stage = it.getString("stage"),
                room = it.getString("room"),
                people = List(people.length()) { at ->
                    val one = people.getJSONObject(at)
                    Face(
                        name = one.getString("name"),
                        face = one.word("face"),
                        motion = one.word("motion"),
                        isMe = one.getBoolean("is_me"),
                        connected = one.getBoolean("connected"),
                        speaking = one.getBoolean("speaking"),
                        muted = one.getBoolean("muted"),
                        deafened = one.getBoolean("deafened"),
                        delay = one.getInt("delay"),
                        id = one.getLong("id"),
                        key = one.word("key"),
                        volume = one.getInt("volume"),
                        screen = one.feed("screen"),
                        camera = one.feed("camera"),
                        isWatched = one.getBoolean("is_watched"),
                        isSeen = one.getBoolean("is_seen"),
                        screenVolume = one.getInt("screen_volume"),
                        screenFps = one.number("screen_fps")?.toInt(),
                        glimpse = one.word("glimpse"),
                        isDark = one.getBoolean("is_dark"),
                    )
                },
                muted = it.getBoolean("muted"),
                deafened = it.getBoolean("deafened"),
                hasMicrophone = it.getBoolean("has_microphone"),
                trouble = if (it.isNull("trouble")) null else it.getString("trouble"),
                me = it.optJSONObject("me")?.let { me ->
                    val devices = me.getJSONArray("devices")
                    Me(
                        name = me.getString("name"),
                        id = me.getString("id"),
                        face = me.word("face"),
                        motion = me.word("motion"),
                        devices = List(devices.length()) { at ->
                            val one = devices.getJSONObject(at)
                            Device(one.getString("name"), one.getBoolean("is_here"), one.getString("key"))
                        },
                        canManage = me.getBoolean("can_manage"),
                        managesFrom = me.number("manages_from"),
                        needsCode = me.getBoolean("needs_code"),
                        hasPin = me.getBoolean("has_pin"),
                        leavesAt = me.number("leaves_at"),
                        phrase = me.getString("phrase"),
                        mood = me.getString("mood"),
                        medals = me.getJSONArray("medals").let { all ->
                            List(all.length()) { at -> all.getJSONObject(at).let { Medal(it.getInt("kind"), it.getInt("number")) } }
                        },
                    )
                },
                isBringing = it.getBoolean("is_bringing"),
                isLocked = it.getBoolean("is_locked"),
                pinWait = it.number("pin_wait")?.toInt(),
                rests = it.number("rests"),
                paper = it.optJSONObject("paper")?.let { one ->
                    Paper(one.getString("kind"), one.getString("code"), one.word("squares"))
                },
                isLending = it.getBoolean("is_lending"),
                hubs = it.getJSONArray("hubs").each(::readHub),
                talk = it.optJSONObject("talk")?.let(::readTalk),
                desk = it.optJSONObject("desk")?.let(::readDesk),
                friends = it.getJSONArray("friends").each { one ->
                    Friend(
                        code = one.getString("code"),
                        id = one.getString("id"),
                        key = one.getString("key"),
                        name = one.getString("name"),
                        bond = one.getString("bond"),
                        face = one.word("face"),
                        mood = one.word("mood"),
                        onPhone = one.getBoolean("on_phone"),
                        about = one.getString("about"),
                        unread = one.getInt("unread"),
                        isTrusted = one.getBoolean("is_trusted"),
                        needsTrust = one.getBoolean("needs_trust"),
                    )
                },
                lines = it.getJSONArray("lines").each(::readSaid),
                rings = it.getJSONArray("rings").each { one ->
                    Ring(one.getString("code"), one.getString("name"), one.getString("room"))
                },
                alerts = it.getJSONArray("alerts").each(::readAlert),
                elsewhere = it.word("elsewhere"),
                rooms = it.getJSONArray("rooms").each(::readPlace),
                entered = it.number("entered")?.toInt(),
                here = it.optJSONObject("here")?.let { one ->
                    val sounds = one.getJSONArray("sounds").each { Jingle(it.getLong("id"), it.getString("name")) }
                    Here(one.getInt("hub"), one.number("talk"), one.getInt("unread"), sounds)
                },
                calling = it.optJSONObject("calling")?.let { one ->
                    Calling(one.getString("name"), one.word("face"), one.getBoolean("is_ringing"))
                },
                chat = it.optJSONObject("chat")?.let { one ->
                    RoomTalk(one.getJSONArray("lines").each(::readSaid), one.getInt("unread"))
                },
                tune = it.optJSONObject("tune")?.let { one ->
                    Tune(
                        one.getString("title"),
                        one.getString("by"),
                        one.word("face"),
                        one.getInt("volume"),
                        one.getBoolean("skips"),
                        one.word("verse"),
                        one.optJSONObject("lyrics")?.let(::readLyrics),
                    )
                },
                blocked = it.getJSONArray("blocked").each { one -> Blocked(one.getString("key"), one.getString("name")) },
                camera = it.optJSONObject("camera")?.let { one ->
                    Wish(one.getBoolean("is_watched"), one.getInt("bitrate"), one.getInt("keyframes"))
                },
                renewal = it.optJSONObject("renewal")?.let { one ->
                    Newer(one.getString("version"), one.getString("place"), one.getLong("size"), one.getBoolean("is_ready"))
                },
                banned = it.optJSONObject("banned")?.let { one ->
                    Banned(
                        left = if (one.isNull("left")) null else one.getLong("left"),
                        why = one.getInt("why"),
                        hasAppealed = one.getBoolean("has_appealed"),
                        isSending = one.getBoolean("is_sending"),
                        hasFailed = one.getBoolean("has_failed"),
                    )
                },
                hasCrew = it.getBoolean("has_crew"),
            )
        }
    }
}
