# redactly başvuru belgesi

[English](reference.md) | **Türkçe** · [README'ye dön](../README.tr.md)

- [Komutlar](#komutlar)
- [Çıkış kodları](#çıkış-kodları)
- [Yapılandırma başvurusu](#yapılandırma-başvurusu)
- [Algılayıcılar](#algılayıcılar)
- [Yer tutucular](#yer-tutucular)
- [Vekil sunucu istekleri ve yanıtları nasıl işler](#vekil-sunucu-istekleri-ve-yanıtları-nasıl-işler)
- [SDK kurulumu](#sdk-kurulumu)
- [Denetim kaydı ve istatistik](#denetim-kaydı-ve-istatistik)
- [Eşleme dosyaları](#eşleme-dosyaları)
- [Güvenlik notları](#güvenlik-notları)

## Komutlar

| Komut | Ne yapar |
|---|---|
| `redactly proxy [--listen ADRES]` | Yerel vekil sunucuyu Ctrl-C ya da SIGTERM ile durdurulana kadar çalıştırır. `--listen`, `proxy.listen` değerinin yerine geçer. |
| `redactly scan [DOSYA...] [--json] [--show-values]` | Neyin maskeleneceğini raporlar: her değerin satırı, sütunu (karakter olarak), türü ve uzunluğu, ardından türe göre sayılar. Dosya verilmezse ya da `-` verilirse stdin okunur. `--show-values` verilmedikçe değerler gösterilmez. |
| `redactly mask [DOSYA] -m EŞLEME [-o ÇIKTI]` | Bir dosyayı ya da stdin'i maskeler, sonucu stdout'a ya da `ÇIKTI` dosyasına yazar. Eşleme dosyası yoksa oluşturulur, varsa genişletilir; böylece birden çok dosya aynı eşlemeyi paylaşabilir. |
| `redactly unmask [DOSYA] -m EŞLEME [-o ÇIKTI]` | Eşlemenin bildiği yer tutucuların yerine gerçek değerleri koyar. Bilinmeyen, yer tutucuya benzeyen metinlere dokunulmaz. |
| `redactly init [--force]` | Açıklamalı örnek yapılandırmayı `redactly.toml` dosyasına (ya da `--config` ile verilen yola) yazar. |
| `redactly check` | Yapılandırmayı doğrular; açık ve kapalı algılayıcıları, kuralları, rotaları ve denetim kaydının yolunu listeler, uyarıları yazar. |
| `redactly stats [--audit YOL] [--json]` | Denetim kaydını özetler: istek sayısı, maskelenen değer içeren istekler, türe göre toplamlar, ilk ve son zaman damgası. |

Genel seçenekler:

- `-c, --config <YOL>`: yapılandırma dosyası. `REDACTLY_CONFIG` ile de
  verilebilir. Verilmezse, varsa geçerli dizindeki `redactly.toml`, yoksa
  yerleşik varsayılanlar kullanılır. Açıkça verilen bir yol mevcut olmalıdır.
- `--lang en|tr`: mesajların dili. `REDACTLY_LANG` ile de verilebilir.
  Verilmezse yapılandırmadaki `language`, ardından `LC_ALL`, `LC_MESSAGES` ya
  da `LANG` (`tr` ile başlayan bir değer Türkçe demektir), en son İngilizce
  kullanılır.
- `-q, --quiet`: stderr'e özet yazılmaz (`mask`, `unmask`). Sonuçlar ve
  hatalar yine yazılır.
- Her komutta `-h, --help`, ayrıca `-V, --version`.

`mask`, `unmask` ve `scan` UTF-8 girdi ister. `mask` ve `unmask` çıktısı,
`-o` verilmedikçe stdout'a gider; özetler stderr'e yazılır, bu yüzden
`redactly mask in.txt -m map.json > out.txt` beklendiği gibi çalışır.

## Çıkış kodları

| Kod | Anlamı |
|---|---|
| `0` | Başarılı. `scan` için: hiçbir şey bulunmadı. |
| `1` | Yalnızca `scan`: en az bir değer bulundu. |
| `2` | Hata: geçersiz yapılandırma, okunamayan girdi, UTF-8 olmayan girdi, eksik ya da geçersiz eşleme dosyası, gidiş-dönüşü bozacak bir maskeleme, açılamayan bağlantı noktası ya da geçersiz komut satırı argümanları. |

## Yapılandırma başvurusu

Açıklamalı, eksiksiz bir örnek [`redactly.example.toml`](../redactly.example.toml)
dosyasındadır. `redactly init` aynı dosyayı yazar. Her anahtar isteğe
bağlıdır; boş bir dosya varsayılanlar demektir. Yazım hatalarının
yakalanması için bilinmeyen anahtarlar reddedilir ve `redactly check` bütün
sorunları bir arada raporlar.

### En üst düzey

| Anahtar | Varsayılan | Açıklama |
|---|---|---|
| `language` | `LANG`'dan | `"en"` ya da `"tr"`. |

### `[proxy]`

| Anahtar | Varsayılan | Açıklama |
|---|---|---|
| `listen` | `"127.0.0.1:8790"` | Vekil sunucunun adresi ve bağlantı noktası. Geri döngü (loopback) adresi değilse `check` uyarır. |
| `max_body_mb` | `32` | En büyük istek gövdesi ve geri açılan, akış olmayan en büyük yanıt gövdesi, MiB cinsinden (1 ile 1024 arası). Daha büyük istekler 413 alır. |
| `connect_timeout_secs` | `10` | Karşı sunucuya bağlanmak için tanınan süre. |
| `read_timeout_secs` | `300` | Bir yanıtın iki okuması arasındaki en uzun bekleme. Veri gelmeye devam ettikçe bir akış bundan uzun sürebilir. |
| `non_json` | `"reject"` | Ne JSON ne `text/*` olan istek gövdeleri: `"reject"` 415 yanıtı verir ve karşı sunucuya hiçbir şey göndermez; `"forward"` taranmadan gönderir ve denetim kaydına `"unmasked_body": true` yazar. |
| `skip_keys` | aşağıya bakın | Metin değerleri taranmayan JSON anahtarları. |
| `log_requests` | `true` | stderr'e her istek için bir satır: zaman, yöntem, yol (sorgu dizgesi olmadan), durum kodu, türe göre sayılar, süre. |

Varsayılan `skip_keys` listesi: `model`, `role`, `type`, `id`,
`tool_call_id`, `tool_use_id`, `media_type`, `mime_type`, `mimeType`,
`data`, `signature`, `encrypted_content`, `stop_reason` ve `finish_reason`.
`skip_keys` ayarlamak bu listenin yerine geçer. Data URL olan dizgeler
(`data:...;base64,...`) her zaman atlanır.

### `[[route]]`

| Anahtar | Açıklama |
|---|---|
| `prefix` | `/` ile başlayan, `/` ile bitmeyen yol öneki. `"/"` her şeyle eşleşir. `/_redactly` ayrılmıştır. |
| `upstream` | `http://` ya da `https://` temel adresi; isteğe bağlı bir yolla (`https://example.com/openai`). Sorgu dizgesi olmaz. |

Bir isteğin yolu öneke eşitse ya da önekten sonra `/` ile devam ediyorsa
istek o rotaya uyar; en uzun uyan önek kazanır. Önek çıkarılır, yolun
kalanı ve sorgu dizgesi `upstream` adresine eklenir:
`upstream = "https://api.openai.com"` iken `/openai/v1/chat/completions?x=1`
isteği `https://api.openai.com/v1/chat/completions?x=1` adresine gider.

Hiç `[[route]]` yoksa şu üçü kullanılır:

| Önek | Karşı sunucu |
|---|---|
| `/openai` | `https://api.openai.com` |
| `/anthropic` | `https://api.anthropic.com` |
| `/gemini` | `https://generativelanguage.googleapis.com` |

Tek bir rota tanımlarsanız yalnızca sizin rotalarınız kullanılır.

### `[detectors]`

| Anahtar | Varsayılan | Açıklama |
|---|---|---|
| `tckn`, `vkn`, `iban`, `card`, `phone_tr`, `phone_intl`, `email`, `ipv4`, `ipv6`, `secret` | `true` | Bir yerleşik algılayıcıyı açar ya da kapatır. |
| `vkn_require_context` | `true` | Bir VKN'yi yalnızca 40 karakter öncesinde ya da 20 karakter sonrasında `vkn`, `verg` (vergi, VERGİ), `tax` veya `v.k.n` geçiyorsa maskeler. |

### `[allow]`

| Anahtar | Varsayılan | Açıklama |
|---|---|---|
| `values` | `[]` | Hiçbir zaman maskelenmeyecek değerler, ör. kendi destek adresiniz. |
| `patterns` | `[]` | Algılanan her değere uygulanan düzenli ifadeler; eşleşme olursa değer maskelenmez. Değerin tamamını kastediyorsanız sabitleyin (`^...$`). |

### `[[rule]]`

| Anahtar | Varsayılan | Açıklama |
|---|---|---|
| `name` | zorunlu | Raporlarda ve denetim kaydında kullanılan ad: `a-z`, `0-9`, `_`; bir yerleşik algılayıcının adı olamaz. |
| `pattern` | zorunlu | Düzenli ifade ([Rust regex sözdizimi](https://docs.rs/regex/latest/regex/#syntax); ileri/geri bakış ve geri başvuru yok). Boş dizgeyle eşleşmemelidir. |
| `label` | adın büyük harflisi | Yer tutucudaki sözcük: büyük harf, rakam ve `_`, harfle başlar. |
| `enabled` | `true` | Bir kuralı kullanmadan saklamak için `false` yapın. |

```toml
[[rule]]
name = "customer_no"
pattern = 'MUS-[0-9]{6}'
label = "CUSTOMER"     # MUS-123456, <CUSTOMER_1> olur
```

Ters bölülerin kaçışlanması gerekmesin diye desenlerde tek tırnaklı TOML
dizgeleri kullanın.

### `[audit]`

| Anahtar | Varsayılan | Açıklama |
|---|---|---|
| `enabled` | `true` | Denetim kaydını yazar. |
| `path` | `"redactly-audit.jsonl"` | Geçerli dizine görelidir. Üst dizinler oluşturulur. |

## Algılayıcılar

Her algılayıcı önce adayları bulur, sonra doğrular. Bir değer ancak hem
önündeki hem arkasındaki karakter harf, rakam ya da alt çizgi değilse
alınır (Unicode'u tanır; Türkçe harfler de harf sayılır). Ondalık bir
sayının parçası gibi duran yalnızca rakamlı değerler (`3.10000000146`)
atlanır. İki aday çakışırsa uzun olan kazanır; uzunluk eşitse sıra şöyledir:
özel kurallar, secret, email, iban, card, ipv6, phone_tr, phone_intl, tckn,
vkn, ipv4.

| Kimlik | Yer tutucu | Kabul ettiği | Doğrulama |
|---|---|---|---|
| `tckn` | `TCKN` | Bitişik yazılmış 11 rakam | İlk rakam 0 değil; 10. rakam = (7 × 1,3,5,7,9. rakamların toplamı − 2,4,6,8. rakamların toplamı) mod 10; 11. rakam = ilk on rakamın toplamı mod 10. |
| `vkn` | `VKN` | Bitişik yazılmış 10 rakam | Resmî kontrol basamağı; varsayılan olarak yakında bir anahtar sözcük de (bkz. `vkn_require_context`). |
| `iban` | `IBAN` | Ülke kodu, 2 kontrol rakamı, ardından kalanı; tek boşluklarla ya da boşluksuz (`TR33 0006 1005 ...`); büyük ya da küçük harf | 79 ülkeden birinin kayıtlı uzunluğu ve mod 97 = 1. |
| `card` | `CARD` | Bitişik ya da tek boşluk veya tireyle ayrılmış, en az 3 haneli gruplar hâlinde 13 ile 19 rakam | Bilinen bir kuruluş öneki ve o kuruluşun kullandığı bir uzunluk (Visa, Mastercard, American Express, Discover, Diners, JCB, UnionPay, Maestro, Mir, Troy) ve Luhn basamağı. |
| `phone_tr` | `PHONE` | `+90 5xx xxx xx xx`, `0090 ...`, `05xx xxx xx xx`, `(0532) 123 45 67`, `0212 555 01 01`, `532 123 45 67` (gruplu); boşluk, tire ya da parantezle | Cep öneki (50x, 53x, 54x, 55x, 56x), bir alan kodu (212, 216, 312, ...) ya da 800/811/822/850/888 ile başlayan on haneli ulusal numara. |
| `phone_intl` | `PHONE` | `+` ve ardından rakamlar, isteğe bağlı gruplu (`+1 415 555 2671`, `+4915112345678`) | 8 ile 15 rakam, ilk rakam 0 değil. `+90` ile başlayan numaralar `phone_tr` tarafından işlenir. |
| `email` | `EMAIL` | `yerel@alan.uzantı`, ASCII dışı harfler dahil | Yerel kısım en çok 64 karakter, başta, sonda ya da art arda nokta yok; en az iki alan adı etiketi, hiçbir etiket `-` ile başlamaz ya da bitmez; son etiket en az iki harf. Sondaki nokta adrese dahil değildir. |
| `ipv4` | `IP` | Noktalı dörtlü | Her parça 0 ile 255 arası, başta sıfır yok; `1.2.3.4.5` gibi daha uzun noktalı bir dizinin (sürüm numarası) parçası değil. |
| `ipv6` | `IP` | Tam ve kısaltılmış biçimler, IPv4 sonekli olanlar da | IPv6 adresi olarak ayrıştırılabilmeli ve en az üç grubu ya da ilk grubu dört haneli iki grubu olmalı (`fe80::1`). Saatler (`12:30:45`), MAC adresleri ve `a::b` reddedilir. |
| `secret` | `SECRET` | OpenAI (`sk-`, `sk-proj-`), Anthropic (`sk-ant-`), AWS erişim anahtarı kimlikleri (`AKIA`, `ASIA`), GitHub (`ghp_` ve benzerleri, `github_pat_`), GitLab (`glpat-`), Google (`AIza`), Slack (`xox?-`), Stripe gizli ve kısıtlı anahtarları, Hugging Face (`hf_`), JWT'ler, PEM özel anahtar blokları | En az uzunluklarıyla tam biçim; önünde harf, rakam, `_` ya da `-` olmamalı (`task-...` bir `sk-` anahtarı değildir). |

## Yer tutucular

Bir yer tutucu şöyle yazılır: `<`, etiket, `_`, 1'den başlayan bir sayı,
`>`: `<EMAIL_1>`, `<PHONE_2>`, `<CUSTOMER_1>`. Numaralandırma etiket
başınadır; iki telefon algılayıcısı `PHONE` etiketini, iki IP algılayıcısı
`IP` etiketini paylaşır.

- Aynı değer bir istek (vekil sunucu) ya da bir eşleme dosyası (`mask`)
  içinde hep aynı yer tutucuyu alır.
- Maskelemeden önce girdide zaten bulunan yer tutucu biçimli metin
  ayrılır ve numarası atlanır: `see <EMAIL_1> and ali@example.com`,
  `see <EMAIL_1> and <EMAIL_2>` olur ve geri açma girdiyi aynen verir.
- Geri açma yalnızca eşlemenin bildiği tam yer tutucuları değiştirir. Yer
  tutucuya benzeyen diğer metinlere dokunulmaz.

## Vekil sunucu istekleri ve yanıtları nasıl işler

**İstekler.** Gövde tamamen okunur (`max_body_mb` sınırına kadar).

| İstek gövdesi | Ne olur |
|---|---|
| Boş (GET, DELETE, ...) | Olduğu gibi iletilir. |
| JSON (`application/json`, `*+json` ya da içerik türü yok ve `{` veya `[` ile başlıyor) | Ayrıştırılır; `skip_keys` altında olmayan her metin değeri taranır ve maskelenir; yalnızca bir şey maskelendiyse yeniden yazılır, aksi hâlde bayt bayt aynen iletilir. Anahtarlar, sayılar ve anahtar sırası korunur. |
| Geçersiz JSON | 400; karşı sunucuya hiçbir şey gönderilmez. |
| `text/*` (UTF-8) | Düz metin olarak maskelenir. |
| Diğer her şey | 415 ve hiçbir şey gönderilmez (`non_json = "reject"`) ya da taranmadan iletilir (`"forward"`). |

Başlıklar olduğu gibi iletilir; `Authorization`, `x-api-key`,
`x-goog-api-key`, `anthropic-version` ve benzerleri dahil. Üç istisna var:
atlamalı başlıklar (`Connection`, `Transfer-Encoding`, ...) ve `Host`
çıkarılır, `Content-Length` yeniden hesaplanır ve yanıt sıkıştırılmadan
gelsin diye `Accept-Encoding` değeri `identity` yapılır. Karşı sunucudan
gelen yönlendirmeler izlenmez, istemciye iletilir.

**Yanıtlar.** İstekte hiçbir şey maskelenmediyse yanıt dokunulmadan, akış
olarak iletilir. Aksi hâlde:

| Yanıt | Ne olur |
|---|---|
| `text/event-stream` | Olay olay geri açılır, aşağıya bakın. |
| JSON | Tamamen okunur (`max_body_mb` sınırına kadar), her metin değeri geri açılır; yalnızca bir yer tutucu bulunduysa yeniden yazılır. Kaçışlanmış yer tutucular (`<EMAIL_1>`) da bulunur. |
| `text/*` | Tamamen okunur ve metin olarak geri açılır. |
| Sıkıştırılmış (`Content-Encoding` identity dışında) | Değiştirilmeden iletilir; bir uyarı kaydedilir. |
| Diğer her şey | Değiştirilmeden iletilir. |

Karşı sunucu yanıtının durum kodu ve başlıkları korunur (atlamalı başlıklar
ve `Content-Length` dışında).

**Akışlar.** Baytlar bir olay tamamlanana (boş satır) kadar toplanır.
`data:` kısmı JSON olan bir olayda her metin geri açılır. Bir metin bu
isteğin bir yer tutucusunun başıyla bitiyorsa (`<`, `<EM`, `<EMAIL_`), o
kuyruk kesilir ve olay bekletilir. Sonraki olay karar verir:

- aynı JSON yolunda, aynı `index` / `*_index` değerleriyle bir metin
  içeriyorsa: kuyruk o metnin başına taşınır ve iki olay da gönderilir;
- paralel bir akışa aitse (aynı yol, farklı `index`; örneğin başka bir
  seçenek): kuyruk beklemeye devam eder ve sonraki olaylar arkasında sıraya
  girer; böylece olayların sırası hiç değişmez;
- değilse (bir durdurma olayı, `[DONE]`, bir yorum): kuyruk değişmeden
  eski yerine konur.

Değişmesi gerekmeyen olaylar, `event:`, `id:` ve yorum satırları ile CRLF
satır sonları dahil bayt bayt aynen iletilir. Değişen bir olay tek bir
`data:` satırıyla yazılır.

**redactly'nin kendi hataları** JSON'dur:
`{"error": {"type": "redactly_error", "message": "..."}}`.

| Durum | Neden |
|---|---|
| 400 | İstek gövdesi geçerli JSON değil. |
| 404 | Yola uyan rota yok ya da bilinmeyen bir `/_redactly/` yolu. |
| 413 | İstek gövdesi `max_body_mb` değerinden büyük. |
| 415 | Gövde türü taranamıyor ve `non_json = "reject"`. |
| 502 | Karşı sunucuya ulaşılamıyor ya da tamponlanan yanıt `max_body_mb` değerinden büyük. |

## SDK kurulumu

Bunlar resmî Python SDK'larıyla (openai 3.60.0, anthropic 2.14.0,
google-genai 3.6.1), vekil sunucu ve yerel bir sahte karşı sunucuya karşı,
hem normal hem akışlı çağrılar için denendi.

| SDK | Ayar |
|---|---|
| OpenAI | `OpenAI(base_url="http://127.0.0.1:8790/openai/v1")` ya da `OPENAI_BASE_URL=http://127.0.0.1:8790/openai/v1` |
| Anthropic | `Anthropic(base_url="http://127.0.0.1:8790/anthropic")` ya da `ANTHROPIC_BASE_URL=http://127.0.0.1:8790/anthropic` |
| Google Gen AI | `genai.Client(http_options=types.HttpOptions(base_url="http://127.0.0.1:8790/gemini"))` |
| curl / diğerleri | Adresteki `https://api.openai.com` kısmını `http://127.0.0.1:8790/openai` ile değiştirin (diğerleri de aynı şekilde). |

## Denetim kaydı ve istatistik

Denetim kaydı bir JSON Lines dosyasıdır; iletilen her istek için bir kayıt:

```json
{"ts":"2026-11-30T07:37:54Z","route":"/openai","method":"POST","path":"/openai/v1/chat/completions","status":200,"masked":{"email":1,"tckn":1},"duration_ms":1}
```

| Alan | Anlamı |
|---|---|
| `ts` | Karşı sunucunun yanıt verdiği zaman (UTC). |
| `route` | Uyan rotanın öneki. |
| `method`, `path` | HTTP yöntemi ve yol, sorgu dizgesi olmadan (Gemini API anahtarlarını oraya koyar). |
| `status` | Karşı sunucunun durum kodu. |
| `masked` | Algılayıcı kimliği ya da kural adı başına maskelenen geçiş sayısı. |
| `unmasked_body` | Yalnızca JSON olmayan bir gövde taranmadan iletildiyse vardır ve `true`'dur. |
| `duration_ms` | Karşı sunucunun yanıt başlıkları gelene kadar geçen süre. |

Değerler, yer tutucular, başlıklar ve sorgu dizgeleri asla yazılmaz.
redactly'nin reddettiği istekler (400, 413, 415) ve karşı sunucuya
ulaşamayan istekler denetim kaydında yer almaz; `/_redactly/stats`
içinde sayılırlar.

Vekil sunucunun kendi uç noktaları (iletilmez):

| Yol | İçerik |
|---|---|
| `GET /_redactly/stats` | JSON: vekil sunucu başladığından beri `started`, `requests`, `requests_masked`, `masked` (türe göre), `restored`, `rejected`, `upstream_errors`. |
| `GET /_redactly/health` | `{"status":"ok"}` |

`redactly stats` denetim kaydını (varsayılan `audit.path`) okur ve
toplamları yazar; `--json` bunları JSON olarak yazar.

## Eşleme dosyaları

`redactly mask` eşlemeyi JSON olarak yazar:

```json
{
  "version": 1,
  "entries": [
    { "placeholder": "<EMAIL_1>", "value": "ayse@ornek.com.tr", "type": "email" }
  ]
}
```

Dosya gerçek değerleri içerir. Unix'te `0600` izniyle oluşturulur ve
atomik olarak değiştirilir (önce geçici bir dosyaya yazılır, sonra yeniden
adlandırılır). Özgün veri gibi koruyun.

`mask` girdisi, mevcut eşlemenin geri açacağı bir yer tutucuyu zaten
içeriyorsa (örneğin daha önce maskelenmiş bir dosya), `mask` gidiş-dönüşü
bozacak bir çıktı üretmek yerine 2 koduyla durur. Bu durumda yeni bir eşleme
dosyası kullanın.

## Güvenlik notları

- Vekil sunucuyu `127.0.0.1` üzerinde tutun. Kendi kimlik doğrulaması yoktur
  ve içinden geçen istekler API anahtarlarınızı taşır.
- İsteğe özel eşleme yalnızca istek sürdüğü kadar bellekte yaşar. Vekil
  sunucu değerleri hiçbir zaman diske yazmaz; denetim kaydında yalnızca
  sayılar bulunur.
- Kayıtlarda hiçbir zaman istek başlıkları, sorgu dizgeleri, değerler ya da
  yer tutucular yer almaz.
- Karşı sunucu TLS'i, programla gelen Mozilla kök sertifikalarıyla rustls
  kullanır. Sertifika denetimini atlamak için bir seçenek yoktur.
- Giden bağlantılar alışılmış `HTTPS_PROXY` / `HTTP_PROXY` / `NO_PROXY`
  ortam değişkenlerine uyar.
