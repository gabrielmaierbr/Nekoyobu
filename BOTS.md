# Bots

Um bot é um programa seu que entra em um servidor de grupo como um membro. Ele aparece com a marca **BOT**, não conta como pessoa online e só pode o que os cargos dele deixam. Dá para fazer em qualquer linguagem: a ponte cuida da rede, das chaves e das assinaturas, e o seu programa só lê e escreve linhas de texto.

Precisa de um servidor na 0.20.0 ou mais novo.

## Ligar um bot

1. No servidor, em **Gerenciar**, **Bots**, escolha **Criar bot**. Dê um nome e os cargos.
2. Copie a chave. Ela só aparece uma vez. Guarde em um arquivo, por exemplo `chave.txt`. Quem a tiver fala como o bot.
3. Baixe o servidor de grupo na [página dos lançamentos](https://github.com/gabrielmaierbr/Nekoyobu/releases/latest), para Windows ou Linux. Só o programa interessa: não precisa ligar um servidor.
4. Abra a ponte, com o seu programa depois de `--`:

```
nekoyobu-servidor bot @chave.txt -- python musica.py C:/Musicas
```

O bot fica ligado enquanto essa janela estiver aberta, e volta sozinho se a internet cair. Para desligar de vez, apague-o em **Gerenciar**: a chave deixa de valer.

> Em um servidor que fica no computador de alguém, e não em uma VPS, o bot precisa rodar nesse mesmo computador.

## Exemplos prontos

Na pasta [bots](bots), em Python, sem instalar mais nada:

- **`musica.py`** toca as músicas de uma pasta, ou uma rádio, no canal de voz de quem pede. Precisa do [ffmpeg](https://ffmpeg.org).
- **`moderacao.py`** apaga palavras proibidas e quem repete demais.
- **`avisos.py`** dá as boas-vindas e manda um aviso por dia.

## Como a conversa funciona

Cada linha é um objeto JSON. O programa **lê** o que acontece na entrada padrão e **escreve** o que quer na saída padrão. Para mostrar algo na janela, use a saída de erros.

### O que chega

| `event` | Quando | O que traz |
|---|---|---|
| `ready` | Entrou | `server`, `me`, `channels`, `voices`, `members`. Desde a 0.31.0, também `radio`, o canal de texto escolhido para a rádio, ou nulo, e `chat`, a conversa de cada canal de voz. Se `radio` mudar, chega um `state` |
| `message` | Alguém escreveu | `id`, `channel`, `channel_name`, `text`, `author`, `mentions_me`, `reply_to`, `files`. Desde a 0.32.0, `radio`: se quem escreveu pode ligar a rádio (`start`), pedir (`ask`) e controlar (`control`), e se pular é por votação (`votes`) |
| `joined`, `left` | Alguém virou membro, ou saiu | `member` |
| `waiting` | Alguém espera ser aceito | `member` |
| `online`, `offline` | Alguém se ligou, ou saiu do ar | `member` |
| `voice` | Alguém entrou, saiu ou mudou de canal de voz | `member`, com o canal de agora em `voice` |
| `music_end` | A música que o bot pôs acabou, ou alguém parou o som ao vivo | `voice` |
| `skip` | Alguém no canal clicou em pular. O bot decide o que fazer. Desde a 0.24.0 | `voice`, `member` e, desde a 0.32.0, `radio` |
| `error` | Um pedido não deu certo | `why` |

Uma pessoa tem `key`, `name`, `role` (`member`, `admin` ou `owner`), `grades`, `bot`, `online` e `voice`.

### O que se pode pedir

| `do` | O que mais vai junto |
|---|---|
| `say` | `channel`, `text` e, se quiser, `reply_to` e `files`, com caminhos deste computador |
| `typing` | `channel` |
| `phrase` | `text`: a frase do perfil dele. Desde a 0.31.0. Com `!radio`, quem ligar a rádio usa a deste bot, e não a do próprio computador |
| `react` | `message`, `emoji` e, para tirar, `on: false` |
| `pin` | `message` e, para soltar, `on: false` |
| `delete` | `message` |
| `play` | `voice`, `file` ou `live` e, se quiser, `title` |
| `queue` | `voice`, `next` com os nomes do que vem depois e, se quiser, `skip` como `false` para tirar o botão de pular. Vale para o que toca agora e para o que tocar depois, até outro `queue` ou `stop`. Desde a 0.24.0 |
| `stop` | `voice` |
| `move` | `member`, `voice` |
| `expel` | `member`: tira do canal de voz |
| `hush` | `member` e, se quiser, `voice` e `on: false` |
| `ban` | `member` |
| `admit` | `member` e, para recusar, `yes: false` |
| `state` | Nada: responde com tudo o que há no servidor agora |

`channel` e `voice` aceitam o número ou o nome. `member` é a `key` da pessoa. Apagar e fixar pedem um cargo que apague mensagens, e mover, calar, aceitar e banir, um que cuide das pessoas.

```
{"event":"message","id":12,"channel":1,"channel_name":"geral","text":"oi, @Vigia","mentions_me":true,...}
{"do":"say","channel":"geral","text":"**Oi!**","reply_to":12}
```

O texto aceita `**negrito**`, `*itálico*`, `` `código` `` e `||spoiler||`.

## Música

Cada pessoa no canal baixa o arquivo e o toca no próprio programa, no mesmo ponto que as outras, com o volume que escolher. O arquivo tem até 64 MB e some do servidor depois. Toque só o que você tem direito de tocar.

Um `title` como `Garota de Ipanema · Tom Jobim` mostra o nome em cima e o artista embaixo. O que o bot escreve no chat de um canal de voz aparece sem avisar ninguém, a não ser quem ele marcar.

O bot não entra no canal de voz como uma pessoa nem compartilha a tela. O som é estéreo, a 128 kbps, e não passa pelo tratamento da voz.

### Ao vivo

Para o que não é um arquivo pronto, use `live` no lugar de `file`. Precisa do ffmpeg, e da 0.22.0 no servidor e no programa de quem ouve.

```
{"do":"play","voice":"voz","live":"https://radio.exemplo/ao-vivo","title":"Rádio"}
{"do":"queue","voice":"voz","next":["Segunda música","Terceira música"]}
{"do":"play","voice":"voz","live":["-f","pulse","-i","saida.monitor"],"title":"Som deste computador"}
{"do":"play","voice":"voz","live":["-f","s16le","-ar","48000","-ac","2","-i","tcp://127.0.0.1:9000?listen"]}
```

- **Um endereço** `http://` ou `https://`: uma rádio, ou qualquer som que o ffmpeg abra pela internet.
- **Uma lista:** a entrada do ffmpeg, do jeito que ele a pede. No Linux, o som de uma saída do computador. Ou o que o seu programa já toca, como no terceiro exemplo: ele se liga a essa porta e manda o som sem compressão, tão rápido quanto quiser. A ponte acerta o ritmo.

A ponte manda o som 1,5 segundo adiantado, e cada programa junta isso antes de tocar. Uma internet que oscila, um servidor longe ou um computador que engasga não cortam a música. Até três canais ao mesmo tempo por bot.

Não passe para `live` um endereço ou uma lista que alguém escreveu no chat: o computador do bot o abriria.

## Cuidados

- A chave dá ao programa tudo o que os cargos do bot permitem. Dê só os que ele usa.
- O bot lê todas as mensagens dos canais que vê. Avise as pessoas, e não guarde o que não precisa.
- O servidor aceita uns 8 pedidos por segundo de cada um.

## O robô da rádio

A rádio do Nekoyobu toca pelo **Utaneko**, um robô que o próprio servidor cria na primeira vez que alguém escreve `!radio`. Quem administra escolhe, em Gerenciar, Bots, quem liga, quem pede músicas, quem controla e como se pula. Para tocar por um bot seu, crie-o ali e cole a chave dele em **Usar chave**.

A rádio usa o [Aeri](https://github.com/grapedjuice/aeri), de grapedjuice e colaboradores, sob a GPL-3.0. O Nekoyobu não é ligado ao projeto.
