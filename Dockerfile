FROM rust:1.100-alpine@sha256:1906bb6dd3d6de828a5b0707f06fb35c1f1de4e79c3bceb0193df54e7caa6d32 AS rust-builder
WORKDIR /backend
COPY ./backend .
RUN apk add --no-cache musl-dev openssl-dev openssl-libs-static pkgconfig git build-base
RUN cargo fetch --locked
RUN cargo build --release --locked --target x86_64-unknown-linux-musl

FROM node:26-alpine@sha256:0b8e30cad39525bc7475b098af04fae90f37a981945a51bc129288087ec9129f AS react-builder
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