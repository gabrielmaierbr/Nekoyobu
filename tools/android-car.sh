#!/bin/sh
# Um amigo liga com o celular em um carro de mentira: a chamada precisa aparecer no telefone do Android, que é o que o
# Android Auto mostra, e obedecer a ele. Roda depois de android-open.sh, com o app já instalado.
set -eu
adb="$ANDROID_HOME/platform-tools/adb"
# O Android simulado às vezes congela em um comando: sem prazo, a prova ficaria parada até o fim da hora.
printf '#!/bin/sh\nexec timeout -k 5 200 "%s" "$@"\n' "$adb" > adb-com-prazo
chmod +x adb-com-prazo
adb="$PWD/adb-com-prazo"
id=io.github.gabrielmaierbr.nekoyobu
mkdir -p fotos
rm -f ligar chamou encerrar
sdk=$("$adb" shell getprop ro.build.version.sdk | tr -d '\r')
photo() { "$adb" exec-out screencap -p > "fotos/carro-$1.png"; }
fail() {
    echo "carro: $1"
    photo falhou
    cat ligacao.txt
    "$adb" shell dumpsys telecom | grep -iE "nekoyobu|mCallAudio|state|route" | head -60 || true
    "$adb" logcat -d | grep -iE "nekoyobu|Telecom|CallsManager|ForegroundService|JetpackConn" | tail -80
    exit 1
}
look() {
    for _ in 1 2 3 4 5 6; do
        "$adb" shell rm -f /sdcard/tela.xml
        "$adb" shell uiautomator dump /sdcard/tela.xml > /dev/null 2>&1 || true
        "$adb" shell test -s /sdcard/tela.xml && return
        sleep 2
    done
    fail "não consegui ler a tela"
}
tap() {
    look
    place=$("$adb" shell cat /sdcard/tela.xml | tr '>' '\n' | grep -E "(text|content-desc)=\"$1\"" | tail -1 |
        sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')
    [ -n "$place" ] || fail "não achei: $1"
    set -- $place
    "$adb" shell input tap $((($1 + $3) / 2)) $((($2 + $4) / 2))
    sleep 1
}
# Espera Leo contar isto mais uma vez do que já contou.
told() { grep -c "^$1$" ligacao.txt || true; }
wait_for() {
    for _ in $(seq "${3:-30}"); do [ "$(told "$1")" -gt "$2" ] && return; sleep 1; done
    fail "Leo não viu: $1"
}
# As chamadas abertas no telefone do Android. As que já acabaram ficam no histórico dele, escritas de outro jeito.
calls() { "$adb" shell dumpsys telecom | grep -E "\[(Call id=|TC@)" | grep "$id" || true; }
if [ ! -f prova.apk ]; then
    keytool -genkeypair -keystore prova.jks -storepass prova-prova -alias prova -keyalg RSA -dname CN=prova 2> /dev/null
    signer=$(ls -d "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -1)
    "$signer" sign --ks prova.jks --ks-pass pass:prova-prova --out prova.apk \
        apps/android/app/build/outputs/apk/release/app-x86_64-release-unsigned.apk
    "$adb" install -r prova.apk
    "$adb" shell dumpsys deviceidle whitelist +$id > /dev/null
fi
"$adb" shell am force-stop $id
"$adb" shell pm clear $id > /dev/null
for one in RECORD_AUDIO CAMERA POST_NOTIFICATIONS; do "$adb" shell pm grant $id android.permission.$one 2> /dev/null || true; done
"$adb" shell settings put global nekoyobu_carro 1
"$adb" logcat -c
target/release/examples/ligacao 600 > ligacao.txt 2>&1 &
for _ in $(seq 60); do grep -q . ligacao.txt && break; sleep 1; done
code=$(head -1 ligacao.txt)
"$adb" shell am start -W -n $id/.MainActivity > /dev/null
sleep 3
tap "I read and accept"
tap "I use it on my computer"
sleep 3
tap "Or type the code"
"$adb" shell input text "$code"
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
tap "Open"
wait_for online 0 60
echo "carro: Leo está ligado a Ana"

# Fora da tela, como no bolso: toca, e o carro atende.
"$adb" shell input keyevent KEYCODE_HOME
sleep 2
touch ligar
wait_for tocando 0
sleep 3
photo 1-tocando
calls | grep -q RINGING || fail "o telefone do Android não soube da chamada"
# O botão de atender do volante.
"$adb" shell input keyevent KEYCODE_HEADSETHOOK
wait_for atendida 0
echo "carro: atendida"
sleep 6
photo 2-em-chamada
calls | grep -q ACTIVE || fail "o telefone do Android não soube que foi atendida"
"$adb" shell dumpsys activity services $id | grep -iE "ServiceRecord|types=|isForeground|foregroundServiceType" | head -12 || true
"$adb" shell appops get $id RECORD_AUDIO || true
"$adb" shell dumpsys audio | grep -iE "mode owner|mMode|actual mode" | head -5 || true
"$adb" shell dumpsys activity services $id | grep -q "CallService" || fail "a chamada não segura o app"
# Desligada pelo telefone do Android.
"$adb" shell input keyevent KEYCODE_ENDCALL
"$adb" shell input keyevent KEYCODE_WAKEUP
"$adb" shell wm dismiss-keyguard
for _ in $(seq 6); do [ "$(told desligada)" -gt 0 ] && break; sleep 1; done
if [ "$(told desligada)" = 0 ]; then
    echo "carro: o botão de desligar não serve a este Android; desligo segurando o do fone"
    "$adb" shell input keyevent --longpress KEYCODE_HEADSETHOOK
fi
wait_for desligada 0
echo "carro: desligada"
touch encerrar
sleep 4
[ -z "$(calls)" ] || fail "a chamada ficou no telefone do Android"

# Leo desiste antes de alguém atender: para de tocar, também no carro.
touch ligar
wait_for tocando 1
sleep 3
touch encerrar
sleep 9
photo 3-desistiu
[ -z "$(calls)" ] || fail "continuou tocando no carro"
"$adb" shell pidof $id > /dev/null || fail "o app caiu"

# Atendida no celular, o carro acompanha.
"$adb" shell am start -W -n $id/.MainActivity > /dev/null
sleep 2
touch ligar
wait_for tocando 2
sleep 2
photo 4-tocando-no-app
tap "(Accept|Answer)"
wait_for atendida 1
sleep 5
photo 5-atendida-no-app
calls | grep -q ACTIVE || fail "o carro perdeu a chamada atendida no celular"
tap "Leave"
wait_for desligada 1
touch encerrar
sleep 3
# A tela do app no carro: as salas do servidor, e um toque que entra, com o app fora da tela.
target/release/examples/casa 47812 600 internet > casa-carro.txt 2>&1 &
for _ in $(seq 30); do grep -q "^aberto" casa-carro.txt && break; sleep 1; done
"$adb" install -r apps/android/carro/build/outputs/apk/debug/carro-debug.apk
heard() { "$adb" logcat -d -s carro:I | grep -qE "$1"; }
hears() {
    for _ in $(seq 30); do heard "$1" && return; sleep 1; done
    "$adb" logcat -d -s carro:I | tail -40
    fail "o carro não viu: $1"
}
car() { "$adb" shell am start -n $id.prova/.CarActivity "$@" > /dev/null; sleep 2; }
tap "Home"
tap "Join a server"
tap "Address, code or invite"
"$adb" shell input text "10.0.2.2:47812"
tap "Join"
sleep 6
car
hears "ligado"
hears "item nekoyobu: Friends"
hears "item amigos: Leo"
hears "item salas: voz"
photo 6-lista
# A ligação direta com um amigo pede, antes, que a pessoa leia o aviso no celular.
car -e toca Leo
hears "estado 7 Do this on your phone first"
car -e toca voz
hears "estado 3 .*silenciar.*sair"
photo 7-na-sala
calls | grep -q ACTIVE || fail "a sala não foi ao telefone do Android"
"$adb" shell dumpsys activity services $id | grep -q "CallService" || fail "a sala não segura o app"
"$adb" shell dumpsys activity services $id | grep -iE "types=|foregroundServiceType" | head -6 || true
car -e faz sair
for _ in $(seq 10); do [ -z "$(calls)" ] && break; sleep 1; done
[ -z "$(calls)" ] || fail "a sala ficou no telefone do Android"
"$adb" shell pidof $id > /dev/null || fail "o app caiu na tela do carro"
"$adb" logcat -d | grep -i "a chamada não foi ao telefone" && fail "o telefone do Android recusou" || true
# Sem o carro de mentira, ninguém mais vê a lista.
"$adb" shell settings delete global nekoyobu_carro > /dev/null
"$adb" shell am force-stop $id.prova
"$adb" logcat -c
car
hears "recusado"
echo "carro: a lista funciona"
echo "carro: tudo certo no Android $sdk"
