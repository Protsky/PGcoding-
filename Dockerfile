# PG toolchain image: the compiler, a C compiler and the WASI SDK. By default it runs
# the playground (website + sandboxed runs); `pg registry serve` runs a registry.
#
#   docker build -t pg .
#   docker run -p 8080:8080 pg                                     # playground
#   docker run -p 8090:8090 -v pgreg:/data pg registry serve /data --host 0.0.0.0
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN rustup target add wasm32-wasip1 \
 && cargo build --release \
 && cargo build --release --target wasm32-wasip1 \
 && ./target/release/pg site /site --wasm target/wasm32-wasip1/release/pg.wasm

FROM debian:bookworm-slim
ARG WASI_SDK=25
ARG WASMTIME=46.0.1
RUN apt-get update \
 && apt-get install -y --no-install-recommends gcc libc6-dev curl ca-certificates xz-utils git \
 && rm -rf /var/lib/apt/lists/* \
 && case "$(uname -m)" in x86_64) a=x86_64; s=x86_64 ;; aarch64) a=aarch64; s=arm64 ;; *) exit 1 ;; esac \
 && mkdir -p /opt/wasi-sdk \
 && curl -fsSL "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-$WASI_SDK/wasi-sdk-$WASI_SDK.0-$s-linux.tar.gz" \
    | tar -xz -C /opt/wasi-sdk --strip-components=1 \
 && curl -fsSL "https://github.com/bytecodealliance/wasmtime/releases/download/v$WASMTIME/wasmtime-v$WASMTIME-$a-linux.tar.xz" \
    | tar -xJ -C /tmp \
 && mv /tmp/wasmtime-v$WASMTIME-$a-linux/wasmtime /usr/local/bin/ \
 && rm -rf /tmp/wasmtime-* /opt/wasi-sdk/share/doc \
 && useradd --create-home pg
COPY --from=build /src/target/release/pg /usr/local/bin/pg
COPY --from=build /site /srv/site
ENV PG_WASM_CC=/opt/wasi-sdk/bin/clang WASI_SYSROOT=/opt/wasi-sdk/share/wasi-sysroot
USER pg
WORKDIR /home/pg
EXPOSE 8080 8090
ENTRYPOINT ["pg"]
CMD ["playground", "--host", "0.0.0.0", "--port", "8080", "--site", "/srv/site"]
