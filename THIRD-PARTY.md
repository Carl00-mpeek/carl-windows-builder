# Third-party software / Üçüncü taraf yazılımlar

## Not included, downloaded separately / Dahil değil, ayrıca indirilir

None of these are in this repository or in `cwb.exe`. Get them only from the sources below.

Bunların hiçbiri bu depoda ya da `cwb.exe` içinde yoktur. Yalnızca aşağıdaki kaynaklardan indirin.

| Software / Yazılım | Needed? / Gerekli mi? | Who downloads it / Kim indirir | License / Lisans |
|---|---|---|---|
| Windows ISO: [Windows 10](https://www.microsoft.com/software-download/windows10), [Windows 11](https://www.microsoft.com/software-download/windows11) | Required: the source ISO. / Gerekli: kaynak ISO. | You / Siz | Proprietary, Microsoft Software License Terms. You need your own Windows license. / Tescilli, Microsoft lisans koşulları. Windows lisansı size aittir. |
| [Windows ADK](https://learn.microsoft.com/windows-hardware/get-started/adk-install), only "Deployment Tools" / yalnızca "Deployment Tools" | Optional. Its newer DISM can update Windows 11 24H2 and later; if installed, its `oscdimg` writes the ISO. / İsteğe bağlı. Yeni DISM, Windows 11 24H2 ve sonrasını güncelleyebilir; kuruluysa ISO'yu `oscdimg` yazar. | You / Siz | Proprietary, Microsoft Software License Terms / Tescilli, Microsoft lisans koşulları |
| Windows updates / Windows güncellemeleri, [Microsoft Update Catalog](https://www.catalog.update.microsoft.com) | Optional / İsteğe bağlı | cwb, only after you press the download button or set `latest_update` / cwb, yalnızca indirme düğmesine basarsanız ya da `latest_update` açıksa | Proprietary, Microsoft; the terms of your Windows license apply / Tescilli, Microsoft; Windows lisansınızın koşulları geçerlidir |
| [CarlUI](https://github.com/Carl00-mpeek/CarlUI) | Optional, on by default / İsteğe bağlı, varsayılan açık | cwb, the latest release from GitHub, unless you turn CarlUI off or choose your own file / cwb, GitHub'daki son sürümü; CarlUI'yi kapatırsanız ya da kendi dosyanızı seçerseniz indirmez | MIT |
| [ISLC](https://www.wagnardsoft.com/content/Download-Intelligent-standby-list-cleaner-ISLC-1048) (Intelligent standby list cleaner) | Optional / İsteğe bağlı | cwb, only if you turn on ISLC / cwb, yalnızca ISLC'yi açarsanız | Proprietary freeware, Wagnardsoft; the license is in its installation folder. cwb adds the original, unmodified installer to your ISO. / Tescilli, ücretsiz, Wagnardsoft; lisansı kurulum klasöründedir. cwb, orijinal ve değiştirilmemiş kurulum dosyasını ISO'nuza ekler. |
| [PowerShell 7](https://github.com/PowerShell/PowerShell) | Optional / İsteğe bağlı | cwb, the latest release from GitHub, only if you turn it on / cwb, GitHub'daki son sürümü, yalnızca açarsanız | MIT |
| [Visual C++ 2005-2022](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist), [DirectX June 2010](https://www.microsoft.com/download/details.aspx?id=8109) | Optional / İsteğe bağlı | cwb, from Microsoft, only if you turn it on / cwb, Microsoft'tan, yalnızca açarsanız | Proprietary, Microsoft Software License Terms, accepted silently during installation / Tescilli, Microsoft lisans koşulları, kurulumda sessizce kabul edilir |
| Drivers / Sürücüler: [NVIDIA](https://www.nvidia.com/drivers/nvidia-license/), [Microsoft Update Catalog](https://www.catalog.update.microsoft.com) | Optional / İsteğe bağlı | The new Windows, only for devices without a driver and only if you turn it on / Yeni Windows, yalnızca açarsanız ve yalnızca sürücüsü olmayan aygıtlar için | Proprietary, the maker of each device; the NVIDIA license is accepted silently. Not included in the ISO. / Tescilli, aygıtın üreticisi; NVIDIA lisansı sessizce kabul edilir. ISO'ya konmaz. |
| NVIDIA Control Panel / NVIDIA Denetim Masası, [Microsoft Store](https://apps.microsoft.com/detail/9NF8H0H7WMLT) | Optional, with the drivers / İsteğe bağlı, sürücülerle birlikte | The new Windows, if it has an NVIDIA card / Yeni Windows, NVIDIA kartı varsa | Proprietary, NVIDIA. Not included in the ISO. / Tescilli, NVIDIA. ISO'ya konmaz. |
| Browser you choose / Seçtiğiniz tarayıcı: [Firefox](https://www.mozilla.org/about/legal/terms/firefox/), [Chrome](https://www.google.com/chrome/terms/), [Brave](https://brave.com/terms-of-use/), [Opera, Opera GX](https://legal.opera.com/eula/computers/), [Vivaldi](https://vivaldi.com/privacy/vivaldi-end-user-license-agreement/) | Optional / İsteğe bağlı | You, in the new Windows, with the file on the desktop / Siz, yeni Windows'ta masaüstündeki dosyayla | The terms of each browser, linked on the left. Not included in the ISO. / Her tarayıcının soldaki bağlantıda yazan koşulları. ISO'ya konmaz. |
| Store apps you choose / Seçtiğiniz Store uygulamaları, [Microsoft Store](https://apps.microsoft.com) | Optional / İsteğe bağlı | You, in the new Windows, with CarlUI Tools / Siz, yeni Windows'ta CarlUI Tools ile | The terms of each app, shown on its Store page. Not included in the ISO. / Her uygulamanın Store sayfasındaki koşulları. ISO'ya konmaz. |

By building an ISO with cwb you accept the license terms of the software you use from this table. The ISO contains that software, so keep it for your own use and do not distribute it.

cwb ile ISO oluşturduğunuzda bu tablodan kullandığınız yazılımların lisans koşullarını kabul etmiş olursunuz. ISO bu yazılımları içerir; kendi kullanımınız içindir, dağıtmayın.

The values of the CarlUI - Performance power plan are based on the "Ultra Performance" plan of [Revision](https://revi.cc). No Revision files are included. cwb is not affiliated with Revision, Wagnardsoft or Microsoft.

CarlUI - Performance güç planının değerleri [Revision](https://revi.cc)'ın "Ultra Performance" planına dayanır. Revision dosyası içermez. cwb'nin Revision, Wagnardsoft ya da Microsoft ile bağlantısı yoktur.

cwb also runs tools that are already part of Windows (DISM, PowerShell, curl, reg). They are not distributed with it.

cwb ayrıca Windows'ta zaten bulunan araçları (DISM, PowerShell, curl, reg) çalıştırır. Bunlar cwb ile dağıtılmaz.

## Included in cwb.exe / cwb.exe içinde bulunanlar

You do not need to download these. They are open source Rust libraries built into the program, plus the fonts that come with `epaint_default_fonts`. Full license texts: [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

Bunları indirmeniz gerekmez. Programın içine derlenen açık kaynak Rust kütüphaneleri ve `epaint_default_fonts` ile gelen yazı tipleridir. Lisans metinlerinin tamamı: [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

| Library / Kütüphane | Version / Sürüm | License / Lisans |
|---|---|---|
| [Rust standard library](https://github.com/rust-lang/rust) | - | MIT OR Apache-2.0 |
| [ab_glyph](https://crates.io/crates/ab_glyph/0.2.32) | 0.2.32 | Apache-2.0 |
| [ab_glyph_rasterizer](https://crates.io/crates/ab_glyph_rasterizer/0.1.10) | 0.1.10 | Apache-2.0 |
| [accesskit](https://crates.io/crates/accesskit/0.17.1) | 0.17.1 | MIT OR Apache-2.0 |
| [accesskit_consumer](https://crates.io/crates/accesskit_consumer/0.26.0) | 0.26.0 | MIT OR Apache-2.0 |
| [accesskit_windows](https://crates.io/crates/accesskit_windows/0.24.1) | 0.24.1 | MIT OR Apache-2.0 |
| [accesskit_winit](https://crates.io/crates/accesskit_winit/0.23.1) | 0.23.1 | Apache-2.0 |
| [adler2](https://crates.io/crates/adler2/2.0.1) | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| [ahash](https://crates.io/crates/ahash/0.8.16) | 0.8.16 | MIT OR Apache-2.0 |
| [anstream](https://crates.io/crates/anstream/1.0.1) | 1.0.1 | MIT OR Apache-2.0 |
| [anstyle](https://crates.io/crates/anstyle/1.0.15) | 1.0.15 | MIT OR Apache-2.0 |
| [anstyle-parse](https://crates.io/crates/anstyle-parse/1.0.1) | 1.0.1 | MIT OR Apache-2.0 |
| [anstyle-query](https://crates.io/crates/anstyle-query/1.1.6) | 1.1.6 | MIT OR Apache-2.0 |
| [anstyle-wincon](https://crates.io/crates/anstyle-wincon/3.0.12) | 3.0.12 | MIT OR Apache-2.0 |
| [anyhow](https://crates.io/crates/anyhow/1.0.105) | 1.0.105 | MIT OR Apache-2.0 |
| [arboard](https://crates.io/crates/arboard/3.7.0) | 3.7.0 | MIT OR Apache-2.0 |
| [arrayvec](https://crates.io/crates/arrayvec/0.7.9) | 0.7.9 | MIT OR Apache-2.0 |
| [bitflags](https://crates.io/crates/bitflags/2.13.2) | 2.13.2 | MIT OR Apache-2.0 |
| [bytemuck](https://crates.io/crates/bytemuck/1.25.2) | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| [byteorder-lite](https://crates.io/crates/byteorder-lite/0.1.0) | 0.1.0 | Unlicense OR MIT |
| [cfg-if](https://crates.io/crates/cfg-if/1.0.5) | 1.0.5 | MIT OR Apache-2.0 |
| [chrono](https://crates.io/crates/chrono/0.4.45) | 0.4.45 | MIT OR Apache-2.0 |
| [clap](https://crates.io/crates/clap/4.6.10) | 4.6.10 | MIT OR Apache-2.0 |
| [clap_builder](https://crates.io/crates/clap_builder/4.6.10) | 4.6.10 | MIT OR Apache-2.0 |
| [clap_lex](https://crates.io/crates/clap_lex/1.1.2) | 1.1.2 | MIT OR Apache-2.0 |
| [clipboard-win](https://crates.io/crates/clipboard-win/5.5.0) | 5.5.0 | BSL-1.0 |
| [colorchoice](https://crates.io/crates/colorchoice/1.0.6) | 1.0.6 | MIT OR Apache-2.0 |
| [crc32fast](https://crates.io/crates/crc32fast/1.5.6) | 1.5.6 | MIT OR Apache-2.0 |
| [cursor-icon](https://crates.io/crates/cursor-icon/1.2.0) | 1.2.0 | MIT OR Apache-2.0 OR Zlib |
| [dpi](https://crates.io/crates/dpi/0.1.2) | 0.1.2 | Apache-2.0 AND MIT |
| [ecolor](https://crates.io/crates/ecolor/0.31.1) | 0.31.1 | MIT OR Apache-2.0 |
| [eframe](https://crates.io/crates/eframe/0.31.1) | 0.31.1 | MIT OR Apache-2.0 |
| [egui](https://crates.io/crates/egui/0.31.1) | 0.31.1 | MIT OR Apache-2.0 |
| [egui-winit](https://crates.io/crates/egui-winit/0.31.1) | 0.31.1 | MIT OR Apache-2.0 |
| [egui_glow](https://crates.io/crates/egui_glow/0.31.1) | 0.31.1 | MIT OR Apache-2.0 |
| [emath](https://crates.io/crates/emath/0.31.1) | 0.31.1 | MIT OR Apache-2.0 |
| [epaint](https://crates.io/crates/epaint/0.31.1) | 0.31.1 | MIT OR Apache-2.0 |
| [epaint_default_fonts](https://crates.io/crates/epaint_default_fonts/0.31.1) | 0.31.1 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 |
| [error-code](https://crates.io/crates/error-code/3.4.0) | 3.4.0 | BSL-1.0 |
| [fdeflate](https://crates.io/crates/fdeflate/0.3.7) | 0.3.7 | MIT OR Apache-2.0 |
| [flate2](https://crates.io/crates/flate2/1.1.11) | 1.1.11 | MIT OR Apache-2.0 |
| [foldhash](https://crates.io/crates/foldhash/0.1.5) | 0.1.5 | Zlib |
| [form_urlencoded](https://crates.io/crates/form_urlencoded/1.2.3) | 1.2.3 | MIT OR Apache-2.0 |
| [glow](https://crates.io/crates/glow/0.16.0) | 0.16.0 | MIT OR Apache-2.0 OR Zlib |
| [glutin](https://crates.io/crates/glutin/0.32.3) | 0.32.3 | Apache-2.0 |
| [glutin-winit](https://crates.io/crates/glutin-winit/0.5.0) | 0.5.0 | MIT |
| [glutin_egl_sys](https://crates.io/crates/glutin_egl_sys/0.7.1) | 0.7.1 | Apache-2.0 |
| [glutin_wgl_sys](https://crates.io/crates/glutin_wgl_sys/0.6.1) | 0.6.1 | Apache-2.0 |
| [hashbrown](https://crates.io/crates/hashbrown/0.15.5) | 0.15.5 | MIT OR Apache-2.0 |
| [icu_collections](https://crates.io/crates/icu_collections/2.4.0) | 2.4.0 | Unicode-3.0 |
| [icu_locale_core](https://crates.io/crates/icu_locale_core/2.4.0) | 2.4.0 | Unicode-3.0 |
| [icu_normalizer](https://crates.io/crates/icu_normalizer/2.4.0) | 2.4.0 | Unicode-3.0 |
| [icu_normalizer_data](https://crates.io/crates/icu_normalizer_data/2.4.0) | 2.4.0 | Unicode-3.0 |
| [icu_properties](https://crates.io/crates/icu_properties/2.4.0) | 2.4.0 | Unicode-3.0 |
| [icu_properties_data](https://crates.io/crates/icu_properties_data/2.4.0) | 2.4.0 | Unicode-3.0 |
| [icu_provider](https://crates.io/crates/icu_provider/2.4.0) | 2.4.0 | Unicode-3.0 |
| [idna](https://crates.io/crates/idna/1.1.0) | 1.1.0 | MIT OR Apache-2.0 |
| [idna_adapter](https://crates.io/crates/idna_adapter/1.2.2) | 1.2.2 | Apache-2.0 OR MIT |
| [image](https://crates.io/crates/image/0.25.10) | 0.25.10 | MIT OR Apache-2.0 |
| [immutable-chunkmap](https://crates.io/crates/immutable-chunkmap/2.1.8) | 2.1.8 | Apache-2.0 OR MIT |
| [is_terminal_polyfill](https://crates.io/crates/is_terminal_polyfill/1.70.2) | 1.70.2 | MIT OR Apache-2.0 |
| [itoa](https://crates.io/crates/itoa/1.0.19) | 1.0.19 | MIT OR Apache-2.0 |
| [libloading](https://crates.io/crates/libloading/0.8.9) | 0.8.9 | ISC |
| [litemap](https://crates.io/crates/litemap/0.8.3) | 0.8.3 | Unicode-3.0 |
| [lock_api](https://crates.io/crates/lock_api/0.4.14) | 0.4.14 | MIT OR Apache-2.0 |
| [log](https://crates.io/crates/log/0.4.35) | 0.4.35 | MIT OR Apache-2.0 |
| [memchr](https://crates.io/crates/memchr/2.8.4) | 2.8.4 | Unlicense OR MIT |
| [memoffset](https://crates.io/crates/memoffset/0.9.1) | 0.9.1 | MIT |
| [miniz_oxide](https://crates.io/crates/miniz_oxide/0.8.9) | 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| [miniz_oxide](https://crates.io/crates/miniz_oxide/0.9.1) | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| [moxcms](https://crates.io/crates/moxcms/0.8.1) | 0.8.1 | BSD-3-Clause OR Apache-2.0 |
| [nohash-hasher](https://crates.io/crates/nohash-hasher/0.2.0) | 0.2.0 | Apache-2.0 OR MIT |
| [num-traits](https://crates.io/crates/num-traits/0.2.19) | 0.2.19 | MIT OR Apache-2.0 |
| [once_cell](https://crates.io/crates/once_cell/1.21.4) | 1.21.4 | MIT OR Apache-2.0 |
| [once_cell_polyfill](https://crates.io/crates/once_cell_polyfill/1.70.2) | 1.70.2 | MIT OR Apache-2.0 |
| [owned_ttf_parser](https://crates.io/crates/owned_ttf_parser/0.25.1) | 0.25.1 | Apache-2.0 |
| [parking_lot](https://crates.io/crates/parking_lot/0.12.5) | 0.12.5 | MIT OR Apache-2.0 |
| [parking_lot_core](https://crates.io/crates/parking_lot_core/0.9.12) | 0.9.12 | MIT OR Apache-2.0 |
| [percent-encoding](https://crates.io/crates/percent-encoding/2.3.2) | 2.3.2 | MIT OR Apache-2.0 |
| [pin-project-lite](https://crates.io/crates/pin-project-lite/0.2.19) | 0.2.19 | Apache-2.0 OR MIT |
| [png](https://crates.io/crates/png/0.18.1) | 0.18.1 | MIT OR Apache-2.0 |
| [potential_utf](https://crates.io/crates/potential_utf/0.1.6) | 0.1.6 | Unicode-3.0 |
| [profiling](https://crates.io/crates/profiling/1.0.18) | 1.0.18 | MIT OR Apache-2.0 |
| [pxfm](https://crates.io/crates/pxfm/0.1.30) | 0.1.30 | BSD-3-Clause OR Apache-2.0 |
| [raw-window-handle](https://crates.io/crates/raw-window-handle/0.6.2) | 0.6.2 | MIT OR Apache-2.0 OR Zlib |
| [rfd](https://crates.io/crates/rfd/0.15.4) | 0.15.4 | MIT |
| [scopeguard](https://crates.io/crates/scopeguard/1.2.0) | 1.2.0 | MIT OR Apache-2.0 |
| [serde](https://crates.io/crates/serde/1.0.229) | 1.0.229 | MIT OR Apache-2.0 |
| [serde_core](https://crates.io/crates/serde_core/1.0.229) | 1.0.229 | MIT OR Apache-2.0 |
| [serde_json](https://crates.io/crates/serde_json/1.0.154) | 1.0.154 | MIT OR Apache-2.0 |
| [simd-adler32](https://crates.io/crates/simd-adler32/0.3.10) | 0.3.10 | MIT |
| [smallvec](https://crates.io/crates/smallvec/1.16.6) | 1.16.6 | MIT OR Apache-2.0 |
| [smol_str](https://crates.io/crates/smol_str/0.2.2) | 0.2.2 | MIT OR Apache-2.0 |
| [stable_deref_trait](https://crates.io/crates/stable_deref_trait/1.2.1) | 1.2.1 | MIT OR Apache-2.0 |
| [static_assertions](https://crates.io/crates/static_assertions/1.1.0) | 1.1.0 | MIT OR Apache-2.0 |
| [strsim](https://crates.io/crates/strsim/0.11.1) | 0.11.1 | MIT |
| [tinystr](https://crates.io/crates/tinystr/0.8.5) | 0.8.5 | Unicode-3.0 |
| [tracing](https://crates.io/crates/tracing/0.1.44) | 0.1.44 | MIT |
| [tracing-core](https://crates.io/crates/tracing-core/0.1.36) | 0.1.36 | MIT |
| [ttf-parser](https://crates.io/crates/ttf-parser/0.25.1) | 0.25.1 | MIT OR Apache-2.0 |
| [unicode-segmentation](https://crates.io/crates/unicode-segmentation/1.13.3) | 1.13.3 | MIT OR Apache-2.0 |
| [url](https://crates.io/crates/url/2.5.9) | 2.5.9 | MIT OR Apache-2.0 |
| [utf8_iter](https://crates.io/crates/utf8_iter/1.1.0) | 1.1.0 | Apache-2.0 OR MIT |
| [utf8parse](https://crates.io/crates/utf8parse/0.2.2) | 0.2.2 | Apache-2.0 OR MIT |
| [utf_types](https://crates.io/crates/utf_types/1.0.0) | 1.0.0 | Apache-2.0 OR MIT |
| [web-time](https://crates.io/crates/web-time/1.1.0) | 1.1.0 | MIT OR Apache-2.0 |
| [webbrowser](https://crates.io/crates/webbrowser/1.2.8) | 1.2.8 | MIT OR Apache-2.0 |
| [winapi](https://crates.io/crates/winapi/0.3.9) | 0.3.9 | MIT OR Apache-2.0 |
| [windows](https://crates.io/crates/windows/0.58.0) | 0.58.0 | MIT OR Apache-2.0 |
| [windows-core](https://crates.io/crates/windows-core/0.58.0) | 0.58.0 | MIT OR Apache-2.0 |
| [windows-link](https://crates.io/crates/windows-link/0.2.1) | 0.2.1 | MIT OR Apache-2.0 |
| [windows-link](https://crates.io/crates/windows-link/0.101.0) | 0.101.0 | MIT OR Apache-2.0 |
| [windows-result](https://crates.io/crates/windows-result/0.2.0) | 0.2.0 | MIT OR Apache-2.0 |
| [windows-strings](https://crates.io/crates/windows-strings/0.1.0) | 0.1.0 | MIT OR Apache-2.0 |
| [windows-sys](https://crates.io/crates/windows-sys/0.52.0) | 0.52.0 | MIT OR Apache-2.0 |
| [windows-sys](https://crates.io/crates/windows-sys/0.59.0) | 0.59.0 | MIT OR Apache-2.0 |
| [windows-sys](https://crates.io/crates/windows-sys/0.61.2) | 0.61.2 | MIT OR Apache-2.0 |
| [windows-sys](https://crates.io/crates/windows-sys/0.101.0) | 0.101.0 | MIT OR Apache-2.0 |
| [windows-targets](https://crates.io/crates/windows-targets/0.52.6) | 0.52.6 | MIT OR Apache-2.0 |
| [windows_x86_64_msvc](https://crates.io/crates/windows_x86_64_msvc/0.52.6) | 0.52.6 | MIT OR Apache-2.0 |
| [winit](https://crates.io/crates/winit/0.30.13) | 0.30.13 | Apache-2.0 |
| [writeable](https://crates.io/crates/writeable/0.6.4) | 0.6.4 | Unicode-3.0 |
| [yoke](https://crates.io/crates/yoke/0.8.4) | 0.8.4 | Unicode-3.0 |
| [zerocopy](https://crates.io/crates/zerocopy/0.8.66) | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| [zerofrom](https://crates.io/crates/zerofrom/0.1.8) | 0.1.8 | Unicode-3.0 |
| [zerotrie](https://crates.io/crates/zerotrie/0.2.5) | 0.2.5 | Unicode-3.0 |
| [zerovec](https://crates.io/crates/zerovec/0.11.9) | 0.11.9 | Unicode-3.0 |
| [zmij](https://crates.io/crates/zmij/1.0.23) | 1.0.23 | MIT |
