#!/bin/sh
# Som e tela de mentira, o Aeri sem conta nenhuma, e a ponte com o servidor.
set -e
export HOME=/home/radio XDG_RUNTIME_DIR=/tmp/radio DISPLAY=:7 LIBGL_ALWAYS_SOFTWARE=1
export YTM_DATA_DIR=/tmp/radio/aeri
mkdir -p "$YTM_DATA_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
# A saída de som que só existe aqui dentro: é dela que a ponte ouve.
pulseaudio --daemonize=yes --exit-idle-time=-1 -n -L module-native-protocol-unix \
    -L 'module-null-sink sink_name=radio rate=48000 channels=2'
pactl set-default-sink radio
printf 'pcm.!default pulse\nctl.!default pulse\n' > "$HOME/.asoundrc"
cat > "$YTM_DATA_DIR/app.ron" <<'P'
{
    "remote_enabled": "1",
    "autoplay": "0",
    "volume": "0.8",
    "log_volume": "1",
    "autostart": "off",
    "discord_enabled": "0",
}
P
rm -f /tmp/.X7-lock
Xvfb :7 -screen 0 1100x700x24 -nolisten tcp > /tmp/radio/tela.log 2>&1 &
sleep 1
# Se ele cair, volta.
aeri=$(command -v ytm-rs || command -v aeri)
(while :; do "$aeri" > /tmp/radio/aeri.log 2>&1 || true; sleep 3; done) &
if [ "$1" = provar ]; then exec python3 radio.py --provar; fi
exec ./nekoyobu-servidor bot @/chave.txt -- python3 radio.py
