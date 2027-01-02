#!/bin/bash
# Prova um AppImage de verdade, em uma tela de mentira: abre, desenha, entra em uma sala, leva os
# dados para a pasta da pessoa e troca a si mesmo por uma versão nova.
# Uso: tools/appimage-test.sh <AppImage> <AppImage de teste> <pasta do lançamento> <versão> <fotos>
#
# O de teste diz ser a 0.0.1 e procura em http://127.0.0.1:8799, com a chave de teste.
set -euo pipefail
real=$(realpath "$1"); old=$(realpath "$2"); release=$(realpath "$3"); version=$4
photos=$(realpath -m "$5"); mkdir -p "$photos"
root=$(dirname "$(dirname "$(realpath "$0")")")
home=$(mktemp -d); export HOME="$home" LANG=pt_BR.UTF-8
unset WAYLAND_DISPLAY XDG_CONFIG_HOME XDG_DATA_HOME
[ -n "${XDG_RUNTIME_DIR:-}" ] || export XDG_RUNTIME_DIR=$(mktemp -d)
fail() { echo "FALHOU: $1"; import -window root "$photos/falha.png" || true; exit 1; }
photo() { import -window root "$photos/$1.png"; }
# Os lugares são os de uma janela de 1280 por 800 no canto da tela.
press() { xdotool mousemove "$1" "$2"; sleep 0.3; xdotool click 1; sleep 0.5; }
# De “Antes de entrar”, o último controle entra na chamada. Pelo teclado, porque a altura da tela
# muda quando o computador não tem microfone.
join() {
    xdotool mousemove 640 400; sleep 0.3
    xdotool windowfocus --sync "$(xdotool getmouselocation --shell | sed -n 's/^WINDOW=//p')" || true
    xdotool key shift+Tab; sleep 0.3; xdotool key Return; sleep 0.5
}
# O código de recuperação aparece em uma conta nova, quando o ponto de encontro responde. Entre os dois
# botões dele, o fundo é mais claro que o da tela. O botão Depois o fecha.
calm() {
    local tone
    for _ in $(seq 40); do
        tone=$(import -window root miff:- | convert - -crop 1x1+640+537 -format '%[fx:int(255*r)]' info:-)
        if [ "${tone:-0}" -gt 18 ]; then sleep 0.7; press 501 537; sleep 1; return; fi
        sleep 0.5
    done
}
# Quem abriu a sala escolhe entre copiar e trocar o convite, em um menu embaixo do botão. Descendo por ele, o
# primeiro clique que vale é o de copiar.
copy_invite() {
    local from at
    for from in 60 70 80 90; do
        press 1210 28
        for at in $(seq "$from" 10 140); do
            press 1210 "$at"; invite=$(xclip -selection clipboard -o 2>/dev/null || true)
            if [[ "$invite" == NEKO-* ]]; then return; fi
        done
    done
    fail "não copiou o convite"
}
# Estas contas são de mentira: já pediram a insígnia dos primeiros 50 tantas vezes que não pedem mais. Sem
# isto, cada prova gastava três dos 50 números de verdade.
no_medal() { printf 'version = 2\nasks = 255\n' > "$1/Data/Settings/medals.toml"; }
window() { xdotool search --sync --onlyvisible --name Nekoyobu | head -1; }

echo "== abre e traz os dados que estavam ao lado"
place="$home/Meu Neko"; mkdir -p "$place"; cp "$real" "$place/Neko.AppImage"
mkdir -p "$place/Data/Settings"
# Sem ninguém para aceitar quem chega depois.
printf 'version = 2\nterms = 9\nwarn_direct = false\nnickname = "Teste"\nauto_update = false\nlanguage = "pt-BR"\napproval = false\n' \
    > "$place/Data/Settings/interface.toml"
no_medal "$place"
"$place/Neko.AppImage" > "$photos/saida.txt" 2>&1 & pid=$!
timeout 30 bash -c "$(declare -f window); window" > /dev/null || fail "nenhuma janela"
sleep 5; photo inicio
kill -0 $pid || { cat "$photos/saida.txt"; fail "fechou sozinho"; }
id=$(window); xdotool windowfocus --sync "$id" || true
calm
# Oito controles até “Criar sala”. Prova também o teclado.
for _ in 1 2 3 4 5 6 7 8; do xdotool key Tab; sleep 0.15; done; xdotool key Return; sleep 3; photo antes
join; sleep 8; photo sala
own="$home/.local/share/Nekoyobu"; ls -la "$own/Settings"
[ -s "$own/Settings/identity.toml" ] || fail "não guardou a identidade"
grep -q Teste "$own/Settings/interface.toml" || fail "não trouxe a conta"
[ ! -e "$place/Data" ] || fail "deixou os dados para trás"
[ "$(stat -c %a "$home/.config/Nekoyobu/key")" = 600 ] || fail "a chave não está protegida"

echo "== abrir de novo não abre outro"
timeout 15 "$place/Neko.AppImage" > /dev/null 2>&1 || fail "abriu uma segunda cópia"
kill -0 $pid || fail "a primeira fechou"

echo "== nem de outra pasta: a conta é a mesma"
mkdir "$home/copia"; cp "$real" "$home/copia/"
timeout 15 "$home/copia/$(basename "$real")" > /dev/null 2>&1 || fail "abriu a mesma conta duas vezes"

echo "== outra pessoa entra na mesma sala"
copy_invite
other="$home/Amiga"; mkdir -p "$other/Data/Settings"; cp "$real" "$other/"; touch "$other/portatil.txt"
printf 'version = 2\nterms = 9\nwarn_direct = false\nnickname = "Amiga"\nauto_update = false\nlanguage = "pt-BR"\n' \
    > "$other/Data/Settings/interface.toml"
no_medal "$other"
# É outra pessoa, que na vida real estaria em outro computador.
NEKO_OUTRO=amiga "$other/$(basename "$real")" > "$photos/saida-amiga.txt" 2>&1 & friend=$!
sleep 6; calm; press 785 240; press 873 240; sleep 2; photo amiga-antes; join
for _ in $(seq 30); do [ -s "$own/Settings/people.toml" ] && break; sleep 1; done
sleep 8; photo amiga-na-sala
grep -q Amiga "$own/Settings/people.toml" || fail "a primeira não viu a segunda"
grep -q Teste "$other/Data/Settings/people.toml" || fail "a segunda não viu a primeira"
kill $friend; wait $friend 2>/dev/null || true; sleep 4; photo sala-depois
kill $pid; wait $pid 2>/dev/null || true

echo "== pasta que não aceita escrita"
if [ "$(id -u)" != 0 ]; then
    closed="$home/fechada"; mkdir "$closed"; cp "$real" "$closed/"; chmod 555 "$closed"
    HOME="$home/outra" "$closed/$(basename "$real")" > /dev/null 2>&1 & pid=$!
    sleep 6; kill $pid; wait $pid 2>/dev/null || true; chmod 755 "$closed"
    [ -d "$home/outra/.local/share/Nekoyobu/Settings" ] || fail "não usou a pasta da pessoa"
    [ ! -e "$closed/Data" ] || fail "escreveu onde não devia"
fi

echo "== troca a si mesmo"
swap="$home/troca"; mkdir -p "$swap/Data/Settings"; cp "$old" "$swap/Outro nome.AppImage"; touch "$swap/portatil.txt"
printf 'version = 2\nterms = 9\nwarn_direct = false\nnickname = "Fica"\n' > "$swap/Data/Settings/interface.toml"; no_medal "$swap"
cmp -s "$old" "$real" && fail "as duas versões são iguais"
python3 "$root/tools/release-server.py" "$release" "$version" & server=$!
trap 'kill $server' EXIT; sleep 1
"$swap/Outro nome.AppImage" & pid=$!
for _ in $(seq 60); do [ -e "$swap/Nekoyobu-atualizacao/update.json" ] && break; sleep 0.5; done
[ -e "$swap/Nekoyobu-atualizacao/update.json" ] || fail "não baixou"
kill $pid; wait $pid 2>/dev/null || true; sleep 1
"$swap/Outro nome.AppImage" & sleep 8; photo atualizado
cmp "$swap/Outro nome.AppImage" "$real" || fail "não virou a versão nova"
[ -x "$swap/Outro nome.AppImage" ] || fail "perdeu a permissão"
pgrep -f "Outro nome.AppImage" > /dev/null || fail "a nova não abriu"
grep -q Fica "$swap/Data/Settings/interface.toml" || fail "perdeu os dados"
ls -la "$swap"
pkill -f "Outro nome.AppImage" || true; sleep 2

echo "== troca no meio de uma chamada, e volta a ela"
call="$home/chamada"; mkdir -p "$call/Data/Settings"; cp "$old" "$call/Neko.AppImage"; touch "$call/portatil.txt"
printf 'version = 2\nterms = 9\nwarn_direct = false\nnickname = "Volta"\n' > "$call/Data/Settings/interface.toml"; no_medal "$call"
"$call/Neko.AppImage" &
# Só há o que trocar depois que a versão nova chega.
for _ in $(seq 60); do [ -e "$call/Nekoyobu-atualizacao/update.json" ] && break; sleep 0.5; done
[ -e "$call/Nekoyobu-atualizacao/update.json" ] || fail "não baixou"
sleep 4; calm; press 398 160; sleep 2; join; sleep 8; press 263 753; press 103 596; sleep 1; photo atualizar-na-chamada
press 772 221
for _ in $(seq 40); do cmp -s "$call/Neko.AppImage" "$real" && break; sleep 0.5; done
cmp "$call/Neko.AppImage" "$real" || fail "não trocou no meio da chamada"
sleep 14; photo de-volta-na-sala
printf nada | xclip -selection clipboard; copy_invite
grep -q resume "$call/Data/Settings/interface.toml" && fail "voltaria à sala para sempre"
pkill -f "$call/Neko.AppImage" || true
echo "tudo certo"
