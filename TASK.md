# hearth-web

Statik dosya sunar, TLS sertifikası alır (küçük Caddy).

## Requirements

- Serve a directory with correct content types, index files, ETag or Last-Modified, and single byte ranges.
- Block path traversal and symlinks that leave the root.
- TLS from certificate files, plus automatic certificates through ACME with an existing crate. ACME is opt-in and defaults to the staging directory.
- Do not contact Let's Encrypt or any real ACME service. Test TLS with a self-signed certificate; test ACME only against a local server such as Pebble if one can be run, otherwise write in the README that issuance was not tested end to end.
- Compress text with gzip and Brotli, following `Accept-Encoding` weights, with `Vary`, a separate ETag per encoding, and correct ranges and HEAD.
- `--list` shows directories without an index file, with escaped names and without hidden files.
- `--redirect-http ADDRESS` sends plain HTTP visitors to HTTPS without being an open redirect.
- Load renewed certificate files without a restart; keep the old certificate while the files are broken.
- `--fallback FILE` for single-page applications, a custom `404.html`, and `--cache-control VALUE`.
- HTTP/2 only if it stays simple; otherwise explain the limit in the README.
- Test certificate renewal against Pebble with a short-lived certificate.
- A TOML settings file next to the command line options, with several sites chosen by host name, redirects, rewrites and extra headers.
- A reverse proxy for path prefixes, including WebSocket.
- HTTP/2 with limits on streams, open files, idle connections and stalled streams.
- `--reload` for development, stored `.br`/`.zst`/`.gz` copies, zstd, clean URLs, `If-Match` and `If-Unmodified-Since`.
- Basic authentication per path. Passwords are stored only as hashes, and running without TLS gives a warning.
- Access log as JSON and to a file. Never log queries or credentials.
- A directory page with size, date, sorting, search, icons and dark mode, without external resources.
- `--open`, `--lan` with a QR code (the network is opened only on request), `check`, `completions`, and reading the settings again on SIGHUP.
- New features keep to the root directory and hidden file rules above.

## Done

Every check in `CLAUDE.md` passes, the program was run and its output seen, the README is complete, and a pull request to `main` is open with its CI green.
