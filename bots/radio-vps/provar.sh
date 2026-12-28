#!/bin/sh
# Primeiro passo: o YouTube deixa esta VPS tocar, sem conta? Não mexe em servidor nenhum.
set -e
cd "$(dirname "$0")"
docker build -q -t nekoyobu-radio . > /dev/null
docker run --rm nekoyobu-radio provar
