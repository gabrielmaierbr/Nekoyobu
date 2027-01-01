<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-fundo-escuro.svg">
  <img src="assets/brand/logo-fundo-claro.svg" alt="Nekoyobu" width="460">
</picture>

<br>

**Voz, tela e webcam entre amigos.**

Grátis, sem cadastro e de código aberto.

[![Versão](https://img.shields.io/github/v/release/gabrielmaierbr/Nekoyobu?label=vers%C3%A3o&color=FF0084&labelColor=1B1821&style=for-the-badge)](https://github.com/gabrielmaierbr/Nekoyobu/releases/latest)
[![Sistemas](https://img.shields.io/badge/Windows%20%C2%B7%20Linux%20%C2%B7%20Mac%20%C2%B7%20Android-1B1821?style=for-the-badge)](https://github.com/gabrielmaierbr/Nekoyobu/releases/latest)
[![Licença](https://img.shields.io/badge/GPL--3.0-1B1821?style=for-the-badge)](LICENSE)

### [Baixar](https://github.com/gabrielmaierbr/Nekoyobu/releases/latest) &nbsp;·&nbsp; [Conhecer no site](https://nekoyobu.gmaier.com.br/)

</div>

<br>

## O que ele faz

<table>
  <tr>
    <td><b>Voz</b></td>
    <td>Até 15 pessoas, sem eco e com menos ruído. Volume de cada um, apertar para falar e atalhos que funcionam no jogo.</td>
  </tr>
  <tr>
    <td><b>Tela&nbsp;e&nbsp;webcam</b></td>
    <td>Até 4K e 90 quadros por segundo, com o som só do programa escolhido. Várias ao mesmo tempo, em mosaico ou em uma janela sobre o jogo.</td>
  </tr>
  <tr>
    <td><b>Amigos</b></td>
    <td>Conversa particular, chamada com toque, perfil com foto animada, o jogo aberto e a música que toca.</td>
  </tr>
  <tr>
    <td><b>Salas</b></td>
    <td>Entre com um convite. A sala continua quando quem a criou sai, e abre de novo outro dia.</td>
  </tr>
  <tr>
    <td><b>Chat</b></td>
    <td>Imagens, vídeos, links e arquivos de qualquer tamanho, com pausa e retomada.</td>
  </tr>
  <tr>
    <td><b>Rádio</b></td>
    <td>Peça músicas no chat e ouçam juntos, com a letra. Quem liga precisa do Windows. Quem ouve, não.</td>
  </tr>
  <tr>
    <td><b>No&nbsp;celular</b></td>
    <td>A mesma conta do computador, no Android: fale, converse, assista às telas e use a câmera. Os avisos chegam com o app fechado.</td>
  </tr>
  <tr>
    <td><b>Servidor&nbsp;do&nbsp;grupo</b></td>
    <td>Opcional. Canais, cargos, histórico, busca e <a href="BOTS.md">bots</a>, no seu computador ou em uma VPS. <a href="apps/server/docker/LEIA-ME.txt">Como hospedar</a>.</td>
  </tr>
</table>

Em português, inglês e espanhol.

## Instalar

| Sistema | Arquivo | Funciona em |
|:--|:--|:--|
| **Windows** | `Nekoyobu_Setup.exe` | Windows 10 e 11 |
| **Linux** | `linux-x64.zip` | Sistemas de 2022 em diante, com Vulkan e PipeWire |
| **Mac** | `mac.zip` | macOS 13 em diante, Apple ou Intel |
| **Android** | `android.apk` | Android 10 em diante, 64 bits |

Está tudo na [página da versão mais nova](https://github.com/gabrielmaierbr/Nekoyobu/releases/latest), com o passo a passo de cada sistema. Depois, o programa se atualiza sozinho.

> O Nekoyobu ainda não tem certificado da Microsoft nem da Apple, e o sistema pode avisar que não o conhece. No Windows: **Mais informações**, **Executar assim mesmo**. No Mac: Ajustes, Privacidade e Segurança, **Abrir Mesmo Assim**. No Android, permita instalar apps do navegador que baixou o arquivo.

## Privacidade

- **Sem cadastro.** A sua conta é uma chave que fica com você, nos seus aparelhos.
- **Cifrado de ponta a ponta.** Só quem está na conversa a lê.
- **Conversas só com quem participou,** por até 6 meses, no aparelho de cada um.

[Política de privacidade](PRIVACY.md) · [Termos de uso](TERMS.md) · [Para autoridades](AUTHORITIES.md)

## Para quem programa

Feito em Rust, com [Iced](https://iced.rs).

```sh
cargo run --release -p nekoyobu
```

No Windows, precisa das ferramentas de C++ do Visual Studio e do CMake. No [Linux](.github/workflows/linux.yml) e no [Mac](.github/workflows/mac.yml), o que falta está em cada receita. O app de [Android](.github/workflows/android.yml) usa o mesmo núcleo em Rust, com telas em Kotlin.

Achou um problema ou tem uma ideia? [Conte aqui](https://github.com/gabrielmaierbr/Nekoyobu/issues), sem dados pessoais: a página é pública.

## Créditos

A rádio usa o [Aeri](https://github.com/grapedjuice/aeri), de grapedjuice e colaboradores, e a letra vem do [Better Lyrics](https://betterlyrics.org). O Nekoyobu não é ligado a nenhum dos dois projetos.

## Licença

[GPL-3.0](LICENSE). Versões modificadas precisam continuar abertas e usar [outro nome e outra marca](TRADEMARK.md).

<br>

<div align="center">

<img src="assets/brand/simbolo-fundo-claro.svg" alt="" width="56">

<sub><b>English:</b> voice, screen and webcam among friends. Free, open source, no sign-up.<br>
<a href="https://github.com/gabrielmaierbr/Nekoyobu/releases/latest">Download for Windows, Linux, Mac and Android</a></sub>

</div>
