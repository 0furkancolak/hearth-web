# Changelog

## 0.2.0

- The licence is Apache-2.0 instead of MIT
- A setup program for Windows and a `.deb` package for Debian and Ubuntu
- The Mac package also runs on Macs with an Intel processor.
- Package for Windows (x86_64). There, saving the settings file takes the place of SIGHUP.
- Installation with Homebrew and Scoop.

## 0.1.0

First version.

- Static files with content types, `ETag`, `Last-Modified`, conditional requests and single byte ranges
- Paths and symlinks cannot leave the served directory; names that start with a dot are refused by default
- TLS from certificate files, reloaded when they change, or from ACME (opt-in, staging by default)
- HTTP/2 over TLS, redirect from HTTP to HTTPS
- Brotli, zstd and gzip compression, and stored `.br`, `.zst` and `.gz` copies
- Directory page with sorting and search, custom `404.html`, single-page applications, clean URLs
- TOML settings with several sites, redirects, rewrites, headers, reverse proxy with WebSocket and passwords
- `--reload` for development, `--open`, `--lan` with a QR code
- Access log as text or JSON, on standard output or in a file
- Commands `check`, `hash-password` and `completions`; settings are read again on SIGHUP
