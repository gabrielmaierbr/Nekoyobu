package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import android.system.Os
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** O resto do programa, em Rust. Um pedido em JSON vai, e volta como tudo está. Ver `crates/mobile`. */
object Native {
    init {
        System.loadLibrary("nekoyobu_mobile")
    }

    @JvmStatic
    private external fun call(words: String): String

    private fun ask(what: String, fill: JSONObject.() -> Unit = {}) =
        Shown.read(call(JSONObject().put("do", what).apply(fill).toString()))

    fun look() = ask("look")

    /** A conta fica na pasta do app, fora das cópias de segurança. */
    fun open(context: Context): Shown {
        val home = context.noBackupFilesDir
        // Onde o Rust põe a chave que tranca o resto.
        Os.setenv("HOME", home.path, true)
        return ask("open") { put("folder", File(home, "Data").path) }
    }

    fun bring(code: String) = ask("bring") { put("code", code) }

    fun forget() = ask("forget")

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

    /** Escreve no canal de texto aberto. */
    fun post(text: String) = ask("post") { put("text", text) }

    /** Abre a conversa com este amigo. Vazio, fecha. */
    fun talk(code: String) = ask("talk") { put("code", code) }

    fun say(text: String) = ask("say") { put("text", text) }

    fun befriend(code: String) = ask("befriend") { put("code", code) }

    /** Responde a um pedido. Com `yes` falso, também desfaz a amizade. */
    fun answer(code: String, yes: Boolean) = ask("answer") { put("code", code).put("yes", yes) }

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
)

data class Device(val name: String, val isHere: Boolean)

/** A minha conta neste celular. */
data class Me(
    val name: String,
    val id: String,
    val face: String?,
    val motion: String?,
    val devices: List<Device>,
)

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
    val isLocked: Boolean,
    val isHere: Boolean,
)

/** Uma categoria, ou os canais soltos de um tipo. */
data class Group(val name: String?, val isText: Boolean, val rooms: List<Room>)

data class Attachment(val name: String, val size: Long, val isPicture: Boolean, val picture: String?)

data class Message(
    val id: Long,
    val name: String,
    val face: String?,
    val isMine: Boolean,
    val text: String,
    val at: Long,
    val files: List<Attachment>,
    val isWaiting: Boolean,
)

/** O canal de texto aberto. */
data class TextTalk(
    val name: String,
    val messages: List<Message>,
    val canWrite: Boolean,
    val isReady: Boolean,
    val hasMore: Boolean,
)

data class Hub(
    val name: String,
    val standing: String,
    val online: Int,
    val image: String?,
    val banner: String?,
    val unread: Int,
    val isDirect: Boolean,
    val groups: List<Group>,
    val trouble: String?,
) {
    val isOpen get() = standing == "open"
}

private fun <T> JSONArray.each(read: (JSONObject) -> T) = List(length()) { read(getJSONObject(it)) }

private fun JSONObject.word(name: String) = if (isNull(name)) null else getString(name)

private fun readHub(it: JSONObject) = Hub(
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
                    isLocked = room.getBoolean("is_locked"),
                    isHere = room.getBoolean("is_here"),
                )
            },
        )
    },
    trouble = it.word("trouble"),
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
            files = one.getJSONArray("files").each { file ->
                Attachment(
                    name = file.getString("name"),
                    size = file.getLong("size"),
                    isPicture = file.getBoolean("is_picture"),
                    picture = file.word("picture"),
                )
            },
            isWaiting = one.getBoolean("is_waiting"),
        )
    },
    canWrite = it.getBoolean("can_write"),
    isReady = it.getBoolean("is_ready"),
    hasMore = it.getBoolean("has_more"),
)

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
    val name: String,
    val bond: String,
    val face: String?,
    val mood: String?,
    val onPhone: Boolean,
    val about: String,
    val unread: Int,
)

/** Uma mensagem. `at` em segundos desde 1970. */
data class Said(val isMine: Boolean, val text: String, val at: Long, val isWaiting: Boolean)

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
    val hubs: List<Hub> = emptyList(),
    val talk: TextTalk? = null,
    val friends: List<Friend> = emptyList(),
    val lines: List<Said> = emptyList(),
    val rings: List<Ring> = emptyList(),
    val alerts: List<Alert> = emptyList(),
    /** A sala em que estou por outro dispositivo. */
    val elsewhere: String? = null,
    /** As salvas, e depois as recentes. */
    val rooms: List<Place> = emptyList(),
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
                            Device(one.getString("name"), one.getBoolean("is_here"))
                        },
                    )
                },
                isBringing = it.getBoolean("is_bringing"),
                hubs = it.getJSONArray("hubs").each(::readHub),
                talk = it.optJSONObject("talk")?.let(::readTalk),
                friends = it.getJSONArray("friends").each { one ->
                    Friend(
                        code = one.getString("code"),
                        id = one.getString("id"),
                        name = one.getString("name"),
                        bond = one.getString("bond"),
                        face = one.word("face"),
                        mood = one.word("mood"),
                        onPhone = one.getBoolean("on_phone"),
                        about = one.getString("about"),
                        unread = one.getInt("unread"),
                    )
                },
                lines = it.getJSONArray("lines").each { one ->
                    Said(
                        isMine = one.getBoolean("is_mine"),
                        text = one.getString("text"),
                        at = one.getLong("at"),
                        isWaiting = one.getBoolean("is_waiting"),
                    )
                },
                rings = it.getJSONArray("rings").each { one ->
                    Ring(one.getString("code"), one.getString("name"), one.getString("room"))
                },
                alerts = it.getJSONArray("alerts").each(::readAlert),
                elsewhere = it.word("elsewhere"),
                rooms = it.getJSONArray("rooms").each(::readPlace),
            )
        }
    }
}
