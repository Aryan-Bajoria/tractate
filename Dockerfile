# Builds the web interface and the server, then a runtime image with TeX Live and pandoc.
FROM node:22-bookworm-slim AS web
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web ./
RUN npm run build

FROM rust:1-bookworm AS server
WORKDIR /app
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates crates
COPY server server
COPY notices notices
COPY --from=web /app/web/dist web/dist
RUN cargo build --release --locked -p server

# Ubuntu 24.04 ships the TeX Live and pandoc versions the test suite runs against.
FROM ubuntu:24.04
RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates lmodern pandoc \
       texlive-latex-base texlive-latex-recommended texlive-latex-extra texlive-fonts-recommended \
       texlive-science texlive-bibtex-extra \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /var/lib/tractate tractate
COPY --from=server /app/target/release/tractate /usr/local/bin/tractate
USER tractate
WORKDIR /var/lib/tractate
# Created here so that a new volume mounted on it belongs to this user, not to root.
RUN mkdir data
ENV DATA_DIR=/var/lib/tractate/data BIND=0.0.0.0:8787
VOLUME /var/lib/tractate/data
EXPOSE 8787
CMD ["tractate", "serve"]
