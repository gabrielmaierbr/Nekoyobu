#!/bin/sh
# Instala o app no celular simulado, abre, passeia por ele e tira fotos. Falha se ele cair.
set -eu
adb="$ANDROID_HOME/platform-tools/adb"
id=io.github.gabrielmaierbr.nekoyobu
mkdir -p fotos
"$adb" install -r apps/android/app/build/outputs/apk/debug/app-debug.apk
"$adb" shell pm grant $id android.permission.RECORD_AUDIO
"$adb" logcat -c
photo() { "$adb" exec-out screencap -p > "fotos/$1.png"; }
alive() {
    "$adb" shell pidof $id > /dev/null || { echo "caiu: $1"; "$adb" logcat -d -b crash | tail -60; exit 1; }
}
# Onde está o centro do que tem este texto na tela.
tap() {
    "$adb" shell uiautomator dump /sdcard/tela.xml > /dev/null
    place=$("$adb" shell cat /sdcard/tela.xml | tr '>' '\n' | grep -F "text=\"$1\"" | tail -1 |
        sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')
    [ -n "$place" ] || { echo "não achei: $1"; photo nao-achei; exit 1; }
    set -- $place
    "$adb" shell input tap $((($1 + $3) / 2)) $((($2 + $4) / 2))
    sleep 1
}
"$adb" shell am start -W -n $id/.MainActivity
sleep 4
photo inicio
alive "ao abrir"
tap "Your name"
"$adb" shell input text Lia
tap "Room invite"
"$adb" shell input text NEKO-ABCD-EFGH
"$adb" shell input keyevent KEYCODE_BACK
sleep 1
photo convite
tap "Join"
photo aviso
tap "Join anyway"
sleep 3
photo entrando
alive "ao entrar"
"$adb" shell dumpsys activity services $id | grep -E "isForeground|foregroundServiceType" || true
sleep 20
photo depois
alive "depois de não achar a sala"
"$adb" logcat -d | grep -iE "nekoyobu|AndroidRuntime" | tail -40 || true
