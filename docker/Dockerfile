# Ambiente de build/execução do motor-llm (Rust + cutile-rs, CUDA 13.4).
# Por que container: o cutile-rs é suportado só em Linux (testado em Ubuntu 24.04) e precisa do
# CUDA Toolkit 13.2+ (tileiras). Esta máquina é Windows sem toolkit — o container traz os dois e a
# GPU entra pelo Docker Desktop (WSL2, --gpus). Nada é instalado no Windows.
FROM nvidia/cuda:13.4.3-devel-ubuntu24.04

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl build-essential pkg-config clang libclang-dev \
 && rm -rf /var/lib/apt/lists/*

ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH \
    CUDA_TOOLKIT_PATH=/usr/local/cuda
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable \
 && rustc --version

WORKDIR /work
