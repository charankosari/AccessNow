# Relay + web viewer only (no screen capture / GUI libraries needed).
#   docker build -t accessnow-relay .
#   docker run -d -p 8080:8080 -e ACCESSNOW_RELAY_KEY=change-me accessnow-relay
FROM rust:1-slim AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY web ./web
RUN cargo build --release --no-default-features

FROM debian:stable-slim
COPY --from=build /src/target/release/accessnow /usr/local/bin/accessnow
ENV PORT=8080 HOST=0.0.0.0
EXPOSE 8080
USER nobody
CMD ["accessnow", "relay"]
