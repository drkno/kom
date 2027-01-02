FROM rust:1.101-alpine@sha256:8d4d01b8a90fa378730b35ca7a07c6dae02c95a3b4ca5e4905807206f26ae997 AS rust-builder
WORKDIR /backend
COPY ./backend .
RUN apk add --no-cache musl-dev openssl-dev openssl-libs-static pkgconfig git build-base
RUN cargo fetch --locked
RUN cargo build --release --locked --target x86_64-unknown-linux-musl

FROM node:26-alpine@sha256:5f34ae846dc28d3666d2929d94301a3cf79ca946c36f467525ee869dfb171e33 AS react-builder
WORKDIR /frontend
COPY ./frontend /frontend
RUN rm -f /usr/local/bin/yarn /usr/local/bin/yarnpkg && \
    npm install -g corepack@0.36.0 && \
    corepack yarn install --immutable && \
    corepack yarn build

FROM scratch AS prod
WORKDIR /app
COPY --from=rust-builder /backend/target/x86_64-unknown-linux-musl/release/kom /app
# Companion collector; run the same image with `entrypoint: /app/kom-ingest`.
COPY --from=rust-builder /backend/target/x86_64-unknown-linux-musl/release/kom-ingest /app
COPY --from=react-builder /frontend/build /app/frontend
ENV PORTNUMBER=5000
EXPOSE 5000
# Run unprivileged (nobody:nogroup); port 5000 needs no root.
USER 65534:65534
ENTRYPOINT ["/app/kom"]