<img src="assets/logo.svg" width="96" alt="Carl Windows Builder logosu">

# Carl Windows Builder (cwb)

[English](README.md) | **Türkçe**

Stok bir Windows 10/11 ISO'sundan özelleştirilmiş, önyüklenebilir bir ISO üretir. Neyin
kalıp neyin gideceğini pencereden ya da komut satırından seçersiniz. Rust ile yazılmıştır,
Windows'la gelen DISM araçlarını kullanır ve orijinal ISO'yu değiştirmez.

![Her uygulama için bir anahtar bulunan Uygulamalar sayfası](assets/screenshot-tr.png)

## İndirme

Son sürüm [Releases sayfasında](https://github.com/Carl00-mpeek/carl-windows-builder/releases/latest):

| Dosya | Kullanım |
|---|---|
| `cwb-setup-x64.exe` | Kurulum dosyası |
| `cwb-portable-x64.exe` | Tek dosya, kurulum gerekmez |
| `cwb-portable-x64.zip` | Kataloglar, README'ler ve lisans metinleriyle birlikte taşınabilir sürüm |

Dosyalarda kod imzası yok, bu yüzden Windows SmartScreen uyarı gösterebilir.

## Neler yapar

- Listeden seçtiğiniz uygulamaları ve isteğe bağlı özellikleri kaldırır
- Telemetriyi Microsoft'un belgelediği ayarlarla kapatır
- İsterseniz Windows Update, Defender ve OneDrive'ı kapatır ya da kaldırır, Edge'i
  kaldırır. Önerilen seçim bunların hiçbirine dokunmaz
- ISO'ya uygun Windows güncellemelerini listeler, seçtiğinizi Microsoft'tan indirir ve
  başka hiçbir şey değişmeden önce ekler
- Bir klasördeki kendi `.msu` / `.cab` güncellemelerinizi ekler
- CarlUI'ı ekler ve ilk açılışta kurar
- **CarlUI - Performance** güç planını ekler ve ilk açılışta etkinleştirir
- ISLC'yi Wagnardsoft'tan indirir, ilk açılışta kurar, başlangıçta çalıştırır ve bilgisayarın
  RAM'ine göre ayarlar
- `autounattend.xml` yazar: sürüm, dil, yerel hesap, isteğe bağlı olarak Windows 11
  donanım kontrolünü ve Microsoft hesabı zorunluluğunu atlama
- İmajı temizler ve yeniden sıkıştırır
- Deneme: yeni ISO üretmeden neyin değişeceğini raporlar

Katalogdaki her öğeyi `src/guard.rs` denetler. Windows'u bozduğu bilinen işlemler listeden
çıkarılır; `catalogs/` klasörüne kendi eklediğiniz kataloglar da denetlenir.

## Gerekenler

- Windows 10/11 x64 ve yönetici izni
- 30-40 GB boş alan; OneDrive gibi eşitlenen bir klasörde olmamalı
- Bir Windows 10 ya da 11 ISO'su
- Önerilen: [Windows ADK](https://learn.microsoft.com/windows-hardware/get-started/adk-install)'nin
  "Deployment Tools" bölümü. Olmazsa yeni ISO yalnızca UEFI ile açılır

Başka bir şey kurmanız gerekmez. Ayrıca indirebileceğiniz yazılımlar, kaynakları ve
lisansları ile `cwb.exe` içindeki kütüphaneler [THIRD-PARTY.md](THIRD-PARTY.md) dosyasındadır.

## Kullanım

1. `cwb.exe` dosyasını açın, istendiğinde yönetici izni verin.
2. **Kaynak** sayfasında ISO'yu seçin, **ISO'yu oku**'ya basın ve sürümü seçin.
3. İsteğe bağlı: ISO için bulunan güncellemelerden birini seçip **İndir ve ISO'ya ekle**'ye
   basın. Güncel ISO orijinalin yanına kaydedilir ve otomatik olarak yeniden okunur.
4. **Uygulamalar**, **Sistem** ve **Kurulum** sayfalarında istediklerinizi açıp kapatın.
5. **Oluştur** sayfasında önce **Deneme yap**'a, sonra **ISO oluştur**'a basın. İşlem,
   kullanılan üçüncü taraf yazılımların lisans koşullarını kabul edince başlar.

**Önerilen sıra:** ISO'yu güncelleyecekseniz önce 3. adımı yapın, diğer değişiklikleri
güncellenmiş ISO üzerinde yapın. Sonuç daha temiz olur, çünkü sonradan eklenen bir
güncelleme kaldırdığınız uygulamaları ve ayarları geri getirebilir.

Dil (Türkçe / English) sol alttan değişir.

Komut satırında:

```powershell
cwb editions --iso C:\ISO\Win11.iso
cwb updates --iso C:\ISO\Win11.iso --index 1
cwb apps
cwb telemetry
cwb sample-config --out build.json
cwb build --config build.json --dry-run
cwb build --config build.json --accept-licenses
cwb cleanup
```

`--accept-licenses`, kullanılan üçüncü taraf yazılımların lisans koşullarını okuyup kabul
ettiğiniz anlamına gelir, bkz. [THIRD-PARTY.md](THIRD-PARTY.md). Olmadan yalnızca deneme yapılabilir.

`cwb cleanup`, yarım kalan bir işlemden kalan bağlamaları temizler. Çıktı dilini
`--lang tr` ya da `--lang en` ile seçebilirsiniz.

## Yapılandırma

`cwb sample-config`, düzenleyebileceğiniz bir `build.json` yazar:

| Alan | Anlamı |
|---|---|
| `iso_in`, `out_iso` | Kaynak ISO ve yeni ISO |
| `work_dir` | Büyük geçici dosyaların klasörü |
| `edition_index` | İşlenecek sürüm, bkz. `cwb editions` |
| `keep_single_edition` | Yalnızca o sürümü bırakır, ISO küçülür |
| `apps_preset`, `remove_apps` | `"recommended"` ve/veya `cwb apps` listesinden tek tek id'ler |
| `telemetry_preset`, `telemetry` | Aynısı, `cwb telemetry` listesi için |
| `purge` | Kapatmak yerine kaldırılacak öğeler, örn. `"sys.defender"` |
| `latest_update` | Son toplu güncellemeyi indirip ekler |
| `update_kb` | `latest_update` ile: en yenisi yerine bu güncellemeyi ekler, örn. `"KB5066791"` |
| `updates_dir` | Kendi `.msu` / `.cab` dosyalarınızın klasörü |
| `carlui_setup` | `CarlUI-Setup.exe` yolu |
| `power_plan` | CarlUI - Performance güç planını ekler. `unattend` gerekir |
| `islc` | ISLC'yi indirip ekler. `unattend` gerekir |
| `cleanup_resetbase`, `recompress` | İmaj temizliği ve `"max"` ya da `"recovery"` sıkıştırma |
| `unattend` | `autounattend.xml` seçenekleri |

### Önerilen ISLC ayarları

cwb bunları otomatik yapar. Sonradan ISLC penceresinden değiştirebilirsiniz.

| Ayar | Değer |
|---|---|
| Bekleme listesi sınırı | 1024 MB |
| Boş bellek sınırı | RAM'in yarısı: 8 GB için yaklaşık 4096 MB, 16 GB için 8192 MB, 32 GB için 16384 MB |
| Zamanlayıcı çözünürlüğü | 0,5 ms |
| Denetleme aralığı | 1000 ms |

Takılma görürseniz ya da oyunlar yavaş yüklenirse boş bellek sınırını düşürün, örneğin 1024 MB yapın.

## Sınırlamalar

- Gerçek bir ISO ile baştan sona oluşturma henüz doğrulanmadı. Yeni ISO'yu mutlaka önce
  sanal makinede deneyin.
- CarlUI - Performance fişe takılıyken daha çok elektrik harcar. Pilde Dengeli plan gibi çalışır.
- Güncelleme seçeneği aynı Windows sürümünde kalır; 10'u 11'e, 23H2'yi 24H2'ye çevirmez.
  Windows 10, ESU aboneliği istemeyen son güncellemesi olan KB5066791'de durur.
- Windows 11 24H2 ve sonrasını güncellemek için güncel bir DISM gerekir (Windows'un
  kendisinden ya da Windows ADK'den).

## Kaynaktan derleme

```powershell
cargo build --release
```
