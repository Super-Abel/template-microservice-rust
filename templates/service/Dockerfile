# Build from the repository root: docker build -f templates/service/Dockerfile .
# A service is one crate per layer inside a workspace, so the build context cannot be the
# service folder alone.
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY templates ./templates
RUN cargo build --release --locked -p svc-template

FROM debian:bookworm-slim
RUN useradd --uid 10001 --create-home app
# One image, two processes: the API answers requests, the worker relays the outbox. Compose
# picks the entrypoint, so the two can never drift apart on dependencies.
COPY --from=build /src/target/release/svc-template /usr/local/bin/svc-template
COPY --from=build /src/target/release/svc-template-worker /usr/local/bin/svc-template-worker
USER app
ENV KIT_HOST=0.0.0.0
ENV KIT_PORT=8080
EXPOSE 8080
CMD ["svc-template"]
