# Cópias com mudanças

`iced_winit` é a 0.14.1 do [Iced](https://github.com/iced-rs/iced), com licença MIT, e uma mudança
só: nenhuma janela é desenhada mais de 90 vezes por segundo. As linhas mudadas têm “Nekoyobu” no
comentário. Ao atualizar o Iced, refazer a cópia e a mudança, ou apagar a pasta e o trecho
`[patch.crates-io]` do `Cargo.toml` se ele já tiver um limite próprio.

Até a 0.24.2, uma imagem que chegava à placa pedia para desenhar por fora do limite, e a janela
passava de 140. Agora tudo passa por ele, e cada desenho tem hora marcada, para a média ficar em 90.

Para medir: `cargo run --release -p nekoyobu --example ritmo`. Com `COM_IMAGENS=1`, imagens novas
chegam sem parar. Com `SO_A_VISTA=1`, mede só a janela à vista.

Também devolve à placa o que é das janelas que ninguém vê, quando o programa pede: `rescue::rest`.
Voltam sozinhas ao aparecer.

Quando a placa falha no meio de um texto, `rescue::contain` também solta a trava das fontes. Até a
0.33.0 ela ficava marcada, e o texto seguinte fechava o programa. Para provar: `NEKO_FALHA=placa`, ou o
teste em `src/rescue.rs`, com `cargo test -p iced_winit rescue`.

`iced_wgpu` é a 0.14.0 do mesmo Iced, com a mesma licença, e estas mudanças: as imagens
que ninguém desenha há uns segundos saem da placa mesmo sem chegar outra, e o espaço delas encolhe
depois. Sem isto, as fotos de uma conversa já fechada ficavam na placa até o programa fechar.
Os desenhos em SVG, em `src/image/vector.rs`, saem do tamanho exato que ocupam na tela, com cada ponto
em um ponto, e as beiras seguem a mesma conta das letras. Antes sobrava um ponto, e em 125% uma linha do
desenho sumia: os ícones pareciam serrilhados. Teste: `drawings_have_no_steps_at_any_scale`.
`src/window/card.rs` é novo: diz por que o Windows tirou a placa do programa, e a tira de propósito
nos testes. Para provar: `NEKO_FALHA=placa-some`.

`windows-capture` é a 2.0.1 de [NiiightmareXD](https://github.com/NiiightmareXD/windows-capture), com
licença MIT, e uma mudança só: a captura guarda duas imagens em vez de uma. Com um jogo ocupando a
placa inteira, o envio subiu de 34 para 60 quadros por segundo, e de 16 para 31 em um jogo mais
pesado. Para medir: teste `my_preview_keeps_up_with_a_heavy_game`, em `crates/video/src/mirror.rs`.

`sctp-proto` é a 0.10.9 de [algesten](https://github.com/algesten/sctp-proto), com licença MIT ou
Apache 2.0, e duas mudanças:

- Um pedaço perdido é repetido depois de 300 ms, e não de 1 s. No túnel de um servidor na casa de alguém,
  a voz espera atrás dele. A espera por uma confirmação é de até 200 ms: menos que isso repetiria à toa.
  Para medir: teste `a_lost_piece_does_not_hold_the_voice_for_long`, em `crates/network/src/tunnel.rs`.
- `set_window`, para quem cuida do próprio ritmo, como `crates/network/src/pace.rs`. As regras comuns
  cortam a velocidade pela metade a cada perda e recuperam um pacote por ida e volta. Com ela, as perdas
  são achadas e repetidas todas juntas, e o ritmo segue o atraso. Só vale depois de um arquivo começar a
  sair. Sem ela, no máximo 1 MB a caminho (`MOST_UNPACED`), mesmo que o outro lado aceite mais. Para medir: testes `a_file_uses_what_the_connection_has`, `how_fast_a_file_goes` e
  `a_file_beside_a_screen`, em `crates/network/src/band.rs`. As provas da própria biblioteca rodam com
  `cargo test --lib` dentro da pasta dela.

`cryoglyph` é a 0.1.0 de [hecrj](https://github.com/iced-rs/cryoglyph), com licença MIT, Apache 2.0 ou
Zlib, e uma mudança só, em `src/shader.wgsl`: quanto mais clara a letra, mais a beira dela conta. Sem
isto, texto claro em fundo escuro sai fino e parece serrilhado. Para ver: teste
`photo_of_the_letters`, em `apps/desktop/src/ui/tests.rs`, que amplia as letras.

`str0m` é a 0.26.0 de [algesten](https://github.com/algesten/str0m), com licença MIT ou Apache 2.0, sem os
exemplos e testes dela, e sete mudanças em `src`:

- `streams/register_nack.rs`: um pacote reenviado é aceito entre os 2048 últimos, e não os 100. Uma tela manda
  mais de mil por segundo: o de um amigo longe chegava sempre tarde demais, e a imagem parava.
- `streams/send.rs`: `set_echo` manda cada pacote duas ou três vezes, como reenvios comuns. Quem decide é
  `crates/network/src/band.rs`.
- `session.rs`: guarda os últimos 16 384 envios, e não 1000. Longe, a resposta voltava depois de o envio
  ser esquecido, a medida da rede parava e o atraso só crescia. E quem assiste pede o que faltou a cada 8 ms, e não 33.
- `dtls.rs`: a cifra só guarda 30 pacotes à espera de leitura, e jogava fora o resto. Com o computador ocupado chegam
  mais que isso de uma vez, e a voz ao lado de um arquivo falhava. Agora eles esperam. Teste:
  `a_crowd_of_packets_at_once_is_all_read`, em `crates/network/src/tunnel.rs`.
- `sctp/snap.rs`, `sctp/mod.rs` e `channel.rs`: até 8 MB recebidos sem confirmar, e não 1, e o acesso a
  `set_window`.
- `session.rs` e `bwe/mod.rs`: só enche a rede para a medir enquanto alguém quer uma imagem. Antes eram 65 pacotes por
  segundo a cada pessoa da chamada, até o fim dela. Teste: `crates/network/tests/crowd.rs`.
- `streams/send.rs` e `streams/receive.rs`: o relatório de envio só sai se algo foi enviado desde o último, e o de
  recebimento, se algo já chegou. Uma conversa sem chamada mandava
  dois por segundo, sobre som e imagem que não existiam.

Para medir: teste `a_friend_far_away_still_sees_the_screen_move` e
`the_delay_does_not_grow_with_the_distance`, em `band.rs`. Ao atualizar, refazer as
sete; procurar por “Nekoyobu” no código.

`mundy` é a 0.2.3 de [tautropfli](https://github.com/tautropfli/mundy), com licença Apache 2.0, e uma
mudança só: usa o `zbus` 6.9, sem a falha RUSTSEC-2026-0724. Só existe no Linux, para seguir o tema
claro ou escuro do sistema. Quando sair uma versão com o `zbus` 6, apagar a pasta e o trecho dela em
`[patch.crates-io]`.
