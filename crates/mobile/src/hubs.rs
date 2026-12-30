//! Os servidores da conta no celular: a ligação com cada um, os canais, e a voz de um deles.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use nekoyobu_core::looks;
use nekoyobu_hub::{
    Address, Ask, Client, Doing, Event, Key, Phase, Sign, State, VoiceChannel, is_pin,
};
use nekoyobu_network::{
    About, Friends, Invite, Keeping, Key as RoomKey, Mood, Network, PublicKey, RelayPass, Roster,
    Ticket, Tunnel, Way, clean_name, clean_phrase, hex, read_code, unhex,
};
use serde::Serialize;

use crate::Trouble;
use crate::account::Account;

/// Ligar e desligar o microfone várias vezes seguidas não vira uma mensagem a cada vez.
const TELL_EVERY: Duration = Duration::from_millis(700);
/// Quanto o motivo de uma chamada ter caído pode demorar a chegar pelo servidor.
const LATE: Duration = Duration::from_secs(5);

/// Em que pé está a ligação com um servidor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    #[default]
    Connecting,
    /// Falta a administração aceitar.
    Waiting,
    /// Falta o código da segunda verificação.
    Guarded,
    Open,
    Lost,
    /// O computador que hospeda está desligado.
    Absent,
    NoPath,
    Offline,
    Refused,
}

/// Alguém em um canal de voz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Talker {
    pub name: String,
    pub muted: bool,
    pub deafened: bool,
    pub shares: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VoiceRoom {
    pub id: i64,
    pub name: String,
    pub people: Vec<Talker>,
    /// Falta digitar o PIN.
    pub is_locked: bool,
    pub is_here: bool,
}

/// Uma categoria, ou os canais que não estão em nenhuma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    pub name: Option<String>,
    pub rooms: Vec<VoiceRoom>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub name: String,
    pub standing: Standing,
    pub online: usize,
    /// Nos canais de voz, quem está neles pode ver o meu IP.
    pub is_direct: bool,
    pub groups: Vec<Group>,
    /// O último pedido não deu certo.
    pub trouble: Option<Trouble>,
}

#[derive(Default)]
struct Hub {
    /// Como está salvo. Muda se a conta mudar.
    address: String,
    /// O caminho até um servidor que fica no computador de alguém.
    tunnel: Option<Tunnel>,
    client: Option<Client>,
    state: State,
    /// O meu perfil de lá já foi visto, até esta hora.
    looked: u64,
    trouble: Option<Trouble>,
}

impl Hub {
    /// O endereço de verdade. `None` enquanto não há caminho.
    fn place(&self) -> Option<Address> {
        let Some(tunnel) = &self.tunnel else { return self.address.parse().ok() };
        let is_known = self.client.is_some() && self.state.phase != Phase::Connecting;
        let here = Address { host: "127.0.0.1".into(), port: tunnel.address.port() };
        (is_known || tunnel.way() == Way::Open).then_some(here)
    }

    fn standing(&self) -> Standing {
        // Sem caminho, o que se sabe é por que ele não se abriu.
        let way = self.tunnel.as_ref().filter(|_| self.state.phase != Phase::Open).map(Tunnel::way);
        match way {
            Some(Way::Waiting) => return Standing::Waiting,
            Some(Way::Refused) => return Standing::Refused,
            Some(Way::Absent) => return Standing::Absent,
            Some(Way::NoPath) => return Standing::NoPath,
            Some(Way::Offline) => return Standing::Offline,
            Some(Way::Connecting | Way::Open) | None => {}
        }
        match self.state.phase {
            Phase::Connecting => Standing::Connecting,
            Phase::Waiting => Standing::Waiting,
            Phase::Guarded => Standing::Guarded,
            Phase::Open => Standing::Open,
            Phase::Lost => Standing::Lost,
            Phase::Refused(_) | Phase::Unlinked | Phase::Elsewhere | Phase::Changed => {
                Standing::Refused
            }
        }
    }

    fn voice(&self, channel: i64) -> Option<&VoiceChannel> {
        self.state.voices.iter().find(|voice| voice.id == channel)
    }

    /// Se neste servidor ninguém vê o IP de ninguém.
    fn is_hidden(&self) -> bool {
        self.state.rules.as_ref().is_some_and(|rules| rules.relay && rules.hidden)
    }

    /// Um servidor de antes dos cargos não diz: qualquer membro.
    fn allowed(&self, voice: &VoiceChannel) -> Vec<PublicKey> {
        if voice.allowed.is_empty() {
            return self.state.members.iter().map(|member| member.key).collect();
        }
        voice.allowed.clone()
    }

    /// Leva recados entre os membros.
    fn whispers(&self) -> bool {
        self.state.phase == Phase::Open && self.state.my_letters.is_some()
    }

    fn ask(&self, ask: Ask) {
        if let Some(client) = &self.client {
            client.ask(ask);
        }
    }

    fn room(&self, voice: &VoiceChannel, is_here: bool) -> VoiceRoom {
        let talker = |key: &PublicKey| {
            let member = self.state.members.iter().find(|member| member.key == *key)?;
            let doing = voice.doing(*key);
            Some(Talker {
                name: member.name.clone(),
                muted: doing.muted,
                deafened: doing.deaf,
                shares: doing.screen,
            })
        };
        VoiceRoom {
            id: voice.id,
            name: voice.name.clone(),
            people: voice.people.iter().filter_map(talker).collect(),
            is_locked: voice.locked == Some(true),
            is_here,
        }
    }

    /// Os canais de voz na ordem do servidor: primeiro os soltos, depois cada categoria.
    fn groups(&self, here: Option<i64>) -> Vec<Group> {
        let order = self.state.line_up();
        let of = |category: Option<&nekoyobu_hub::Category>| {
            let is_in = |sign: &&Sign| match category {
                Some(category) => category.rooms.contains(sign),
                None => self.state.categories.iter().all(|it| !it.rooms.contains(sign)),
            };
            let rooms = order.iter().filter(is_in).filter_map(|sign| match sign {
                Sign::Voice(id) => Some(self.room(self.voice(*id)?, here == Some(*id))),
                _ => None,
            });
            Group { name: category.map(|it| it.name.clone()), rooms: rooms.collect() }
        };
        let categories = self.state.categories.iter().map(|it| of(Some(it)));
        std::iter::once(of(None)).chain(categories).filter(|it| !it.rooms.is_empty()).collect()
    }
}

/// O canal em que estou.
struct Seat {
    address: String,
    channel: i64,
    ticket: Ticket,
    /// Quem pode estar nele e a senha de agora, como contei à chamada.
    only: Vec<PublicKey>,
    secret: String,
    hidden: bool,
    /// O que o servidor já sabe de mim, e quando contei.
    doing: Doing,
    told: Instant,
}

/// O que é preciso para abrir a chamada de um canal.
pub struct Entry {
    pub key: RoomKey,
    pub about: About,
    pub network: Network,
}

/// O que mudou para quem está em um canal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A chamada acaba aqui.
    Over(Option<Trouble>),
    /// Quem pode estar nele, e a senha.
    Only(Vec<PublicKey>, String),
    /// Me levaram a outro canal deste servidor.
    Move(usize, i64),
}

#[derive(Default)]
pub struct Hubs {
    all: Vec<Hub>,
    /// A mesma enquanto o app viver: o servidor sabe que é a mesma ligação que voltou.
    session: String,
    seat: Option<Seat>,
    /// O que o servidor mandou, para a chamada saber.
    order: Option<Change>,
    /// De que servidor era a chamada que acabou de cair.
    fell: Option<(String, Instant)>,
    /// Com o app fora da tela, só fica o servidor da chamada.
    is_away: bool,
    /// Recados fechados de amigos que os servidores trouxeram.
    whispers: Vec<(PublicKey, Vec<u8>)>,
    reached: Option<(HashSet<PublicKey>, bool)>,
    /// A conta deixou de valer neste celular.
    pub is_unlinked: bool,
}

fn relay_address(Address { host, port }: &Address) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

impl Hubs {
    pub const fn set_away(&mut self, on: bool) {
        self.is_away = on;
    }

    pub const fn is_seated(&self) -> bool {
        self.seat.is_some()
    }

    fn seated(&self) -> Option<(&Hub, &Seat)> {
        let seat = self.seat.as_ref()?;
        Some((self.all.iter().find(|hub| hub.address == seat.address)?, seat))
    }

    fn open_client(&self, account: &Account, address: Address, saved: &str) -> Option<Client> {
        let it = &account.settings.interface;
        let me = account.hub_key()?.in_mood(Mood::from_code(&it.mood));
        let me = me.with_phrase(&clean_phrase(&it.phrase)).looking(it.look_at);
        let me: Key = me.in_session(&self.session);
        Some(Client::open(address, me, clean_name(&it.nickname), saved.parse().ok(), None))
    }

    /// Liga-se aos servidores da conta, e ouve o que eles contam.
    pub fn follow(&mut self, account: &mut Account, network: &Network) {
        if self.session.is_empty()
            && let Ok(seed) = Key::random_seed()
        {
            self.session = PublicKey(seed).to_string();
        }
        // Os que estão no computador de quem os hospeda têm outro endereço lá.
        let saved: Vec<_> =
            account.settings.servers.iter().filter(|it| !it.here).cloned().collect();
        let mut old = std::mem::take(&mut self.all);
        for saved in &saved {
            let found = old.iter().position(|hub| hub.address == saved.address);
            self.all.push(found.map_or_else(
                || Hub { address: saved.address.clone(), ..Hub::default() },
                |at| old.swap_remove(at),
            ));
        }
        drop(old);
        let seat = self.seat.as_ref().map(|seat| seat.address.clone());
        let mut has_changed = false;
        for (index, saved) in saved.iter().enumerate() {
            let hub = &mut self.all[index];
            if self.is_away && seat.as_ref() != Some(&hub.address) {
                // O que já se sabia continua na tela.
                (hub.client, hub.tunnel) = (None, None);
                continue;
            }
            if hub.tunnel.is_none()
                && let Some(code) = read_code(&hub.address)
            {
                let bare = Network { photo: None, ..network.clone() };
                hub.tunnel = Tunnel::open(code, account.me.name.clone(), bare).ok();
            }
            if hub.client.is_none()
                && let Some(place) = hub.place()
            {
                let client = self.open_client(account, place, &saved.key);
                self.all[index].client = client;
            }
            has_changed |= self.listen(index, account);
        }
        if has_changed {
            account.save();
        }
    }

    /// Verdadeiro quando há algo novo para salvar.
    fn listen(&mut self, index: usize, account: &mut Account) -> bool {
        let hub = &mut self.all[index];
        let Some(client) = &hub.client else { return false };
        client.refresh(&mut hub.state);
        let events: Vec<_> = std::iter::from_fn(|| client.poll()).collect();
        for event in events {
            let fell = self.fell.as_ref().filter(|(_, at)| at.elapsed() < LATE);
            let place = self.seat.as_ref().map(|it| &it.address).or(fell.map(|(place, _)| place));
            let is_mine = place == Some(&hub.address);
            match event {
                Event::Trouble(trouble) => {
                    hub.trouble = Some(match trouble {
                        nekoyobu_hub::Trouble::WrongPin => Trouble::WrongPin,
                        nekoyobu_hub::Trouble::WrongCode => Trouble::WrongCode,
                        _ => Trouble::NotAllowed,
                    });
                }
                // A voz é de um dispositivo só, e o último a entrar fica com ela.
                Event::SpeaksElsewhere if is_mine => {
                    self.order = Some(Change::Over(Some(Trouble::Elsewhere)));
                }
                Event::Expelled(_) if is_mine => {
                    self.order = Some(Change::Over(Some(Trouble::Expelled)));
                }
                Event::Whispered(from, data) => {
                    self.whispers.extend(unhex(&data).map(|data| (from, data)));
                }
                Event::Carried(channel, ..) if is_mine => {
                    self.order = Some(Change::Move(index, channel));
                }
                _ => {}
            }
        }
        if let Some(roster) = hub.state.unlinked.clone() {
            self.is_unlinked |= account.is_out(&roster);
            return false;
        }
        let hub = &mut self.all[index];
        if hub.state.phase != Phase::Open {
            return false;
        }
        let mut has_changed = false;
        let saved = account.settings.servers.iter_mut().filter(|it| !it.here).nth(index);
        if let Some(saved) = saved {
            let key = hub.state.key.map(|key| key.to_string()).unwrap_or_default();
            if (&saved.name, &saved.key) != (&hub.state.server, &key) {
                (saved.name, saved.key) = (hub.state.server.clone(), key);
                has_changed = true;
            }
        }
        // O perfil pode ter mudado em outro dispositivo: sem isto, o servidor não me mostra a ninguém.
        let kept = hub.state.kept.as_ref();
        let at = kept.map_or(0, |kept| kept.at);
        if hub.state.keeps && (at > hub.looked || hub.state.is_behind) {
            hub.looked = at;
            let known = kept.and_then(|kept| looks::read(&account.seed, kept));
            let me = &mut account.settings.interface;
            has_changed |= known.is_some_and(|known| looks::catch_up(me, &known));
            if at > me.look_at {
                me.look_at = at;
                has_changed = true;
            }
            if let Some(client) = &hub.client {
                client.set_name(&clean_name(&me.nickname));
                client.set_phrase(&clean_phrase(&me.phrase));
                client.set_mood(Mood::from_code(&me.mood));
                client.catch_up(at);
            }
        }
        has_changed
    }

    pub fn shown(&self, account: &Account) -> Vec<Shown> {
        let saved = account.settings.servers.iter().filter(|it| !it.here);
        let here = |hub: &Hub| {
            self.seat.as_ref().filter(|seat| seat.address == hub.address).map(|seat| seat.channel)
        };
        let shown = |(hub, saved): (&Hub, &nekoyobu_storage::SavedServer)| Shown {
            name: saved.name.clone(),
            standing: hub.standing(),
            online: hub.state.online(),
            is_direct: !hub.is_hidden(),
            groups: hub.groups(here(hub)),
            trouble: hub.trouble,
        };
        self.all.iter().zip(saved).map(shown).collect()
    }

    /// O código da segunda verificação.
    pub fn prove(&mut self, index: usize, code: String) {
        if let Some(hub) = self.all.get_mut(index) {
            hub.trouble = None;
            hub.ask(Ask::Code(code));
        }
    }

    pub fn unlock(&mut self, index: usize, channel: i64, pin: String) {
        let Some(hub) = self.all.get_mut(index) else { return };
        hub.trouble = (!is_pin(&pin)).then_some(Trouble::WrongPin);
        if hub.trouble.is_none() {
            hub.ask(Ask::Unlock { of: Sign::Voice(channel), pin });
        }
    }

    /// Senta em um canal. Quem chama abre a chamada, já fora da anterior.
    pub fn sit(&mut self, index: usize, channel: i64, network: &Network) -> Option<Entry> {
        self.stand();
        (self.order, self.fell) = (None, None);
        let hub = self.all.get_mut(index).filter(|hub| hub.state.phase == Phase::Open)?;
        hub.trouble = None;
        let voice = hub.voice(channel).filter(|voice| voice.locked != Some(true))?.clone();
        let (place, ticket) = (hub.place()?, Ticket::random().ok()?);
        let (only, hidden) = (hub.allowed(&voice), hub.is_hidden());
        let has_relay = hub.state.rules.as_ref().map_or(hub.state.relay, |rules| rules.relay);
        let relay = has_relay.then(|| RelayPass {
            server: relay_address(&place),
            ticket,
            lent: None,
            is_ample: hub.state.rules.is_some(),
        });
        // Antes de ligar: o servidor precisa conhecer o bilhete.
        let doing = Doing::default();
        hub.ask(Ask::Voice { channel: Some(channel), ticket: ticket.to_string(), doing });
        self.seat = Some(Seat {
            address: hub.address.clone(),
            channel,
            ticket,
            only: only.clone(),
            secret: voice.secret.clone(),
            hidden,
            doing,
            told: Instant::now(),
        });
        let server = network.meeting.first().cloned();
        let invite = Invite { addresses: Vec::new(), secret: voice.secret, server, lent: None };
        Some(Entry {
            key: RoomKey { invite, pass: voice.pass },
            about: About { owner: None, keeping: Keeping::Nobody, ..voice.name.as_str().into() },
            network: Network { only: Some(only), relay, hidden, ..network.clone() },
        })
    }

    /// Conta que saí.
    pub fn stand(&mut self) {
        if let Some((hub, seat)) = self.seated() {
            let ticket = seat.ticket.to_string();
            hub.ask(Ask::Voice { channel: None, ticket, doing: Doing::default() });
        }
        self.seat = None;
    }

    /// A chamada acabou sem eu pedir: o servidor ainda pode dizer por quê.
    pub fn fall(&mut self) {
        self.fell = self.seat.as_ref().map(|seat| (seat.address.clone(), Instant::now()));
        self.stand();
    }

    /// Por que a chamada que caiu acabou, se o servidor já disse.
    pub fn why_fell(&mut self) -> Option<Trouble> {
        self.fell.as_ref()?;
        let Some(Change::Over(why)) = self.order.take() else { return None };
        self.fell = None;
        why
    }

    /// Quem está em um servidor comigo se acha por ele, sem gastar o ponto de encontro.
    pub fn reach(&mut self, desk: &Friends) {
        for (from, data) in std::mem::take(&mut self.whispers) {
            desk.carried(from, data);
        }
        let open = self.all.iter().filter(|hub| hub.whispers());
        let members = open.flat_map(|hub| &hub.state.members).filter(|it| it.whispers);
        let here: HashSet<_> = members.map(|member| member.key).collect();
        let is_connecting =
            |hub: &Hub| hub.client.is_some() && hub.state.phase == Phase::Connecting;
        let reach = (here, self.all.iter().any(is_connecting));
        if self.reached.as_ref() != Some(&reach) {
            desk.set_reach(reach.0.clone(), reach.1);
            self.reached = Some(reach);
        }
    }

    /// Outra mesa de amigos ainda não sabe de ninguém.
    pub fn forget_reach(&mut self) {
        self.reached = None;
    }

    /// Manda um recado fechado por um servidor em que os dois estão.
    pub fn whisper(&self, to: PublicKey, data: &[u8]) {
        let knows = |hub: &&Hub| hub.state.members.iter().any(|it| it.key == to && it.whispers);
        if let Some(hub) = self.all.iter().filter(|hub| hub.whispers()).find(knows) {
            hub.ask(Ask::Whisper { to, data: hex(data) });
        }
    }

    /// Mantém a chamada em dia com o servidor. `shown` é a senha que ela usa, se fui eu que a abri.
    pub fn follow_voice(&mut self, now: Doing, shown: Option<&str>) -> Option<Change> {
        if let Some(order) = self.order.take().filter(|_| self.seat.is_some()) {
            return Some(order);
        }
        let Some((hub, seat)) = self.seated() else {
            return self.seat.take().map(|_| Change::Over(None));
        };
        let has_news = seat.doing != now && seat.told.elapsed() > TELL_EVERY;
        if has_news {
            let ticket = seat.ticket.to_string();
            hub.ask(Ask::Voice { channel: Some(seat.channel), ticket, doing: now });
        }
        let change = Self::changed(hub, seat, shown);
        let seat = self.seat.as_mut()?;
        if has_news {
            (seat.doing, seat.told) = (now, Instant::now());
        }
        if let Some(Change::Only(only, secret)) = &change {
            (seat.only, seat.secret) = (only.clone(), secret.clone());
        }
        change
    }

    fn changed(hub: &Hub, seat: &Seat, shown: Option<&str>) -> Option<Change> {
        if hub.state.phase.is_over() {
            return Some(Change::Over(Some(Trouble::Refused)));
        }
        // Fora do ar, a conversa continua: ela não passa pelo servidor.
        if hub.state.phase != Phase::Open || hub.state.voices.is_empty() {
            return None;
        }
        let Some(voice) = hub.voice(seat.channel) else {
            return Some(Change::Over(Some(Trouble::Closed)));
        };
        // A administração mudou como as pessoas se ligam: entrar de novo é o que vale.
        if hub.state.rules.is_some() && seat.hidden != hub.is_hidden() {
            return Some(Change::Over(Some(Trouble::Lost)));
        }
        let only = hub.allowed(voice);
        let is_old = shown.is_some_and(|secret| secret != voice.secret);
        let is_new = is_old || seat.only != only || seat.secret != voice.secret;
        is_new.then(|| Change::Only(only, voice.secret.clone()))
    }

    /// Quem a administração calou no canal em que estou, e se fui eu.
    pub fn hushed(&self, me: PublicKey) -> (Vec<PublicKey>, bool) {
        let Some((hub, seat)) = self.seated() else { return Default::default() };
        let members = hub.state.members.iter().filter(|it| it.is_hushed(seat.channel));
        let all: Vec<_> = members.map(|member| member.key).collect();
        let is_me = all.contains(&me);
        (all, is_me)
    }
}

/// A lista da conta em que este celular não está mais.
pub fn is_out(roster: &Roster, mine: &Roster, here: PublicKey) -> bool {
    roster.replaces(mine) && !roster.devices.contains(&here)
}
