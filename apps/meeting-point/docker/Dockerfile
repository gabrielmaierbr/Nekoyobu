# O ponto de encontro: só o programa, sem sistema nem mais nada para manter em dia.
#
# Espera os executáveis em `amd64/` e `arm64/`, compilados para musl, e as licenças, ao lado deste arquivo.
FROM scratch
ARG TARGETARCH
COPY ${TARGETARCH}/nekoyobu-encontro /encontro
COPY LICENSE THIRD-PARTY-LICENSES.txt /
ENV NEKO_DATA=/data NEKO_ENDERECO=0.0.0.0:8787
EXPOSE 8787
HEALTHCHECK --interval=60s --timeout=10s --start-period=10s CMD ["/encontro", "saude"]
ENTRYPOINT ["/encontro"]
