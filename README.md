# hearth-web

Bir dizini HTTP veya HTTPS üzerinden sunan küçük bir komut satırı programı. Sertifikayı dosyadan okur ya da isterseniz ACME ile kendisi alır.

- Doğru içerik türü, `index.html`, `ETag`, `Last-Modified` ve tek parça byte range
- `..` ile ya da sembolik bağlantıyla dizin dışına çıkmayı engelleme
- Sertifika dosyasıyla TLS 1.2 ve 1.3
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
| `server`, `connection` | Bağlantı kabulü, sayı sınırı, TLS el sıkışması, zaman aşımları, düzgün kapanma |
| `request_path` | URL yolunu çözer; `..`, kodlanmış `/` ve NUL içeren yolları reddeder |
| `site` | Dosyayı kök dizinin içinden açar |
| `conditional`, `range` | `If-None-Match`, `If-Modified-Since`, `If-Range` ve `Range` kuralları |
| `respond` | Yanıtı kurar, dosyayı parça parça gönderir |
| `tls`, `acme` | Sertifika dosyaları; sertifika alma, saklama ve yenileme (`rustls-acme`) |

- **Dizin sınırı:** Dosyalar `cap-std` ile kök dizinin tanıtıcısı üzerinden açılır. Denetim açma işleminin parçasıdır; araya girip bağlantıyı değiştirmek işe yaramaz. Dışarı çıkan bağlantılar 403 alır.
- **ETag:** Değişiklik zamanı (nanosaniye) ve boyuttan üretilir, dosya içeriği okunmaz.
- **Önbellek:** Bütün yanıtlar `Cache-Control: no-cache` taşır. Tarayıcı dosyayı saklar ama her kullanımda sunucuya sorar; değişmemişse yalnızca kısa bir 304 alır. Yönlendirmeler de bu kurala uyar, böylece bir dizin sonradan dosyaya dönüşürse tarayıcı eski adrese takılmaz.
- **ACME:** TLS-ALPN-01 doğrulaması aynı port üzerinden yapılır, 80 numaralı port gerekmez. Hesap anahtarı ve sertifika `--acme-cache` dizininde yalnızca sizin okuyabileceğiniz dosyalarda durur. Alma başarısız olursa artan aralıklarla yeniden denenir, sunucu çalışmayı sürdürür.
- **Noktayla başlayan adlar:** `.env` ve `.git/config` gibi yollar 404 alır. En üstteki `.well-known` bunun dışındadır. Hepsini sunmak için `--serve-hidden` kullanabilirsiniz.
- **Özel anahtarlar:** `--cert` veya `--key` dosyası ya da `--acme-cache` dizini sunulan dizinin içindeyse program başlamaz. Sorgu dizgisi loga yazılmaz.
- **Sınır değerler:** 100 eşzamanlı bağlantı (`--max-connections`, en çok 65535; dolunca dakikada en çok bir uyarı yazılır ve yeni istemciler bekler), 16 KiB istek başlığı, TLS el sıkışması için 10 saniye, istek başlığı ve boşta bekleme için 15 saniye, okumayan istemci için 30 saniye. Kapanırken süren indirmelere 5 saniye tanınır; takılı kalan disk işlemleri beklenmez.

## Testler

```console
$ cargo test
```

Testler yalnızca yerel makineyi ve sistemin seçtiği portları kullanır. Gerçek sertifika alma akışı, Let's Encrypt'in yerel test sunucusu [Pebble](https://github.com/letsencrypt/pebble) ile denenir. Pebble kurulu olmayabileceği için bu test varsayılan olarak ve CI'da atlanır:

```console
$ go install github.com/letsencrypt/pebble/v2/cmd/pebble@latest
$ PEBBLE=~/go/bin/pebble cargo test -- --ignored
```

## Sınırlar

**Denenmeyenler**

- **macOS'ta denenmedi.** Rust kodu `aarch64-apple-darwin` için tip denetiminden geçti, ancak C bağımlılığı (`aws-lc-sys`) o hedefe derlenmedi ve program Mac'te çalıştırılmadı.
- ACME akışı (alma, saklama, yeniden başlatınca kullanma) Linux'ta Pebble ile denendi. Let's Encrypt'in deneme ve üretim ortamlarıyla **denenmedi**. Süresi yaklaşan sertifikanın yenilenmesi de denenmedi.

**Bulunmayanlar**

- HTTP/2, HTTP/3, sıkıştırma, dizin listeleme, HTTP'den HTTPS'e yönlendirme, sanal sunucu, ters vekil ve yapılandırma dosyası yok.
- Birden çok parçalı `Range` isteğine dosyanın tamamı gönderilir. `If-Match` ve `If-Unmodified-Since` dikkate alınmaz.
- Dizin sayfası olarak yalnızca `index.html` aranır.
- ACME için yalnızca TLS-ALPN-01 vardır; joker (`*.`) alan adı alınamaz.
- `--cert` dosyası yenilenirse programı yeniden başlatmanız gerekir.

**Bilinmesi gerekenler**

- Gizli dosya denetimi istenen yola bakar. Adı noktayla başlamayan bir sembolik bağlantı, kök dizin içindeki gizli bir dosyayı gösteriyorsa o dosya sunulur.
- Mutlak yollu sembolik bağlantılar, hedefi kök dizinin içinde olsa bile reddedilir. Göreli bağlantı kullanabilirsiniz.
- Metin dosyalarının UTF-8 olduğu varsayılır. Adı UTF-8 olmayan dosyalar sunulmaz.
- Boyutu ve değişiklik zamanı aynı kalan bir içerik değişikliğini `ETag` fark etmez.
