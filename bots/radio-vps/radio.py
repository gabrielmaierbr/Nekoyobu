"""Rádio do canal de voz, com o Aeri. Os comandos valem em qualquer canal de texto, para quem está em um
de voz: a resposta vai para onde se escreveu, e as músicas aparecem na conversa da chamada. Quem administra o
servidor pode deixar um canal só para ela, em Gerenciar, Bots: aí tudo fica nele. Lá também escolhe quem liga,
quem pede e quem controla.

    !radio            liga a rádio para quem escreveu, que passa a mandar nela. De novo, desliga
    !joingroup        só quem ligou: toca no canal de voz dele, para todos
    !tocar <nome>     põe na fila a música do YouTube Music com esse nome, ou a de um link dele
    !buscar <nome>    mostra cinco, e !tocar 2 escolhe
    !pular            um voto: pula quando mais da metade do canal quiser. Sem outra na fila, é o mesmo que !parar
    !parar            interrompe a música, que não volta. Quem a pediu, na hora. Os outros votam
    !fila
    !pausar           só quem ligou

O Aeri já precisa estar aberto neste computador, com o controle remoto ligado. Ver `entrar.sh`.
"""

import base64
import json
import os
import queue
import re
import socket
import struct
import sys
import threading
import time
import unicodedata
import urllib.request
from concurrent.futures import ThreadPoolExecutor

from base import do, events, log

PLACE = ("127.0.0.1", 26540)
SOUND = json.loads(os.environ.get("RADIO_SOM", '["-f","pulse","-i","radio.monitor"]'))
LINK = re.compile(r"https://music\.youtube\.com/watch\?(?:[^#\s]*&)?v=([A-Za-z0-9_-]{11})(?:[&#]\S*)?")
MOST = 30
# O que diz que não é a gravação original. Quem escreve uma destas quer mesmo essa.
COPIES = (
    "karaoke", "cover", "covers", "tribute", "tributo", "originally", "made famous", "in the style",
    "instrumental", "playback", "lullaby", "nightcore", "slowed", "sped up", "speed up", "reverb",
    "8 bit", "8bit", "mashup", "remix", "made popular", "backing", "ringtone", "as made",
)
# Os mesmos comandos, em inglês e em espanhol.
OTHERS = {
    "!play": "!tocar", "!search": "!buscar", "!skip": "!pular", "!saltar": "!pular", "!queue": "!fila",
    "!aeri": "!radio", "!rádio": "!radio", "!cola": "!fila", "!pause": "!pausar", "!stop": "!parar", "!detener": "!parar",
}
# Com mais de uma rádio, cada uma cuida só do seu canal de voz, pelo nome.
ONLY = os.environ.get("RADIO_CANAL", "")
# O que cada um pode, em um servidor que ainda não deixa escolher.
ALL = {"start": True, "ask": True, "control": False, "votes": True}
# Sem ninguém no canal por este tempo, ou calada por este, pausada ou sem fila, ela se desliga. Em segundos.
EMPTY, IDLE = 5 * 60, 30 * 60


def plain(text):
    text = unicodedata.normalize("NFD", text.lower())
    return "".join(it for it in text if not unicodedata.combining(it))


def words_of(text):
    text = plain(text).replace("'", "").replace("’", "")
    return " ".join("".join(it if it.isalnum() else " " for it in text).split())


def has(text, words):
    return f" {words} " in f" {text} "


def plays(text):
    """“Tocou 2,7 mil vezes”, em número."""
    found = re.search(r"([\d.,]+)\s*(mil|mi|bi)?", text)
    if not found:
        return 0
    try:
        number = float(found[1].replace(".", "").replace(",", "."))
    except ValueError:
        return 0
    return int(number * {"mil": 1e3, "mi": 1e6, "bi": 1e9}.get(found[2], 1))


def search(words):
    """As músicas com esse nome, a original na frente: (id, nome, artista, vezes). None se o site não respondeu.

    Com o artista na frente do nome, às vezes ele só devolve cópias: pergunta também em outras ordens."""
    parts = words.split()
    ways = [words] + [" ".join(parts[-turn:] + parts[:-turn]) for turn in range(1, min(len(parts), 3))]
    with ThreadPoolExecutor(3) as pool:
        answers = [it for it in pool.map(ask_site, ways) if it is not None]
    if not answers:
        return None
    found = list({it[0]: it for answer in reversed(answers) for it in answer}.values())
    asked = words_of(words)

    def rank(it):
        """Todas as palavras, sem ser uma cópia, com o nome pedido, e a mais tocada."""
        whole, title = words_of(f"{it[1]} {it[2]}"), words_of(re.split(r"[(\[]", it[1])[0] or it[1])
        return (
            sum(not has(whole, word) for word in asked.split()),
            any(has(whole, copy) and not has(asked, copy) for copy in COPIES),
            not set(title.split()) <= set(asked.split()),
            -it[3],
        )

    return sorted(found, key=rank)


def ask_site(words):
    client = {"clientName": "WEB_REMIX", "clientVersion": "1.20261201.01.00", "hl": "pt", "gl": "BR"}
    body = {"context": {"client": client}, "query": words[:100], "params": "EgWKAQIIAWoKEAkQBRAKEAMQBA=="}
    ask = urllib.request.Request(
        "https://music.youtube.com/youtubei/v1/search?prettyPrint=false",
        json.dumps(body).encode(),
        {"Content-Type": "application/json", "Origin": "https://music.youtube.com", "User-Agent": "Mozilla/5.0"},
    )
    try:
        with urllib.request.urlopen(ask, timeout=8) as answer:
            data = json.loads(answer.read(4 << 20))
    except (OSError, ValueError):
        return None
    found = []

    def walk(it):
        if isinstance(it, dict):
            item = it.get("musicResponsiveListItemRenderer")
            if item is None:
                for inner in it.values():
                    walk(inner)
                return
            song = item.get("playlistItemData", {}).get("videoId")
            texts = [
                "".join(run.get("text", "") for run in column.get("musicResponsiveListItemFlexColumnRenderer", {}).get("text", {}).get("runs", []))
                for column in item.get("flexColumns", [])
            ]
            if song and texts:
                texts += ["", ""]
                found.append((song, texts[0], texts[1], plays(texts[2])))
        elif isinstance(it, list):
            for inner in it:
                walk(inner)

    walk(data)
    return found


class Aeri:
    """O controle remoto dele: um WebSocket que só atende este computador."""

    def __init__(self):
        self.now, self.wire, self.asked = {}, None, None
        self.halted, self.is_quiet = None, False  # a música interrompida, e se ele já contou que parou
        self.lock = threading.Lock()
        threading.Thread(target=self.follow, daemon=True).start()

    def connect(self):
        wire = socket.create_connection(PLACE, 3)
        key = base64.b64encode(os.urandom(16)).decode()
        wire.sendall(
            f"GET / HTTP/1.1\r\nHost: {PLACE[0]}:{PLACE[1]}\r\nUpgrade: websocket\r\n"
            f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode()
        )
        head = b""
        while not head.endswith(b"\r\n\r\n"):
            byte = wire.recv(1)
            if not byte:
                raise OSError("o Aeri fechou")
            head += byte
        if b" 101 " not in head.split(b"\r\n")[0]:
            raise OSError("o Aeri recusou")
        wire.settimeout(0.3)
        return wire

    def send(self, **order):
        data, mask = json.dumps(order).encode(), os.urandom(4)
        body = bytes(byte ^ mask[at % 4] for at, byte in enumerate(data))
        with self.lock:
            if self.wire is None:
                return False
            try:
                self.wire.sendall(bytes([0x81, 0x80 | len(data)]) + mask + body)
            except OSError:
                return False
        return True

    def play(self, song):
        if not self.now.get("playing"):
            self.asked = time.time()
        before, since = self.count(song), time.time()
        if not self.send(cmd="enqueue", value=song):
            return None
        # A seguinte só vai depois que esta entra: assim a fila é a ordem dos pedidos.
        while time.time() - since < 6:
            if self.count(song) > before:
                ahead = [it.get("id") for it in self.now.get("up_next", [])]
                return max((at for at, it in enumerate(ahead, 1) if it == song), default=0)
            time.sleep(0.1)
        return None

    def count(self, song):
        ahead = [it.get("id") for it in self.now.get("up_next", [])]
        return ahead.count(song) + (self.now.get("id") == song)

    def live(self):
        """A música de agora. Uma interrompida não conta: ela não volta."""
        return None if self.halted else self.now.get("id")

    def halt(self):
        """Ele só sabe pausar: o resto é não o deixar continuar."""
        self.halted, self.is_quiet, self.asked = self.now.get("id"), not self.now.get("playing"), None
        if not self.is_quiet:
            self.send(cmd="toggle")

    def follow_halt(self):
        """Volta a valer o que ele toca, quando for outra coisa."""
        self.is_quiet = self.is_quiet or not self.now.get("playing")
        if self.now.get("id") != self.halted or (self.is_quiet and self.now.get("playing")):
            self.halted = None

    def nudge(self):
        """Parado, ele não começa sozinho a música que chega."""
        if self.now.get("playing"):
            self.asked = None
        elif self.asked and time.time() - self.asked > 1.5:
            self.asked = time.time()
            if self.now.get("up_next"):
                self.send(cmd="next")
            elif self.live():
                self.send(cmd="toggle")

    def follow(self):
        while True:
            try:
                wire = self.connect()
            except OSError:
                time.sleep(1)
                continue
            log("Aeri: ligado")
            self.wire, data = wire, b""
            try:
                while True:
                    self.nudge()
                    try:
                        more = wire.recv(65536)
                    except socket.timeout:
                        continue
                    if not more:
                        raise OSError
                    data = self.read(data + more)
            except OSError:
                log("Aeri: caiu, tento de novo")
                self.wire, self.now, self.halted = None, {}, None

    def read(self, data):
        while len(data) >= 2:
            size, start = data[1] & 127, 2
            if size == 126 and len(data) >= 4:
                size, start = struct.unpack(">H", data[2:4])[0], 4
            elif size == 127 and len(data) >= 10:
                size, start = struct.unpack(">Q", data[2:10])[0], 10
            elif size > 125:
                break
            if len(data) < start + size:
                break
            if data[0] & 15 == 1:
                self.now = json.loads(data[start : start + size])
                if self.halted:
                    self.follow_halt()
            data = data[start + size :]
        return data


def named(song):
    return " · ".join(it for it in (song.get("title"), song.get("artist")) if it)


def inbox():
    """O que chega do servidor, sem parar o resto enquanto nada chega."""
    box = queue.Queue()

    def read():
        for event in events():
            box.put(event)
        box.put(None)

    threading.Thread(target=read, daemon=True).start()
    return box


def main():
    aeri, box = Aeri(), inbox()
    voice = channel = None  # onde a rádio está, e onde se conta o que toca
    owner = None  # quem ligou: a chave e o nome
    told, heard, listed = "", "", []
    shown, votes = [], {"!pular": set(), "!parar": set()}
    owners = []  # a chave de quem pediu cada música, na ordem em que entraram
    mine, places = None, {}  # o canal que é só meu, e em qual cada pessoa está
    empty = idle = time.monotonic()  # a última vez em que havia alguém, e em que tocava
    chats, only_here = {}, None  # a conversa de cada canal de voz, e o canal da rádio, se há um só

    def stop():
        nonlocal voice, owner
        if voice is not None:
            do("stop", voice=voice)
        if aeri.now.get("playing"):
            aeri.send(cmd="toggle")
        voice = owner = None
        forget_votes()

    def forget_votes():
        for all in votes.values():
            all.clear()

    def decide(what):
        """Faz, e devolve o que contar."""
        nonlocal told
        forget_votes()
        if what == "!pular":
            aeri.send(cmd="next")
            return "Música pulada."
        aeri.halt()
        # Pedida de novo, conta outra vez que toca.
        told = ""
        return "Música interrompida."

    def tell(words, at=None):
        for place in {channel, at or channel}:
            do("say", channel=place, text=words)

    def count(what, tells, at=None):
        """Só contam os que estão no canal agora. `at`: de onde veio o voto, se foi escrito."""
        people = {key for key, place in places.items() if place == voice}
        yes, needed = len(votes[what] & people), len(people) // 2 + 1
        if people and yes >= needed:
            tell(decide(what), at)
        elif tells:
            ask = "Pular" if what == "!pular" else "Parar"
            tell(f"{ask} esta música? {yes} de {needed} votos. Escreva **{what}** para votar.", at)

    def interrupt(what, key, may, at=None):
        """Pular, ou parar. `at`: onde se escreveu, se não foi pela barra."""
        is_boss = may["control"] or (owner and owner[0] == key)
        has_next = bool(aeri.now.get("up_next"))
        if what == "!pular" and not has_next:
            what = "!parar"
        if not aeri.live():
            # Parada, com outras esperando: segue para a próxima.
            if what == "!pular" and (may["ask"] or is_boss):
                decide(what)
            elif at:
                do("say", channel=at, text="Nada está tocando.")
        elif what == "!parar" and any(it == (aeri.live(), key) for it in owners[:1]):
            tell(decide(what), at)
        elif may["votes"]:
            if (may["ask"] or is_boss) and key not in votes[what]:
                votes[what].add(key)
                count(what, True, at)
        elif is_boss:
            tell(decide(what), at)
        elif at:
            do("say", channel=at, text="Neste servidor, só quem controla a rádio pula músicas.")

    while True:
        try:
            event = box.get(timeout=0.5)
            if event is None:
                return
        except queue.Empty:
            event = {}
        kind, text = event.get("event"), event.get("text", "")
        who = event.get("member") or {}
        if kind in ("ready", "state"):
            only_here = event.get("radio")
        if kind == "ready":
            # O programa de quem escreve !radio vê esta frase e deixa a rádio com este robô.
            do("phrase", text=f"!radio {ONLY}".strip())
            places = {it["key"]: it.get("voice") for it in event.get("members", []) if not it.get("bot")}
            chats = {it["id"]: it.get("chat") for it in event.get("voices", [])}
            if ONLY:
                mine = next((it["id"] for it in event.get("voices", []) if it["name"] == ONLY), None)
                if mine is None:
                    log("Não há canal de voz com este nome:", ONLY)
        elif kind in ("voice", "online") and not who.get("bot"):
            places[who.get("key")] = who.get("voice")
        elif kind in ("offline", "left"):
            places.pop(who.get("key"), None)
        elif kind == "error":
            log("erro:", event["why"])
        elif kind == "music_end" and event.get("voice") == voice:
            voice = owner = None
        elif kind == "skip" and voice is not None and event.get("voice") == voice:
            interrupt("!pular", who.get("key"), event.get("radio") or ALL)
        elif kind == "message" and text.startswith("!"):
            command, _, rest = text.partition(" ")
            command = OTHERS.get(command.lower(), command.lower())
            author, rest = event.get("author") or {}, rest.strip()
            key, theirs = author.get("key"), author.get("voice")
            say = lambda words: do("say", channel=event["channel"], text=words, reply_to=event["id"])
            may = event.get("radio") or ALL
            is_boss = may["control"] or (owner and owner[0] == key)
            orders = ("!radio", "!join", "!joingroup", "!pausar")
            asks = ("!tocar", "!buscar", "!pular", "!parar", "!fila")
            # Outra rádio cuida do canal desta pessoa.
            if command not in orders + asks or (ONLY and theirs != mine):
                continue
            # Quem administra o servidor escolheu um canal só para ela.
            if only_here is not None and event["channel"] != only_here:
                continue
            # Quem ligou e saiu do canal não manda mais. A música segue, e outra pessoa pode assumir.
            if owner and voice is not None and places.get(owner[0]) != voice:
                owner = None
            if command in orders and owner and not is_boss:
                say(f"Só quem ligou a rádio pode fazer isso: {owner[1]}.")
            elif command == "!radio" and not owner and not may["start"]:
                say("Neste servidor, só algumas pessoas podem ligar a rádio.")
            elif command in asks and not may["ask"] and not is_boss and command != "!parar":
                say("Neste servidor, só algumas pessoas podem pedir músicas.")
            elif command == "!radio" and owner:
                stop()
                say("Rádio desligada.")
            elif command == "!radio":
                if theirs is None:
                    say("Entre em um canal de voz antes.")
                elif voice not in (None, theirs) and voice in places.values():
                    say("A rádio está em outro canal, com gente ouvindo.")
                elif aeri.wire is None:
                    say("O tocador da rádio não está respondendo.")
                else:
                    owner = (key, author.get("name", ""))
                    say("Rádio ligada. **!joingroup** toca para todos deste canal. Qualquer um pede com **!tocar** e o nome da música. **!pular** e **!parar** abrem uma votação. Para desligar, **!radio** de novo.")
            elif command in orders and not owner:
                say("Ligue a rádio com **!radio**.")
            elif command in ("!join", "!joingroup"):
                if theirs is None:
                    say("Entre em um canal de voz antes.")
                else:
                    if voice not in (None, theirs):
                        do("stop", voice=voice)
                    voice, channel, told, listed = theirs, only_here or chats.get(theirs) or event["channel"], "", []
                    do("play", voice=voice, live=SOUND, title="Rádio")
            elif command == "!pausar" and aeri.halted:
                # Uma interrompida não volta. Se há outra na fila, é ela que toca.
                if aeri.now.get("up_next"):
                    aeri.send(cmd="next")
                else:
                    say("Nada está tocando.")
            elif command == "!pausar":
                aeri.send(cmd="toggle")
            elif voice is None or theirs != voice:
                say("A rádio ainda não toca para todos neste canal.")
            elif command == "!tocar":
                song, link = None, LINK.fullmatch(rest)
                if len(aeri.now.get("up_next", [])) >= MOST:
                    say("A fila está cheia.")
                elif link:
                    song = link[1]
                elif not rest or "://" in rest or ".com/" in rest:
                    say("Escreva o nome da música, ou um link do YouTube Music.")
                elif rest.isdigit() and 1 <= int(rest) <= len(shown):
                    song = shown[int(rest) - 1][0]
                else:
                    found = search(rest)
                    if not found:
                        say("O YouTube Music não respondeu." if found is None else "Não achei nenhuma com esse nome.")
                    else:
                        song = found[0][0]
                if song:
                    at = aeri.play(song)
                    if at is not None:
                        owners.append((song, key))
                    if at is None:
                        say("O YouTube Music não respondeu.")
                    elif at:
                        say(f"Na fila, em {at}º: **{named(aeri.now['up_next'][at - 1])}**")
            elif command == "!buscar":
                shown = (search(rest) or [])[:5] if rest else []
                lines = [f"{at}. {it[1]} · {it[2]}" for at, it in enumerate(shown, 1)]
                say("\n".join([*lines, "Escolha com **!tocar** e o número."]) if lines else "Não achei nenhuma.")
            elif command in votes:
                interrupt(command, key, may, event["channel"])
            elif command == "!fila":
                songs = [named(it) for it in aeri.now.get("up_next", [])[:10]]
                say("\n".join(f"{at}. {it}" for at, it in enumerate(songs, 1)) or "A fila está vazia.")
        # Quem ligou e saiu da voz não a prende.
        if voice is None and owner and places.get(owner[0]) is None:
            owner = None
        now = time.monotonic()
        if voice is None or voice in places.values():
            empty = now
        if voice is None or aeri.now.get("playing"):
            idle = now
        if now - empty > EMPTY or now - idle > IDLE:
            stop()
            do("say", channel=channel, text="Rádio desligada.")
        if voice is None:
            continue
        song = aeri.now.get("id") or ""
        if song != heard:
            heard = song
            forget_votes()
            # As de antes já tocaram.
            del owners[: next((at for at, it in enumerate(owners) if it[0] == song), 0)]
        if aeri.now.get("playing") and song and song != told and not aeri.halted:
            told = song
            title, artist = aeri.now.get("title", ""), aeri.now.get("artist", "")
            do("say", channel=channel, text=f"♪ **{title}**" + (f" · {artist}" if artist else ""))
            # A barra mostra o nome da que toca. O som não para.
            do("play", voice=voice, live=SOUND, title=named(aeri.now))
        for what in votes:
            if votes[what]:
                count(what, False)
        ahead = [named(it) for it in aeri.now.get("up_next", [])[:10]]
        if ahead != listed:
            listed = ahead
            do("queue", voice=voice, next=ahead)


def check():
    """Sem servidor nem chave: diz se o YouTube deixa este computador tocar."""
    aeri, since = Aeri(), time.time()
    while aeri.wire is None:
        if time.time() - since > 60:
            sys.exit("O Aeri não abriu.")
        time.sleep(0.5)
    aeri.play("jNQXAC9IVRw")
    since = time.time()
    while time.time() - since < 45:
        if aeri.now.get("playing") and aeri.now.get("position", 0) >= 3:
            print("DEU CERTO: tocou", named(aeri.now))
            return
        time.sleep(0.5)
    sys.exit(f"NÃO TOCOU. O YouTube deve ter barrado este endereço. Última notícia: {named(aeri.now) or 'nenhuma'}")


if __name__ == "__main__":
    check() if "--provar" in sys.argv else main()
