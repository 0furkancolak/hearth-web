# Hearth Web: usage reference

[Back to the README](../README.md) | [Türkçe](usage.tr.md)

## Packages and source

Installation with Homebrew, Scoop or an installer is described in the [README](../README.md#install).

**From an archive:** for Linux (x86-64, glibc 2.35 or newer) the [Releases](https://github.com/0furkancolak/hearth-web/releases) page also has a `.tar.gz`:

```console
$ tar xzf hearth-web-*-x86_64-unknown-linux-gnu.tar.gz
$ sudo install hearth-web-*-x86_64-unknown-linux-gnu/hearth-web /usr/local/bin/
```

The Mac package is signed and approved by Apple. The Windows package is not signed, so Windows warns when a copy downloaded by hand is opened.

**From source:** you need Rust 1.88 or newer and a C compiler. On macOS `xcode-select --install` should be enough, on Windows the Visual Studio Build Tools.

```console
$ git clone https://github.com/0furkancolak/hearth-web
$ cargo install --locked --path hearth-web
```

`cargo install` installs the program to `~/.cargo/bin`, which has to be in your `PATH`.

## Running

```console
$ hearth-web site
serving /home/me/site on http://127.0.0.1:8080
127.0.0.1 GET / 200
127.0.0.1 GET /a.txt 206
```

To look at the site from a phone on the same network, or to open the page at once:

```console
$ hearth-web site --lan      # opens to the local network, shows the address and a QR code
$ hearth-web site --open     # opens in the default browser
```

Without `--lan` or another `--listen` address, the program can be reached only from this computer. With `--lan`, everybody on the network can see the site.

`Ctrl-C` stops it. `--help` shows all options.

### HTTPS with a certificate file

For a local trial you can create a self-signed certificate:

```console
$ openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 30 \
    -subj /CN=localhost -addext subjectAltName=DNS:localhost
$ hearth-web site --cert cert.pem --key key.pem
$ curl --cacert cert.pem -r 2-4 https://localhost:8080/a.txt
```

When you renew the certificate files, the program loads the new certificate within a few seconds. If the files are broken or do not match, it prints the error and goes on with the old certificate.

### Development, directory page and cache

```console
$ hearth-web site --reload
$ hearth-web downloads --list
$ hearth-web dist --clean-urls --precompressed
$ hearth-web app --fallback index.html --cache-control "public, max-age=3600"
```

- `--reload` adds a small script to HTML pages. When a visible file of the site changes, open pages reload. It is for development only.
- `--list` shows the contents of directories without an `index.html`, with size, date, sorting and search. Without scripts it is still readable as a table.
- With `--clean-urls`, a request for `/about` finds the file `about.html`. A directory with the same name takes priority.
- `--precompressed` sends `app.js.br`, `app.js.zst` or `app.js.gz` for `app.js` if it exists. Copies older than the original file are not used.
- `--fallback` answers every path that is not found with the given file and status 200. A missing picture or script gets this page too.
- If there is a `404.html` in the root directory, it is shown for pages that are not found.
- `--cache-control` applies only to files that were found. Errors, redirects, lists and `--fallback` responses always carry `no-cache`.

### Settings file

Command line options are enough for one site. For several sites and the rules below, use a TOML file:

```toml
listen = "0.0.0.0:443"
redirect_http = "0.0.0.0:80"
max_connections = 200
log = { format = "json", file = "log/access.log" }

[[certificate]]              # one per name, for ACME [acme]: domains, cache, email, production
cert = "tls/cert.pem"
key = "tls/key.pem"

[[site]]
hosts = ["example.com", "www.example.com"]   # without it, all other names come to this site
root = "site"
clean_urls = true            # also list, reload, precompressed, serve_hidden, fallback, cache_control
redirect = [{ from = "/old/*", to = "/new/*", status = 302 }]   # default 301
rewrite = [{ from = "/app/*", to = "/index.html" }]
auth = [{ path = "/admin", users = "users.txt" }]

[[site.header]]
path = "/*"                  # all paths if left out
name = "Content-Security-Policy"
value = "default-src 'self'"

[[site.header]]
name = "Strict-Transport-Security"           # added to HTTPS responses only
value = "max-age=31536000"

[[site.proxy]]
path = "/api"                # this path and all below it, with WebSocket
to = "http://127.0.0.1:3000"
strip_prefix = true          # the service sees /x instead of /api/x
```

```console
$ hearth-web check hearth.toml
hearth.toml is fine
$ hearth-web --config hearth.toml
$ kill -HUP $(pgrep hearth-web)
```

- Relative paths in the file start at the directory of the file. Unknown keys are errors. `--config` is not combined with other options.
- `check` checks the settings, directories, certificates and password files. It does not listen and creates no files.
- On `SIGHUP` the sites are read again. If the new settings are wrong, the old ones stay in use. The address, the list of certificates, the connection limit and the log settings need a restart.
- Windows has no `SIGHUP`. There, the settings file is read again on its own within a few seconds after every save. If only the password file changed, save the settings file again.
- Order of the rules: password, redirect, reverse proxy, rewrite, file. The first matching rule of each kind applies. For passwords, the longest path is chosen.

### Password protection

```console
$ hearth-web hash-password alice >> users.txt
Password:
```

The file contains only the Argon2 hash and has to be outside the served directories. Without TLS the program warns, because the password can be read on the network. In Windows PowerShell 5.1, `>>` writes the file as UTF-16 and the program cannot read it. Use the Command Prompt or PowerShell 7 there. Protect a directory rather than a single file: a rule for `/notes.txt` does not cover the copy `/notes.txt.gz`.

### Access log and shell completion

```console
$ hearth-web site --log-format json --access-log /var/log/hearth.log
$ hearth-web completions zsh > ~/.zfunc/_hearth-web
```

For zsh to find the file, `~/.zshrc` needs the line `fpath=(~/.zfunc $fpath)` before the call of `compinit`. macOS does not add it. If the directory `~/.zfunc` does not exist, create it first with `mkdir ~/.zfunc`.

A JSON line contains the time, address, domain name, method, path, protocol, status, bytes sent and duration. After the file has been rotated, `SIGHUP` switches to a new one. On Windows the program notices within a few seconds that the file was moved.

### Redirect from HTTP to HTTPS

```console
$ hearth-web site --listen 0.0.0.0:443 --cert cert.pem --key key.pem --redirect-http 0.0.0.0:80
```

Only names in the certificate are redirected (with ACME, those given with `--acme-domain`), others get 421. The address is built with the port given by `--listen`.

### HTTPS with ACME

```console
$ hearth-web site --listen 0.0.0.0:443 \
    --acme-domain example.com --acme-email me@example.com --acme-cache ~/.hearth-web-acme
```

- The domain name has to point to this machine, and port 443 has to be reachable from the internet.
- This command uses the staging environment, and browsers do not trust its certificate. When everything works, add `--acme-production`.
- Using `--acme-domain` means accepting the terms of service of the certificate authority.
- `--acme-directory URL` selects another ACME server, and `--acme-ca FILE` gives its private root certificate.

## How it works

| Module | Task |
| --- | --- |
| `cli`, `settings`, `config` | Reads and validates the options and the settings file |
| `command` | `check`, `hash-password` and `completions` |
| `server` | Builds the parts, runs the listeners and the certificate work together |
| `router`, `virtual_host`, `rules` | Chooses the site by domain name, applies redirect, rewrite and header rules |
| `proxy` | Forwards a request to another service, carries the WebSocket tunnel |
| `auth` | Password file and protected paths |
| `reload`, `hangup`, `file_watch` | Applies new settings while running, watches for the `SIGHUP` signal, or for file changes on Windows |
| `platform` | What differs between systems: stop signals, file identity, private files, browser |
| `live_reload` | Tells open pages about file changes |
| `access_log` | Access log as text or JSON |
| `welcome`, `browser` | Network address and QR code, opening the browser |
| `activity` | Notices idle connections and HTTP/2 streams that are not read |
| `endpoint`, `connection` | Accepting connections, their limit, TLS handshake, timeouts, orderly shutdown |
| `request_path` | Decodes the URL path, refuses paths with `..`, an encoded `/` or NUL |
| `site`, `listing` | Opens files from inside the root directory, writes the directory list as HTML |
| `conditional`, `range` | Rules for `If-Match`, `If-None-Match`, `If-Modified-Since`, `If-Unmodified-Since`, `If-Range` and `Range` |
| `respond`, `send_file`, `body` | Builds the response, sends the file piece by piece |
| `compression` | Chooses the compression from the `Accept-Encoding` header |
| `redirect` | Sends HTTP visitors to the HTTPS address |
| `tls`, `certificate`, `acme` | Certificate files and reloading them, obtaining, keeping and renewing certificates (`rustls-acme`) |

- **Directory boundary:** files are opened with `cap-std` through a handle of the root directory. The check is part of opening the file, so swapping a link in between does not help. Links that lead outside get 403.
- **ETag:** made from the time of modification (nanoseconds) and the size. The content of the file is not read.
- **Compression:** with equal preference the order is Brotli, zstd, gzip. Text files of 1 KiB and more are compressed while they are sent, and the result is not kept. Each format has its own `ETag`. Requests with `Range` get the uncompressed file.
- **HTTP/2:** offered to clients that connect with TLS. Without encryption there is only HTTP/1.1. A connection can open at most 32 streams at a time. All running responses together cannot exceed `--max-connections`, so the number of open files is limited too. Idle connections and streams that are not read are closed after the same times as in HTTP/1.1.
- **Reverse proxy:** the path is decoded, checked and encoded again before it is forwarded. A request with `..` does not reach the service. `Host` is kept. The server writes `X-Forwarded-For`, `-Host` and `-Proto`, and those sent by the visitor are dropped. If the service cannot be reached the answer is 502, if it does not respond within 60 seconds it is 504. Every request opens a new connection.
- **Passwords:** the requested path, the rewritten path and the real place of the file are checked separately. A symlink to a protected directory or a difference in upper and lower case does not get around the password. At most two hashes are calculated at the same time. The password for this server is not passed on to the service behind it.
- **Cache:** unless you change it, all responses carry `Cache-Control: no-cache`. The browser keeps the file but asks the server at every use. If nothing changed, it gets only a short 304. Redirects follow this rule too, so when a directory later becomes a file, the browser is not stuck with the old address.
- **ACME:** the TLS-ALPN-01 validation uses the same port, port 80 is not needed. The account key and the certificate are kept in the `--acme-cache` directory in files that only you can read. If obtaining a certificate fails, it is tried again at growing intervals while the server goes on.
- **Names that start with a dot:** paths such as `.env` and `.git/config` get 404. The `.well-known` at the top level is an exception. `--serve-hidden` serves all of them.
- **Names on Windows:** names that reach a file under another spelling get 404: characters such as `\`, `:` and `*` (`a.txt::$DATA`), a dot or space at the end, device names such as `NUL`, and short names of the form `GIT~1`. A file that is really called that is not served either.
- **Private files:** the program does not start if the certificate, key, password or access log file or the `--acme-cache` directory is inside a served directory. It warns if the settings file is there. The query string is not written to the log. The log file and the `--acme-cache` directory that the program creates are open only to your account. On Windows an access list is written for that.
- **Limits in numbers:** 100 connections at a time per listener (`--max-connections`, at most 65535, when all are in use there is at most one warning per minute and new clients wait), 16 KiB of request headers, 10 seconds for the TLS handshake, 15 seconds for the request headers and for idling, 30 seconds for a client that does not read. On shutdown, running downloads get 5 seconds. Disk operations that hang are not waited for. The directory list shows at most 10,000 names. The program raises the limit of open files (which starts at 256 on macOS) to 10,240 as far as the system allows. For more than about 3,000 connections, raise it with `ulimit -n` before you start.

## Tests

```console
$ cargo test
```

The tests use only the local machine and ports chosen by the system. Obtaining and renewing a real certificate is tried with [Pebble](https://github.com/letsencrypt/pebble), the local test server of Let's Encrypt. Pebble may not be installed, so these two tests are skipped by default and in CI:

```console
$ go install github.com/letsencrypt/pebble/v2/cmd/pebble@latest
$ PEBBLE=~/go/bin/pebble cargo test -- --ignored
```

## Limits

**Not tried**

- On macOS 27.3 (Apple M4) it was built from source and tried only on the addresses `127.0.0.1` and `::1`: serving files, compression, HTTPS and HTTP/2, redirects, reverse proxy, WebSocket, passwords, `SIGHUP`, stopping when the terminal is closed and the behaviour of APFS, which ignores upper and lower case.
- **Not tried** on a Mac: `--lan`, the addresses `0.0.0.0` and `[::]`, ports below 1024, the package from the Releases page and `cargo install`. `--open` was tried only with a fake `open` command, no real browser was opened.
- On Windows the tests run on a Windows Server 2022 machine of GitHub, and the program was **not used** there by hand. Stopping with `Ctrl-Break` is tested. `Ctrl-C`, closing the window, a real browser with `--open` and typing a hidden password were not tried.
- The Intel half of the Mac package was only started with Rosetta, never used on a real Intel Mac.
- The ACME process (obtaining, keeping, using after a restart and renewing a short-lived certificate while running) was tried with Pebble on Linux and with a simple local fake ACME server on a Mac. The Pebble tests were not run on a Mac. It was **not tried** with the staging and production environments of Let's Encrypt.

**Not available**

- No HTTP/3 and no HTTP/2 without encryption (h2c).
- The reverse proxy connects only to `http://` services. There is no load balancing, health check, connection pool or response cache. There is no WebSocket over HTTP/2, browsers open a separate HTTP/1.1 connection for it.
- The settings file cannot be combined with `--open` and `--lan`.
- Adding a new certificate needs a restart. Renewing existing files does not.
- A `Range` request with several parts gets the whole file.
- Only `index.html` is looked for as the page of a directory.
- For ACME there is only TLS-ALPN-01. Wildcard domains (`*.`) cannot be obtained.
- The redirect does not know about routers that expose a different port. The port in the address is the port of `--listen`.

**Good to know**

- On Windows, the Task Manager or `taskkill /F` ends the program at once and running downloads are not waited for. When the window is closed, Windows allows about 5 seconds.
- `check`, `completions`, `hash-password` and `help` are names of subcommands. To serve a directory with such a name, write `./check`.
- The look, sorting and search of the directory page are in a style and a script inside the page. A strict CSP header such as `default-src 'self'` turns them off. The table and the links remain.
- `--reload` does not watch inside directories added by symlink, looks at no more than 50,000 names and adds no script to pages behind the proxy. Every open page holds one connection.
- An open WebSocket has no idle limit. It uses one place of the connection limit.
- If `404.html` is in a protected directory, pages that are not found ask for a password too.
- Wrong passwords are slowed down, but the address is not blocked.
- A program started from the command line without a log file stops on `SIGHUP` on macOS and Linux.
- The check for hidden files looks at the requested path. If a symlink whose name does not start with a dot points to a hidden file inside the root directory, that file is served.
- Redirect, rewrite, header and proxy rules distinguish upper and lower case. macOS and Windows disks do not, so a request for `/Docs/a.txt` finds the file but does not get a header written for `/docs/*`. Rules for passwords and hidden files are not affected.
- Symlinks with an absolute path are refused even if their target is inside the root directory. Use relative links.
- Text files are assumed to be UTF-8. Files whose names are not UTF-8 are not served.
- The `ETag` does not notice a change of content that leaves the size and the time of modification the same.
