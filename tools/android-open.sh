#!/bin/sh
# Instala o app no celular simulado, abre, passeia por ele e tira fotos. Falha se ele cair.
set -eu
adb="$ANDROID_HOME/platform-tools/adb"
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
"$adb" logcat -c
photo() { "$adb" exec-out screencap -p > "fotos/$1.png"; }
alive() {
    "$adb" shell pidof $id > /dev/null || { echo "caiu: $1"; "$adb" logcat -d -b crash | tail -60; exit 1; }
}
# Onde está o centro do que tem este texto, ou este nome para o leitor de tela.
tap() {
    "$adb" shell uiautomator dump /sdcard/tela.xml > /dev/null
    place=$("$adb" shell cat /sdcard/tela.xml | tr '>' '\n' | grep -E "(text|content-desc)=\"$1\"" | tail -1 |
        sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')
    [ -n "$place" ] || { echo "não achei: $1"; photo nao-achei; "$adb" logcat -d | grep -i neko | tail -40; exit 1; }
    set -- $place
    "$adb" shell input tap $((($1 + $3) / 2)) $((($2 + $4) / 2))
    sleep 1
}
service() { "$adb" shell dumpsys activity services $id | grep -c "isForeground=true" || true; }
"$adb" shell am start -W -n $id/.MainActivity
sleep 4
photo 1-inicio
alive "ao abrir"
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
target/release/examples/sala 280 > sala.txt 2>&1 &
for _ in $(seq 30); do grep -q ^convite sala.txt && break; sleep 1; done
invite=$(sed -n 's/^convite //p' sala.txt)
[ -n "$invite" ] || { echo "a sala não abriu"; exit 1; }
"$adb" shell am force-stop $id
"$adb" shell am start -W -n $id/.MainActivity
sleep 3
tap "Room invite"
"$adb" shell "input text '$invite'"
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
tap "Join"
tap "Join anyway"
sleep 10
photo 4-chamada
alive "na chamada"
tap "Mute"
photo 5-mudo
tap "Unmute"
"$adb" shell cmd statusbar expand-notifications
sleep 2
photo 6-aviso-fixo
"$adb" shell cmd statusbar collapse
[ "$(service)" = 1 ] || { echo "sem o serviço à vista"; exit 1; }
# No ouvido, a tela apaga; longe dele, ou com o alto-falante, não.
screen() { "$adb" shell dumpsys power | grep -q "Display Power: state=$1"; }
near() { "$adb" emu sensor set proximity 0; sleep 3; }
far() { "$adb" emu sensor set proximity 1; sleep 3; }
near
screen ON || { echo "a tela apagou com o alto-falante ligado"; exit 1; }
far
tap "Speaker"
sleep 1
photo 6b-no-ouvido
# Mais de uma vez, e com folga: o Android esquece de quem é a chamada depois de alguns segundos.
sound() {
    "$adb" shell dumpsys power | grep -iE "proximity|Display Power" || true
    "$adb" shell dumpsys audio | grep -iE "mode owner|mMode|requested mode|actual mode|communication (device|route)|mActiveComm|setMode|setCommunication|speakerphone" | tail -30 || true
}
ear=0
for turn in 1 2 3; do
    near
    screen OFF || { echo "a tela não apagou no ouvido, na vez $turn"; ear=1; sound; }
    far
    screen ON || { echo "a tela não voltou longe do ouvido, na vez $turn"; ear=1; sound; }
    sleep 6
done
sound
[ $ear = 0 ] || exit 1
tap "Speaker"
alive "no ouvido"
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
"$adb" logcat -d | grep -iE "aaudio|nekoyobu" | grep -iE " [EWF] " | tail -30 || true
