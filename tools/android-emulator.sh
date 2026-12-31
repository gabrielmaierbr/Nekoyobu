#!/bin/sh
# Cria e liga um celular simulado, sem tela, com as ferramentas que a máquina do GitHub já tem.
# Uso: tools/android-emulator.sh <nível do Android> [fraco]
# Fraco: pouca memória, dois núcleos e, depois de ligar, só uma parte do tempo deles.
set -eu
image="system-images;android-$1;default;x86_64"
tools="$ANDROID_HOME/cmdline-tools/latest/bin"
# Sem isto, uma ferramenta o cria em um lugar, e a outra o procura em outro.
export ANDROID_AVD_HOME="$HOME/.android/avd"
mkdir -p "$ANDROID_AVD_HOME"
echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' | sudo tee /etc/udev/rules.d/99-kvm.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --name-match=kvm
yes | "$tools/sdkmanager" --licenses > /dev/null 2>&1 || true
"$tools/sdkmanager" emulator platform-tools > /dev/null
# Nem todo Android tem a versão sem os programas do Google.
"$tools/sdkmanager" "$image" > /dev/null 2>&1 || {
    image="system-images;android-$1;google_apis;x86_64"
    "$tools/sdkmanager" "$image" > /dev/null
}
echo no | "$tools/avdmanager" create avd --force --name prova --package "$image" --device pixel_5
size="-memory 3072"
[ "${2:-}" = fraco ] && size="-memory 1536 -cores 2 -lowram"
# shellcheck disable=SC2086
nohup "$ANDROID_HOME/emulator/emulator" -avd prova -no-window -no-audio -no-boot-anim -no-snapshot \
    -camera-front emulated -camera-back emulated \
    -gpu swiftshader_indirect $size -partition-size 4096 > emulador.txt 2>&1 &
adb="$ANDROID_HOME/platform-tools/adb"
for _ in $(seq 90); do
    [ "$("$adb" shell getprop sys.boot_completed 2> /dev/null | tr -d '\r')" = 1 ] && break
    sleep 2
done
[ "$("$adb" shell getprop sys.boot_completed | tr -d '\r')" = 1 ] || { tail -40 emulador.txt; exit 1; }
# Lento, o próprio Android às vezes diz que não responde, e o aviso cobriria o app. Um app que cai é visto à parte.
"$adb" shell settings put global hide_error_dialogs 1
"$adb" shell 'getprop ro.build.version.release; nproc; df /data | tail -1'
