//! Windows'un arayuz dilleri ve adlari.

use crate::lang::t;

/// Kod, Turkce ad, Ingilizce ad.
const LANGUAGES: &[(&str, &str, &str)] = &[
    ("tr-TR", "Türkçe", "Turkish"),
    ("en-US", "İngilizce (ABD)", "English (United States)"),
    (
        "en-GB",
        "İngilizce (Birleşik Krallık)",
        "English (United Kingdom)",
    ),
    ("de-DE", "Almanca", "German"),
    ("ar-SA", "Arapça", "Arabic"),
    ("bg-BG", "Bulgarca", "Bulgarian"),
    ("cs-CZ", "Çekçe", "Czech"),
    ("zh-CN", "Çince (Basitleştirilmiş)", "Chinese (Simplified)"),
    ("zh-TW", "Çince (Geleneksel)", "Chinese (Traditional)"),
    ("da-DK", "Danca", "Danish"),
    ("et-EE", "Estonca", "Estonian"),
    ("fi-FI", "Fince", "Finnish"),
    ("fr-FR", "Fransızca", "French"),
    ("fr-CA", "Fransızca (Kanada)", "French (Canada)"),
    ("nl-NL", "Felemenkçe", "Dutch"),
    ("hr-HR", "Hırvatça", "Croatian"),
    ("he-IL", "İbranice", "Hebrew"),
    ("es-ES", "İspanyolca (İspanya)", "Spanish (Spain)"),
    ("es-MX", "İspanyolca (Meksika)", "Spanish (Mexico)"),
    ("sv-SE", "İsveççe", "Swedish"),
    ("it-IT", "İtalyanca", "Italian"),
    ("ja-JP", "Japonca", "Japanese"),
    ("ko-KR", "Korece", "Korean"),
    ("lv-LV", "Letonca", "Latvian"),
    ("lt-LT", "Litvanca", "Lithuanian"),
    ("pl-PL", "Lehçe", "Polish"),
    ("hu-HU", "Macarca", "Hungarian"),
    ("nb-NO", "Norveççe", "Norwegian"),
    ("pt-BR", "Portekizce (Brezilya)", "Portuguese (Brazil)"),
    ("pt-PT", "Portekizce (Portekiz)", "Portuguese (Portugal)"),
    ("ro-RO", "Rumence", "Romanian"),
    ("ru-RU", "Rusça", "Russian"),
    ("sr-Latn-RS", "Sırpça (Latin)", "Serbian (Latin)"),
    ("sk-SK", "Slovakça", "Slovak"),
    ("sl-SI", "Slovence", "Slovenian"),
    ("th-TH", "Tayca", "Thai"),
    ("uk-UA", "Ukraynaca", "Ukrainian"),
    ("el-GR", "Yunanca", "Greek"),
];

pub fn codes() -> Vec<String> {
    LANGUAGES.iter().map(|l| l.0.to_string()).collect()
}

/// Dilin arayuzde gosterilen adi; listede yoksa kodu.
pub fn name(code: &str) -> String {
    match LANGUAGES.iter().find(|l| l.0.eq_ignore_ascii_case(code)) {
        Some((_, tr, en)) => t(tr, en).to_string(),
        None => code.to_string(),
    }
}
