<div align="center">

<img src="assets/logo/logo.svg" width="112" alt="Hearth Web logo">

<h1>Hearth Web</h1>

A small static web server: it serves a folder over HTTP or HTTPS with one command.

[Website](https://hearth-web.nafru.com/en/) | [Download](https://github.com/0furkancolak/hearth-web/releases/latest) | [Sponsor](https://github.com/sponsors/nafrucom)

English | [Türkçe](README.tr.md) | [Deutsch](README.de.md)

[![Latest release](https://img.shields.io/github/v/release/0furkancolak/hearth-web)](https://github.com/0furkancolak/hearth-web/releases/latest)
[![CI status](https://github.com/0furkancolak/hearth-web/actions/workflows/ci.yml/badge.svg)](https://github.com/0furkancolak/hearth-web/actions/workflows/ci.yml)
[![Licence: Apache-2.0](https://img.shields.io/badge/licence-Apache--2.0-blue)](LICENSE)

</div>

![The directory page of Hearth Web in a browser: a search field and a table with name, size and time of modification](docs/ekran.png)

## Why

You want to look at a folder as a website, on this computer or on your phone. Opening the files directly breaks paths and scripts, and a full web server needs a configuration before it shows the first page.

Hearth Web serves the folder with one command and reloads the page when a file changes. When the project grows, the same program runs several sites over HTTPS from one settings file.

## Features

- **Nothing outside the folder is served.** Neither `..` nor a symlink leads out, and names such as `.env` and `.git` get a 404.
- **Made for development:** `--reload` refreshes open pages, `--open` starts the browser, and `--lan` shows a QR code for your phone.
- **Correct and small answers:** content types, `ETag`, byte ranges and Brotli, zstd or gzip compression.
- **HTTPS and HTTP/2** with certificate files, which are reloaded when they change, or with certificates obtained through ACME.
- **For real sites:** single-page applications, clean URLs, a `404.html` of your own and a directory page with sorting and search.
- **One settings file for several sites**, with redirects, rewrites, headers, password protection and a reverse proxy that carries WebSocket.
- **Access log** as text or JSON.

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

**Installers and archives** are on the [page of the latest release](https://github.com/0furkancolak/hearth-web/releases/latest):

| System | File |
| --- | --- |
| Windows (x86_64) | `-setup.exe` |
| Debian and Ubuntu (x86_64) | `.deb` |
| Other Linux systems (x86_64, glibc 2.35 or newer) | `.tar.gz` |

The Mac package is signed and approved by Apple. The Windows files are not signed, so Windows warns when you open a copy that you downloaded by hand. `SHA256SUMS` on the same page lets you check a download.

**From source**, with Rust 1.88 or newer and a C compiler:

```sh
git clone https://github.com/0furkancolak/hearth-web
cd hearth-web
cargo install --locked --path .
```

## Quick start

The site is at `http://127.0.0.1:8080` and can be reached only from this computer, unless you use `--lan` or another `--listen` address:

```sh
hearth-web site                                  # serves the folder "site"
hearth-web site --reload --open                  # opens the browser, reloads on change
hearth-web site --lan                            # for the local network, shows a QR code
hearth-web downloads --list                      # shows directories without index.html
hearth-web dist --fallback index.html            # single-page application
hearth-web site --cert cert.pem --key key.pem    # HTTPS and HTTP/2
```

For several sites or rules, write a `hearth.toml`:

```toml
listen = "127.0.0.1:8080"

[[site]]
root = "site"
clean_urls = true
redirect = [{ from = "/old/*", to = "/new/*" }]

[[site.proxy]]
path = "/api"                # this path and everything below it
to = "http://127.0.0.1:3000"
```

Check it and start:

```sh
hearth-web check hearth.toml
hearth-web --config hearth.toml
```

`hearth-web --help` lists all options.

## Limits

- **`--lan` shows the site to everybody on the network.** Without TLS, passwords can be read on the way, and the program warns about that.
- **ACME was not tried with Let's Encrypt itself**, only with local test servers. The staging environment is the default, `--acme-production` switches to real certificates.
- There is no HTTP/3 and no wildcard certificate.
- The reverse proxy connects to `http://` services only and does not balance load.
- Wrong passwords are slowed down, but the address is not blocked.
- Rules for redirects, rewrites, headers and the proxy distinguish upper and lower case, while macOS and Windows disks do not. Password rules hold for every spelling.
- On macOS it was tried on `127.0.0.1` and `::1` only. `--lan`, ports below 1024 and a real browser with `--open` were not tried. The Intel half of the Mac package was only started with Rosetta, never used on a real Intel Mac.
- On Windows only the automatic tests ran, nobody has used it by hand. There is no `SIGHUP` there, the settings file is read again after every save.

The [full list](docs/usage.md#limits) has more details.

## Documentation

- [Usage reference](docs/usage.md): options, a complete settings file, passwords, ACME, how it works and how it was tested
- [CHANGELOG.md](CHANGELOG.md): what changed in each version

## Contributing

Found a bug or missing something? Open an [issue](https://github.com/0furkancolak/hearth-web/issues). For a pull request, run the tests first:

```sh
cargo test
```

Please do not report a security problem in a public issue. [SECURITY.md](SECURITY.md) describes the private way. For anything else, there is the [Nafru contact page](https://nafru.com/en/contact).

## Support

Hearth Web is free, and every feature stays free whether or not you support it. If it is useful to you, you can support the work through [GitHub Sponsors](https://github.com/sponsors/nafrucom).

## Licence

[Apache-2.0](LICENSE). The licences of the libraries inside the program are in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).
