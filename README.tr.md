<div align="center">

<img src="assets/logo/logo.svg" width="112" alt="Hearth Web logosu">

<h1>Hearth Web</h1>

Küçük bir statik web sunucusu: bir klasörü tek komutla HTTP veya HTTPS üzerinden sunar.

[Web sitesi](https://hearth-web.nafru.com/) | [İndirme](https://github.com/0furkancolak/hearth-web/releases/latest) | [Destek](https://github.com/sponsors/nafrucom)

[English](README.md) | Türkçe | [Deutsch](README.de.md)

[![Son sürüm](https://img.shields.io/github/v/release/0furkancolak/hearth-web)](https://github.com/0furkancolak/hearth-web/releases/latest)
[![CI durumu](https://github.com/0furkancolak/hearth-web/actions/workflows/ci.yml/badge.svg)](https://github.com/0furkancolak/hearth-web/actions/workflows/ci.yml)
[![Lisans: Apache-2.0](https://img.shields.io/badge/licence-Apache--2.0-blue)](LICENSE)

</div>

![Hearth Web'in tarayıcıdaki dizin sayfası: arama alanı ve ad, boyut, değişiklik tarihi sütunlarından oluşan tablo](docs/ekran.png)

## Neden

Bir klasöre web sitesi olarak bakmak istiyorsunuz, bu bilgisayarda veya telefonunuzda. Dosyaları doğrudan açınca yollar ve betikler bozulur, tam bir web sunucusu ise ilk sayfayı göstermeden önce ayar ister.

Hearth Web klasörü tek komutla sunar ve dosya değişince sayfayı yeniler. Proje büyüyünce aynı program, tek ayar dosyasıyla birkaç siteyi HTTPS üzerinden yayımlar.

## Özellikler

- **Klasörün dışındaki hiçbir şey sunulmaz.** `..` veya sembolik bağlantı dışarı çıkaramaz, `.env` ve `.git` gibi adlar 404 alır.
- **Geliştirirken işe yarar:** `--reload` açık sayfaları yeniler, `--open` tarayıcıyı açar, `--lan` telefonunuz için QR kod gösterir.
- **Doğru ve küçük yanıtlar:** içerik türü, `ETag`, byte range ve Brotli, zstd veya gzip sıkıştırma.
- **HTTPS ve HTTP/2.** Sertifika dosyadan okunur ve değişince yeniden yüklenir ya da ACME ile alınır.
- **Gerçek siteler için:** tek sayfa uygulaması, uzantısız adresler, kendi `404.html` sayfanız, sıralamalı ve aramalı dizin sayfası.
- **Birden çok site için tek ayar dosyası:** yönlendirme, yeniden yazma, başlıklar, parola koruması ve WebSocket taşıyan ters vekil.
- **Erişim günlüğü**, metin veya JSON olarak.

## Kurulum

**macOS ve Linux**, [Homebrew](https://brew.sh) ile. Mac paketi Apple Silicon ve Intel işlemcide çalışır:

```sh
brew install 0furkancolak/tap/hearth-web
```

**Windows**, [Scoop](https://scoop.sh) ile:

```powershell
scoop bucket add 0furkancolak https://github.com/0furkancolak/scoop-bucket
scoop install hearth-web
```

**Kurulum dosyaları ve arşivler** [son sürümün sayfasındadır](https://github.com/0furkancolak/hearth-web/releases/latest):

| Sistem | Dosya |
| --- | --- |
| Windows (x86_64) | `-setup.exe` |
| Debian ve Ubuntu (x86_64) | `.deb` |
| Diğer Linux sistemleri (x86_64, glibc 2.35 veya yenisi) | `.tar.gz` |

Mac paketi imzalı ve Apple onaylıdır. Windows dosyaları imzasızdır, elle indirilen dosya açılırken Windows uyarır. İndirilen dosyayı aynı sayfadaki `SHA256SUMS` ile karşılaştırabilirsiniz.

**Kaynaktan**, Rust 1.88 veya üstü ve bir C derleyicisi ile:

```sh
git clone https://github.com/0furkancolak/hearth-web
cd hearth-web
cargo install --locked --path .
```

## Hızlı başlangıç

Site `http://127.0.0.1:8080` adresinde açılır. `--lan` veya başka bir `--listen` adresi verilmedikçe yalnızca bu bilgisayardan ulaşılır:

```sh
hearth-web site                                  # "site" klasörünü sunar
hearth-web site --reload --open                  # tarayıcıyı açar, değişince yeniler
hearth-web site --lan                            # yerel ağa açar, QR kod gösterir
hearth-web downloads --list                      # index.html olmayan dizinleri gösterir
hearth-web dist --fallback index.html            # tek sayfa uygulaması
hearth-web site --cert cert.pem --key key.pem    # HTTPS ve HTTP/2
```

Birden çok site veya kural için bir `hearth.toml` yazılabilir:

```toml
listen = "127.0.0.1:8080"

[[site]]
root = "site"
clean_urls = true
redirect = [{ from = "/old/*", to = "/new/*" }]

[[site.proxy]]
path = "/api"                # bu yol ve altındaki her şey
to = "http://127.0.0.1:3000"
```

Ayarı denetleyip başlatabilirsiniz:

```sh
hearth-web check hearth.toml
hearth-web --config hearth.toml
```

Bütün seçenekleri `hearth-web --help` gösterir.

## Sınırlar

- **`--lan` siteyi ağdaki herkese gösterir.** TLS yoksa parolalar yolda okunabilir, program bunun için uyarır.
- **ACME, Let's Encrypt'in kendisiyle denenmedi**, yalnızca yerel test sunucularıyla denendi. Varsayılan, deneme ortamıdır. Gerçek sertifika için `--acme-production` eklenir.
- HTTP/3 ve joker sertifika yoktur.
- Ters vekil yalnızca `http://` servislerine bağlanır ve yük dağıtmaz.
- Yanlış parola denemeleri yavaşlatılır ama adres engellenmez.
- Yönlendirme, yeniden yazma, başlık ve vekil kuralları büyük/küçük harfe duyarlıdır, macOS ve Windows diskleri ise değildir. Parola kuralları her yazılışta geçerlidir.
- macOS'ta yalnızca `127.0.0.1` ve `::1` üzerinde denendi. `--lan`, 1024'ten küçük portlar ve `--open` ile gerçek tarayıcı denenmedi. Mac paketinin Intel bölümü yalnızca Rosetta ile açılıp sürümüne bakılarak denendi, gerçek bir Intel Mac'te kullanılmadı.
- Windows'ta yalnızca otomatik testler koştu, elle kullanılmadı. Orada `SIGHUP` yoktur, ayar dosyası her kaydedildiğinde yeniden okunur.

Ayrıntılar [tam listededir](docs/usage.tr.md#sınırlar).

## Belgeler

- [Kullanım kılavuzu](docs/usage.tr.md): seçenekler, tam bir ayar dosyası, parola, ACME, çalışma biçimi ve denemeler
- [CHANGELOG.md](CHANGELOG.md): sürümlerdeki değişiklikler

## Katkı

Hataları ve eksik bulduklarınızı [issue](https://github.com/0furkancolak/hearth-web/issues) olarak yazabilirsiniz. Pull request göndermeden önce testleri çalıştırabilirsiniz:

```sh
cargo test
```

Güvenlik açıkları herkese açık issue olarak yazılmamalıdır, özel bildirim yolu [SECURITY.md](SECURITY.md) dosyasındadır. Diğer konular için [Nafru iletişim sayfasını](https://nafru.com/tr/iletisim) kullanabilirsiniz.

## Destek

Hearth Web ücretsizdir ve destek olsanız da olmasanız da bütün özellikleri ücretsiz kalır. İşinize yarıyorsa çalışmayı [GitHub Sponsors](https://github.com/sponsors/nafrucom) üzerinden destekleyebilirsiniz.

## Lisans

[Apache-2.0](LICENSE). Programın içindeki kitaplıkların lisansları [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt) dosyasındadır.
