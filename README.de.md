<div align="center">

<img src="assets/logo/logo.svg" width="112" alt="Hearth Web Logo">

<h1>Hearth Web</h1>

Ein kleiner statischer Webserver: Er stellt einen Ordner mit einem Befehl über HTTP oder HTTPS bereit.

[Website](https://hearth-web.nafru.com/en/) | [Download](https://github.com/0furkancolak/hearth-web/releases/latest) | [Sponsor](https://github.com/sponsors/nafrucom)

[English](README.md) | [Türkçe](README.tr.md) | Deutsch

[![Aktuelle Version](https://img.shields.io/github/v/release/0furkancolak/hearth-web)](https://github.com/0furkancolak/hearth-web/releases/latest)
[![CI-Status](https://github.com/0furkancolak/hearth-web/actions/workflows/ci.yml/badge.svg)](https://github.com/0furkancolak/hearth-web/actions/workflows/ci.yml)
[![Lizenz: Apache-2.0](https://img.shields.io/badge/licence-Apache--2.0-blue)](LICENSE)

</div>

![Die Verzeichnisseite von Hearth Web im Browser: ein Suchfeld und eine Tabelle mit Name, Größe und Änderungszeit](docs/ekran.png)

## Warum

Sie möchten einen Ordner als Website ansehen, auf diesem Rechner oder auf dem Handy. Öffnet man die Dateien direkt, funktionieren Pfade und Skripte nicht, und ein vollwertiger Webserver will erst konfiguriert werden, bevor er die erste Seite zeigt.

Hearth Web stellt den Ordner mit einem Befehl bereit und lädt die Seite neu, wenn sich eine Datei ändert. Wächst das Projekt, liefert dasselbe Programm mit einer Konfigurationsdatei mehrere Websites über HTTPS aus.

## Funktionen

- **Nichts außerhalb des Ordners wird ausgeliefert.** Weder `..` noch ein Symlink führt hinaus, und Namen wie `.env` und `.git` ergeben 404.
- **Für die Entwicklung gemacht:** `--reload` lädt offene Seiten neu, `--open` startet den Browser, `--lan` zeigt einen QR-Code für Ihr Handy.
- **Korrekte und kleine Antworten:** Inhaltstypen, `ETag`, Byte-Bereiche und Kompression mit Brotli, zstd oder gzip.
- **HTTPS und HTTP/2** mit Zertifikatsdateien, die bei Änderungen neu geladen werden, oder mit Zertifikaten über ACME.
- **Für echte Websites:** Single-Page-Anwendungen, Adressen ohne Endung, eine eigene `404.html` und eine Verzeichnisseite mit Sortierung und Suche.
- **Eine Konfigurationsdatei für mehrere Websites**, mit Weiterleitungen, Rewrites, Headern, Passwortschutz und einem Reverse Proxy, der WebSocket überträgt.
- **Zugriffsprotokoll** als Text oder JSON.

## Installation

**macOS und Linux** mit [Homebrew](https://brew.sh). Das Mac-Paket läuft auf Apple Silicon und Intel:

```sh
brew install 0furkancolak/tap/hearth-web
```

**Windows** mit [Scoop](https://scoop.sh):

```powershell
scoop bucket add 0furkancolak https://github.com/0furkancolak/scoop-bucket
scoop install hearth-web
```

**Installationsprogramme und Archive** stehen auf der [Seite der aktuellen Version](https://github.com/0furkancolak/hearth-web/releases/latest):

| System | Datei |
| --- | --- |
| Windows (x86_64) | `-setup.exe` |
| Debian und Ubuntu (x86_64) | `.deb` |
| Andere Linux-Systeme (x86_64, glibc 2.35 oder neuer) | `.tar.gz` |

Das Mac-Paket ist signiert und von Apple freigegeben. Die Windows-Dateien sind nicht signiert, deshalb warnt Windows beim Öffnen einer von Hand heruntergeladenen Datei. Mit `SHA256SUMS` auf derselben Seite können Sie einen Download prüfen.

**Aus dem Quellcode** mit Rust 1.88 oder neuer und einem C-Compiler:

```sh
git clone https://github.com/0furkancolak/hearth-web
cd hearth-web
cargo install --locked --path .
```

## Schnellstart

Die Website liegt unter `http://127.0.0.1:8080` und ist nur von diesem Rechner aus erreichbar, solange Sie nicht `--lan` oder eine andere Adresse mit `--listen` angeben:

```sh
hearth-web site                                  # stellt den Ordner "site" bereit
hearth-web site --reload --open                  # öffnet den Browser, lädt bei Änderungen neu
hearth-web site --lan                            # für das lokale Netz, zeigt einen QR-Code
hearth-web downloads --list                      # zeigt Verzeichnisse ohne index.html
hearth-web dist --fallback index.html            # Single-Page-Anwendung
hearth-web site --cert cert.pem --key key.pem    # HTTPS und HTTP/2
```

Für mehrere Websites oder eigene Regeln schreiben Sie eine `hearth.toml`:

```toml
listen = "127.0.0.1:8080"

[[site]]
root = "site"
clean_urls = true
redirect = [{ from = "/old/*", to = "/new/*" }]

[[site.proxy]]
path = "/api"                # dieser Pfad und alles darunter
to = "http://127.0.0.1:3000"
```

Prüfen und starten:

```sh
hearth-web check hearth.toml
hearth-web --config hearth.toml
```

Alle Optionen zeigt `hearth-web --help`.

## Grenzen

- **`--lan` zeigt die Website allen im Netz.** Ohne TLS lassen sich Passwörter unterwegs mitlesen, das Programm warnt davor.
- **ACME wurde nicht mit Let's Encrypt selbst getestet**, nur mit lokalen Testservern. Voreingestellt ist die Staging-Umgebung, echte Zertifikate gibt es mit `--acme-production`.
- HTTP/3 und Wildcard-Zertifikate gibt es nicht.
- Der Reverse Proxy verbindet sich nur mit `http://`-Diensten und verteilt keine Last.
- Falsche Passwörter werden verlangsamt, die Adresse wird aber nicht gesperrt.
- Regeln für Weiterleitungen, Rewrites, Header und den Proxy unterscheiden Groß- und Kleinschreibung, die Datenträger von macOS und Windows nicht. Passwortregeln gelten für jede Schreibweise.
- Unter macOS wurde es nur auf `127.0.0.1` und `::1` getestet. `--lan`, Ports unter 1024 und ein echter Browser mit `--open` wurden nicht ausprobiert. Der Intel-Teil des Mac-Pakets wurde nur mit Rosetta gestartet, nie auf einem echten Intel-Mac benutzt.
- Unter Windows liefen nur die automatischen Tests, von Hand hat es dort niemand benutzt. `SIGHUP` gibt es dort nicht, die Konfigurationsdatei wird nach jedem Speichern neu eingelesen.

Die [vollständige Liste](docs/usage.md#limits) (auf Englisch) nennt weitere Einzelheiten.

## Dokumentation

- [Referenz](docs/usage.md) (auf Englisch): Optionen, eine vollständige Konfigurationsdatei, Passwörter, ACME, Funktionsweise und Tests
- [CHANGELOG.md](CHANGELOG.md): Änderungen in jeder Version

## Mitarbeit

Sie haben einen Fehler gefunden oder vermissen etwas? Eröffnen Sie ein [Issue](https://github.com/0furkancolak/hearth-web/issues). Führen Sie vor einem Pull Request die Tests aus:

```sh
cargo test
```

Melden Sie Sicherheitslücken bitte nicht in einem öffentlichen Issue. Der vertrauliche Weg steht in [SECURITY.md](SECURITY.md). Für alles andere gibt es die [Kontaktseite von Nafru](https://nafru.com/de/kontakt).

## Unterstützung

Hearth Web ist kostenlos, und alle Funktionen bleiben es, ob Sie das Projekt unterstützen oder nicht. Wenn es Ihnen nützt, können Sie die Arbeit über [GitHub Sponsors](https://github.com/sponsors/nafrucom) unterstützen.

## Lizenz

[Apache-2.0](LICENSE). Die Lizenzen der enthaltenen Bibliotheken stehen in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).
