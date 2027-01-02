// Ponto de encontro do Nekoyobu.
//
// Apresenta quem quer entrar a quem criou a sala, e sai do caminho: a chamada vai direto entre
// os computadores. As mensagens chegam lacradas com a senha do convite, que nunca passa por
// aqui. O servidor só vê um número de sala, que não revela a senha, e o tamanho das mensagens.
//
// Um pedido de amizade a quem está com o programa fechado espera aqui, ainda lacrado, e é apagado
// assim que a pessoa o recebe.

import { DurableObject } from "cloudflare:workers";

const MAX_MESSAGE = 64 * 1024;
const MAX_GUESTS = 16;
/** Pedido de entrada e pouco mais. */
const MAX_GUEST_MESSAGES = 4;
/** O anfitrião tem dois minutos para decidir sobre quem chega. */
const GUEST_LIMIT = 3 * 60 * 1000;
/** Por quanto tempo a sala continua sendo de quem a criou depois que ele some. */
const KEEP_OWNER = 10 * 60 * 1000;

/** Um pedido à espera, e quantos cabem em cada porta. */
const MAX_LETTER = 4 * 1024;
const MAX_LETTERS = 32;
const KEEP_LETTER = 30 * 24 * 60 * 60 * 1000;

/**
 * A cópia de um perfil, para quem perder o computador. Chega cifrada, e o endereço dela sai do código de
 * recuperação da pessoa: aqui não se sabe de quem é. Sem ninguém a renovar por um ano, é apagada.
 */
const MAX_VAULT = 256 * 1024;
const KEEP_VAULT = 365 * 24 * 60 * 60 * 1000;
/** Quantas cópias novas uma rede deixa por dia. Renovar a que já existe não conta. */
const MAX_NEW_VAULTS = 20;
/** Contas novas de uma rede por dia. Uma casa cria poucas, e quem cria muitas espera. */
const MAX_NEW_BIRTHS = 5;
const DAY = 24 * 60 * 60 * 1000;
/** Por quanto tempo uma porta continua do dono, contado da última vez que ele veio. */
const KEEP_PIN = 400 * DAY;

/** Outro anfitrião assumiu a sala. */
const REPLACED = 4001;
const TOO_MUCH = 4002;
const EXPIRED = 4003;
const HOST_GONE = 4004;
/** O pedido ficou à espera. */
const LEFT = 4005;

/**
 * Carimbo de horário: assina que um resumo (SHA-256) já existia agora. Nada é guardado, e o resumo
 * não revela o que foi resumido. Só existe com a chave no segredo `STAMP_KEY`.
 */
const STAMP = /^\/v1\/stamp\/([0-9a-f]{64})$/;
/** Assina desde quando uma conta existe. Nada dela é guardado. */
const BIRTH = /^\/v1\/birth\/([0-9a-f]{64})$/;
const PATH = /^\/v1\/room\/([0-9a-f]{64})$/;
const VAULT = /^\/v1\/vault\/([0-9a-f]{64})$/;
const OWNER = /^[0-9a-f]{64}$/;
/** De quem é o pedido. O mesmo remetente tem sempre um só, e o número não diz quem ele é. */
const LETTER = /^[0-9a-f]{64}$/;

/** Quantos programas estão abertos agora. Cada um deixa uma ligação aqui, sem dizer de quem é. */
const ONLINE = "/v1/online";
/** De tempos em tempos, desconta quem sumiu sem se despedir. */
const RECOUNT = 5 * 60 * 1000;
/** O programa dá sinal a cada 25 segundos. */
const SILENCE = 90 * 1000;

export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    const path = PATH.exec(pathname);
    const hash = STAMP.exec(pathname);
    const birth = env.GATES === undefined ? null : BIRTH.exec(pathname);
    const vault = env.VAULTS === undefined ? null : VAULT.exec(pathname);
    const isCount = pathname === ONLINE && env.ONLINE !== undefined;
    if ((!path && !hash && !birth && !vault && !isCount) || request.headers.get("Upgrade") !== "websocket") {
      return new Response("Ponto de encontro do Nekoyobu\n", { status: path ? 426 : 200 });
    }
    // A Cloudflare sempre informa o endereço. Só em testes neste computador ele é local.
    const visitor = request.headers.get("CF-Connecting-IP") ?? "127.0.0.1";
    const isTest = visitor === "127.0.0.1" || visitor === "::1";
    if (!isTest && !(await env.LIMIT.limit({ key: networkOf(visitor) })).success) {
      return new Response(null, { status: 429, headers: HERE });
    }
    if (hash) return stamp(env, (now) => `BandoLargo carimbo 1\0${now}\0${hash[1]}`);
    // Só nos testes a rede vem de quem pede.
    const network = isTest ? request.headers.get("X-Test-Network") : networkOf(visitor);
    try {
      if (birth) {
        const name = await nameOf(env, network, `contas ${today()}`);
        const gate = name && env.GATES.get(env.GATES.idFromName(name));
        if (gate && !(await gate.take(MAX_NEW_BIRTHS))) return new Response(null, { status: 429, headers: HERE });
        return await stamp(env, (now) => `Nekoyobu idade 1\0${now}\0${birth[1]}`);
      }
      if (isCount) return await env.ONLINE.get(env.ONLINE.idFromName("todos")).fetch(request);
      if (vault) {
        const marked = await mark(env, request, network, `cofre ${today()}`);
        return await env.VAULTS.get(env.VAULTS.idFromName(vault[1])).fetch(marked);
      }
      const marked = await mark(env, request, network, `porta ${path[1]}`, 4);
      return await env.ROOMS.get(env.ROOMS.idFromName(path[1])).fetch(marked);
    } catch (error) {
      // A cota grátis do dia acabou: o programa espera ela voltar, em vez de insistir.
      const isFull = /exceeded|limit/i.test(String(error?.message));
      const headers = isFull ? { ...HERE, "X-Bando-Full": "1", "X-Neko-Full": "1" } : HERE;
      return new Response(null, { status: 503, headers });
    }
  },
};

/** Em IPv6 uma casa tem uma faixa inteira de endereços, e trocaria de um para outro à vontade. */
function networkOf(visitor) {
  if (!visitor.includes(":")) return visitor;
  const [start, end] = visitor.split("::");
  const first = start === "" ? [] : start.split(":");
  const last = end ? end.split(":") : [];
  const zeros = end === undefined ? 0 : Math.max(0, 8 - first.length - last.length);
  const groups = [...first, ...Array(zeros).fill("0"), ...last];
  return groups.slice(0, 4).map((group) => Number.parseInt(group, 16).toString(16)).join(":");
}

function today() {
  return new Date().toISOString().slice(0, 10);
}

const MARK = "X-Network-Mark";

/**
 * Leva ao outro lado uma marca da rede de quem pede, no lugar do IP. Ela sai de um segredo e de
 * `place`: não volta a ser o IP, e a mesma rede tem outra em cada lugar. Curta, serve a várias redes.
 */
async function mark(env, request, network, place, length = 64) {
  const marked = new Request(request);
  // O que veio de fora com este nome não vale.
  marked.headers.delete(MARK);
  const needs = said(request, "Letter") !== null || said(request, "Owner") !== null;
  if (network === null || !needs) return marked;
  marked.headers.set(MARK, (await nameOf(env, network, place)).slice(0, length));
  return marked;
}

async function nameOf(env, network, place) {
  if (network === null) return null;
  const text = JSON.stringify(["Nekoyobu rede 1", env.STAMP_KEY ?? "", place, network]);
  return hex(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text)));
}

function hex(buffer) {
  return [...new Uint8Array(buffer)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

function unhex(text) {
  return Uint8Array.from(text.match(/../g), (pair) => Number.parseInt(pair, 16));
}

/**
 * Se este lugar é mesmo de quem assina. A porta de uma pessoa sai do ID dela, e a da equipe e os murais, de uma
 * chave pública: qualquer um sabe onde ficam, e por isso ter chegado primeiro não basta. As mesmas contas estão
 * em `crates/deed`: ao mudar um, mudar o outro.
 */
async function isOwner(place, owner, claim) {
  if (!/^[0-9a-f]{192}$/.test(claim ?? "")) return false;
  const text = new TextEncoder();
  const key = unhex(claim.slice(0, 64));
  const mural = text.encode("Nekoyobu mural 1\0");
  const board = await crypto.subtle.digest("SHA-256", new Uint8Array([...mural, ...key]));
  const places = [hex(board), await roomOf(await codeOf(key)), await roomOf(`nekoyobu equipe ${hex(key)}`)];
  if (!places.includes(place)) return false;
  try {
    const known = await crypto.subtle.importKey("raw", key, "Ed25519", false, ["verify"]);
    const words = text.encode(`Nekoyobu dono do lugar 1\0${place}\0${owner}`);
    return await crypto.subtle.verify("Ed25519", known, unhex(claim.slice(64)), words);
  } catch {
    return false;
  }
}

/** O ID de uma chave: 60 bits do resumo dela. */
async function codeOf(key) {
  const letters = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
  const bits = [...new Uint8Array(await crypto.subtle.digest("SHA-256", key)).slice(0, 8)]
    .map((byte) => byte.toString(2).padStart(8, "0")).join("");
  const code = bits.slice(0, 60).match(/.{5}/g).map((five) => letters[Number.parseInt(five, 2)]).join("");
  return code.match(/.{4}/g).join("-");
}

/** O número da sala desta senha. */
async function roomOf(secret) {
  const text = new TextEncoder();
  const root = await crypto.subtle.importKey("raw", text.encode(secret), "HKDF", false, ["deriveBits"]);
  const how = { name: "HKDF", hash: "SHA-256", salt: text.encode("BandoLargo/encontro/1"), info: text.encode("sala") };
  return hex(await crypto.subtle.deriveBits(how, root, 256));
}

/** O que o programa mandou neste cabeçalho. Ele pode vir a trocar de nome: os dois valem. */
function said(request, name) {
  return request.headers.get(`X-Bando-${name}`) ?? request.headers.get(`X-Neko-${name}`);
}

/** Diz que é este servidor, com os dois nomes. */
const HERE = { "X-Bando": "1", "X-Neko": "1" };

/** `words` diz o que se assina, com a hora. */
async function stamp(env, words) {
  const headers = { ...HERE, "Cache-Control": "no-store" };
  if (env.STAMP_KEY) {
    const now = String(Date.now());
    const key = await crypto.subtle.importKey(
      "jwk",
      { ...JSON.parse(env.STAMP_KEY), key_ops: ["sign"] },
      "Ed25519",
      false,
      ["sign"],
    );
    const proof = hex(await crypto.subtle.sign("Ed25519", key, new TextEncoder().encode(words(now))));
    for (const name of Object.keys(HERE)) {
      headers[`${name}-Time`] = now;
      headers[`${name}-Signature`] = proof;
    }
  }
  return new Response(null, { status: 404, headers });
}

/**
 * Conta as ligações abertas. O total de agora é a resposta de cada sinal de vida: quem está ligado
 * fica sabendo em até 25 segundos, sem ninguém precisar acordar. Não guarda de quem são as ligações.
 */
export class Presence extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    if (ctx.getWebSocketAutoResponse() === null) this.answer(0);
  }

  answer(total) {
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", String(total)));
  }

  async fetch() {
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment(Date.now());
    const total = this.present().length;
    this.answer(total);
    server.send(String(total));
    if ((await this.ctx.storage.getAlarm()) === null) await this.recountLater();
    return new Response(null, { status: 101, webSocket: client });
  }

  /** `leaving` está de saída, mesmo que ainda pareça aberto. */
  present(leaving) {
    return this.ctx.getWebSockets().filter((socket) => {
      if (socket === leaving || socket.readyState !== WebSocket.OPEN) return false;
      const heard = this.ctx.getWebSocketAutoResponseTimestamp(socket)?.getTime();
      return Date.now() - (heard ?? socket.deserializeAttachment()) < SILENCE;
    });
  }

  recountLater() {
    return this.ctx.storage.setAlarm(Date.now() + RECOUNT);
  }

  /** Aqui ninguém tem o que dizer. */
  async webSocketMessage(socket) {
    close(socket, TOO_MUCH);
  }

  async webSocketClose(socket) {
    close(socket, 1000);
    this.answer(this.present(socket).length);
  }

  async webSocketError(socket) {
    this.answer(this.present(socket).length);
  }

  async alarm() {
    const present = this.present();
    for (const socket of this.ctx.getWebSockets()) {
      if (!present.includes(socket)) close(socket, EXPIRED);
    }
    this.answer(present.length);
    if (present.length === 0) return this.ctx.storage.deleteAll();
    await this.recountLater();
  }
}

/** Conta as cópias, ou as contas, novas de uma rede em um dia. Só guarda o número, e o esquece depois. */
export class Gate extends DurableObject {
  async take(most = MAX_NEW_VAULTS) {
    const made = (await this.ctx.storage.get("made")) ?? 0;
    if (made >= most) return false;
    await this.ctx.storage.put("made", made + 1);
    if (made === 0) await this.ctx.storage.setAlarm(Date.now() + DAY);
    return true;
  }

  async alarm() {
    await this.ctx.storage.deleteAll();
  }
}

/** Uma cópia só, que cada renovação troca. Lê quem sabe o endereço, e muda quem mostra a prova. */
export class Vault extends DurableObject {
  async fetch(request) {
    const owner = said(request, "Owner");
    const kept = await this.ctx.storage.get("kept");
    if (owner === null) {
      if (kept === undefined) return new Response(null, { status: 404, headers: HERE });
      const [client, server] = this.open(null);
      server.send(kept.data);
      return client;
    }
    if (!OWNER.test(owner)) return new Response(null, { status: 400 });
    if (kept !== undefined && kept.owner !== owner) {
      const place = VAULT.exec(new URL(request.url).pathname)[1];
      if (!(await isOwner(place, owner, said(request, "Claim")))) return new Response(null, { status: 409 });
      await this.ctx.storage.put("kept", { ...kept, owner });
    }
    return this.open(owner, request.headers.get(MARK))[0];
  }

  open(owner, network = null) {
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment({ owner, network, at: Date.now() });
    return [new Response(null, { status: 101, webSocket: client }), server];
  }

  async webSocketMessage(socket, data) {
    const { owner, network } = socket.deserializeAttachment();
    if (owner === null || typeof data === "string" || data.byteLength > MAX_VAULT) {
      return close(socket, TOO_MUCH);
    }
    // Outra pode ter chegado antes desta, com outra prova.
    const kept = await this.ctx.storage.get("kept");
    if (kept !== undefined && kept.owner !== owner) return close(socket, TOO_MUCH);
    if (data.byteLength === 0) {
      await this.ctx.storage.deleteAlarm();
      await this.ctx.storage.deleteAll();
    } else {
      const isNew = kept === undefined && network !== null && this.env.GATES !== undefined;
      if (isNew && !(await this.env.GATES.get(this.env.GATES.idFromName(network)).take())) {
        return close(socket, TOO_MUCH);
      }
      await this.ctx.storage.put("kept", { owner, at: Date.now(), data });
      await this.ctx.storage.setAlarm(Date.now() + KEEP_VAULT);
    }
    close(socket, LEFT);
  }

  async webSocketClose(socket) {
    close(socket, 1000);
  }

  async alarm() {
    const kept = await this.ctx.storage.get("kept");
    const left = (kept?.at ?? 0) + KEEP_VAULT - Date.now();
    if (left > 0) await this.ctx.storage.setAlarm(Date.now() + left);
    else await this.ctx.storage.deleteAll();
  }
}

export class Meeting extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    // Respondido sem acordar a sala.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  async fetch(request) {
    const owner = said(request, "Owner");
    if (owner !== null) return this.receiveHost(owner, request);
    const letter = said(request, "Letter");
    if (letter === null || !LETTER.test(letter)) return this.receiveGuest();
    const network = request.headers.get(MARK) ?? undefined;
    // Só para desistir do pedido, ou para quem não está.
    return this.host() ? this.receiveGuest(letter, network) : this.accept("writer", { letter, network });
  }

  /** `leaving` está de saída, mesmo que ainda pareça aberto. */
  host(leaving) {
    const isHere = (socket) => socket !== leaving && socket.readyState === WebSocket.OPEN;
    return this.ctx.getWebSockets("host").find(isHere);
  }

  guest(number) {
    return this.ctx
      .getWebSockets("guest")
      .find((socket) => socket.deserializeAttachment().number === number);
  }

  async receiveHost(owner, request) {
    const epoch = Number(said(request, "Epoch"));
    if (!OWNER.test(owner) || !Number.isSafeInteger(epoch) || epoch < 0) {
      return new Response(null, { status: 400 });
    }
    // Quem só tem o convite não consegue se passar pelo anfitrião.
    const pin = await this.ctx.storage.get("pin");
    const known = (await this.ctx.storage.get("owner")) ?? pin?.owner;
    // Um anfitrião antigo que voltou não derruba o que assumiu.
    const isOlder = (this.host()?.deserializeAttachment().epoch ?? 0) > epoch;
    // Contra outro aparelho da mesma conta, a assinatura não vale: os dois a têm.
    if (known === owner && isOlder) return new Response(null, { status: 409 });
    if ((known !== undefined && known !== owner) || isOlder) {
      // O dono do lugar o toma de volta de quem chegou antes.
      const place = PATH.exec(new URL(request.url).pathname)[1];
      if (!(await isOwner(place, owner, said(request, "Claim")))) return new Response(null, { status: 409 });
    }
    if (known !== owner) await this.ctx.storage.put("owner", owner);
    if (said(request, "Keep") !== null && (pin?.owner !== owner || pin.at + DAY < Date.now())) {
      await this.ctx.storage.put("pin", { owner, at: Date.now() });
    }
    for (const old of this.ctx.getWebSockets("host")) close(old, REPLACED);
    // Os que falavam com o anterior precisam bater de novo.
    for (const guest of this.ctx.getWebSockets("guest")) close(guest, HOST_GONE);
    const answer = this.accept("host", { epoch });
    for (const [name, letter] of await this.letters()) {
      if (letter.at + KEEP_LETTER > Date.now()) this.tellHost(numberOf(name), letter.data);
    }
    return answer;
  }

  /** Os pedidos à espera, pelo nome em que foram gravados. */
  letters(prefix = "") {
    return this.ctx.storage.list({ prefix: `letter:${prefix}` });
  }

  /** Grava, troca ou, sem conteúdo, apaga o pedido deste remetente. */
  async write(letter, message, network) {
    const name = `letter:${letter}`;
    if (message.byteLength === 0) {
      await this.ctx.storage.delete(name);
      return true;
    }
    const all = await this.letters();
    if (message.byteLength > MAX_LETTER) return false;
    if (all.size >= MAX_LETTERS && !all.has(name)) {
      // Cheio: a rede que ocupa mais lugares cede o mais antigo a quem ocupa menos.
      const crowd = crowds(all);
      const mine = crowd.get(network)?.length ?? 0;
      const largest = [...crowd.values()].reduce((a, b) => (b.length > a.length ? b : a), []);
      if (network === undefined || largest.length <= mine + 1) return false;
      await this.ctx.storage.delete(largest[0]);
    }
    await this.ctx.storage.put(name, { at: Date.now(), data: message, network });
    await this.wakeIn(KEEP_LETTER);
    // Pode ter chegado enquanto isso gravava.
    if (this.host()) this.tellHost(numberOf(name), message);
    return true;
  }

  async receiveGuest(letter, network) {
    if (!this.host()) return new Response(null, { status: 404, headers: HERE });
    const isOpen = (socket) => socket.readyState === WebSocket.OPEN;
    if (this.ctx.getWebSockets("guest").filter(isOpen).length >= MAX_GUESTS) {
      return new Response(null, { status: 503 });
    }
    const number = crypto.getRandomValues(new Uint32Array(1))[0];
    await this.wakeIn(GUEST_LIMIT);
    return this.accept("guest", { number, since: Date.now(), sent: 0, letter, network });
  }

  accept(kind, details) {
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server, [kind]);
    server.serializeAttachment(details);
    return new Response(null, { status: 101, webSocket: client });
  }

  isHost(socket) {
    return this.ctx.getTags(socket).includes("host");
  }

  async webSocketMessage(socket, message) {
    if (typeof message === "string") return;
    if (this.ctx.getTags(socket).includes("writer")) {
      const { letter, network } = socket.deserializeAttachment();
      return close(socket, (await this.write(letter, message, network)) ? LEFT : TOO_MUCH);
    }
    if (this.isHost(socket)) {
      if (message.byteLength > MAX_MESSAGE) return close(socket, TOO_MUCH);
      // Número do convidado na frente. Sem mais nada, é para desligar.
      if (message.byteLength < 4) return;
      const number = new DataView(message).getUint32(0);
      const guest = this.guest(number);
      if (!guest) {
        // A resposta a um pedido que esperava: já foi lido.
        const read = message.byteLength > 4 ? await this.letters(prefixOf(number)) : new Map();
        if (read.size > 0) await this.ctx.storage.delete([...read.keys()]);
        return;
      }
      if (message.byteLength === 4) close(guest, 1000);
      else guest.send(message.slice(4));
      return;
    }
    const details = socket.deserializeAttachment();
    details.sent += 1;
    socket.serializeAttachment(details);
    if (details.sent > MAX_GUEST_MESSAGES || message.byteLength > MAX_MESSAGE) {
      return this.dismiss(socket, TOO_MUCH);
    }
    if (message.byteLength > 0) this.tellHost(details.number, message);
    else if (details.letter) {
      await this.write(details.letter, message, details.network);
      close(socket, LEFT);
    }
  }

  /** Desliga um convidado e avisa já, sem esperar que ele se despeça. */
  dismiss(guest, code) {
    close(guest, code);
    this.tellHost(guest.deserializeAttachment().number, new ArrayBuffer(0));
  }

  tellHost(number, message) {
    const labelled = new Uint8Array(4 + message.byteLength);
    new DataView(labelled.buffer).setUint32(0, number);
    labelled.set(new Uint8Array(message), 4);
    this.host()?.send(labelled);
  }

  async webSocketClose(socket) {
    close(socket, 1000);
    await this.left(socket);
  }

  async webSocketError(socket) {
    await this.left(socket);
  }

  async left(socket) {
    const tags = this.ctx.getTags(socket);
    if (tags.includes("writer")) return;
    if (tags.includes("guest")) {
      this.tellHost(socket.deserializeAttachment().number, new ArrayBuffer(0));
    } else if (!this.host(socket)) {
      for (const guest of this.ctx.getWebSockets("guest")) close(guest, HOST_GONE);
      await this.wakeIn(KEEP_OWNER);
    }
  }

  async wakeIn(delay) {
    const at = Date.now() + delay;
    const current = await this.ctx.storage.getAlarm();
    if (current === null || current > at) await this.ctx.storage.setAlarm(at);
    if (delay === KEEP_OWNER) await this.ctx.storage.put("empty", Date.now());
  }

  /** Desliga quem esperou demais e esquece as salas abandonadas. */
  async alarm() {
    const now = Date.now();
    let next = null;
    for (const guest of this.ctx.getWebSockets("guest")) {
      const left = guest.deserializeAttachment().since + GUEST_LIMIT - now;
      if (left <= 0) this.dismiss(guest, EXPIRED);
      else next = Math.min(next ?? left, left);
    }
    if (!this.host()) {
      const since = await this.ctx.storage.get("empty");
      const left = (since ?? 0) + KEEP_OWNER - now;
      if (left > 0) next = Math.min(next ?? left, left);
      else await this.ctx.storage.delete(["owner", "empty"]);
    }
    for (const [name, letter] of await this.letters()) {
      const left = letter.at + KEEP_LETTER - now;
      if (left <= 0) await this.ctx.storage.delete(name);
      else next = Math.min(next ?? left, left);
    }
    const pin = await this.ctx.storage.get("pin");
    if (pin !== undefined) {
      const left = pin.at + KEEP_PIN - now;
      if (left <= 0) await this.ctx.storage.delete("pin");
      else next = Math.min(next ?? left, left);
    }
    if (next !== null) await this.ctx.storage.setAlarm(now + next + 1000);
    else if (!this.host()) await this.ctx.storage.deleteAll();
  }
}

// As duas de antes, com o nome antigo do servidor na Cloudflare. Ninguém mais as procura: só terminam o
// que tinham a esquecer.
export class Room extends Meeting {}
export class Online extends Presence {}

/** Os nomes dos pedidos de cada rede, do mais antigo ao mais novo. Os de antes desta conta ficam de fora. */
function crowds(letters) {
  const all = new Map();
  for (const [name, { network }] of [...letters].sort(([, a], [, b]) => a.at - b.at)) {
    if (network !== undefined) all.set(network, [...(all.get(network) ?? []), name]);
  }
  return all;
}

/** O número de um pedido à espera sai do começo do nome dele, para a resposta achar o caminho. */
function numberOf(name) {
  return Number.parseInt(name.slice("letter:".length, "letter:".length + 8), 16);
}

function prefixOf(number) {
  return number.toString(16).padStart(8, "0");
}

function close(socket, code) {
  try {
    socket.close(code);
  } catch {
    // Já estava fechado.
  }
}
