# hearth-web

Bir dizini HTTP veya HTTPS üzerinden sunan küçük bir komut satırı programı. Sertifikayı dosyadan okur ya da isterseniz ACME ile kendisi alır.

- Doğru içerik türü, `index.html`, `ETag`, `Last-Modified` ve tek parça byte range
- `..` ile ya da sembolik bağlantıyla dizin dışına çıkmayı engelleme
- Metin dosyaları için gzip ve Brotli sıkıştırma
- İsteğe bağlı dizin listeleme, tek sayfa uygulaması desteği ve özel `404.html`
- Sertifika dosyasıyla TLS 1.2 ve 1.3; yenilenen dosyayı yeniden başlatmadan yükleme
- HTTP'den HTTPS'e yönlendirme
- İsteğe bağlı ACME; varsayılan adres Let's Encrypt'in deneme (staging) ortamıdır

## Çalıştırma

Rust 1.88 veya üstü ve bir C derleyicisi gerekir (`aws-lc-rs` için). macOS'ta `xcode-select --install` yeterli olmalıdır.

```console
$ cargo install --path .
$ hearth-web site
serving /home/ben/site on http://127.0.0.1:8080
127.0.0.1 GET / 200
127.0.0.1 GET /a.txt 206
```

`cargo install` komutu `hearth-web`'i `~/.cargo/bin` dizinine kurar; bu dizin `PATH` içinde olmalıdır. `Ctrl-C` ile durdurabilirsiniz. Bütün seçenekleri `--help` gösterir.

### Sertifika dosyasıyla HTTPS

Yerelde denemek için kendinden imzalı bir sertifika üretebilirsiniz:

```console
$ openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 30 \
    -subj /CN=localhost -addext subjectAltName=DNS:localhost
$ hearth-web site --cert cert.pem --key key.pem
$ curl --cacert cert.pem -r 2-4 https://localhost:8080/a.txt
```

Sertifika dosyalarını yenilediğinizde program yeni sertifikayı birkaç saniye içinde kendisi yükler. Dosyalar bozuksa veya birbirine uymuyorsa hatayı yazar ve eski sertifikayla sürer.

### Dizin listeleme, tek sayfa uygulaması ve önbellek

```console
$ hearth-web indirilenler --list
$ hearth-web uygulama --fallback index.html --cache-control "public, max-age=3600"
```

- `--list`, `index.html` bulunmayan dizinlerin içeriğini gösterir.
- `--fallback`, bulunamayan her yol için verdiğiniz dosyayı 200 ile gönderir. Eksik bir resim veya betik için de bu sayfa gelir.
- Kök dizinde `404.html` varsa bulunamayan sayfalarda o gösterilir.
- `--cache-control` yalnızca bulunan dosyalara uygulanır. Hata, yönlendirme, liste ve `--fallback` yanıtları hep `no-cache` taşır.

### HTTP'den HTTPS'e yönlendirme

```console
$ hearth-web site --listen 0.0.0.0:443 --cert cert.pem --key key.pem --redirect-http 0.0.0.0:80
```

Yalnızca sertifikada bulunan (ACME'de `--acme-domain` ile verilen) adlar yönlendirilir, diğerleri 421 alır. Adres, `--listen` ile verilen porta göre kurulur.

### ACME ile HTTPS

```console
$ hearth-web site --listen 0.0.0.0:443 \
    --acme-domain example.com --acme-email ben@example.com --acme-cache ~/.hearth-web-acme
```

- Alan adı bu makineyi göstermeli ve 443 numaralı port internetten erişilebilir olmalıdır.
- Bu komut deneme ortamını kullanır; tarayıcılar o sertifikaya güvenmez. Her şey yolundaysa `--acme-production` ekleyebilirsiniz.
- `--acme-domain` kullanmak, sertifika kurumunun hizmet koşullarını kabul etmek anlamına gelir.
- Başka bir ACME sunucusu için `--acme-directory URL`, onun özel kök sertifikası için `--acme-ca DOSYA` vardır.

## Nasıl çalışır

| Modül | Görevi |
| --- | --- |
| `cli`, `config` | Seçenekleri okur ve doğrular |
| `server` | Parçaları kurar, dinleyicileri ve sertifika işlerini birlikte yürütür |
| `endpoint`, `connection` | Bağlantı kabulü, sayı sınırı, TLS el sıkışması, zaman aşımları, düzgün kapanma |
| `request_path` | URL yolunu çözer; `..`, kodlanmış `/` ve NUL içeren yolları reddeder |
| `site`, `listing` | Dosyayı kök dizinin içinden açar; dizin listesini HTML olarak yazar |
| `conditional`, `range` | `If-None-Match`, `If-Modified-Since`, `If-Range` ve `Range` kuralları |
| `respond`, `send_file`, `body` | Yanıtı kurar, dosyayı parça parça gönderir |
| `compression` | `Accept-Encoding` başlığına göre sıkıştırmayı seçer |
| `redirect` | HTTP ziyaretçilerini HTTPS adresine gönderir |
| `tls`, `certificate`, `acme` | Sertifika dosyaları ve yeniden yükleme; sertifika alma, saklama ve yenileme (`rustls-acme`) |

- **Dizin sınırı:** Dosyalar `cap-std` ile kök dizinin tanıtıcısı üzerinden açılır. Denetim açma işleminin parçasıdır; araya girip bağlantıyı değiştirmek işe yaramaz. Dışarı çıkan bağlantılar 403 alır.
- **ETag:** Değişiklik zamanı (nanosaniye) ve boyuttan üretilir, dosya içeriği okunmaz.
- **Sıkıştırma:** 1 KiB ve üstü metin dosyaları gönderilirken sıkıştırılır, sonuç saklanmaz. Her biçimin ayrı bir `ETag` değeri vardır. `Range` içeren istekler dosyanın sıkıştırılmamış halini alır.
- **Önbellek:** Siz değiştirmedikçe bütün yanıtlar `Cache-Control: no-cache` taşır. Tarayıcı dosyayı saklar ama her kullanımda sunucuya sorar; değişmemişse yalnızca kısa bir 304 alır. Yönlendirmeler de bu kurala uyar, böylece bir dizin sonradan dosyaya dönüşürse tarayıcı eski adrese takılmaz.
- **ACME:** TLS-ALPN-01 doğrulaması aynı port üzerinden yapılır, 80 numaralı port gerekmez. Hesap anahtarı ve sertifika `--acme-cache` dizininde yalnızca sizin okuyabileceğiniz dosyalarda durur. Alma başarısız olursa artan aralıklarla yeniden denenir, sunucu çalışmayı sürdürür.
- **Noktayla başlayan adlar:** `.env` ve `.git/config` gibi yollar 404 alır. En üstteki `.well-known` bunun dışındadır. Hepsini sunmak için `--serve-hidden` kullanabilirsiniz.
- **Özel anahtarlar:** `--cert` veya `--key` dosyası ya da `--acme-cache` dizini sunulan dizinin içindeyse program başlamaz. Sorgu dizgisi loga yazılmaz.
- **Sınır değerler:** Her dinleyici için 100 eşzamanlı bağlantı (`--max-connections`, en çok 65535; dolunca dakikada en çok bir uyarı yazılır ve yeni istemciler bekler), 16 KiB istek başlığı, TLS el sıkışması için 10 saniye, istek başlığı ve boşta bekleme için 15 saniye, okumayan istemci için 30 saniye. Kapanırken süren indirmelere 5 saniye tanınır; takılı kalan disk işlemleri beklenmez. Dizin listesi en çok 10.000 ad gösterir.

## Testler

```console
$ cargo test
```

Testler yalnızca yerel makineyi ve sistemin seçtiği portları kullanır. Gerçek sertifika alma ve yenileme akışı, Let's Encrypt'in yerel test sunucusu [Pebble](https://github.com/letsencrypt/pebble) ile denenir. Pebble kurulu olmayabileceği için bu iki test varsayılan olarak ve CI'da atlanır:

```console
$ go install github.com/letsencrypt/pebble/v2/cmd/pebble@latest
$ PEBBLE=~/go/bin/pebble cargo test -- --ignored
```

## Sınırlar

**Denenmeyenler**

- **macOS'ta denenmedi.** Rust kodu `aarch64-apple-darwin` için tip denetiminden geçti, ancak C bağımlılığı (`aws-lc-sys`) o hedefe derlenmedi ve program Mac'te çalıştırılmadı.
- ACME akışı (alma, saklama, yeniden başlatınca kullanma ve 20 saniye ömürlü sertifikayı çalışırken yenileme) Linux'ta Pebble ile denendi. Let's Encrypt'in deneme ve üretim ortamlarıyla **denenmedi**.

**Bulunmayanlar**

- HTTP/2 yok. Kullanılan kütüphane destekliyor, ancak buradaki sınırlar HTTP/1.1'e göre kurulu: tek bağlantıda çok sayıda dosya açılabileceği için dosya sayısı sınırı, boşta bekleyen bağlantı ve okumayan akış için ayrı zaman aşımları gerekirdi. Bu korumalar olmadan açmak yerine dışarıda bırakıldı.
- HTTP/3, zstd, sanal sunucu, ters vekil ve yapılandırma dosyası yok.
- Birden çok parçalı `Range` isteğine dosyanın tamamı gönderilir. `If-Match` ve `If-Unmodified-Since` dikkate alınmaz.
- Dizin sayfası olarak yalnızca `index.html` aranır.
- ACME için yalnızca TLS-ALPN-01 vardır; joker (`*.`) alan adı alınamaz.
- Yönlendirme, dışarıya farklı bir port açan yönlendiricileri bilemez; adresteki port `--listen` portudur.

**Bilinmesi gerekenler**

- Gizli dosya denetimi istenen yola bakar. Adı noktayla başlamayan bir sembolik bağlantı, kök dizin içindeki gizli bir dosyayı gösteriyorsa o dosya sunulur.
- Mutlak yollu sembolik bağlantılar, hedefi kök dizinin içinde olsa bile reddedilir. Göreli bağlantı kullanabilirsiniz.
- Metin dosyalarının UTF-8 olduğu varsayılır. Adı UTF-8 olmayan dosyalar sunulmaz.
- Boyutu ve değişiklik zamanı aynı kalan bir içerik değişikliğini `ETag` fark etmez.
