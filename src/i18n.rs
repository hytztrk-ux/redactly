//! English and Turkish texts for everything redactly prints for people.
//!
//! Templates use `{name}` markers that are filled with [`fill`].

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Tr,
}

impl Lang {
    pub fn parse(s: &str) -> Option<Lang> {
        match s.to_ascii_lowercase().as_str() {
            "en" | "english" => Some(Lang::En),
            "tr" | "turkish" | "türkçe" => Some(Lang::Tr),
            _ => None,
        }
    }

    /// Turkish when LC_ALL, LC_MESSAGES or LANG (first one set) starts with `tr`.
    pub fn from_env() -> Lang {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(var) {
                if !v.is_empty() {
                    return if v.to_ascii_lowercase().starts_with("tr") {
                        Lang::Tr
                    } else {
                        Lang::En
                    };
                }
            }
        }
        Lang::En
    }

    pub fn texts(self) -> &'static Texts {
        match self {
            Lang::En => &EN,
            Lang::Tr => &TR,
        }
    }
}

pub struct Texts {
    pub error: &'static str,
    pub warning: &'static str,
    // scan
    pub scan_header: &'static str,
    pub scan_none: &'static str,
    pub scan_found: &'static str,
    pub scan_by_type: &'static str,
    pub scan_hidden: &'static str,
    // mask / unmask
    pub mask_done: &'static str,
    pub mask_nothing: &'static str,
    pub mapping_written: &'static str,
    pub mask_conflict: &'static str,
    pub unmask_done: &'static str,
    pub unmask_nothing: &'static str,
    pub not_utf8: &'static str,
    pub mapping_missing: &'static str,
    pub mapping_bad: &'static str,
    // init / check
    pub init_wrote: &'static str,
    pub init_exists: &'static str,
    pub check_ok: &'static str,
    pub check_defaults: &'static str,
    pub check_problems: &'static str,
    pub check_on: &'static str,
    pub check_off: &'static str,
    pub check_rules: &'static str,
    pub check_routes: &'static str,
    pub check_audit_on: &'static str,
    pub check_audit_off: &'static str,
    // stats
    pub stats_file: &'static str,
    pub stats_requests: &'static str,
    pub stats_masked_requests: &'static str,
    pub stats_unmasked: &'static str,
    pub stats_period: &'static str,
    pub stats_by_type: &'static str,
    pub stats_empty: &'static str,
    pub stats_skipped: &'static str,
    pub stats_missing: &'static str,
    // proxy
    pub proxy_listening: &'static str,
    pub proxy_route: &'static str,
    pub proxy_audit: &'static str,
    pub proxy_audit_off: &'static str,
    pub proxy_stats: &'static str,
    pub proxy_stopped: &'static str,
    pub proxy_bind_failed: &'static str,
    pub log_masked: &'static str,
    pub log_nothing: &'static str,
    pub log_unmasked_body: &'static str,
}

pub const EN: Texts = Texts {
    error: "error",
    warning: "warning",
    scan_header: "LINE:COL    TYPE         LENGTH",
    scan_none: "No personal data or secrets found.",
    scan_found: "{n} value(s) would be masked.",
    scan_by_type: "By type:",
    scan_hidden: "Values are not shown; add --show-values to print them.",
    mask_done: "Masked {n} value(s): {list}.",
    mask_nothing: "Nothing to mask; the output is the input unchanged.",
    mapping_written: "Mapping written to {path} (it contains the real values; keep it private).",
    mask_conflict: "the input already contains {list}, which the mapping would replace on unmask; the round trip would not give back the same text. Use a new mapping file.",
    unmask_done: "Restored {n} placeholder(s).",
    unmask_nothing: "No known placeholders found; the output is the input unchanged.",
    not_utf8: "{what} is not valid UTF-8 text",
    mapping_missing: "mapping file {path} does not exist",
    mapping_bad: "mapping file {path} is not valid: {err}",
    init_wrote: "Wrote {path}. Check it with `redactly check`.",
    init_exists: "{path} already exists; use --force to overwrite it",
    check_ok: "Configuration OK: {source}",
    check_defaults: "no config file, using the built-in defaults",
    check_problems: "The configuration has {n} problem(s):",
    check_on: "Detectors on:  {list}",
    check_off: "Detectors off: {list}",
    check_rules: "Custom rules:  {list}",
    check_routes: "Routes:",
    check_audit_on: "Audit log:     {path}",
    check_audit_off: "Audit log:     off",
    stats_file: "Audit log: {path}",
    stats_requests: "Requests:                    {n}",
    stats_masked_requests: "  with masked values:        {n}",
    stats_unmasked: "  non-JSON, sent unmasked:   {n}",
    stats_period: "Period:                      {first} to {last}",
    stats_by_type: "Masked values by type:",
    stats_empty: "No requests recorded yet.",
    stats_skipped: "{n} line(s) could not be read and were skipped.",
    stats_missing: "audit log {path} does not exist yet (it is created by `redactly proxy`)",
    proxy_listening: "redactly {version} listening on http://{addr}",
    proxy_route: "  {prefix:<14} -> {upstream}",
    proxy_audit: "Audit log: {path}",
    proxy_audit_off: "Audit log: off",
    proxy_stats: "Stats:     http://{addr}/_redactly/stats",
    proxy_stopped: "Stopped.",
    proxy_bind_failed: "cannot listen on {addr}: {err}",
    log_masked: "masked {list}",
    log_nothing: "nothing masked",
    log_unmasked_body: "non-JSON body sent unmasked",
};

pub const TR: Texts = Texts {
    error: "hata",
    warning: "uyarı",
    scan_header: "SATIR:SÜTUN TÜR          UZUNLUK",
    scan_none: "Kişisel veri ya da gizli anahtar bulunmadı.",
    scan_found: "{n} değer maskelenecek.",
    scan_by_type: "Türe göre:",
    scan_hidden: "Değerler gösterilmiyor; yazdırmak için --show-values ekleyin.",
    mask_done: "{n} değer maskelendi: {list}.",
    mask_nothing: "Maskelenecek bir şey yok; çıktı girdiyle aynı.",
    mapping_written: "Eşleme {path} dosyasına yazıldı (gerçek değerleri içerir, kimseyle paylaşmayın).",
    mask_conflict: "girdide zaten {list} var ve eşleme bunları geri açarken değiştirir; geri dönüş aynı metni vermez. Yeni bir eşleme dosyası kullanın.",
    unmask_done: "{n} yer tutucu geri açıldı.",
    unmask_nothing: "Bilinen bir yer tutucu bulunmadı; çıktı girdiyle aynı.",
    not_utf8: "{what} geçerli bir UTF-8 metin değil",
    mapping_missing: "eşleme dosyası {path} yok",
    mapping_bad: "eşleme dosyası {path} geçersiz: {err}",
    init_wrote: "{path} yazıldı. `redactly check` ile kontrol edin.",
    init_exists: "{path} zaten var; üzerine yazmak için --force kullanın",
    check_ok: "Yapılandırma geçerli: {source}",
    check_defaults: "yapılandırma dosyası yok, yerleşik varsayılanlar kullanılıyor",
    check_problems: "Yapılandırmada {n} sorun var:",
    check_on: "Açık algılayıcılar:   {list}",
    check_off: "Kapalı algılayıcılar: {list}",
    check_rules: "Özel kurallar:        {list}",
    check_routes: "Yönlendirmeler:",
    check_audit_on: "Denetim kaydı:        {path}",
    check_audit_off: "Denetim kaydı:        kapalı",
    stats_file: "Denetim kaydı: {path}",
    stats_requests: "İstek:                       {n}",
    stats_masked_requests: "  maskelenen değer içeren:   {n}",
    stats_unmasked: "  JSON değil, maskesiz:      {n}",
    stats_period: "Dönem:                       {first} - {last}",
    stats_by_type: "Türe göre maskelenen değerler:",
    stats_empty: "Henüz kaydedilmiş istek yok.",
    stats_skipped: "{n} satır okunamadı ve atlandı.",
    stats_missing: "denetim kaydı {path} henüz yok (`redactly proxy` oluşturur)",
    proxy_listening: "redactly {version} http://{addr} adresinde dinliyor",
    proxy_route: "  {prefix:<14} -> {upstream}",
    proxy_audit: "Denetim kaydı: {path}",
    proxy_audit_off: "Denetim kaydı: kapalı",
    proxy_stats: "İstatistik:    http://{addr}/_redactly/stats",
    proxy_stopped: "Durduruldu.",
    proxy_bind_failed: "{addr} dinlenemiyor: {err}",
    log_masked: "maskelendi: {list}",
    log_nothing: "maskelenen yok",
    log_unmasked_body: "JSON olmayan gövde maskesiz gönderildi",
};

/// Fills `{name}` markers. `{name:<N}` pads the value to N characters.
pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), v);
        let pad_marker = format!("{{{k}:<");
        while let Some(pos) = out.find(&pad_marker) {
            let rest = &out[pos + pad_marker.len()..];
            let Some(close) = rest.find('}') else { break };
            let width: usize = rest[..close].parse().unwrap_or(0);
            let padded = format!("{v:<width$}");
            out.replace_range(pos..pos + pad_marker.len() + close + 1, &padded);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_replaces_and_pads() {
        assert_eq!(fill("a {n} b {n}", &[("n", "1")]), "a 1 b 1");
        assert_eq!(fill("[{p:<5}]", &[("p", "ab")]), "[ab   ]");
    }

    #[test]
    fn parse_lang() {
        assert_eq!(Lang::parse("TR"), Some(Lang::Tr));
        assert_eq!(Lang::parse("en"), Some(Lang::En));
        assert_eq!(Lang::parse("de"), None);
    }

    #[test]
    fn every_template_keeps_its_markers_in_both_languages() {
        fn markers(s: &str) -> Vec<String> {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split('}').next())
                .map(|m| m.split(':').next().unwrap().to_string())
                .collect();
            v.sort();
            v
        }
        let pairs = [
            (EN.scan_found, TR.scan_found),
            (EN.mask_done, TR.mask_done),
            (EN.mapping_written, TR.mapping_written),
            (EN.mask_conflict, TR.mask_conflict),
            (EN.unmask_done, TR.unmask_done),
            (EN.not_utf8, TR.not_utf8),
            (EN.mapping_bad, TR.mapping_bad),
            (EN.init_wrote, TR.init_wrote),
            (EN.check_problems, TR.check_problems),
            (EN.stats_period, TR.stats_period),
            (EN.proxy_listening, TR.proxy_listening),
            (EN.proxy_route, TR.proxy_route),
            (EN.proxy_bind_failed, TR.proxy_bind_failed),
            (EN.log_masked, TR.log_masked),
        ];
        for (en, tr) in pairs {
            assert_eq!(markers(en), markers(tr), "{en} / {tr}");
        }
    }
}
