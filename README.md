<img src="assets/logo/logo.svg" alt="Taş ocakta yanan ateş" width="128">

# hearth-web

[English](README.en.md)

Bir dizini HTTP veya HTTPS üzerinden sunan küçük bir komut satırı programı. Sertifikayı dosyadan okur ya da isterseniz ACME ile kendisi alır.

- Doğru içerik türü, `index.html`, `ETag`, `Last-Modified` ve tek parça byte range
- `..` ile ya da sembolik bağlantıyla dizin dışına çıkmayı engelleme
- Metin dosyaları için Brotli, zstd ve gzip sıkıştırma; önceden sıkıştırılmış kopyaları sunma
- İsteğe bağlı dizin sayfası, tek sayfa uygulaması desteği, uzantısız adresler ve özel `404.html`
- Geliştirirken dosya değişince sayfayı yenileme
- TOML ayar dosyasıyla birden çok site, yönlendirme, yeniden yazma, ek başlıklar, ters vekil ve parola koruması
- TLS üzerinden HTTP/2
- Sertifika dosyasıyla TLS 1.2 ve 1.3; yenilenen dosyayı yeniden başlatmadan yükleme
- HTTP'den HTTPS'e yönlendirme
- İsteğe bağlı ACME; varsayılan adres Let's Encrypt'in deneme (staging) ortamıdır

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

Kurulum dosyaları [son sürümün sayfasında](https://github.com/0furkancolak/hearth-web/releases/latest): Windows için `-setup.exe`, Debian ve Ubuntu için `.deb`. Windows dosyası imzasız olduğu için ilk açılışta uyarı çıkar.

**Paketten:** [Releases](https://github.com/0furkancolak/hearth-web/releases) sayfasından sisteminize uygun paketi indirebilirsiniz. Mac (Apple Silicon ve Intel) ve Windows (x86-64) için `.zip`, Linux (x86-64, glibc 2.35 veya üstü) için `.tar.gz` vardır.

```console
$ tar xzf hearth-web-*-x86_64-unknown-linux-gnu.tar.gz
$ sudo install hearth-web-*-x86_64-unknown-linux-gnu/hearth-web /usr/local/bin/
```

Mac paketi imzalı ve Apple onaylıdır. Windows paketi imzasızdır; elle indirilirse Windows ilk açılışta uyarır.

**Kaynaktan:** Rust 1.88 veya üstü ve bir C derleyicisi gerekir. macOS'ta `xcode-select --install`, Windows'ta Visual Studio Build Tools yeterli olmalıdır.

```console
$ git clone https://github.com/0furkancolak/hearth-web
$ cargo install --locked --path hearth-web
```

`cargo install` programı `~/.cargo/bin` dizinine kurar; bu dizin `PATH` içinde olmalıdır.

## Çalıştırma

```console
$ hearth-web site
serving /home/ben/site on http://127.0.0.1:8080
127.0.0.1 GET / 200
127.0.0.1 GET /a.txt 206
```

Aynı ağdaki telefondan bakmak veya sayfayı hemen açmak için:

```console
$ hearth-web site --lan      # yerel ağa açılır, adresi ve QR kodunu gösterir
$ hearth-web site --open     # varsayılan tarayıcıda açar
```

`--lan` verilmedikçe program yalnızca bu bilgisayardan erişilebilir. `--lan` ile ağdaki herkes siteyi görebilir.

`Ctrl-C` ile durdurabilirsiniz. Bütün seçenekleri `--help` gösterir.

### Sertifika dosyasıyla HTTPS

Yerelde denemek için kendinden imzalı bir sertifika üretebilirsiniz:

```console
$ openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 30 \
    -subj /CN=localhost -addext subjectAltName=DNS:localhost
$ hearth-web site --cert cert.pem --key key.pem
$ curl --cacert cert.pem -r 2-4 https://localhost:8080/a.txt
```

Sertifika dosyalarını yenilediğinizde program yeni sertifikayı birkaç saniye içinde kendisi yükler. Dosyalar bozuksa veya birbirine uymuyorsa hatayı yazar ve eski sertifikayla sürer.

### Geliştirme, dizin sayfası ve önbellek

```console
$ hearth-web site --reload
$ hearth-web indirilenler --list
$ hearth-web dist --clean-urls --precompressed
$ hearth-web uygulama --fallback index.html --cache-control "public, max-age=3600"
```

- `--reload`, HTML sayfalarına küçük bir betik ekler. Sitedeki görünür bir dosya değişince açık sayfalar yenilenir. Yalnızca geliştirme içindir.
- `--list`, `index.html` bulunmayan dizinlerin içeriğini boyut, tarih, sıralama ve arama ile gösterir. Betik kapalıyken de tablo olarak okunur.
- `--clean-urls` ile `/hakkinda` isteği `hakkinda.html` dosyasını bulur. Aynı adda bir dizin varsa dizin önceliklidir.
- `--precompressed`, `app.js` için varsa `app.js.br`, `app.js.zst` veya `app.js.gz` dosyasını gönderir. Asıl dosyadan eski kopyalar kullanılmaz.
- `--fallback`, bulunamayan her yol için verdiğiniz dosyayı 200 ile gönderir. Eksik bir resim veya betik için de bu sayfa gelir.
- Kök dizinde `404.html` varsa bulunamayan sayfalarda o gösterilir.
- `--cache-control` yalnızca bulunan dosyalara uygulanır. Hata, yönlendirme, liste ve `--fallback` yanıtları hep `no-cache` taşır.

### Ayar dosyası

Komut satırı seçenekleri tek site için yeterlidir. Birden çok site ve aşağıdaki kurallar için bir TOML dosyası kullanabilirsiniz:

```toml
listen = "0.0.0.0:443"
redirect_http = "0.0.0.0:80"
max_connections = 200
log = { format = "json", file = "log/access.log" }

[[certificate]]              # ad başına bir tane; ACME için [acme]: domains, cache, email, production
cert = "tls/cert.pem"
key = "tls/key.pem"

[[site]]
hosts = ["example.com", "www.example.com"]   # yoksa diğer bütün adlar bu siteye gelir
root = "site"
clean_urls = true            # list, reload, precompressed, serve_hidden, fallback, cache_control da vardır
redirect = [{ from = "/eski/*", to = "/yeni/*", status = 302 }]   # varsayılan 301
rewrite = [{ from = "/uygulama/*", to = "/index.html" }]
auth = [{ path = "/yonetim", users = "kullanicilar.txt" }]

[[site.header]]
path = "/*"                  # yazılmazsa bütün yollar
name = "Content-Security-Policy"
value = "default-src 'self'"

[[site.header]]
name = "Strict-Transport-Security"           # yalnızca HTTPS yanıtlarına eklenir
value = "max-age=31536000"

[[site.proxy]]
path = "/api"                # bu yol ve altındaki her şey, WebSocket dahil
to = "http://127.0.0.1:3000"
strip_prefix = true          # servis /api/x yerine /x görür
```

```console
$ hearth-web check hearth.toml
hearth.toml is fine
$ hearth-web --config hearth.toml
$ kill -HUP $(pgrep hearth-web)
```

- Dosyadaki göreli yollar dosyanın bulunduğu dizine göredir. Bilinmeyen anahtarlar hata sayılır. `--config` başka seçeneklerle birlikte kullanılmaz.
- `check` ayarı, dizinleri, sertifikaları ve parola dosyalarını denetler; dinlemeye başlamaz, dosya oluşturmaz.
- `SIGHUP` gelince siteler yeniden okunur. Yeni ayar hatalıysa eskisiyle sürer. Adres, sertifika listesi, bağlantı sınırı ve log ayarı için yeniden başlatmak gerekir.
- Windows'ta `SIGHUP` yoktur. Orada ayar dosyası her kaydedildiğinde birkaç saniye içinde kendiliğinden yeniden okunur. Yalnızca parola dosyası değiştiyse ayar dosyasını yeniden kaydedebilirsiniz.
- Kuralların sırası: parola, yönlendirme, ters vekil, yeniden yazma, dosya. Her türden ilk uyan kural geçerlidir; parolada en uzun yol seçilir.

### Parola koruması

```console
$ hearth-web hash-password ayse >> kullanicilar.txt
Password:
```

Dosyada yalnızca Argon2 özeti durur ve dosya sunulan dizinlerin dışında olmalıdır. TLS yoksa program uyarır, çünkü parola ağda okunabilir. Windows PowerShell 5.1'de `>>` dosyayı UTF-16 olarak yazar ve program onu okuyamaz; orada Komut İstemi'ni veya PowerShell 7'yi kullanabilirsiniz. Tek bir dosya yerine dizin korumanız önerilir: `/not.txt` kuralı `/not.txt.gz` kopyasını kapsamaz.

### Erişim günlüğü ve kabuk tamamlama

```console
$ hearth-web site --log-format json --access-log /var/log/hearth.log
$ hearth-web completions zsh > ~/.zfunc/_hearth-web
```

zsh'ın dosyayı bulması için `~/.zshrc` içinde `compinit` çağrısından önce `fpath=(~/.zfunc $fpath)` satırı bulunmalıdır; macOS bunu kendiliğinden eklemez. `~/.zfunc` dizini yoksa önce `mkdir ~/.zfunc` ile oluşturabilirsiniz.

JSON satırında zaman, adres, alan adı, yöntem, yol, protokol, durum, gönderilen bayt ve süre bulunur. Dosya döndürüldükten sonra `SIGHUP` gönderirseniz yeni dosyaya geçilir. Windows'ta dosyanın taşındığı birkaç saniye içinde kendiliğinden fark edilir.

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
| `cli`, `settings`, `config` | Seçenekleri ve ayar dosyasını okur, doğrular |
| `command` | `check`, `hash-password` ve `completions` |
| `server` | Parçaları kurar, dinleyicileri ve sertifika işlerini birlikte yürütür |
| `router`, `virtual_host`, `rules` | Siteyi alan adına göre seçer; yönlendirme, yeniden yazma ve başlık kuralları |
| `proxy` | İsteği başka bir servise iletir, WebSocket tünelini taşır |
| `auth` | Parola dosyası ve korunan yollar |
| `reload`, `hangup`, `file_watch` | Çalışırken yeni ayarı uygular; `SIGHUP` sinyalini, Windows'ta dosyaları izler |
| `platform` | Sistemler arasında farklı olanlar: durma sinyalleri, dosya kimliği, özel dosyalar, tarayıcı |
| `live_reload` | Dosya değişikliklerini açık sayfalara bildirir |
| `access_log` | Metin veya JSON erişim günlüğü |
| `welcome`, `browser` | Ağ adresi ve QR kodu; tarayıcıyı açma |
| `activity` | Boşta kalan bağlantıyı ve okunmayan HTTP/2 akışını fark eder |
| `endpoint`, `connection` | Bağlantı kabulü, sayı sınırı, TLS el sıkışması, zaman aşımları, düzgün kapanma |
| `request_path` | URL yolunu çözer; `..`, kodlanmış `/` ve NUL içeren yolları reddeder |
| `site`, `listing` | Dosyayı kök dizinin içinden açar; dizin listesini HTML olarak yazar |
| `conditional`, `range` | `If-Match`, `If-None-Match`, `If-Modified-Since`, `If-Unmodified-Since`, `If-Range` ve `Range` kuralları |
| `respond`, `send_file`, `body` | Yanıtı kurar, dosyayı parça parça gönderir |
| `compression` | `Accept-Encoding` başlığına göre sıkıştırmayı seçer |
| `redirect` | HTTP ziyaretçilerini HTTPS adresine gönderir |
| `tls`, `certificate`, `acme` | Sertifika dosyaları ve yeniden yükleme; sertifika alma, saklama ve yenileme (`rustls-acme`) |

- **Dizin sınırı:** Dosyalar `cap-std` ile kök dizinin tanıtıcısı üzerinden açılır. Denetim açma işleminin parçasıdır; araya girip bağlantıyı değiştirmek işe yaramaz. Dışarı çıkan bağlantılar 403 alır.
- **ETag:** Değişiklik zamanı (nanosaniye) ve boyuttan üretilir, dosya içeriği okunmaz.
- **Sıkıştırma:** Eşit tercihte sıra Brotli, zstd, gzip biçimindedir. 1 KiB ve üstü metin dosyaları gönderilirken sıkıştırılır, sonuç saklanmaz. Her biçimin ayrı bir `ETag` değeri vardır. `Range` içeren istekler dosyanın sıkıştırılmamış halini alır.
- **HTTP/2:** TLS ile bağlanan istemciye önerilir; şifresiz bağlantıda yalnızca HTTP/1.1 vardır. Bir bağlantı aynı anda en çok 32 akış açabilir. Süren yanıtların toplamı `--max-connections` sayısını geçemez, böylece açık dosya sayısı da sınırlı kalır. Boşta kalan bağlantı ve okunmayan akış, HTTP/1.1'deki süreler dolunca kapatılır.
- **Ters vekil:** Yol çözülüp denetlenir ve yeniden kodlanarak iletilir; `..` içeren istek servise ulaşmaz. `Host` korunur. `X-Forwarded-For`, `-Host` ve `-Proto` başlıklarını sunucu yazar, ziyaretçinin gönderdikleri atılır. Servise bağlanamama 502, 60 saniye içinde yanıt gelmemesi 504 olur. Her istek yeni bir bağlantı açar.
- **Parola:** İstenen yol, yeniden yazılan yol ve dosyanın gerçek yeri ayrı ayrı denetlenir. Korunan dizine giden sembolik bağlantı veya büyük/küçük harf farkı parolayı atlatmaz. Aynı anda en çok iki özet hesaplanır. Bu sunucunun parolası arkadaki servise iletilmez.
- **Önbellek:** Siz değiştirmedikçe bütün yanıtlar `Cache-Control: no-cache` taşır. Tarayıcı dosyayı saklar ama her kullanımda sunucuya sorar; değişmemişse yalnızca kısa bir 304 alır. Yönlendirmeler de bu kurala uyar, böylece bir dizin sonradan dosyaya dönüşürse tarayıcı eski adrese takılmaz.
- **ACME:** TLS-ALPN-01 doğrulaması aynı port üzerinden yapılır, 80 numaralı port gerekmez. Hesap anahtarı ve sertifika `--acme-cache` dizininde yalnızca sizin okuyabileceğiniz dosyalarda durur. Alma başarısız olursa artan aralıklarla yeniden denenir, sunucu çalışmayı sürdürür.
- **Noktayla başlayan adlar:** `.env` ve `.git/config` gibi yollar 404 alır. En üstteki `.well-known` bunun dışındadır. Hepsini sunmak için `--serve-hidden` kullanabilirsiniz.
- **Windows'ta adlar:** Bir dosyaya başka bir yazımla ulaştıran adlar 404 alır: `\`, `:` ve `*` gibi karakterler (`a.txt::$DATA`), sondaki nokta veya boşluk, `NUL` gibi aygıt adları ve `GIT~1` biçimindeki kısa adlar. Gerçekten böyle adlandırılmış bir dosya da sunulmaz.
- **Özel dosyalar:** Sertifika, anahtar, parola veya erişim günlüğü dosyası ya da `--acme-cache` dizini sunulan dizinin içindeyse program başlamaz. Ayar dosyası oradaysa uyarır. Sorgu dizgisi loga yazılmaz. Programın oluşturduğu günlük dosyası ve `--acme-cache` dizini yalnızca sizin hesabınıza açıktır; Windows'ta bunun için erişim listesi yazılır.
- **Sınır değerler:** Her dinleyici için 100 eşzamanlı bağlantı (`--max-connections`, en çok 65535; dolunca dakikada en çok bir uyarı yazılır ve yeni istemciler bekler), 16 KiB istek başlığı, TLS el sıkışması için 10 saniye, istek başlığı ve boşta bekleme için 15 saniye, okumayan istemci için 30 saniye. Kapanırken süren indirmelere 5 saniye tanınır; takılı kalan disk işlemleri beklenmez. Dizin listesi en çok 10.000 ad gösterir. Program açık dosya sınırını (macOS'ta 256 ile başlar) sistemin izin verdiği ölçüde 10.240'a yükseltir; yaklaşık 3.000'den çok bağlantı için başlatmadan önce `ulimit -n` ile artırabilirsiniz.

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

- macOS 27.3 (Apple M4) üzerinde kaynaktan derlenip yalnızca `127.0.0.1` ve `::1` adreslerinde denendi: dosya sunma, sıkıştırma, HTTPS ve HTTP/2, yönlendirme, ters vekil, WebSocket, parola, `SIGHUP`, terminal kapanınca durma ve büyük/küçük harf ayırmayan APFS davranışı.
- Mac'te **denenmeyenler:** `--lan`, `0.0.0.0` ve `[::]` adresleri, 1024'ten küçük portlar, Releases sayfasındaki paket ve `cargo install`. `--open` yalnızca yerine konan sahte bir `open` komutuyla denendi, gerçek tarayıcı açılmadı.
- Windows'ta testler GitHub'ın Windows Server 2022 makinesinde koşar, program orada elle **kullanılmadı**. `Ctrl-Break` ile durma sınanır; `Ctrl-C`, pencerenin kapanması, `--open` ile gerçek tarayıcı ve gizli parola girişi denenmedi.
- Mac paketinin Intel bölümü Rosetta ile denendi, gerçek bir Intel Mac'te denenmedi.
- ACME akışı (alma, saklama, yeniden başlatınca kullanma ve kısa ömürlü sertifikayı çalışırken yenileme) Linux'ta Pebble ile, Mac'te ise yerel ve basit bir sahte ACME sunucusuyla denendi; Pebble testleri Mac'te çalıştırılmadı. Let's Encrypt'in deneme ve üretim ortamlarıyla **denenmedi**.

**Bulunmayanlar**

- HTTP/3 ve şifresiz HTTP/2 (h2c) yok.
- Ters vekil yalnızca `http://` servislere bağlanır. Yük dengeleme, sağlık denetimi, bağlantı havuzu ve yanıt önbelleği yok. HTTP/2 üzerinden WebSocket yok; tarayıcılar bunun için ayrıca HTTP/1.1 bağlantısı açar.
- Ayar dosyası `--open` ve `--lan` ile birlikte kullanılamaz.
- Yeni bir sertifika eklemek yeniden başlatma ister; var olan dosyaların yenilenmesi istemez.
- Birden çok parçalı `Range` isteğine dosyanın tamamı gönderilir.
- Dizin sayfası olarak yalnızca `index.html` aranır.
- ACME için yalnızca TLS-ALPN-01 vardır; joker (`*.`) alan adı alınamaz.
- Yönlendirme, dışarıya farklı bir port açan yönlendiricileri bilemez; adresteki port `--listen` portudur.

**Bilinmesi gerekenler**

- Windows'ta Görev Yöneticisi veya `taskkill /F` programı hemen sonlandırır, süren indirmeler beklenmez. Pencere kapanınca Windows yaklaşık 5 saniye tanır.
- `check`, `completions`, `hash-password` ve `help` alt komut adlarıdır. Bu adda bir dizini `./check` biçiminde sunabilirsiniz.
- Dizin sayfasının görünümü, sıralaması ve araması sayfanın içindeki stil ve betiktedir. `default-src 'self'` gibi sıkı bir CSP başlığı bunları kapatır; tablo ve bağlantılar kalır.
- `--reload` sembolik bağlantıyla eklenen dizinlerin içini izlemez, en çok 50.000 ada bakar ve vekil arkasındaki sayfalara betik eklemez. Açık her sayfa bir bağlantı tutar.
- Açık bir WebSocket için boşta kalma süresi yoktur; bağlantı sınırından bir yer tutar.
- `404.html` korunan bir dizindeyse bulunamayan sayfalar da parola ister.
- Yanlış parola denemeleri yavaşlatılır ama adres engellenmez.
- Komut satırıyla ve log dosyası olmadan başlatılan program macOS ve Linux'ta `SIGHUP` gelince durur.
- Gizli dosya denetimi istenen yola bakar. Adı noktayla başlamayan bir sembolik bağlantı, kök dizin içindeki gizli bir dosyayı gösteriyorsa o dosya sunulur.
- Yönlendirme, yeniden yazma, başlık ve vekil kuralları büyük/küçük harfe duyarlıdır. macOS ve Windows diskleri ise harf farkına bakmadığı için `/Docs/a.txt` isteği dosyayı bulur ama `/docs/*` için yazılmış başlığı almaz. Parola ve gizli dosya kuralları bundan etkilenmez.
- Mutlak yollu sembolik bağlantılar, hedefi kök dizinin içinde olsa bile reddedilir. Göreli bağlantı kullanabilirsiniz.
- Metin dosyalarının UTF-8 olduğu varsayılır. Adı UTF-8 olmayan dosyalar sunulmaz.
- Boyutu ve değişiklik zamanı aynı kalan bir içerik değişikliğini `ETag` fark etmez.

## Lisans

[Apache-2.0](LICENSE). Kullanılan kütüphanelerin lisansları [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt) dosyasındadır. Güvenlik sorunlarını [SECURITY.md](SECURITY.md) dosyasında anlatıldığı gibi bildirebilirsiniz. Değişiklikler [CHANGELOG.md](CHANGELOG.md) dosyasındadır.
