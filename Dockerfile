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
COPY legal legal
COPY --from=web /app/web/dist web/dist
RUN cargo build --release --locked -p server

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates latexmk lmodern pandoc \
       texlive-latex-base texlive-latex-recommended texlive-latex-extra texlive-fonts-recommended \
       texlive-science texlive-bibtex-extra \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --home-dir /var/lib/tractate tractate
COPY --from=server /app/target/release/tractate /usr/local/bin/tractate
USER tractate
WORKDIR /var/lib/tractate
ENV DATA_DIR=/var/lib/tractate/data BIND=0.0.0.0:8787
VOLUME /var/lib/tractate/data
EXPOSE 8787
CMD ["tractate", "serve"]
