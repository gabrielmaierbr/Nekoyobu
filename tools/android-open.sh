#!/bin/sh
# Instala o app no celular simulado, abre, passeia por ele e tira fotos. Falha se ele cair.
set -eu
adb="$ANDROID_HOME/platform-tools/adb"
# O Android simulado às vezes congela em um comando: sem prazo, a prova ficaria parada até o fim da hora.
printf '#!/bin/sh\nexec timeout -k 5 200 "%s" "$@"\n' "$adb" > adb-com-prazo
chmod +x adb-com-prazo
adb="$PWD/adb-com-prazo"
id=io.github.gabrielmaierbr.nekoyobu
mkdir -p fotos
# O mesmo app que vai para as pessoas, só que com uma assinatura de brincadeira.
keytool -genkeypair -keystore prova.jks -storepass prova-prova -alias prova -keyalg RSA -dname CN=prova 2> /dev/null
signer=$(ls -d "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -1)
"$signer" sign --ks prova.jks --ks-pass pass:prova-prova --out prova.apk \
    apps/android/app/build/outputs/apk/release/app-x86_64-release-unsigned.apk
"$adb" install -r prova.apk
"$adb" shell pm grant $id android.permission.RECORD_AUDIO
"$adb" shell pm grant $id android.permission.POST_NOTIFICATIONS 2> /dev/null || true
# O Android explica a tela cheia na primeira vez, por cima dela.
"$adb" shell settings put secure immersive_mode_confirmations confirmed
# O mesmo que a pessoa tocar em Permitir, quando o Android pergunta da bateria.
"$adb" shell dumpsys deviceidle whitelist +$id > /dev/null
"$adb" logcat -c
photo() { "$adb" exec-out screencap -p > "fotos/$1.png"; }
alive() {
    "$adb" shell pidof $id > /dev/null || { echo "caiu: $1"; "$adb" logcat -d -b crash | tail -60; exit 1; }
}
# O Android às vezes mata quem lê a tela, ou diz que leu sem ter lido: sem apagar a leitura anterior, ela valeria.
look() {
    for _ in 1 2 3 4 5 6; do
        "$adb" shell rm -f /sdcard/tela.xml
        "$adb" shell uiautomator dump /sdcard/tela.xml > /dev/null 2>&1 || true
        "$adb" shell test -s /sdcard/tela.xml && return
        sleep 2
    done
    echo "não consegui ler a tela"
    photo nao-achei
    exit 1
}
# Onde está o centro do que tem este texto, ou este nome para o leitor de tela.
tap() {
    look
    # O simulado, sobrecarregado, trava a barra dele e cobre o app com esta pergunta.
    if [ "$1" != Wait ] && "$adb" shell cat /sdcard/tela.xml | grep -q "System UI isn.t responding"; then
        echo "o simulado travou a barra: espero"
        (tap Wait)
        sleep 8
        look
    fi
    place=$("$adb" shell cat /sdcard/tela.xml | tr '>' '\n' | grep -E "(text|content-desc)=\"$1\"" |
        if [ "${2:-last}" = first ]; then head -1; else tail -1; fi |
        sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')
    [ -n "$place" ] || { echo "não achei: $1"; photo nao-achei; "$adb" logcat -d | grep -i neko | grep -v AccessibilityNode | tail -40; exit 1; }
    set -- $place
    "$adb" shell input tap $((($1 + $3) / 2)) $((($2 + $4) / 2))
    sleep 1
}
# Escreve um convite no campo, e confere: o simulado, sobrecarregado, perde letras.
invite() {
    tap "Room invite"
    for try in 1 2 3; do
        "$adb" shell "input text '$1'"
        sleep 1
        look
        "$adb" shell cat /sdcard/tela.xml | grep -qF "text=\"$1\"" && return
        [ $try = 3 ] && return
        echo "o simulado perdeu letras do convite: escrevo de novo"
        "$adb" shell input keyevent KEYCODE_MOVE_END
        "$adb" shell "input keyevent $(printf 'KEYCODE_DEL %.0s' $(seq $((${#1} + 5))))"
        sleep 1
    done
}
# Segura o dedo no que tem este texto, até aparecer a escolha que se quer. Uma mensagem que chega no meio move a
# lista, e o dedo cai em outra.
hold() {
    for _ in 1 2 3 4 5; do
        look
        place=$("$adb" shell cat /sdcard/tela.xml | tr '>' '\n' | grep -E "(text|content-desc)=\"$1\"" | tail -1 |
            sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')
        if [ -n "$place" ]; then
            x=$(echo "$place" | awk '{print int(($1 + $3) / 2)}')
            y=$(echo "$place" | awk '{print int(($2 + $4) / 2)}')
            "$adb" shell input swipe "$x" "$y" "$x" "$y" 900
            sleep 1
            seen "text=\"$2\"" && return
            seen 'text="Copy text"' && "$adb" shell input keyevent KEYCODE_BACK
        fi
        sleep 1
    done
    echo "não achei: $1, com $2"
    photo nao-achei
    exit 1
}
seen() { look; "$adb" shell cat /sdcard/tela.xml | grep -q "$1"; }
# Só com o teclado aberto: sem ele, Voltar sairia da tela.
fold() {
    "$adb" shell dumpsys input_method | grep -q "mInputShown=true" && "$adb" shell input keyevent KEYCODE_BACK
    sleep 1
}
service() { "$adb" shell dumpsys activity services $id | grep -c "isForeground=true" || true; }
"$adb" shell am start -W -n $id/.MainActivity
sleep 4
photo 0-termos
alive "ao abrir"
tap "I read and accept"
photo 1-inicio
tap "Join with an invite"
tap "Your name"
"$adb" shell input text Lia
tap "Room invite"
"$adb" shell input text NEKO-ABCD-EFGH
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
tap "Join"
photo 2-aviso
tap "Join anyway"
photo 3-convite-errado
alive "com um convite errado"

# Uma sala de verdade, aberta por esta máquina.
target/release/examples/sala 480 > sala.txt 2>&1 &
for _ in $(seq 30); do grep -q ^convite sala.txt && break; sleep 1; done
invite=$(sed -n 's/^convite //p' sala.txt)
[ -n "$invite" ] || { echo "a sala não abriu"; exit 1; }
"$adb" shell am force-stop $id
"$adb" shell am start -W -n $id/.MainActivity
sleep 3
tap "Join with an invite"
invite "$invite"
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
tap "Join"
tap "Join anyway"
sleep 10
photo 4-chamada
alive "na chamada"
# A conversa da sala, e a música de quem a abriu.
seen "Samba da prova" || { echo "a música da sala não apareceu"; exit 1; }
tap "Chat"
sleep 1
seen "boas-vindas" || { echo "a mensagem da sala não chegou"; photo nao-achei; exit 1; }
tap "Message"
"$adb" shell input text "oi-da-sala"
tap "Send"
fold
sleep 1
photo 4d-conversa-da-sala
grep -q "escrito: oi-da-sala" sala.txt || { echo "a sala não recebeu a mensagem"; exit 1; }
tap "Back"
tap "Mute"
photo 5-mudo
tap "Unmute"
"$adb" shell cmd statusbar expand-notifications
sleep 2
photo 6-aviso-fixo
"$adb" shell cmd statusbar collapse
[ "$(service)" = 1 ] || { echo "sem o serviço à vista"; exit 1; }
# Em outro app, a chamada segue, com o aviso dela. O microfone também: a sala conta o que ouve.
hears() { grep "Lia" sala.txt | tail -1 | sed -E 's/.*ouvidos=([0-9]+).*/\1/'; }
call_notice() { "$adb" shell dumpsys notification --noredact | sed "/Notification[ _]*Archive\|mArchive/,\$d" | grep -c "channel=chamada\|mChannel.*chamada" || true; }
fixed_notice() { "$adb" shell dumpsys notification --noredact | sed "/Notification[ _]*Archive\|mArchive/,\$d" | grep -c "channel=ligado\|mChannel.*ligado" || true; }
"$adb" shell am start -W -a android.settings.SETTINGS > /dev/null
sleep 3
photo 6a-em-outro-app
first=$(hears)
sleep 30
last=$(hears)
echo "em outro app: a sala ouviu de $first a $last"
[ "$last" -gt "$((first + 500))" ] || { echo "a chamada parou em outro app"; tail -5 sala.txt; exit 1; }
[ "$(call_notice)" -gt 0 ] || { echo "sem o aviso da chamada em outro app"; "$adb" shell dumpsys notification | grep -A3 "$id" | head -40; exit 1; }
# Pelo aviso: silenciar, e voltar.
"$adb" shell cmd statusbar expand-notifications
sleep 2
photo 6a2-aviso-em-outro-app
# O tempo da chamada muda a cada segundo, e o leitor de tela espera ela parar: toca-se pelo lugar.
if [ "$("$adb" shell getprop ro.build.version.sdk | tr -d '\r')" -ge 31 ]; then
    hush="771 890" title="300 685"
else
    hush="108 812" title="92 650"
fi
"$adb" shell input tap $hush
sleep 5
grep "Lia" sala.txt | tail -1 | grep -q "mudo=true" || { echo "o aviso não silenciou"; tail -3 sala.txt; exit 1; }
"$adb" shell input tap $hush
sleep 5
grep "Lia" sala.txt | tail -1 | grep -q "mudo=false" || { echo "o aviso não voltou a falar"; tail -3 sala.txt; exit 1; }
"$adb" shell input tap $title
sleep 4
seen 'content-desc="Mute"' || { echo "a chamada não estava lá na volta"; photo nao-achei; exit 1; }
# No ouvido, a tela apaga; longe dele, ou com o alto-falante, não. Mais de uma vez e com folga: o Android
# esquece de quem é a chamada depois de alguns segundos.
screen() {
    "$adb" shell dumpsys display | grep -E "mScreenState|mGlobalDisplayState" | tail -1 | grep -qE "=$1|= *$1"
}
sound() {
    "$adb" shell dumpsys power | grep -iE "proximity|Display Power|nekoyobu|mWakefulness=" || true
    "$adb" shell dumpsys display | grep -iE "mScreenState|mGlobalDisplayState|mProximity" | head -12 || true
    "$adb" shell dumpsys sensorservice | grep -i proximity | head -8 || true
    "$adb" shell dumpsys audio | grep -iE "nekoyobu|mode owner|mMode|actual mode|communication ?(device|route)|mActiveComm|setMode|setCommunication|speakerphone|voice_comm" | tail -45 || true
}
ear=0
wrong() { echo "ouvido: $1"; ear=1; sound; }
near() { "$adb" emu sensor set proximity 0 > /dev/null; sleep 3; }
far() { "$adb" emu sensor set proximity 1 > /dev/null; sleep 3; }
near
screen ON || wrong "a tela apagou com o alto-falante ligado"
far
screen ON || wrong "a tela não voltou, com o alto-falante"
tap "Speaker"
sleep 1
photo 6b-no-ouvido
for turn in 1 2 3; do
    near
    screen OFF || wrong "a tela não apagou, na vez $turn"
    far
    screen ON || wrong "a tela não voltou longe dele, na vez $turn"
    sleep 6
done
sound
[ $ear = 0 ] || exit 1
tap "Speaker"
alive "no ouvido"

# Do Wi-Fi para a rede do celular, e de volta: a chamada continua sozinha.
route() { "$adb" shell ip route get 1.1.1.1 2> /dev/null | head -1 | sed -E 's/.* dev ([^ ]+).* src ([^ ]+).*/\1 \2/'; }
heard() { grep "Lia" sala.txt | tail -1; }
"$adb" shell svc data enable
for change in disable enable; do
    was=$(route)
    "$adb" shell svc wifi $change
    sleep 25
    echo "rede: de $was para $(route)"
    first=$(hears)
    sleep 5
    last=$(heard)
    echo "  $last"
    if ! echo "$last" | grep -q "ligado=true" || [ "$(hears)" -le "$first" ]; then
        echo "a chamada não voltou depois de trocar de rede"
        grep Lia sala.txt | tail -25
        exit 1
    fi
done
alive "ao trocar de rede"
echo "apaga a tela"
"$adb" shell input keyevent KEYCODE_SLEEP
before=$(grep -c "ligado=true" sala.txt || true)
sleep 25
after=$(grep -c "ligado=true" sala.txt || true)
"$adb" shell input keyevent KEYCODE_WAKEUP
"$adb" shell wm dismiss-keyguard
sleep 2
alive "com a tela apagada"
echo "o que a sala viu:"
grep -v ^convite sala.txt
[ $((after - before)) -ge 8 ] || { echo "a chamada não seguiu com a tela apagada"; exit 1; }
tap "Leave"
sleep 4
photo 7-saiu
alive "ao sair"
[ "$(service)" = 0 ] || { echo "o serviço ficou depois de sair"; exit 1; }
# A conta, com o código que um computador mostraria. Fechado e aberto, o celular continua com ela.
"$adb" shell pm grant $id android.permission.CAMERA
target/release/examples/casa 47811 900 > casa.txt 2>&1 &
# O simulado alcança esta máquina por este endereço.
target/release/examples/perfil mesa 10.0.2.2:47811 400 > perfil.txt 2>&1 &
for _ in $(seq 40); do grep -q . perfil.txt && break; sleep 1; done
code=$(head -1 perfil.txt)
"$adb" shell am force-stop $id
"$adb" shell am start -W -n $id/.MainActivity
sleep 3
tap "I use it on my computer"
sleep 3
photo 8-trazer
tap "Or type the code"
"$adb" shell input text "$code"
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
tap "Open"
sleep 10
alive "ao trazer a conta"
"$adb" shell am force-stop $id
"$adb" shell am start -W -n $id/.MainActivity
sleep 3
photo 9-com-conta
tap "Friends"
photo 9b-amigos
tap "Leo"
photo 9c-conversa
# Fora, ele não pode ser chamado nem receber um arquivo.
seen 'content-desc="Call"' && { echo "dá para chamar quem está fora"; exit 1; }
"$adb" shell input keyevent KEYCODE_BACK
tap "Rooms"
photo 9d-salas
seen "Saved rooms" && seen "Recent rooms" || { echo "faltam as salas"; exit 1; }
tap "Save this room"
seen "Recent rooms" && { echo "a sala não foi salva"; exit 1; }
tap "Jogatina"
photo 9e-aviso-da-sala
tap "Cancel"
tap "Home"
sleep 5
photo 10a-servidores
tap "Toca"
sleep 1
photo 10b-canais
# A mesma conta está lá pelo "computador".
look
"$adb" shell cat /sdcard/tela.xml | grep -q "On another device" || { echo "não me vi no canal"; cat casa.txt perfil.txt; exit 1; }
tap "geral"
sleep 2
photo 10b2-conversa
# O megafone, na conversa.
seen "Reinicio hoje" || { echo "o aviso não apareceu"; photo nao-achei; exit 1; }
# A imagem de Bia abre inteira e vai para a galeria. De lá, volta como um arquivo meu.
# Um recado que chega no meio move a lista, e o dedo cai em outra coisa.
for _ in 1 2 3 4; do
    tap "faixa.jpg"
    sleep 3
    seen 'content-desc="Save"' && break
done
photo 10b2c-imagem
tap "Save"
sleep 3
"$adb" shell ls /sdcard/Pictures/Nekoyobu | grep -q "faixa.jpg" || { echo "a imagem não foi salva"; exit 1; }
tap "Back"
tap "Attach"
photo 10b2d-anexar
tap "Files"
sleep 4
# Os recentes do Android 10 simulado ficam vazios: aí, vai-se pela pasta.
if ! seen 'text="faixa.jpg"'; then
    "$adb" shell cp /sdcard/Pictures/Nekoyobu/faixa.jpg /sdcard/Download/faixa.jpg
    tap "Show roots"
    photo 10b2e-pastas
    tap "Downloads"
    sleep 3
fi
photo 10b2e-escolher
tap "faixa.jpg"
sleep 3
photo 10b2f-escolhida
tap "Send"
# A primeira, de Bia, já saiu da tela: a que se vê é a minha.
sent() { seen 'text="Ana"' && seen 'content-desc="faixa.jpg"'; }
for _ in $(seq 10); do sleep 2; sent && break; done
photo 10b2g-enviada
sent || { echo "a imagem não foi enviada"; exit 1; }
tap "Message"
"$adb" shell input text "do-celular"
photo 10b2b-teclado
tap "Send"
"$adb" shell input keyevent KEYCODE_BACK
sleep 2
photo 10b3-escrita
look
"$adb" shell cat /sdcard/tela.xml | grep -q "do-celular" || { echo "a mensagem não apareceu"; exit 1; }
# Cuida do servidor pelo que escreve: a lista aparece com a barra, e o comando não vira mensagem.
tap "Message"
"$adb" shell input text "/in"
sleep 2
seen 'text="/info"' || { echo "a lista de comandos não apareceu"; photo nao-achei; exit 1; }
photo 10b3g-comandos
"$adb" shell input text "fo%sBia"
tap "Send"
fold
sleep 3
photo 10b3h-ficha
seen "Here since" || { echo "a ficha não abriu"; photo nao-achei; exit 1; }
tap "Got it"
sleep 1
seen 'text="/info Bia"' && { echo "o comando virou mensagem"; exit 1; }
# Um lembrete só da administração: não vira mensagem, e fica no alto das fixadas.
tap "Message"
"$adb" shell input text "/admin-pin%sOlho-aberto"
tap "Send"
fold
sleep 2
seen "Olho-aberto" && { echo "o lembrete foi para a conversa"; photo nao-achei; exit 1; }
tap "Pinned messages"
sleep 2
photo 10b3i-fixadas
seen 'text="Olho-aberto"' && seen 'text="Staff only"' || { echo "o lembrete não apareceu"; photo nao-achei; exit 1; }
tap "Delete"
sleep 3
seen 'text="Olho-aberto"' && { echo "o lembrete não saiu"; photo nao-achei; exit 1; }
tap "Close"
sleep 1
# Responde, muda e apaga.
hold "do-celular" "Edit"
photo 10b3b-escolhas
tap "Edit"
"$adb" shell dumpsys input_method | grep -q "mInputShown=true" || { echo "o teclado não abriu para editar"; exit 1; }
photo 10b3c-editando
"$adb" shell input keyevent KEYCODE_MOVE_END
"$adb" shell input text "-novo"
tap "Send"
fold
sleep 2
seen "do-celular-novo" && seen "edited" || { echo "a mensagem não mudou"; photo nao-achei; exit 1; }
hold "do-celular-novo" "Reply"
tap "Reply"
tap "Message"
"$adb" shell input text "resposta"
photo 10b3d-respondendo
tap "Send"
fold
sleep 2
photo 10b3e-respondida
# Editar só aparece no que é dela: um recado novo empurra a lista, e o toque pega o de baixo.
hold "resposta" "Edit"
tap "Delete message"
photo 10b3f-apagar
tap "Delete"
gone=0
for turn in 1 2 3 4 5 6; do
    sleep 2
    seen 'text="resposta"' || { gone=$turn; break; }
done
echo "apagada na leitura $gone"
if [ $gone = 0 ]; then
    photo nao-achei
    echo "a mensagem não foi apagada; o que o servidor viu por último:"
    tail -15 casa.txt
    "$adb" logcat -d | grep -iE "nekoyobu|ANR in|aierbr" | grep -v Accessibility | tail -25
    exit 1
fi
# Fora da tela e com o celular dormindo, quem escreve continua a chegar.
notices() { "$adb" shell dumpsys notification --noredact | sed "/Notification[ _]*Archive\|mArchive/,\$d" | grep -c "tag=hub:" || true; }
"$adb" shell input keyevent KEYCODE_HOME
sleep 14
[ "$(notices)" -gt 0 ] || { echo "nenhum aviso com o app fechado"; "$adb" shell dumpsys notification | grep -A3 "$id" | head -40; exit 1; }
"$adb" shell cmd statusbar expand-notifications
sleep 2
photo 10b4-avisos
# Responde pelo próprio aviso.
if seen '"(Reply|REPLY)"' || "$adb" shell cat /sdcard/tela.xml | grep -qE 'text="(Reply|REPLY)"'; then
    tap "(Reply|REPLY)"
    sleep 1
    "$adb" shell input text "pelo-aviso"
    sleep 1
    photo 10b4b-respondendo
    tap "Send"
    sleep 12
    grep -q "pelo-aviso" casa.txt && echo "respondeu pelo aviso" || echo "AVISO: a resposta pelo aviso não chegou"
else
    echo "AVISO: sem o botão de responder à vista"
fi
"$adb" shell cmd statusbar collapse
last() { "$adb" shell dumpsys notification --noredact | grep -o "recado [0-9]*" | sort -V | tail -1; }
"$adb" shell input keyevent KEYCODE_SLEEP
"$adb" shell dumpsys battery unplug
"$adb" shell dumpsys deviceidle force-idle || true
first=$(last)
sleep 75
second=$(last)
# O programa só pode segurar o processador por instantes.
holds() { "$adb" shell dumpsys power | sed -n '/Wake Locks:/,/^$/p' | grep -c "nekoyobu:" || true; }
free=0
for _ in $(seq 40); do [ "$(holds)" = 0 ] && free=$((free + 1)); sleep 1; done
echo "processador solto em $free de 40 segundos"
"$adb" shell dumpsys alarm | grep -m2 "$id" || echo "AVISO: sem despertador"
"$adb" shell dumpsys deviceidle unforce > /dev/null || true
"$adb" shell dumpsys battery reset
"$adb" shell input keyevent KEYCODE_WAKEUP
"$adb" shell wm dismiss-keyguard
echo "dormindo: de $first a $second"
[ "$first" != "$second" ] || { echo "dormindo, nada chegou"; "$adb" logcat -d | grep -i nekoyobu | tail -30; exit 1; }
"$adb" shell am start -W -n $id/.MainActivity
sleep 4
alive "de volta dos avisos"
[ "$(notices)" = 0 ] || echo "AVISO: os avisos continuaram com a conversa aberta"
photo 10b5-de-volta
tap "Back"
tap "voz"
sleep 1
photo 10b6-previa
tap "Microphone"
tap "Join"
sleep 8
photo 10c-na-voz
seen "Reinicio hoje" || { echo "o aviso não apareceu na chamada"; exit 1; }
alive "no canal de voz"
# Com o app na tela, o aviso fixo de quem só espera mensagens não aparece.
[ "$(service)" = 1 ] && [ "$(fixed_notice)" = 0 ] || { echo "o canal de voz não abriu, ou o aviso fixo ficou"; cat casa.txt; exit 1; }
# Os recados da Bia descem sobre os botões de cima, e o toque abriria a resposta deles.
"$adb" shell settings put global heads_up_notifications_enabled 0
# Em outro app por mais tempo do que ele leva para cochilar: em chamada, não cochila.
"$adb" shell am start -W -a android.settings.SETTINGS > /dev/null
sleep 75
[ "$(service)" = 2 ] && [ "$(call_notice)" -gt 0 ] && [ "$(fixed_notice)" -gt 0 ] || { echo "o canal de voz caiu em outro app"; exit 1; }
"$adb" shell dumpsys power | grep -q "nekoyobu:chamada" || { echo "a chamada soltou o processador"; exit 1; }
"$adb" shell am start -W -n $id/.MainActivity > /dev/null
sleep 3
seen 'content-desc="Leave"' || { echo "a chamada não estava lá na volta"; photo nao-achei; exit 1; }
tap "Chat"
sleep 2
photo 10c2-conversa-da-voz
tap "Dismiss"
sleep 2
seen "Reinicio hoje" && { echo "o aviso não saiu"; exit 1; }
"$adb" shell settings put global heads_up_notifications_enabled 1
tap "Message"
"$adb" shell input text "na-voz"
tap "Send"
fold
sleep 2
seen "na-voz" || { echo "a conversa da voz não recebeu"; exit 1; }
tap "Back"
# A chamada vira uma barra, e dá para andar pelo resto.
tap "Back"
sleep 1
photo 10c3-barra-da-chamada
tap "geral"
sleep 2
photo 10c4-lendo-na-chamada
# Entrou silenciado, pela prévia.
tap "Unmute"
seen 'content-desc="Mute"' || { echo "a barra não ligou o microfone"; exit 1; }
tap "Mute"
tap "Friends"
tap "Home"
tap "Back"
[ "$(service)" = 1 ] && [ "$(fixed_notice)" = 0 ] || { echo "a chamada caiu ao sair da tela dela, ou o aviso fixo voltou"; exit 1; }
tap "voz"
tap "Leave"
sleep 3
photo 10d-de-volta-ao-servidor
look
"$adb" shell cat /sdcard/tela.xml | grep -q "text=\"geral\"" || { echo "não voltou ao servidor"; exit 1; }
# Gerenciar: um canal novo, e a página de uma pessoa.
tap "Manage server"
sleep 2
photo 10d2-gerenciar
tap "Channels"
tap "New text channel"
tap "Name"
"$adb" shell input text "novidades"
tap "Save"
sleep 3
seen 'text="novidades"' || { echo "o canal não foi criado"; exit 1; }
photo 10d3-canais
tap "Members can create voice rooms"
sleep 2
tap "Back"
tap "Roles"
tap "New role"
tap "Name"
"$adb" shell input text "Guarda"
tap "Save"
sleep 3
tap "Guarda"
sleep 1
photo 10d4-cargo
tap "Back"
tap "Back"
tap "Members"
sleep 1
photo 10d5-membros
tap "Bia"
sleep 1
photo 10d6-pessoa
tap "Back"
tap "Back"
tap "Invites"
sleep 1
tap "Create invite"
sleep 3
seen 'content-desc="Copy invite"' || { echo "o convite não foi criado"; exit 1; }
photo 10d7-convites
tap "Back"
tap "Megaphone"
sleep 1
photo 10d8-megafone
tap "Back"
tap "Limits"
sleep 1
seen 'text="Anyone who confirms their age"' || { echo "os limites não abriram"; photo nao-achei; exit 1; }
tap "Guarda"
sleep 2
photo 10d8b-limites
tap "Anyone who confirms their age"
sleep 1
tap "Back"
tap "Back"
alive "em Gerenciar"
# Uma sala minha: abre-se sozinha, e eu a fecho.
tap "Create voice room"
tap "Name"
"$adb" shell input text "Cantinho"
fold
photo 10d9-sala-nova
tap "Create"
sleep 4
photo 10d10-minha-sala
tap "Close room"
sleep 3
seen 'text="Cantinho"' && { echo "a sala não fechou"; photo nao-achei; exit 1; }
# Sai do servidor, e entra nele outra vez pelo endereço.
tap "Leave server"
photo 10e-sair-do-servidor
tap "Leave"
sleep 2
tap "Join a server"
tap "Address, code or invite"
"$adb" shell input text "10.0.2.2:47811"
photo 10f-entrar
tap "Join"
sleep 6
photo 10g-de-novo-nele
seen 'text="geral"' || { echo "não entrou no servidor"; exit 1; }
alive "ao entrar em um servidor"
tap "Back"
# Com a conta, em uma sala: o volume da música e o de cada pessoa.
target/release/examples/sala 200 imagens > sala2.txt 2>&1 &
for _ in $(seq 30); do grep -q ^convite sala2.txt && break; sleep 1; done
tap "Rooms"
invite "$(sed -n 's/^convite //p' sala2.txt)"
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
tap "Join"
tap "Join anyway"
sleep 2
if seen 'text="Switch"'; then tap "Switch"; fi
sleep 10
tap "Samba da prova"
photo 10h-volume-da-musica
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
tap "Duda" first
photo 10i-volume-da-pessoa
# A qualidade com que quero a tela dela.
tap "30 FPS"
sleep 1
photo 10i2-qualidade
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
# A tela dela, em pé e deitada, e a minha câmera.
tap "Watch"
sleep 4
photo 10j-assistindo
tap "Full screen"
sleep 5
photo 10k-tela-cheia
"$adb" shell input tap 700 400
sleep 1
photo 10k2-botoes
"$adb" shell input keyevent KEYCODE_BACK
sleep 3
alive "ao assistir"
tap "Stop watching"
tap "Camera"
sleep 4
photo 10l-previa-da-camera
grep -q "vistos=[1-9]" sala2.txt && { echo "a câmera foi antes da hora"; exit 1; }
tap "Turn on"
sleep 12
photo 10m-camera
tail -2 sala2.txt
grep -q "quadros=30" sala2.txt || { echo "a qualidade não chegou"; exit 1; }
grep -q "vistos=[1-9]" sala2.txt || { echo "a câmera não chegou"; "$adb" logcat -d | grep -iE "nekoyobu|MediaCodec|CameraX" | tail -40; exit 1; }
alive "com a câmera"
tap "Camera"
tap "Leave"
sleep 3
alive "na sala, com a conta"
tap "You"
photo 10-conta
tap "This device"
# Até o fim da página.
down() {
    for _ in 1 2 3; do "$adb" shell input swipe 500 1400 500 500 250; done
    sleep 1
}
down
photo 10-conta-fim
tap "Danger zone"
tap "Remove from this phone"
tap "Remove"
sleep 1
photo 11-sem-conta
tap "I use it on my computer"
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
# Uma conta que nasce aqui, com o código de recuperação.
code_here() {
    look
    "$adb" shell cat /sdcard/tela.xml | grep -oE 'text="[0-9A-Z]{4}(-[0-9A-Z]{4}){3}"' | head -1 | sed -E 's/text="(.*)"/\1/'
}
tap "Create a profile"
tap "Your name"
"$adb" shell input text "Nina"
fold
photo 12-criar
tap "Create"
sleep 2
photo 12b-codigo
code=$(code_here)
[ -n "$code" ] || { echo "sem o código de recuperação"; exit 1; }
tap "Continue"
tap "Recovery code"
"$adb" shell input text "AAAA"
fold
tap "Protect account"
seen "This is not the code" || { echo "um código errado serviu"; photo nao-achei; exit 1; }
photo 12c-codigo-errado
tap "AAAA"
"$adb" shell input keyevent KEYCODE_MOVE_END
for _ in 1 2 3 4; do "$adb" shell input keyevent KEYCODE_DEL; done
"$adb" shell input text "$code"
fold
tap "Protect account"
sleep 2
alive "ao criar a conta"
tap "You"
seen 'text="Nina"' || { echo "a conta não nasceu"; photo nao-achei; exit 1; }
photo 13-conta-nova
# O nome, a frase, o status e a foto, mudados aqui.
tap "Edit profile"
tap "Nina"
"$adb" shell input keyevent KEYCODE_MOVE_END
"$adb" shell input text "Rosa"
tap "Status message"
"$adb" shell input text "no-celular"
fold
tap "Save"
tap "Busy"
sleep 1
tap "Change photo"
sleep 5
photo 13a1-escolher-foto
# O Android 16 mostra a galeria. O 10, as pastas.
if seen 'content-desc="Photo taken'; then
    tap "Photo taken[^\"]*" first
else
    # Só as imagens, em quadros sem o nome. A primeira fica sempre no mesmo lugar.
    seen 'text="Downloads"' || { tap "Show roots"; tap "Downloads"; sleep 3; }
    if seen 'text="faixa.jpg"'; then tap "faixa.jpg"; else "$adb" shell input tap 216 568; fi
fi
sleep 4
photo 13a2-recortar
"$adb" shell input swipe 700 1000 400 1000 300
sleep 1
tap "Save"
sleep 3
photo 13a3-perfil
seen 'text="Remove photo"' || { echo "a foto não foi salva"; photo nao-achei; exit 1; }
tap "Back"
seen 'text="NinaRosa"' && seen 'text="no-celular"' || { echo "o perfil não mudou"; photo nao-achei; exit 1; }
photo 13a4-voce
alive "ao mudar o perfil"
# Vincular outro dispositivo.
tap "Link a device"
tap "Device name"
"$adb" shell input text "Tablet"
tap "Recovery code"
"$adb" shell input text "$code"
fold
photo 13b-vincular
tap "Continue"
for _ in $(seq 10); do sleep 2; seen "Valid for 10 minutes" && break; done
photo 13c-quadradinhos
[ -n "$(code_here)" ] || { echo "sem o código para vincular"; exit 1; }
down
tap "Done"
seen 'text="Tablet"' || { echo "o dispositivo não entrou na lista"; photo nao-achei; exit 1; }
# Excluir o perfil: pede o código, espera, e dá para desistir.
down
tap "Danger zone"
sleep 1
photo 13e-perigo
tap "Delete profile"
tap "Recovery code"
"$adb" shell input text "AAAA"
fold
tap "Request deletion"
seen "This is not the code" || { echo "um código errado pediu a exclusão"; photo nao-achei; exit 1; }
tap "AAAA"
"$adb" shell input keyevent KEYCODE_MOVE_END
for _ in 1 2 3 4; do "$adb" shell input keyevent KEYCODE_DEL; done
"$adb" shell input text "$code"
fold
photo 13f-excluir
tap "Request deletion"
sleep 1
seen "This profile is deleted on" || { echo "a exclusão não foi pedida"; photo nao-achei; exit 1; }
tap "Danger zone"
photo 13g-espera
tap "Cancel deletion"
sleep 1
seen "This profile is deleted on" && { echo "a exclusão não foi cancelada"; photo nao-achei; exit 1; }
# O PIN, com o app fechado e aberto de novo.
down
photo 13d-protecao
tap "Lock with a PIN"
tap "New PIN"
"$adb" shell input text "1234"
tap "Repeat the new PIN"
"$adb" shell input text "1234"
fold
photo 14-pin
tap "Save"
sleep 3
seen 'text="Change PIN"' || { echo "o PIN não foi salvo"; photo nao-achei; exit 1; }
"$adb" shell am force-stop $id
"$adb" shell am start -W -n $id/.MainActivity
sleep 4
photo 14b-fechada
tap "Type your PIN"
"$adb" shell input text "9999"
fold
tap "Open"
sleep 2
photo 14c-pin-errado
seen 'text="Friends"' && { echo "abriu com o PIN errado"; exit 1; }
tap "Type your PIN"
"$adb" shell input text "1234"
fold
tap "Open"
sleep 3
seen 'text="Friends"' || { echo "o PIN certo não abriu"; photo nao-achei; exit 1; }
# Vai para um arquivo, e volta dele.
tap "You"
down
tap "Export profile"
sleep 4
photo 15-salvar-arquivo
tap "(SAVE|Save)"
sleep 5
photo 15b-codigo-do-arquivo
code=$(code_here)
[ -n "$code" ] || { echo "o arquivo não foi salvo"; exit 1; }
tap "Done"
down
tap "Danger zone"
tap "Remove from this phone"
photo 15c-tirar
tap "Remove"
sleep 1
tap "Recover a profile"
tap "Choose a file"
sleep 4
if ! seen 'text="perfil.nekoyobu"'; then
    tap "Show roots"
    tap "Downloads"
    sleep 3
fi
tap "perfil.nekoyobu"
sleep 3
tap "File code"
"$adb" shell input text "$code"
fold
photo 15d-recuperar
tap "Recover"
sleep 3
tap "You"
seen 'text="NinaRosa"' || { echo "a conta não voltou do arquivo"; photo nao-achei; exit 1; }
photo 16-de-volta
alive "ao recuperar a conta"
if "$adb" logcat -d | grep "o cofre do Android falhou"; then exit 1; fi
"$adb" logcat -d | grep -iE "aaudio|nekoyobu" | grep -iE " [EWF] " | tail -30 || true

# A versão nova, de uma pasta do simulado: aparece no alto, e o Android a instala por cima.
news=/data/local/tmp/neko
printf '{"version":"99.0.0","size":1,"sha256":"%064d"}' 0 > neko.json
cargo run -q --release --locked -p nekoyobu-updater --example release -- android prova.key neko.json prova.apk
"$adb" shell mkdir -p $news
"$adb" push neko.json $news/neko.json > /dev/null
"$adb" push neko.json.sig $news/neko.json.sig > /dev/null
"$adb" push prova.apk $news/Nekoyobu-99.0.0-android.apk > /dev/null
"$adb" shell chmod -R a+rX $news
"$adb" shell appops set $id REQUEST_INSTALL_PACKAGES allow
when() { "$adb" shell dumpsys package $id | grep -m1 lastUpdateTime; }
before=$(when)
sleep 2
"$adb" shell am force-stop $id
"$adb" shell am start -W -n $id/.MainActivity
sleep 6
seen "Version 99.0.0 is out" || { echo "a versão nova não apareceu"; photo nao-achei; "$adb" logcat -d | grep -i nekoyobu | tail -20; exit 1; }
photo 17-versao-nova
tap "Update"
sleep 8
photo 17b-o-android-pergunta
if [ "$(when)" = "$before" ]; then tap "(Update|UPDATE|Install|INSTALL)"; fi
for _ in $(seq 15); do sleep 2; [ "$(when)" != "$before" ] && break; done
[ "$(when)" != "$before" ] || { echo "a versão nova não entrou"; photo nao-achei; "$adb" logcat -d | grep -iE "nekoyobu|PackageInstaller" | tail -40; exit 1; }
# O Android ainda fecha o app uma vez, ao terminar de pôr a versão nova.
sleep 8
"$adb" shell am start -W -n $id/.MainActivity
sleep 5
tap "You"
seen 'text="NinaRosa"' || { echo "a conta não sobreviveu à atualização"; photo nao-achei; exit 1; }
photo 17c-depois
alive "depois de se atualizar"
