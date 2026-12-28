#!/bin/sh
# Liga uma rádio, e ela volta sozinha se a VPS reiniciar.
#   sh ligar.sh                    uma só, que vai ao canal de quem chamar. Chave em chave.txt
#   sh ligar.sh 1 "Voz 1"          uma só para este canal. Chave em chave1.txt
#   sh ligar.sh 2 "Voz 2"          outra, com o próprio robô. Chave em chave2.txt
set -e
cd "$(dirname "$0")"
key="chave$1.txt"
[ -s "$key" ] || { echo "Falta $key, com a chave do robô (Gerenciar, Bots, Criar bot)."; exit 1; }
[ -z "$1" ] || [ -n "$2" ] || { echo "Falta o nome do canal de voz."; exit 1; }
chmod 644 "$key"
docker build -q -t nekoyobu-radio . > /dev/null
docker rm -f "radio$1" > /dev/null 2>&1 || true
docker run -d --name "radio$1" --restart unless-stopped --memory 700m --cpus 1 \
    -e RADIO_CANAL="$2" -v "$PWD/$key:/chave.txt:ro" nekoyobu-radio
echo "Ligada. Para ver o que acontece: docker logs -f radio$1. Para desligar: docker rm -f radio$1"
