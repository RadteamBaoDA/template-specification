# syntax=docker/dockerfile:1

FROM rust:1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS builder
WORKDIR /work

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY third_party/earendil/LICENSE ./third_party/earendil/LICENSE

RUN cargo build --release --locked --bin rust-lightweight-agent

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f

COPY --from=builder /work/target/release/rust-lightweight-agent /usr/local/bin/rust-lightweight-agent
COPY --from=builder /work/third_party/earendil/LICENSE /usr/share/licenses/earendil/LICENSE

USER 65532:65532
ENTRYPOINT ["/usr/local/bin/rust-lightweight-agent"]
