# Rádio para um servidor de grupo, em qualquer Linux x86-64 com Docker.
FROM ubuntu:24.04
ADD https://github.com/grapedjuice/aeri/releases/download/v0.5.1/aeri_0.5.1_amd64.deb /tmp/aeri.deb
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates ffmpeg libasound2-plugins libgl1-mesa-dri libgl1 pulseaudio python3 xvfb \
        /tmp/aeri.deb \
    && rm -rf /tmp/aeri.deb /var/lib/apt/lists/* && useradd -m radio
COPY nekoyobu-servidor base.py radio.py entrar.sh /radio/
RUN chmod 755 /radio/nekoyobu-servidor /radio/entrar.sh
USER radio
WORKDIR /radio
ENTRYPOINT ["/radio/entrar.sh"]
