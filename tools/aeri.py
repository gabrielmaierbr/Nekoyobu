"""Prepara o Aeri que vai com o programa do Windows, em dist/aeri/Aeri. É ele quem toca a rádio.

Uso: python tools/aeri.py

A versão é sempre esta, conferida pelo resumo: a que está instalada neste computador, se for igual,
ou a publicada pelo projeto dele. Para trocar de versão, mudar os números daqui, provar a rádio de
novo e gerar outra vez THIRD-PARTY-LICENSES.txt.
"""

import hashlib
import io
import os
import pathlib
import shutil
import sys
import urllib.request
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "dist" / "aeri" / "Aeri"
VERSION = "0.5.1"
PROJECT = "https://github.com/grapedjuice/aeri"
PACKAGE = (f"{PROJECT}/releases/download/v{VERSION}/aeri-portable-{VERSION}.zip",
           "9aa54cd03bb0f10e485f968a8d9fca76cffbf9e05e09015818c5bbad04a2de20")
# Só estes. Com o `portable.txt` do pacote dele, ele se atualizaria sozinho, sem ninguém provar.
FILES = {
    "ytm-rs.exe": "07efc8f9086a55231cf3a8807fffb855587cf3ff6bf42976166c75e4bafabf4f",
    "LICENSE": "230184f60bae2feaf244f10a8bac053c8ff33a183bcc365b4d8b876d2b7f4809",
}
# A GPL pede que o código desta versão esteja a um passo de quem recebe o programa.
SOURCE = f"""Aeri {VERSION}

PT  Quem toca a rádio do Nekoyobu. Programa livre de grapedjuice e colaboradores, sob a GPL-3.0
    (arquivo LICENSE), incluído sem nenhuma mudança. O Nekoyobu não é ligado ao projeto Aeri.
EN  Plays the Nekoyobu radio. Free software by grapedjuice and contributors, under the GPL-3.0
    (LICENSE file), included unmodified. Nekoyobu is not affiliated with the Aeri project.
ES  Reproduce la radio de Nekoyobu. Programa libre de grapedjuice y colaboradores, bajo la GPL-3.0
    (archivo LICENSE), incluido sin cambios. Nekoyobu no está vinculado al proyecto Aeri.

Código-fonte / Source code / Código fuente:
{PROJECT}/tree/v{VERSION}
{PROJECT}/archive/refs/tags/v{VERSION}.zip
"""


def good(name, data):
    return hashlib.sha256(data).hexdigest() == FILES[name]


def installed(name):
    path = pathlib.Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "ytm-rs" / name
    return path.read_bytes() if path.is_file() else b""


def published():
    address, digest = PACKAGE
    with urllib.request.urlopen(address, timeout=60) as answer:
        data = answer.read()
    if hashlib.sha256(data).hexdigest() != digest:
        sys.exit("O pacote do Aeri não é o esperado.")
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        return {name: package.read(name) for name in FILES}


def is_wanted():
    """Sem `aeri` nas opções do programa, ele sai sem a rádio, e nada disto vai junto."""
    options = (ROOT / "apps" / "desktop" / "Cargo.toml").read_text(encoding="utf-8")
    return 'default = ["aeri"]' in options


def main():
    if not is_wanted():
        shutil.rmtree(OUT, ignore_errors=True)
        print("Sem a rádio: o Aeri não vai junto.")
        return

    def here(name):
        path = OUT / name
        return path.read_bytes() if path.is_file() else b""

    files = {name: next((data for data in (here(name), installed(name)) if good(name, data)), None)
             for name in FILES}
    if None in files.values():
        files = published()
    if not all(good(name, data) for name, data in files.items()):
        sys.exit("O Aeri não é o esperado.")
    OUT.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        (OUT / name).write_bytes(data)
    # Com as linhas do Windows: é lá que se abre.
    (OUT / "LEIA-ME.txt").write_text(SOURCE, encoding="utf-8-sig", newline="\r\n")
    wrong = {path.name for path in OUT.iterdir()} - {*FILES, "LEIA-ME.txt"}
    if wrong:
        sys.exit(f"Há arquivos a mais em {OUT}: {', '.join(sorted(wrong))}")
    print(f"Aeri {VERSION} em {OUT}")


main()
