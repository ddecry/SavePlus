FROM rust:1-slim-bookworm AS montar
WORKDIR /nuvem
COPY . .
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev && cargo build --release --locked

FROM debian:bookworm-slim
RUN useradd --uid 1000 nuvem && mkdir /dados && chown nuvem /dados
COPY --from=montar /nuvem/target/release/saveplus-nuvem /usr/local/bin/
USER nuvem
ENV ENDERECO=0.0.0.0:8090 DADOS=/dados
VOLUME /dados
EXPOSE 8090
CMD ["saveplus-nuvem"]
