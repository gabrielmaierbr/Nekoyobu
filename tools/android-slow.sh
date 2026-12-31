#!/bin/sh
# O app em um celular bem fraco: quanto demora a abrir, quanta memória usa, e quanto do processador gasta parado,
# na tela e fora dela. Falha se ele cair, travar ou gastar demais.
set -eu
adb="$ANDROID_HOME/platform-tools/adb"
id=io.github.gabrielmaierbr.nekoyobu
mkdir -p fotos
keytool -genkeypair -keystore prova.jks -storepass prova-prova -alias prova -keyalg RSA -dname CN=prova 2> /dev/null
signer=$(ls -d "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -1)
"$signer" sign --ks prova.jks --ks-pass pass:prova-prova --out prova.apk \
    apps/android/app/build/outputs/apk/release/app-x86_64-release-unsigned.apk
"$adb" install -r prova.apk
"$adb" shell pm grant $id android.permission.RECORD_AUDIO
"$adb" shell dumpsys deviceidle whitelist +$id > /dev/null
sleep 20
"$adb" logcat -c
# Agora sim, devagar: menos de meio núcleo desta máquina para o celular inteiro.
slow=/sys/fs/cgroup/fraco
sudo mkdir -p $slow
echo "45000 100000" | sudo tee $slow/cpu.max
pgrep -f qemu-system | while read -r one; do echo "$one" | sudo tee $slow/cgroup.procs > /dev/null; done
photo() { "$adb" exec-out screencap -p > "fotos/fraco-$1.png"; }
# Centésimos de segundo de processador, desde que abriu.
spent() { "$adb" shell cat "/proc/$("$adb" shell pidof $id | tr -d '\r')/stat" | awk '{print $14 + $15}'; }
tap() {
    for _ in 1 2 3 4 5 6; do
        "$adb" shell uiautomator dump /sdcard/tela.xml > /dev/null 2>&1 || true
        place=$("$adb" shell cat /sdcard/tela.xml | tr '>' '\n' | grep -E "(text|content-desc)=\"$1\"" | tail -1 |
            sed -E 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/')
        [ -n "$place" ] && break
        sleep 3
    done
    [ -n "$place" ] || { echo "não achei: $1"; photo nao-achei; exit 1; }
    set -- $place
    "$adb" shell input tap $((($1 + $3) / 2)) $((($2 + $4) / 2))
    sleep 2
}
"$adb" shell am start -W -n $id/.MainActivity | grep -E "TotalTime|Status"
sleep 8
tap "I read and accept"
photo inicio
# Uma conta, para haver o que manter ligado.
tap "Create a profile"
tap "Your name"
"$adb" shell input text "Nina"
"$adb" shell input keyevent KEYCODE_BACK
sleep 2
tap "Create"
sleep 5
photo conta
"$adb" shell am force-stop $id
"$adb" shell am start -W -n $id/.MainActivity | grep -E "TotalTime|Status"
sleep 8
for page in Friends Rooms You Friends; do tap "$page"; photo "$page"; done
sleep 15
first=$(spent)
sleep 30
second=$(spent)
echo "parado na tela: $((second - first)) centésimos em 30 segundos"
"$adb" shell dumpsys meminfo $id | grep -m1 -E "TOTAL" || true
"$adb" shell input keyevent KEYCODE_HOME
# Um minuto até cochilar, e folga.
sleep 80
third=$(spent)
sleep 40
last=$(spent)
"$adb" shell dumpsys power | sed -n '/Wake Locks:/,/^$/p' | grep "nekoyobu:" && { echo "o processador continua preso"; exit 1; }
"$adb" shell dumpsys alarm | grep -m1 "$id" || { echo "sem despertador"; exit 1; }
echo "fora da tela: $((last - third)) centésimos em 40 segundos"
"$adb" shell pidof $id > /dev/null || { echo "caiu"; "$adb" logcat -d -b crash | tail -40; exit 1; }
"$adb" logcat -d | grep "ANR in $id" && { echo "travou"; exit 1; }
[ $((second - first)) -lt 450 ] || { echo "gasta demais parado na tela"; exit 1; }
[ $((last - third)) -lt 60 ] || { echo "gasta demais fora da tela"; exit 1; }
