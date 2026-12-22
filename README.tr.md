<img src="assets/logo.svg" width="96" alt="Carl Windows Builder logosu">

# Carl Windows Builder (cwb)

[English](README.md) | **Türkçe**

Stok bir Windows 10/11 ISO'sundan özelleştirilmiş, önyüklenebilir bir ISO üretir. Neyin
kalıp neyin gideceğini pencereden ya da komut satırından seçersiniz. Rust ile yazılmıştır,
Windows'la gelen DISM araçlarını kullanır ve orijinal ISO'yu değiştirmez.

> [!WARNING]
> **Önce sanal makinede deneyin.** Şimdiye kadarki denemeler olumlu: cwb ile yapılan ISO'lar
> Windows 10 ve Windows 11 sanal makinelerine kuruldu ve çalıştı. Henüz gerçek bir bilgisayara
> kurulmadı. Yeni bir ISO'yu gerçek bilgisayara kurmadan önce mutlaka bir sanal makinede
> (örneğin VirtualBox ya da Hyper-V) kurup deneyin.

![Uygulamalar sayfası: iki hazır seçenek ve her uygulama için bir anahtar](assets/screenshot-tr.png)

## İndirme

Son sürüm [Releases sayfasında](https://github.com/Carl00-mpeek/carl-windows-builder/releases/latest):

| Dosya | Kullanım |
|---|---|
| `cwb-portable-x64.exe` | Tek dosya, kurulum gerekmez |
| `cwb-portable-x64.zip` | Kataloglar, README'ler ve lisans metinleriyle birlikte taşınabilir sürüm |

Dosyalarda kod imzası yok, bu yüzden Windows SmartScreen uyarı gösterebilir.

**Güncelleme:** cwb her açılışta GitHub'a bir kez bakar. Yeni sürüm varsa üstte bir bildirim
çıkar. **Güncelle**'ye basınca cwb yeni sürümü indirir, SHA-256 özetini GitHub'dakiyle karşılaştırır,
kendi dosyalarını yeniler ve yeniden açılır.

## Neler yapar

- Microsoft Store ve Xbox dahil, listeden seçtiğiniz uygulamaları ve isteğe bağlı özellikleri kaldırır
- Windows'a gerekli olmayan sistem uygulamalarının kurulmasını engeller. Yalnızca sabit bir
  listedekiler seçilebilir; Windows'a gerekli olanlar listede yoktur
- İki hazır seçenek: **CarlUI Recommend** ve **CarlUI Performance**, bkz. [Hazır seçenekler](#hazır-seçenekler)
- Telemetriyi Microsoft'un belgelediği ayarlarla kapatır
- Windows reklamlarını ve önerilerini kapatır; WhatsApp, Adobe Express ve LinkedIn gibi reklam
  simgelerinin Windows 11 Başlat menüsüne gelmesini engeller
- Başlat menüsü aramasındaki Bing web sonuçlarını kapatır
- İsterseniz Windows Update, Defender ve OneDrive'ı kapatır ya da kaldırır, Edge'i
  kaldırır. **Önerilen** düğmesi bunların hiçbirine dokunmaz, iki hazır seçenek dokunur
- ISO'ya uygun Windows güncellemelerini listeler, seçtiğinizi Microsoft'tan indirir ve
  başka hiçbir şey değişmeden önce ekler
- Bir klasördeki kendi `.msu` / `.cab` güncellemelerinizi ekler
- [CarlUI](https://github.com/Carl00-mpeek/CarlUI)'nin son sürümünü indirir ve ilk açılışta kurar.
  Varsayılan olarak açıktır, **Kurulum** sayfasından kapatabilirsiniz
- **CarlUI - Performance** güç planını ekler ve ilk açılışta etkinleştirir
- ISLC'yi Wagnardsoft'tan indirir, ilk açılışta kurar, başlangıçta çalıştırır ve bilgisayarın
  RAM'ine göre ayarlar
- Yeni Windows her açıldıktan 30 saniye sonra eski geçici dosyaları temizler ve kapanır
- PowerShell 7 ile Visual C++ 2005-2022 ve DirectX Haziran 2010 kitaplıklarını ekler, ilk açılışta kurar
- Yeni Windows'ta eksik sürücüleri bulup kurar, bkz. [Eksik sürücüler](#eksik-sürücüler)
- Gerektiğinde yeni masaüstüne dosya koyar, bkz. [Yeni masaüstündeki dosyalar](#yeni-masaüstündeki-dosyalar)
- Yeni Windows için bir ayar uygulaması olan **CarlUI Tools**'u kurar, bkz. [CarlUI Tools](#carlui-tools)
- Windows'u otomatik kurar (`autounattend.xml`): sürüm, dil, klavye ve bölge, yerel hesap,
  isteğe bağlı olarak Windows 11 donanım kontrolünü ve Microsoft hesabı zorunluluğunu atlama
- İmajı temizler ve yeniden sıkıştırır
- Deneme: yeni ISO üretmeden neyin değişeceğini raporlar

Katalogdaki her öğeyi `src/guard.rs` denetler. Windows'u bozduğu bilinen işlemler listeden
çıkarılır; `catalogs/` klasörüne kendi eklediğiniz kataloglar da denetlenir.

## Gerekenler

- Windows 10/11 x64 ve yönetici izni
- 30-40 GB boş alan; OneDrive gibi eşitlenen bir klasörde olmamalı
- Bir Windows 10 ya da 11 ISO'su
- İsteğe bağlı: [Windows ADK](https://learn.microsoft.com/windows-hardware/get-started/adk-install)'nin
  "Deployment Tools" bölümü. Bu bilgisayara kurulmalı, kurulum dosyalarını indirmek yetmez.
  İçindeki yeni DISM, Windows 11 24H2 ve sonrasını güncelleyebilir

Başka bir şey kurmanız gerekmez. Ayrıca indirebileceğiniz yazılımlar, kaynakları ve
lisansları ile `cwb.exe` içindeki kütüphaneler [THIRD-PARTY.md](THIRD-PARTY.md) dosyasındadır.

## Kullanım

1. `cwb.exe` dosyasını açın, istendiğinde yönetici izni verin.
2. **Kaynak** sayfasında ISO'yu seçin, **ISO'yu oku**'ya basın ve sürümü seçin.
3. İsteğe bağlı: ISO için bulunan güncellemelerden birini seçip **İndir ve ISO'ya ekle**'ye
   basın. Güncel ISO orijinalin yanına kaydedilir ve otomatik olarak yeniden okunur.
4. **Uygulamalar** sayfasında isterseniz bir [hazır seçenek](#hazır-seçenekler) seçin. Sonra
   **Uygulamalar**, **Sistem** ve **Kurulum** sayfalarında istediklerinizi açıp kapatın.
5. **Oluştur** sayfasında seçimlerinizin özetine bakın. Önce **Deneme yap**'a, sonra
   **ISO oluştur**'a basın. İşlem, kullanılan üçüncü taraf yazılımların lisans koşullarını kabul edince başlar.

**Önerilen sıra:** ISO'yu güncelleyecekseniz önce 3. adımı yapın, diğer değişiklikleri
güncellenmiş ISO üzerinde yapın. Sonuç daha temiz olur, çünkü sonradan eklenen bir
güncelleme kaldırdığınız uygulamaları ve ayarları geri getirebilir.

Dil (Türkçe / English) sol alttan değişir. **Profili kaydet** seçimlerinizi sonraki sefer için
saklar.

Yeni ISO kendi kullanımınız içindir. Windows ve başka üçüncü taraf yazılımlar içerdiği için
dağıtmayın.

![Kurulum sayfası: dil, klavye ve bölge, CarlUI](assets/setup-tr.png)

## Hazır seçenekler

İkisi de **Uygulamalar** sayfasının başındadır. Hazır seçenek yalnızca başlangıçtır: uygulayın,
sonra istediğiniz öğeyi açıp kapatın.

| | CarlUI Recommend | CarlUI Performance |
|---|---|---|
| Edge, Store ve Xbox dahil listedeki uygulamalar | Kaldırılır | WordPad, Paint, Windows Media Player ve PowerShell ISE dışında kaldırılır |
| Listedeki sistem uygulamaları | Yüz ve parmak izi kurulumu dışında kurulmaz | Yüz ve parmak izi kurulumu dışında kurulmaz |
| Windows Update | Kapalı | Kapalı; güncellemeyi başlatan servisler ve görevler silinir |
| Defender | Açık | Güvenlik Merkezi ile birlikte kapalı |
| OneDrive | Açık | Kapalı; kurulum dosyası silinir |
| Telemetri, reklam ve öneriler | Hepsi kapalı | Edge öğesi dışında kapalı (Edge kaldırılır); DiagTrack servisi, `CompatTelRunner.exe` ve `DeviceCensus.exe` silinir |
| SmartScreen, bellek bütünlüğü, hazırda bekletme, arama dizini, konum, Xbox ve az kullanılan servisler | Değişmez | Kapalı; Windows Update kilitlenir |
| DiagTrack, Update Orchestrator, Edge Update, Faks ve Haritalar gibi gereksiz servisler | Değişmez | Silinir; geri alınamaz |
| .exe gibi dosya uzantıları | Windows'taki gibi gizli | Görünür |
| Oyun, klavye, görev çubuğu ve ek gizlilik ayarları | Yalnızca fare ivmesi kapalı, GPU zamanlaması açık | Uygulanır |
| Boşta daha az bellek için servislerin daha az süreçte gruplanması | Değişmez | Açık |
| CarlUI'nin son sürümü | Eklenir | Eklenir |
| CarlUI - Performance güç planı ve ISLC | Eklenmez | Eklenir |
| Açılış temizliği, PowerShell 7, Visual C++ ve DirectX, eksik sürücüler | Eklenmez | Eklenir |

CarlUI, performans seçenekleri, programlar ve sürücüler otomatik kurulum ayarlarıyla (`autounattend.xml`) kurulur; bu yüzden
hazır seçenekler bu ayarları açar. Windows dili ISO'nun içindeki dillerden seçilir, klavye
ve bölge ayrıca seçilebilir. Windows kurulumunun Wi-Fi ve çevrimiçi hesap sayfaları gizlenir.

Windows Update kapalıyken yeni Windows güvenlik güncellemesi almaz, Defender kapalıyken virüs
koruması olmaz. Masaüstündeki dosya ikisini de geri açar; ama Update Orchestrator servisi silindiği
için Ayarlar'daki Windows Update sayfası bir daha çalışmaz.

## Eksik sürücüler

`drivers` seçeneğiyle yeni Windows, ilk açılıştan sonra internete bağlanınca sürücüsü olmayan
aygıtları arar. NVIDIA ekran kartına nvidia.com'dan son sürücü (yaklaşık 1 GB), Microsoft Store'dan
da NVIDIA Denetim Masası kurulur. Diğer aygıtlar donanım kimliğiyle Microsoft Update Kataloğu'nda
aranır. Yalnızca NVIDIA ya da Microsoft imzalı dosyalar kurulur. Sürücüsü
olan aygıtlara dokunulmaz. Windows Update kapalı kalır.

Arama, indirme ya da NVIDIA kurulumu hata verirse eksik aygıtlar yeniden başlatma beklenmeden 5, 10
ve 15 dakika sonra yeniden denenir. Yine eksik kalan olursa sonraki açılışta denenir. Eksik
kalmayınca ya da üç açılıştan sonra görev kendini kaldırır. Günlüğü
`C:\Windows\Setup\Files\cwb-drivers.log` dosyasıdır. Windows'ta ağ kartının sürücüsü yoksa internet
olmaz ve bir şey indirilemez: o sürücüyü kendiniz kurun, kalanı sonraki açılışta kurulur.

Sürücüler bitince her ekran, kullanılan çözünürlükteki en yüksek yenileme hızına (Hz) bir kez alınır
ve görüntünün iyi olup olmadığı sorulur. 20 saniye içinde yanıt gelmezse eski hıza dönülür ve sonraki
oturum açılışında yeniden denenir, en çok üç kez. Sonra görev ve betik kendini siler. Yalnızca günlüğü
kalır: `C:\Windows\Setup\Files\cwb-refresh.log`.

## Yeni masaüstündeki dosyalar

| Dosya | Ne zaman konur | Ne yapar |
|---|---|---|
| `Tarayıcı indir.bat` | Edge kaldırılınca | Firefox, Chrome, Brave, Opera, Opera GX ya da Vivaldi'yi üreticisinden indirir, imzasını denetler ve kurulumu başlatır |
| `Update ve Defender'ı aç.bat` | Windows Update ya da Defender kapatılınca | Bunları geri açar |
| `ISLC ayarlarını yap.bat` | ISLC eklenince | Önerilen ISLC ayarlarını bilgisayarın RAM'ine göre yeniden yapar |
| `CarlUI Tools` | Microsoft Store kaldırılınca ya da siz açınca | Bkz. [CarlUI Tools](#carlui-tools) |

Yalnızca Windows'la gelen araçları kullanırlar, winget gerekmez. ISO'ya tarayıcı konmaz.

## CarlUI Tools

`cwb.exe`nin ayar uygulaması olarak açılan bir kopyasıdır, yönetici izni ister. Yeni Windows'ta
`C:\Program Files\CarlUI Tools` klasörüne kurulu gelir; kısayolu masaüstünde ve Başlat
menüsündedir, Ayarlar > Uygulamalar'dan kaldırılabilir.

| Sayfa | Ne yapar |
|---|---|
| Bellek bütünlüğü | Bellek bütünlüğünü (HVCI) açıp kapatır. Riot Vanguard isteyebilir. Secure Boot, TPM ve sanallaştırma durumunu da gösterir. Yeniden başlatmak gerekir |
| Performans | Oyun Modu, oyun kaydı, GPU zamanlaması, fare ivmesi, dosya uzantıları, saydamlık, arka plan uygulamaları, hızlı başlatma ve CarlUI - Performance güç planı. Bir düğme oyun için önerilen değerleri, bir düğme Windows varsayılanlarını uygular |
| Store uygulamaları | Microsoft Store'da arayıp ücretsiz uygulamaları Store olmadan kurar: adını yazın ya da Store bağlantısını yapıştırın, sonra Yükle'ye basın. Store'un kendisi de böyle bulunur |

cwb Windows Update'i kapatınca `wuauserv` servisi istendiğinde çalışacak şekilde kalır, çünkü Store
uygulamaları onunla kurar. Güncelleme aramasını başlatan servis kapatılır ya da silinir, güncelleme
adresi de boş bir adrese çevrilir. Eski cwb ISO'larında bu servis tümüyle kapalıdır: CarlUI Tools onu
kurulum süresince açar.

## Önerilen ISLC ayarları

cwb bunları otomatik yapar. Sonradan ISLC penceresinden değiştirebilirsiniz.

| Ayar | Değer |
|---|---|
| Bekleme listesi sınırı | 1024 MB |
| Boş bellek sınırı | RAM'in yarısı: 8 GB için yaklaşık 4096 MB, 16 GB için 8192 MB, 32 GB için 16384 MB |
| Zamanlayıcı çözünürlüğü | 0,5 ms |
| Denetleme aralığı | 1000 ms |

Takılma görürseniz ya da oyunlar yavaş yüklenirse boş bellek sınırını düşürün, örneğin 1024 MB yapın.

## Komut satırı

```powershell
cwb editions --iso C:\ISO\Win11.iso
cwb updates --iso C:\ISO\Win11.iso --index 1
cwb apps
cwb telemetry
cwb sample-config --out build.json
cwb build --config build.json --dry-run
cwb build --config build.json --accept-licenses
cwb cleanup
cwb tools
```

`--accept-licenses`, kullanılan üçüncü taraf yazılımların lisans koşullarını okuyup kabul
ettiğiniz anlamına gelir, bkz. [THIRD-PARTY.md](THIRD-PARTY.md). Olmadan yalnızca deneme yapılabilir.

Yeni işlem, yarıda kalan bir işlemin çalışma klasöründe bağlı bıraktığı imajı kendisi temizler.
`cwb cleanup` yalnızca bunu yapar; klasör `C:\cwb-work` değilse `--work-dir` ekleyin. `cwb tools`, CarlUI Tools'u
bu bilgisayarda açar. Çıktı dilini `--lang tr` ya da `--lang en` ile seçebilirsiniz.

### Yapılandırma

`cwb sample-config`, düzenleyebileceğiniz bir `build.json` yazar:

| Alan | Anlamı |
|---|---|
| `iso_in`, `out_iso` | Kaynak ISO ve yeni ISO |
| `work_dir` | Büyük geçici dosyaların klasörü |
| `edition_index` | İşlenecek sürüm, bkz. `cwb editions` |
| `keep_single_edition` | Yalnızca o sürümü bırakır, ISO küçülür |
| `apps_preset`, `remove_apps` | `"recommended"`, `"carlui-recommend"` ya da `"carlui-performance"` ve/veya `cwb apps` listesinden tek tek id'ler |
| `telemetry_preset`, `telemetry` | Aynısı, `cwb telemetry` listesi için. `"carlui-performance"`, `catalogs/telemetry.json` içinde `remove` altındaki öğeleri kaldırır da |
| `purge` | Kapatmak yerine kaldırılacak öğeler, örn. `"sys.defender"` |
| `latest_update` | Son toplu güncellemeyi indirip ekler |
| `update_kb` | `latest_update` ile: en yenisi yerine bu güncellemeyi ekler, örn. `"KB5066791"` |
| `updates_dir` | Kendi `.msu` / `.cab` dosyalarınızın klasörü |
| `carlui` | CarlUI'nin son sürümünü indirip ekler. `unattend` gerekir |
| `carlui_setup` | İndirmek yerine kullanılacak kendi `CarlUI-Setup.exe` dosyanızın yolu. `unattend` gerekir |
| `power_plan` | CarlUI - Performance güç planını ekler. `unattend` gerekir |
| `islc` | ISLC'yi indirip ekler. `unattend` gerekir |
| `startup_cleanup` | Her açılıştan 30 saniye sonra eski geçici dosyaları siler. `unattend` gerekir |
| `powershell7` | PowerShell 7'yi indirip ekler. `unattend` gerekir |
| `runtimes` | Visual C++ 2005-2022 ve DirectX Haziran 2010'u indirip ekler. `unattend` gerekir |
| `drivers` | Yeni Windows'ta eksik sürücüleri bulup kurar, sonra ekranları en yüksek hızına alır. `unattend` gerekir |
| `tools` | CarlUI Tools'u yeni Windows'a kurar. Store kaldırılınca her zaman eklenir |
| `cleanup_resetbase`, `recompress` | İmaj temizliği ve `"max"` ya da `"recovery"` sıkıştırma |
| `unattend` | `autounattend.xml` seçenekleri |

`build.json` içinde hazır seçenekler yalnızca uygulama ve sistem öğelerini kapsar; `carlui`,
`power_plan`, `islc`, `startup_cleanup`, `powershell7`, `runtimes`, `drivers` ve `unattend` alanlarını ayrıca ayarlayın. `unattend.locale` ISO'nun diliyle
aynı olmalıdır. İsteğe bağlı `unattend.region` (örneğin `tr-TR`) farklı bir klavye ve bölge ayarlar.

## Sınırlamalar

- Baştan sona oluşturma, Windows 10 22H2 ve Windows 11 26H2 ISO'larıyla denendi. Windows 11,
  CarlUI Performance ile yeni ISO'dan sanal makineye de kuruldu. Gerçek bir bilgisayara henüz
  kurulmadı, Windows 10 ise hiç kurulmadı. Yeni ISO'yu mutlaka önce sanal makinede deneyin.
- O kurulumda Dosya Gezgini eski görünümle geldi, "Birlikte aç" penceresi ise açılmadı. 0.5.2 bunun
  nedenini düzeltir, ama 0.5.2 ya da sonrasıyla yapılmış bir ISO'dan Windows henüz yeniden kurulmadı.
- CarlUI 1.5.7 yeni kurulmuş Windows'ta açılmaz, çünkü orada `VCRUNTIME140.dll` yoktur. Önce
  [Visual C++ Redistributable (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe), sonra CarlUI'yi kurun.
- Windows Update kapalı olsa da, bilgisayar internete bağlıysa Windows kurulumu birkaç güncelleme
  ve sürücü yükleyebilir. cwb güncelleme arayan servisi ilk oturum açılışında yeniden kapatır, ama yalnızca otomatik
  kurulum (`autounattend.xml`) açıksa.
- `sfc`, kaldırılan uygulamaların `Windows\InboxApps` içindeki kurulum dosyalarını eksik gösterir.
  Bu beklenen bir durumdur.
- Sistem uygulamalarının dosyaları `Windows\SystemApps` içinde kalır, çünkü silmek Windows
  güncellemelerini bozabilir. Bu yüzden neredeyse hiç yer açılmaz ve sonraki bir güncelleme
  uygulamaları yeniden kurabilir.
- CarlUI - Performance fişe takılıyken daha çok elektrik harcar. Pilde Dengeli plan gibi çalışır.
- CarlUI Tools ile Store uygulaması kurma, Store'u olmayan bir Windows'ta henüz denenmedi; bu yüzden
  Store kaldırıldıktan sonra geri gelmeyebilir. Microsoft'un kendi uygulamalarına ayırdığı ve
  değiştirebileceği Windows kurulum hizmetini kullanır. Ücretli uygulamalar ve Store'da listelenen
  masaüstü programları desteklenmez.
- cwb ve CarlUI Tools pencereleri OpenGL 2.0 ister. Yeni Windows'ta ya da 3B hızlandırması olmayan
  sanal makinede önce ekran kartı sürücüsünü kurun.
- Bir sürücü bellek bütünlüğüyle uyumlu değilse aygıt çalışmayabilir ya da Windows başlamayabilir.
  CarlUI Tools, bunu kurtarma ortamından kapatan komutu gösterir.
- FACEIT, 14 Ekim 2026'dan beri Windows 10 için 22H2 ve Genişletilmiş Güvenlik Güncelleştirmeleri
  (ESU) ister. cwb'nin eklediği son Windows 10 güncellemesi KB5066791 bundan eskidir. Bilgisayarı
  ESU'ya kaydedip Windows Update'i açık bırakın ya da Windows 11 kullanın. İki hazır seçenek de
  Windows Update'i kapatır; uyguladıktan sonra geri açın. Güncellemeler telemetriyi ve kaldırılan
  uygulamaları geri getirebilir. Bkz.
  [FACEIT gereksinimleri](https://support.faceit.com/hc/en-us/articles/23117181142556-Windows-Security-Requirements-FAQ).
- Güncelleme seçeneği aynı Windows sürümünde kalır; 10'u 11'e, 23H2'yi 24H2'ye çevirmez.
  Windows 10, ESU aboneliği istemeyen son güncellemesi olan KB5066791'de durur.
- Windows 11 24H2 ve sonrasını güncellemek için güncel bir DISM gerekir (Windows'un
  kendisinden ya da Windows ADK'den).

## Kaynaktan derleme

```powershell
cargo build --release
```

## Lisans

cwb [MIT lisansı](LICENSE) ile yayınlanır. Üçüncü taraf yazılımların kendi koşulları vardır, bkz.
[THIRD-PARTY.md](THIRD-PARTY.md).
