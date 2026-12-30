package io.github.gabrielmaierbr.nekoyobu

import android.content.Context
import android.system.Os
import java.io.File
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
                photo = if (it.isNull("photo")) null else it.getString("photo"),
            )
        }
    }
}
