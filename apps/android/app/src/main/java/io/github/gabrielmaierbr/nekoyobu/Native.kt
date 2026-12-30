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

    /** Fora da tela, só fica ligado ao servidor da chamada. */
    fun away(on: Boolean) = ask("away") { put("on", on) }

    fun sit(hub: Int, channel: Long) = ask("sit") { put("hub", hub).put("channel", channel) }

    fun unlock(hub: Int, channel: Long, pin: String) =
        ask("unlock") { put("hub", hub).put("channel", channel).put("pin", pin) }

    /** Abre a conversa com este amigo. Vazio, fecha. */
    fun talk(code: String) = ask("talk") { put("code", code) }

    fun say(text: String) = ask("say") { put("text", text) }

    fun befriend(code: String) = ask("befriend") { put("code", code) }

    /** Responde a um pedido. Com `yes` falso, também desfaz a amizade. */
    fun answer(code: String, yes: Boolean) = ask("answer") { put("code", code).put("yes", yes) }

    /** Atende a chamada de um amigo, ou não. */
    fun pickUp(code: String, yes: Boolean) = ask("pick_up") { put("code", code).put("yes", yes) }

    fun prove(hub: Int, code: String) = ask("prove") { put("hub", hub).put("code", code) }

    /** Em base64. */
    fun photo() = ask("photo").photo

    fun join(invite: String, name: String) = ask("join") { put("invite", invite).put("name", name) }

    fun mute(on: Boolean) = ask("mute") { put("on", on) }

    fun deafen(on: Boolean) = ask("deafen") { put("on", on) }

    /** Espera a despedida chegar aos outros: não chamar da tela. */
    fun leave() = ask("leave")
}

data class Face(
    val name: String,
    val isMe: Boolean,
    val connected: Boolean,
    val speaking: Boolean,
    val muted: Boolean,
    val deafened: Boolean,
    val delay: Int,
)

data class Device(val name: String, val isHere: Boolean)

/** A minha conta neste celular. */
data class Me(val name: String, val id: String, val devices: List<Device>)

data class Talker(val name: String, val muted: Boolean, val deafened: Boolean, val shares: Boolean)

data class VoiceRoom(
    val id: Long,
    val name: String,
    val people: List<Talker>,
    val isLocked: Boolean,
    val isHere: Boolean,
)

/** Uma categoria, ou os canais soltos. */
data class Group(val name: String?, val rooms: List<VoiceRoom>)

data class Hub(
    val name: String,
    val standing: String,
    val online: Int,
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
    isDirect = it.getBoolean("is_direct"),
    groups = it.getJSONArray("groups").each { group ->
        Group(
            name = group.word("name"),
            rooms = group.getJSONArray("rooms").each { room ->
                VoiceRoom(
                    id = room.getLong("id"),
                    name = room.getString("name"),
                    people = room.getJSONArray("people").each { one ->
                        Talker(
                            name = one.getString("name"),
                            muted = one.getBoolean("muted"),
                            deafened = one.getBoolean("deafened"),
                            shares = one.getBoolean("shares"),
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

/** `mood` é vazio para quem está fora. */
data class Friend(
    val code: String,
    val id: String,
    val name: String,
    val bond: String,
    val mood: String?,
    val about: String,
    val unread: Int,
)

/** Uma mensagem. `at` em segundos desde 1970. */
data class Said(val isMine: Boolean, val text: String, val at: Long, val isWaiting: Boolean)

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
    val photo: String? = null,
    val hubs: List<Hub> = emptyList(),
    val friends: List<Friend> = emptyList(),
    val lines: List<Said> = emptyList(),
    val rings: List<Ring> = emptyList(),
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
                        devices = List(devices.length()) { at ->
                            val one = devices.getJSONObject(at)
                            Device(one.getString("name"), one.getBoolean("is_here"))
                        },
                    )
                },
                isBringing = it.getBoolean("is_bringing"),
                photo = it.word("photo"),
                hubs = it.getJSONArray("hubs").each(::readHub),
                friends = it.getJSONArray("friends").each { one ->
                    Friend(
                        code = one.getString("code"),
                        id = one.getString("id"),
                        name = one.getString("name"),
                        bond = one.getString("bond"),
                        mood = one.word("mood"),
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
            )
        }
    }
}
