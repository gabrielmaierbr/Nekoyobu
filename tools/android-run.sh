#!/bin/sh
# Leva um programa de provas ao celular e o roda lá. O Cargo o chama com o arquivo e o que passar a ele.
set -eu
adb="$ANDROID_HOME/platform-tools/adb"
place=/data/local/tmp/neko
name=$(basename "$1")
"$adb" shell mkdir -p $place/tmp
"$adb" push "$1" "$place/$name" > /dev/null
shift
code=0
"$adb" shell "cd $place && HOME=$place TMPDIR=$place/tmp RUST_BACKTRACE=1 ./$name $*" || code=$?
"$adb" shell rm -rf "$place/$name" "$place/tmp"
exit $code
