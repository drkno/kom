FROM rust:1.98-alpine@sha256:7cc1c22d77d9432f7fe012a70e6d3e555af54c2a6832700ed7d553f1769ae89f AS rust-builder
WORKDIR /backend
COPY ./backend .
RUN apk add --no-cache musl-dev openssl-dev openssl-libs-static pkgconfig git build-base
RUN cargo fetch --locked
RUN cargo build --release --locked --target x86_64-unknown-linux-musl

FROM node:26-alpine@sha256:0b8e30cad39525bc7475b098af04fae90f37a981945a51bc129288087ec9129f AS react-builder
WORKDIR /frontend
COPY ./frontend /frontend
RUN rm /usr/local/bin/yarn* && \
    npm install -g corepack@0.36.0 && \
    corepack yarn install --immutable && \
    corepack yarn build

FROM scratch AS prod
WORKDIR /app
COPY --from=rust-builder /backend/target/x86_64-unknown-linux-musl/release/kom /app
COPY --from=react-builder /frontend/build /app/frontend
ENV PORTNUMBER=5000
EXPOSE 5000
# Run unprivileged (nobody:nogroup); port 5000 needs no root.
USER 65534:65534
ENTRYPOINT ["/app/kom"]