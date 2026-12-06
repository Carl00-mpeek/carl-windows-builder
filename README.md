<img src="assets/logo.svg" width="96" alt="Carl Windows Builder logosu">

# Carl Windows Builder (cwb)

Stok bir Windows 10/11 ISO'sundan özelleştirilmiş, önyüklenebilir bir ISO üreten
araç: pencereli arayüz ve komut satırı. Rust ile yazılmıştır.


## Tasarım kararı

Araç, WIM biçimini veya Windows bileşen deposunu sıfırdan **yeniden yazmaz**.
Bunun yerine işletim sisteminin **kendi DISM altyapısını** sürer:

- **Yapısal veri okuma** (edition listesi, provisioned AppX, capability, feature):
  PowerShell DISM cmdlet'leri `ConvertTo-Json` ile. Çıktı yerelleştirilmemiştir,
  alan adları sabittir; Türkçe Windows'ta bile güvenle ayrıştırılır.
- **İşlemler** (mount / unmount / remove / add-package / cleanup / export):
  `dism.exe` çıkış koduyla.
- **Offline registry** düzenleme: `reg load/add/delete/unload` çıkış koduyla.
- **ISO üretimi**: ADK `oscdimg` varsa onunla (BIOS+UEFI); yoksa Windows yerleşik
  IMAPI2 ile (yalnızca UEFI, en iyi çaba).

## Kapsam

Yapar:
- Gereksiz uygulama / capability / feature kaldırma (katalogdan seçilerek, risk etiketli)
- Gizlilik / telemetri (tanılama verisi) politikaları — Microsoft'un belgelediği ayarlar
- Güncelleme entegrasyonu (SSU/LCU/.NET CU) — **temizlikten önce**
- CarlUI kurulumunu ISO'ya ekleme + ilk girişte sessiz kurulum
- `autounattend.xml` (edition seçimi, isteğe bağlı Win11 donanım / Microsoft hesabı bypass)
- WinSxS temizliği (`/StartComponentCleanup /ResetBase`) ve yeniden sıkıştırma
- Dry-run (hiçbir değişiklik yapmadan plan üretme) ve `plan.json` raporu

- İsteğe bağlı: Windows Update, Defender ve OneDrive'ı kapatma ya da kaldırma. Hazır
  seçimlerin hiçbiri bunlara dokunmaz, tek tek seçilmeleri gerekir.

**Sistemi bozan işlemler engellenir:** `src/guard.rs`, kataloglardaki her işlemi yüklerken
denetler. Çekirdek servisleri kapatan, Store/çalışma zamanı paketlerini kaldıran ya da izin
listesinde olmayan bir servisi veya dosyayı silen işlemler listeden çıkarılır. `catalogs/`
klasörüne elle konan kataloglar da aynı denetimden geçer.

## Önkoşullar

- Windows 10/11 x64, **yönetici hakları** (DISM mount, reg load, takeown).
- ~30–40 GB boş disk (SSD önerilir); çalışma klasörü OneDrive/eşitlenen klasör **olmamalı**.
- Önerilen: Windows ADK "Deployment Tools" (`dism.exe` + `oscdimg.exe`). Win11 24H2+
  imajlarda host DISM'i eski kalabilir; ADK DISM'i varsa otomatik tercih edilir.
- Antivirüs: çalışma klasörünü gerçek zamanlı taramadan hariç tutun (mount edilen
  imajı tararsa çok yavaşlar / hive kilitlenebilir).

## Kullanım

`cwb.exe` dosyasını çift tıklayarak (ya da argümansız çalıştırarak) pencereli
arayüzü açabilirsiniz: ISO'yu seçin, uygulamaları ve sistem ayarlarını açıp kapatın,
"ISO oluştur"a basın. Aynı işlemler komut satırından:

```powershell
# ISO içindeki edition'ları listele
cwb editions --iso C:\ISO\Win11_24H2.iso

# Bir index'in sürüm bilgisi
cwb inspect --iso C:\ISO\Win11_24H2.iso --index 6

# Katalogları gör
cwb apps
cwb telemetry

# Örnek yapılandırma üret, düzenle
cwb sample-config --out build.json

# Önce dry-run (hiçbir şey değiştirmez, plan.json üretir)
cwb build --config build.json --dry-run

# Gerçek derleme (yönetici konsolundan)
cwb build --config build.json

# Kesinti sonrası yarım kalan mount'ları temizle
cwb cleanup
```

## Yapılandırma (build.json)

`cwb sample-config` ile üretilen dosyayı düzenleyin. Önemli alanlar:

| Alan | Açıklama |
|---|---|
| `iso_in` / `out_iso` | Girdi ve çıktı ISO yolları (orijinal ISO değiştirilmez) |
| `work_dir` | Büyük çalışma klasörü |
| `edition_index` | İşlenecek edition (bkz. `cwb editions`) |
| `keep_single_edition` | Yalnızca o edition'ı bırak (ISO küçülür) |
| `apps_preset` / `remove_apps` | `"recommended"` ön ayarı ve/veya tek tek id'ler |
| `telemetry_preset` / `telemetry` | Aynı mantık, gizlilik kataloğu |
| `purge` | Kapatmakla kalmayıp silinecek öğeler, örn. `"sys.defender"` |
| `updates_dir` | `.msu/.cab` paketleri klasörü (sökümden önce eklenir) |
| `carlui_setup` | `CarlUI-Setup.exe` yolu |
| `cleanup_resetbase` / `recompress` | WinSxS temizliği ve `"max"`/`"recovery"` sıkıştırma |
| `unattend` | autounattend.xml seçenekleri (bypass'lar dahil) |

## Pipeline sırası

ISO mount/çıkar → edition seç → (tek edition) → WIM mount → sürüm tespiti →
**güncelleme entegrasyonu (sökümden ÖNCE)** → uygulama/özellik kaldırma →
registry/telemetri → CarlUI ekle → hive unload → temizlik (ResetBase) →
unmount/commit → yeniden sıkıştır → autounattend → ISO üret → `plan.json`.

Güncelleme neden önce? Bileşenler söküldükten sonra LCU kurulumu bozulabilir
(bkz. araştırma notları, Bölüm 8.5).

## Kataloglar

`catalogs/apps.json` ve `catalogs/telemetry.json` binary'ye gömülüdür; aynı adla
`catalogs/` klasöründe bir dosya varsa o önceliklidir. Her öğe: `id`, `risk`
(`safe`/`low`/`medium`/`high`/`never`), `appliesTo` (win10/win11/build), `actions`,
`removeActions` (varsa öğe kapatılabildiği gibi kaldırılabilir de),
`reversible`. `never` öğeler seçilemez (sistem için gerekli).

## Durum / sınırlamalar

- Non-admin komutlar (`editions`, `inspect`, `apps`, `telemetry`, `sample-config`)
  ve `build --dry-run` test edildi. Tam `build` gerçek bir ISO + yönetici + ADK
  ile denenmelidir; üretilen ISO **mutlaka bir sanal makinede** doğrulanmalıdır.
- Statik "güncel mi?" tablosu (`winver.rs`) referanstır, eskiyebilir; kesin karar
  için Microsoft release-health sayfası.
- IMAPI2 fallback yalnızca UEFI içindir; BIOS+UEFI için ADK oscdimg gerekir.

Ayrıntılar ve kaynaklar için araştırma notlarına bakın.
