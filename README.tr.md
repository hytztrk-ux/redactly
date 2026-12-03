<p align="center">
  <img src="assets/banner.svg" alt="redactly: kişisel veriler makinenizde kalır, yapay zekâ API'leri yer tutucuları görür" width="820">
</p>

<p align="center">
  Kişisel verileri, istek bulut yapay zekâ API'sine ulaşmadan maskeleyen ve gerçek değerleri yanıtta geri yerine koyan yerel bir vekil sunucu (proxy).
</p>

<p align="center">
  <a href="https://github.com/hytztrk-ux/redactly/actions/workflows/ci.yml"><img src="https://github.com/hytztrk-ux/redactly/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/lisans-MIT-blue.svg" alt="Lisans: MIT"></a>
  <img src="https://img.shields.io/badge/rust-1.88%2B-orange.svg" alt="Rust 1.88+">
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey.svg" alt="Platformlar: Linux, macOS, Windows">
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Türkçe</b> · <a href="README.zh-CN.md">简体中文</a>
</p>

---

OpenAI, Anthropic ya da Gemini SDK'nızı sağlayıcı yerine
`http://127.0.0.1:8790` adresine yönlendirirsiniz. redactly istekteki T.C.
kimlik numaralarını, IBAN'ları, telefon numaralarını, e-posta adreslerini,
kart numaralarını, vergi numaralarını, IP adreslerini ve API anahtarlarını
bulur, her birini `<EMAIL_1>` gibi bir yer tutucuyla değiştirir, isteği
iletir ve yanıttaki yer tutucuların yerine gerçek değerleri yeniden koyar;
akış (streaming) yanıtlarında da. Sağlayıcı değerleri hiç görmez,
uygulamanız da yer tutucuları hiç görmez. Müşteri metinlerini bu API'lere
gönderen ve müşteri verisini onlarla birlikte göndermemesi gereken
geliştiriciler ve şirketler için yazıldı. Türkiye'ye özgü biçimler (T.C.
kimlik no, VKN, TR IBAN, Türkiye telefon numaraları, Troy kartları)
uluslararası biçimlerle birlikte birinci sınıf destekleniyor.

Algılama, doğrulamalı desen eşleştirmeye dayanır: bir sayı ancak iki kontrol
basamağı da tutuyorsa T.C. kimlik no sayılır, bir IBAN ancak uzunluğu ülkeye
uyuyor ve mod-97 kontrolü geçiyorsa, bir kart ancak kuruluş öneki ve Luhn
basamağı doğruysa. İsim ve adres bulmaz; bkz. [Sınırlamalar](#sınırlamalar).

<p align="center">
  <img src="assets/proxy.svg" alt="redactly proxy üzerinden bir istek: istemci gerçek değerleri geri alır, karşı sunucu yer tutucuları görür" width="820">
</p>

<p align="center"><sub>Vekil sunucu üzerinden bir istek. Buradaki karşı sunucu, isteği yankılayan ve
ne aldığını kaydeden yerel bir sahte sunucu (mock); çıktı release derlemesinin gerçek çıktısıdır.</sub></p>

Aynı algılama vekil sunucu olmadan dosyalarda da çalışır. `redactly scan`
neyin maskeleneceğini raporlar ve bir şey bulursa 1 koduyla çıkar; böylece
bir CI işini ya da pre-commit kancasını koruyabilir:

<p align="center">
  <img src="assets/scan.svg" alt="redactly scan çıktısı: bir destek kaydında bulunan her değerin satırı, sütunu, türü ve uzunluğu" width="560">
</p>

`redactly mask` ve `redactly unmask` bir eşleme dosyasıyla gidiş-dönüşü
yapar; bir sohbet penceresine yapıştıracağınız ya da bir toplu işe
vereceğiniz metinler için:

<p align="center">
  <img src="assets/mask.svg" alt="redactly mask yer tutucuları yazar, redactly unmask özgün baytları aynen geri getirir" width="720">
</p>

## Hızlı başlangıç

Bugün kurmanın yolu kaynaktan derlemek (Rust 1.88 veya daha yenisi).
Linux, macOS ve Windows için hazır derlemeler [Releases sayfasında](https://github.com/hytztrk-ux/redactly/releases).

```sh
cargo install --git https://github.com/hytztrk-ux/redactly --locked

redactly init      # açıklamalı bir redactly.toml yazar (isteğe bağlı; varsayılanlar çalışır)
redactly check     # dosyayı doğrular ve neyin açık olduğunu gösterir
redactly proxy     # http://127.0.0.1:8790 adresinde dinler
```

Ardından kodunuzda yalnızca temel adresi (base URL) değiştirin. API
anahtarları olduğu gibi iletilir; bu yüzden durdukları yerde kalırlar (ortam
değişkenleri ya da gizli bilgi deponuz):

```python
from openai import OpenAI
client = OpenAI(base_url="http://127.0.0.1:8790/openai/v1")

import anthropic
client = anthropic.Anthropic(base_url="http://127.0.0.1:8790/anthropic")

from google import genai
from google.genai import types
client = genai.Client(http_options=types.HttpOptions(base_url="http://127.0.0.1:8790/gemini"))
```

OpenAI ve Anthropic SDK'ları `OPENAI_BASE_URL` ve `ANTHROPIC_BASE_URL`
değişkenlerini de okur; mevcut programlar kod değişikliği olmadan vekil
sunucuya yönlendirilebilir. OpenAI uyumlu başka her sunucu kendi
`[[route]]` tanımıyla çalışır:

```toml
[[route]]
prefix = "/local"
upstream = "http://127.0.0.1:11434"
```

## Neler yapar

- **Doğrulamalı algılayıcılar:** T.C. kimlik no (iki kontrol basamağı), VKN
  (kontrol basamağı ve varsayılan olarak yakında "vergi"/"VKN"/"tax"), 79
  ülke için IBAN (kayıtlı uzunluk ve mod 97), ödeme kartları (kuruluş öneki
  ve Luhn, Troy dahil), Türkiye cep ve sabit hat numaraları (operatör ve alan
  kodu önekleri), `+` ile yazılmış uluslararası numaralar, e-posta
  (`ayşe@örnek.com.tr` gibi ASCII dışı harfler dahil), IPv4, IPv6 ve bilinen
  biçimlerdeki API anahtarları ve belirteçler (OpenAI, Anthropic, AWS,
  GitHub, GitLab, Google, Slack, Stripe, Hugging Face, JWT, PEM özel
  anahtarlar). Sözcük sınırları Unicode'u tanır: `ş10000000146` bir kimlik
  numarası değildir, ama `(10000000146)` ve `TC:10000000146.` öyledir.
- **Kendi kurallarınız ve izin listesi** yapılandırmada: kendi yer tutucu
  etiketi olan düzenli ifadeler ve hiç maskelenmeyecek değerler ya da
  desenler. Her yerleşik algılayıcı kapatılabilir.
- **Kararlı yer tutucular:** aynı değer bir istek içinde hep aynı yer
  tutucuyu alır; model iki geçişin aynı kişi olduğunu yine anlayabilir.
  İstekte zaten bulunan yer tutucu biçimli metin (kullanıcının yazdığı
  `<EMAIL_1>`) asla yeniden kullanılmaz; geri açma işlemi onu birinin
  adresine çeviremez.
- **Akış:** sunucu gönderimli olay (SSE) akışları olay olay geri açılır. İki
  olaya bölünmüş bir yer tutucu (`"<EMA"` ardından `"IL_1> ..."`)
  tamamlanana kadar bekletilir; değişmesi gerekmeyen olaylar bayt bayt
  aynen geçer.
- **JSON, JSON olarak kalır:** yalnızca metin değerleri değişir; anahtarlar,
  sayılar (basamağı basamağına) ve anahtar sırası korunur. `<` işaretini
  `\u003c` olarak kaçışlayan yanıtlar da geri açılır. Maskelenecek bir şey
  içermeyen istekler bayt bayt değişmeden iletilir.
- **Şüphede kapalı kalır:** JSON ya da metin olmayan istek gövdeleri (dosya
  yüklemeleri, ses) varsayılan olarak taranmadan gönderilmek yerine 415 ile
  reddedilir. Geçersiz JSON 400 ile reddedilir. İki durumda da karşı
  sunucuya hiçbir şey gitmez.
- **Denetim kaydı ve istatistik:** her istek için rota, durum kodu ve her
  türden kaç değerin maskelendiğini içeren bir JSON satırı; değerler, yer
  tutucular, başlıklar ve sorgu dizgeleri asla yazılmaz.
  `GET /_redactly/stats` başlangıçtan beri sayaçları gösterir;
  `redactly stats` kaydı özetler.
- **Kimlik doğrulama başlıkları dokunulmadan iletilir** ve hiçbir zaman
  kaydedilmez.
- **Dosyalar ve stdin:** `scan` (metin ya da JSON rapor), `mask` ve `unmask`;
  eşleme dosyasını birden çok dosya paylaşabilir. Gidiş-dönüş satır sonları
  ve yer tutucuya benzeyen metinler dahil bayt bayt aynıdır.
- İngilizce ve Türkçe çıktı (`--lang`, yapılandırmada `language` ya da
  `LANG`).

## Nasıl çalışır

```mermaid
flowchart LR
    app[Uygulamanız / SDK] -->|gerçek değerli istek| mask[redactly: algıla + maskele<br/>isteğe özel eşleme]
    mask -->|yalnızca yer tutucular| api[Yapay zekâ API'si<br/>OpenAI / Anthropic / Gemini]
    api -->|yer tutuculu yanıt<br/>JSON ya da SSE akışı| restore[redactly: geri aç]
    restore -->|gerçek değerler| app
    mask --> audit[(denetim kaydı<br/>türler ve sayılar)]
```

Her istek kendi eşlemesini alır; eşleme yalnızca o istek sürdüğü kadar
bellekte tutulur, sonra atılır. Yanıttaki bir yer tutucu ancak aynı istek
için üretilmişse değiştirilir; böylece bir model yer tutucu uydursa bile bir
istemci başka bir istemcinin değerlerini asla alamaz. Vekil sunucu eşlemeyi
diske yazmaz.

redactly, yer tutucuları geri açabilmek için karşı sunucudan sıkıştırılmamış
yanıt ister (`accept-encoding: identity`).

## Diğer seçeneklerle karşılaştırma

| | redactly | Veriyi olduğu gibi göndermek | Her uygulamanın içinde maskeleme kodu | Barındırılan gizlilik ağ geçidi |
|---|---|---|---|---|
| Değerler nerede çıkarılır | Makinenizde, istek çıkmadan önce | Hiç | Kendi sürecinizde | Ağ geçidi sağlayıcısının sunucularında |
| Uygulamalarda değişiklik | Yalnızca temel adres | Yok | Her uygulamada kod | Temel adres ve bir hesap |
| Değerler yanıta geri konur mu | Evet, akışlar dahil | Gerekmez | Yalnızca siz yazarsanız | Duruma göre |
| İsimler, adresler, serbest metin | Algılanmaz | Gerekmez | Ne yazdığınıza bağlı | Çoğu zaman makine öğrenmesi modelleriyle algılanır |
| Türkiye biçimleri (TCKN, VKN, TR telefon) | Yerleşik, kontrol basamağı doğrulamalı | Gerekmez | Siz yazarsınız | Duruma göre |

İsim ve adreslerin de çıkarılması gerekiyorsa redactly'ye ek olarak (ya da
onun yerine) model tabanlı bir algılayıcıya ihtiyacınız var. redactly,
desenlerin güvenilir biçimde bulabildiği yapısal kimlikler içindir ve
bunları bulmak için hiçbir şeyi üçüncü bir tarafa göndermez.

## Ölçülen değerler

Bu derlemede, derlendiği makinede ölçüldü (Linux x86_64, başka derlemelerle
paylaşılan 2 çekirdek). Bunlar ölçümdür, garanti değildir.

| | |
|---|---|
| Release derlemesi (`target/release/redactly`, strip edilmiş) | 4,0 MiB (4 165 064 bayt) |
| Vekil sunucunun bellekte kalan kısmı (`VmRSS`), başlangıçtan sonra boşta | 6,6 MiB (6 724 kB) |
| 4 100 istekten sonra bellek (tepe değer) | 7,2 MiB (7 340 kB), 3 iş parçacığı |
| JSON isteği başına eklenen gecikme (medyan) | 0,13 ms (vekil sunucu üzerinden 0,26 ms, doğrudan 0,13 ms) |
| 35 063 değer içeren 10 MiB metin dosyasında `redactly mask` | 0,14 sn, tepe RSS 28 MiB |
| Aynı dosyada `redactly scan` | 0,12 sn, tepe RSS 24 MiB |

Gecikme değeri, aynı makinedeki bir Python istemcisinden bir Python sahte
sunucusuna art arda gönderilen 1 000 kalıcı bağlantılı istekten geliyor; her
istek 689 bayttı ve 20 değer (5'i farklı) maskelenip geri açıldı. Bellek
ölçümü, aynı testin akışlı yanıtlarla da tekrarlanmasıyla yapıldı. Dosya
süreleri üç çalıştırmanın en iyisidir; sonucun geri açılması bayt bayt aynı
dosyayı verdi.

## Belgeler

Başvuru belgesinin tamamı [docs/reference.tr.md](docs/reference.tr.md)
dosyasında: her komut ve seçenek, çıkış kodları, her yapılandırma anahtarı,
her algılayıcı ve neyi kabul ettiği, istek ve yanıtların nasıl işlendiği,
denetim kaydı ve eşleme dosyası biçimleri, SDK kurulumu. Açıklamalı bir
örnek yapılandırma [`redactly.example.toml`](redactly.example.toml)
dosyasında; `redactly init` aynı dosyayı yazar.

## Sınırlamalar

redactly makinenizden çıkan veriyi azaltır. Bir uyum garantisi (KVKK, GDPR
ya da başka) değildir ve müşteri verisini üçüncü bir tarafa göndermeyi tek
başına hukuka uygun hâle getirmez.

- **Yalnızca desen tabanlı.** İsimler, posta adresleri, doğum tarihleri,
  sağlık bilgileri ve diğer serbest biçimli hassas metinler **algılanmaz**.
  "Ayşe Yılmaz" olduğu gibi gider. Özel kurallar yalnızca bir deseni olan
  şeylerde işe yarar.
- **Bilerek bırakılan algılama boşlukları**, yanlış pozitifleri düşük tutmak
  için: başında 0 olmadan ve boşluksuz yazılmış on haneli bir cep numarası
  (`5321234567`) algılanmaz; uluslararası numaralar yalnızca başında `+`
  varsa algılanır; VKN, siz kapatmadıkça yalnızca yakınında "vkn", "vergi"
  ya da "tax" geçiyorsa maskelenir; `444 1 444` gibi kısa numaralar
  algılanmaz; IPv6 için en az üç grup ya da dört haneli bir ilk grup gerekir
  (`fe80::1` evet, `::1` hayır).
- **Model yer tutucuları görür.** Değerin kendisiyle ilgili sorular ("bu IBAN
  geçerli mi?", "bu alan kodu hangi şehrin?") yanıtlanamaz. Model bir yer
  tutucuyu yeniden yazarsa (`<EMAIL 1>`, `<E-MAIL_1>`) geri açılmaz.
- **Numaralandırma isteğe özeldir.** Uzun bir sohbette, geçmişin sırası
  değişirse aynı kişi bir istekte `<EMAIL_1>`, sonrakinde `<EMAIL_2>`
  olabilir.
- **Yalnızca metin taranır.** JSON anahtarları maskelenmez.
  `proxy.skip_keys` içindeki anahtarların (model adları, roller, base64
  `data`) metin değerleri ve data URL'ler taranmaz. Resimler, PDF'ler ve ses
  hiçbir zaman taranmaz: JSON olmayan gövdeler varsayılan olarak reddedilir,
  `non_json = "forward"` ayarlarsanız taranmadan iletilir.
- **Araç çağrısı argümanlarının içine geri konan değerler** argüman
  dizgesine olduğu gibi eklenir. Yerleşik algılayıcılar hiçbir zaman tırnak
  ya da ters bölü eşleştirmez, bu yüzden onlar için güvenlidir; `"`
  eşleştiren bir özel kural geçersiz argüman JSON'u üretebilir.
- **Akış SSE demektir.** Başka akış biçimleri (örneğin tek bir JSON dizisi
  gönderen, `alt=sse` olmadan Gemini) tamponlanır ve tamamlandığında geri
  açılır; yanıt tek seferde gelir. WebSocket ve gerçek zamanlı API'ler
  desteklenmez. Karşı sunucu bağlantıları HTTP/1.1 kullanır.
- **Sıkıştırılmış yanıtlar geri açılmaz.** redactly sıkıştırılmamış yanıt
  ister; karşı sunucu yine de sıkıştırırsa yer tutucular istemciye ulaşır (bu
  durum kaydedilir).
- **TLS güveni:** karşı sunucu sertifikaları programla gelen Mozilla kök
  sertifikalarına göre denetlenir. Özel kök sertifikalı, TLS trafiğini
  inceleyen kurumsal bir vekil sunucu henüz desteklenmiyor.
- **Yalnızca yerel sahte sunucularla denendi.** Vekil sunucu, OpenAI,
  Anthropic ve Gemini veri biçimlerini taklit eden yerel sahte sunuculara
  karşı ve kendisine yönlendirilmiş resmî Python SDK'larıyla (openai 3.60.0,
  anthropic 2.14.0, google-genai 3.6.1) test edildi; gerçek sağlayıcı
  API'lerine karşı denenmedi.
- **Vekil sunucuda erişim denetimi yok.** Bağlantı noktasına erişebilen
  herkes onun üzerinden istek gönderebilir. Varsayılan olarak 127.0.0.1'de
  dinler; orada bırakın.
- Denetim kaydı döndürülmez (rotation yok). İstek gövdeleri tamamen
  tamponlanır (`max_body_mb` sınırına kadar, varsayılan 32 MiB).

## Yol haritası

Fikirler, söz değil:

- Numaralandırmanın istekler arasında da sabit kalması için, istemciye göre
  yalıtılmış, isteğe bağlı sohbet başına eşleme.
- İsimler ve adresler için isteğe bağlı yerel bir model.
- Daha fazla ulusal biçim (başka ülkelerin kimlik ve vergi numaraları, posta
  kodları).
- TLS inceleyen vekil sunucular için özel kök sertifika paketi ve karşı
  sunucuya HTTP/2.
- Denetim kaydı döndürme ve bir Prometheus uç noktası.
- `redactly scan` için hazır pre-commit ve CI tarifleri.

## Katkıda bulunma

Hata bildirimleri ve çekme istekleri (pull request) Türkçe ya da İngilizce
memnuniyetle karşılanır. Bkz. [CONTRIBUTING.md](CONTRIBUTING.md). redactly
bir değeri kaçırdıysa ya da maskelememesi gereken bir şeyi maskelediyse,
gönderebileceğiniz en yararlı şey (uydurma değerlerle) küçük bir örnek
metindir.

## Lisans

[MIT](LICENSE) © The redactly contributors

---

<p align="center"><sub><a href="https://nexnexus.com">NEXNEXUS</a> bünyesinde geliştirilip sürdürülüyor.</sub></p>
