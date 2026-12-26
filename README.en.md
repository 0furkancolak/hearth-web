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

**macOS and Linux**, with [Homebrew](https://brew.sh). The Mac package runs on Apple Silicon and Intel:

```sh
brew install 0furkancolak/tap/hearth-web
```

**Windows**, with [Scoop](https://scoop.sh):

```powershell
scoop bucket add 0furkancolak https://github.com/0furkancolak/scoop-bucket
scoop install hearth-web
```

Installers are on [the page of the latest release](https://github.com/0furkancolak/hearth-web/releases/latest): `-setup.exe` for Windows, `.deb` for Debian and Ubuntu. The Windows file is not signed, so Windows warns when it is opened.

Download a package from the [releases](https://github.com/0furkancolak/hearth-web/releases): `.zip` for macOS (Apple Silicon and Intel) and Windows (x86-64), `.tar.gz` for Linux (x86-64, glibc 2.35 or newer). The Mac package is signed and approved by Apple. The Windows package is not signed, so Windows warns when a copy downloaded by hand is opened.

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
- On Windows the tests run on a Windows Server 2022 machine of GitHub, but nobody has used the program there by hand. Stopping is tested with Ctrl+Break; Ctrl+C, closing the window, `--open` with a real browser and typing a hidden password are not.
- Windows has no SIGHUP. There the settings are read again within seconds after the file was saved, and a log file that was moved away is replaced.
- Windows PowerShell 5.1 writes UTF-16 with `>>`, which the password file must not be. Use the Command Prompt or PowerShell 7 for `hash-password`.
- On Windows, names that reach a file under another spelling get 404: `a.txt::$DATA`, a dot or space at the end, `NUL`, and short names such as `GIT~1`, even if a file is really called that.
- The Intel half of the Mac package was tried with Rosetta, not on a real Intel Mac.
- ACME was tested against a local Pebble server on Linux and a simple local fake server on macOS, not against Let's Encrypt.
- Redirect, rewrite, header and proxy rules are case-sensitive, while macOS and Windows find a file under any spelling. Password and hidden file rules hold for every spelling.
- No HTTP/3, no unencrypted HTTP/2, no wildcard certificates.
- The reverse proxy connects to `http://` services only and does not balance load.
- Requests for several ranges at once get the whole file.
- The server listens on `127.0.0.1` unless you choose another address.

## License

[Apache-2.0](LICENSE). The licenses of the libraries are in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt). Please report security problems as described in [SECURITY.md](SECURITY.md).
