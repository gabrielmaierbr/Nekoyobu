"""Confere as bibliotecas de vídeo em dist/film/windows, que o programa do Windows leva dentro dele.

Uso: python tools/film/check.py [--fixar]

Elas vêm do fluxo Filme, no GitHub: baixar o artefato film-windows e extrair em dist/film/windows. Sem
elas o programa compila do mesmo jeito, mas toca só o que o Windows abre: por isso o lançamento para
aqui. Com --fixar, guarda o resumo das que estão lá, depois de provadas.
"""

import hashlib
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
PARTS = HERE.parent.parent / "dist" / "film" / "windows"
KNOWN = HERE / "windows.sha256"


def main():
    files = sorted((PARTS / "lib").glob("*.lib")) if (PARTS / "lib").is_dir() else []
    now = "".join(f"{hashlib.sha256(file.read_bytes()).hexdigest()}  {file.name}\n" for file in files)
    if not files:
        sys.exit(f"Faltam as bibliotecas de vídeo em {PARTS}. Ver o começo de tools/film/check.py.")
    if "--fixar" in sys.argv:
        KNOWN.write_text(now, encoding="utf-8", newline="\n")
    if KNOWN.read_text(encoding="utf-8") != now:
        sys.exit("As bibliotecas de vídeo não são as provadas.")
    print(f"{len(files)} bibliotecas de vídeo conferidas")


main()
