# hearth-web

Statik dosya sunar, TLS sertifikası alır (küçük Caddy).

## Requirements

- Serve a directory with correct content types, index files, ETag or Last-Modified, and single byte ranges.
- Block path traversal and symlinks that leave the root.
- TLS from certificate files, plus automatic certificates through ACME with an existing crate. ACME is opt-in and defaults to the staging directory.
- Do not contact Let's Encrypt or any real ACME service. Test TLS with a self-signed certificate; test ACME only against a local server such as Pebble if one can be run, otherwise write in the README that issuance was not tested end to end.

## Done

Every check in `CLAUDE.md` passes, the program was run and its output seen, the README is complete, and a pull request to `main` is open with its CI green.
