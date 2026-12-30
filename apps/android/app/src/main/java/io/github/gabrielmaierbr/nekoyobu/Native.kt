package io.github.gabrielmaierbr.nekoyobu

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

data class Shown(
    val stage: String = "home",
    val room: String = "",
    val people: List<Face> = emptyList(),
    val muted: Boolean = false,
    val deafened: Boolean = false,
    val hasMicrophone: Boolean = false,
    val trouble: String? = null,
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
            )
        }
    }
}
