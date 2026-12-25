<img src="assets/logo/logo.svg" alt="Fire in a stone hearth" width="128">

# hearth-web

[Türkçe](README.md) (complete documentation)

A small command line program that serves a directory over HTTP or HTTPS.

- Content types, `ETag`, conditional requests, byte ranges, Brotli, zstd and gzip
- Nothing outside the directory is served, not even through symlinks; names such as `.env` are refused
- TLS from certificate files or automatic certificates through ACME, HTTP/2, redirect from HTTP to HTTPS
- Live reload for development, a directory page with search, single-page applications, clean URLs
- A TOML file for several sites, redirects, headers, a reverse proxy with WebSocket and passwords

## Install

Download a package from the [releases](https://github.com/0furkancolak/hearth-web/releases): `.zip` for Macs with Apple Silicon, `.tar.gz` for Linux (x86-64, glibc 2.35 or newer). If the package was not notarized, macOS blocks the program at first; `xattr -d com.apple.quarantine hearth-web` allows it.

Building from source needs Rust 1.88 or newer and a C compiler:

```console
$ git clone https://github.com/0furkancolak/hearth-web
$ cargo install --locked --path hearth-web
```

## Examples

```console
$ hearth-web site                                  # http://127.0.0.1:8080
$ hearth-web site --reload --open                  # development
$ hearth-web site --lan                            # let the local network in, show a QR code
$ hearth-web downloads --list                      # show directories
$ hearth-web dist --fallback index.html            # single-page application
$ hearth-web site --cert cert.pem --key key.pem    # HTTPS and HTTP/2
$ hearth-web check hearth.toml && hearth-web --config hearth.toml
```

`hearth-web --help` lists every option. A complete settings file is in the [Turkish README](README.md#ayar-dosyası); its keys are English.

ACME uses the staging directory of Let's Encrypt unless you add `--acme-production`:

```console
$ hearth-web site --listen 0.0.0.0:443 --acme-domain example.com --acme-cache ~/.hearth-web-acme
```

## Limits

- Built from source and tried on macOS 27.3 (Apple M4), on `127.0.0.1` and `::1` only. Not tried there: `--lan`, ports below 1024, the release package, `cargo install`, and `--open` with a real browser.
- ACME was tested against a local Pebble server on Linux and a simple local fake server on macOS, not against Let's Encrypt.
- Redirect, rewrite, header and proxy rules are case-sensitive, while macOS finds a file under any spelling. Password and hidden file rules hold for every spelling.
- No HTTP/3, no unencrypted HTTP/2, no wildcard certificates.
- The reverse proxy connects to `http://` services only and does not balance load.
- Requests for several ranges at once get the whole file.
- The server listens on `127.0.0.1` unless you choose another address.

## License

[MIT](LICENSE). The licenses of the libraries are in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt). Please report security problems as described in [SECURITY.md](SECURITY.md).
