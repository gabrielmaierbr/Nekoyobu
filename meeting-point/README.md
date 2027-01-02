# Ponto de encontro do Nekoyobu

Apresenta quem tem o convite a quem criou a sala. A chamada não passa por aqui, e as mensagens chegam lacradas com a senha do convite.

Roda no plano gratuito da Cloudflare. Precisa do [Node.js](https://nodejs.org).

```powershell
npm.cmd install
npx.cmd wrangler login
npx.cmd wrangler deploy
```

O programa usa dois, um principal e um de reserva, na lista `MEETING_POINTS` de `crates/network/src/lib.rs`. O anfitrião atende nos dois, e quem entra usa o que responder. Os do projeto são publicados assim, e não com o comando acima, que criaria outro servidor:

```powershell
npx.cmd wrangler deploy --config wrangler.reserva.jsonc
npx.cmd wrangler deploy --config wrangler.principal.jsonc
```

Quem distribuir uma versão própria precisa publicar os seus e trocar a lista. O domínio precisa estar ativo na conta da Cloudflare: veja `routes`.

## Pedidos de amizade à espera

Com o cabeçalho `X-Bando-Letter: <64 letras hexadecimais>`, quem bate em uma porta sem anfitrião deixa o pedido, lacrado, de até 4 KB. O anfitrião o recebe ao se ligar, e a resposta o apaga. Cabem 32 por porta, um por remetente, por 30 dias. Com a fila cheia, a rede que ocupa mais lugares cede o mais antigo a quem chega de outra. Uma mensagem vazia desiste dele.

## A cópia de um perfil

`/v1/vault/<64 letras hexadecimais>` guarda uma cópia cifrada de até 256 KB, para quem perder o computador. O endereço sai do código de recuperação da pessoa, e o servidor não sabe de quem é nem consegue abri-la. Sem cabeçalho, devolve a cópia, ou 404. Com `X-Bando-Owner`, a mensagem recebida a troca, e uma vazia a apaga; a prova precisa ser a da primeira vez. Sem ser renovada por um ano, some. Cada rede deixa até 20 cópias novas por dia; renovar não conta.

## De quem é cada lugar

A porta de uma pessoa sai do ID dela, e a da equipe e os murais, de uma chave pública: qualquer um sabe onde ficam. Por isso:

- **`X-Bando-Keep: 1`**, junto de `X-Bando-Owner`, prende a porta à prova de dono por 400 dias, contados da última vez que ela veio. Sem ele, são 10 minutos, como em uma sala.
- **`X-Bando-Claim`** leva a chave pública e a assinatura de `Nekoyobu dono do lugar 1`, do lugar e da prova de dono. Quem a tem toma o lugar de volta de quem chegou antes. O programa só o manda depois de um 409, porque a chave diz de quem é a porta.

As contas estão em `crates/deed`.

## A idade de uma conta

`/v1/birth/<64 letras hexadecimais>` assina que aquela conta já existia agora, nos cabeçalhos, como o carimbo. Recebe um resumo da chave e não o guarda. Cada rede pede até 5 por dia.

## Contra abuso

- **Por rede:** 60 ligações por minuto. Em IPv6, a casa inteira conta como uma.
- **Sem guardar IPs:** a fila e a conta de cópias usam uma marca, um resumo do IP com o segredo `STAMP_KEY` e o lugar. A da fila tem 16 bits e some com o pedido. A das cópias muda a cada dia e some em um.
- **Antes do servidor:** o que chega até aqui já gastou a cota do dia, mesmo recusado. Por isso o domínio precisa também de duas regras, em Segurança, no painel da Cloudflare:
    1. Regra personalizada, **Bloquear**, com os endereços dos dois servidores: `(http.host in {"PRINCIPAL" "RESERVA"} and not (starts_with(http.request.uri.path, "/v1/") and any(lower(http.request.headers["upgrade"][*])[*] eq "websocket")))`
    2. Limite de taxa, **Bloquear**, no caminho que começa com `/v1/`: 40 pedidos em 10 segundos, por IP.

## Quantos estão online

`/v1/online` aceita uma ligação de cada programa aberto e manda a todas quantas são, em texto. Não pede nada que diga de quem é, e só guarda o último total avisado. Várias mudanças em 30 segundos viram um aviso só. O programa usa apenas o principal.

## Carimbo de horário

`/v1/stamp/<sha256>` devolve a hora e uma assinatura Ed25519, nos cabeçalhos, e não guarda nada. Só funciona com a chave privada, em formato JWK, no segredo `STAMP_KEY` de cada servidor. A pública fica em `crates/network/src/stamp.rs`. Sem a chave, o resto funciona igual.

As mesmas regras existem em Rust, em `crates/meeting-point`, só para os testes. Ao mudar um, mudar o outro.
