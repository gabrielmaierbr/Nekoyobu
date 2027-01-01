#!/bin/sh
# Um amigo liga com o celular em um carro de mentira: a chamada precisa aparecer no telefone do Android, que é o que o
# Android Auto mostra, e obedecer a ele. Roda depois de android-open.sh, com o app já instalado.
set -eu
adb="$ANDROID_HOME/platform-tools/adb"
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
calls() { "$adb" shell dumpsys telecom | sed -n '/^ *mCalls:/,/^ *mPendingAudio\|^ *mCallAudioManager/p'; }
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
"$adb" shell dumpsys telecom | grep -q "$id" || fail "o telefone do Android não soube da chamada"
"$adb" shell dumpsys telecom | grep -iE "\[Call id=|^ *Call TC|RINGING|SIMULATED" | head -8 || true
# O botão de atender do volante.
"$adb" shell input keyevent KEYCODE_HEADSETHOOK
wait_for atendida 0
echo "carro: atendida"
sleep 6
photo 2-em-chamada
"$adb" shell dumpsys telecom | grep -iE "\[Call id=|^ *Call TC|ACTIVE" | head -8 || true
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
"$adb" shell dumpsys telecom | grep -E "\[Call id=|^ *Call TC" && fail "a chamada ficou no telefone do Android" || true

# Leo desiste antes de alguém atender: para de tocar, também no carro.
touch ligar
wait_for tocando 1
sleep 3
touch encerrar
sleep 9
photo 3-desistiu
"$adb" shell dumpsys telecom | sed -n '/mCalls:/,/^ *m[A-Z]/p' | grep -q "$id" && fail "continuou tocando no carro" || true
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
"$adb" shell dumpsys telecom | grep -q "$id" || fail "o carro perdeu a chamada atendida no celular"
tap "Leave"
wait_for desligada 1
touch encerrar
sleep 3
"$adb" logcat -d | grep -i "a chamada não foi ao telefone" && fail "o telefone do Android recusou" || true
"$adb" shell settings delete global nekoyobu_carro > /dev/null
echo "carro: tudo certo no Android $sdk"
