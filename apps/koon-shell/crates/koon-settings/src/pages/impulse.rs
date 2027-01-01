//! Shell preferences, grouped like the reference settings pages.
use super::*;
use koon_core::impulse::{Activation, activation};
use koon_core::{
    hyprland,
    impulse::{self, DEFAULTS, Options, Value},
};
use std::{collections::HashMap, io};

const EFFECTS: [(&str, u32, u32, u32); 7] = [
    ("effects.rounding", 18, 0, 64),
    ("effects.border", 1, 0, 8),
    ("effects.gaps_in", 4, 0, 48),
    ("effects.gaps_out", 5, 0, 64),
    ("effects.shadow_range", 20, 0, 64),
    ("effects.blur_size", 10, 1, 16),
    ("effects.blur_passes", 3, 1, 3),
];
const SHADOW: &str = "effects.shadow";

pub fn effects() -> HashMap<String, String> {
    let ini = std::fs::read_to_string(hyprland::ini_path()).unwrap_or_default();
    EFFECTS
        .iter()
        .map(|e| e.0)
        .chain([SHADOW])
        .filter_map(|key| {
            Some((
                key.to_owned(),
                hyprland::get(&ini, "effects", key.strip_prefix("effects.")?)?,
            ))
        })
        .collect()
}
pub fn save(key: &str, raw: &str) -> io::Result<()> {
    if let Some(name) = key.strip_prefix("effects.") {
        if !(key == SHADOW && raw.parse::<bool>().is_ok()
            || EFFECTS.iter().any(|&(k, _, lo, hi)| {
                key == k && raw.parse::<u32>().is_ok_and(|v| (lo..=hi).contains(&v))
            }))
        {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, key.to_owned()));
        }
        return hyprland::update(&[("effects", name, raw)]);
    }
    Options::save(key, impulse::parse(key, raw)?)?;
    Ok(())
}
fn section(key: &str) -> Page {
    match key.split('.').next().unwrap_or_default() {
        "panelFamily" => Page::Quick,
        "appearance" if key.starts_with("appearance.wallpaperTheming.") => Page::Advanced,
        "appearance" if key.starts_with("appearance.fonts.") => Page::Interface,
        "appearance" => Page::Quick,
        "audio" | "battery" | "language" | "policies" | "sounds" | "time" | "workSafety" => {
            Page::General
        }
        "bar" | "tray" => Page::Bar,
        "waffles" if key.starts_with("waffles.bar.") => Page::Bar,
        "background" => Page::Background,
        "search" if key.starts_with("search.imageSearch.") => Page::Interface,
        "ai" | "apps" | "media" | "networking" | "resources" | "musicRecognition"
        | "screenRecord" | "screenSnip" | "search" | "updates" => Page::Services,
        "hacks" | "conflictKiller" => Page::Advanced,
        "dock" => Page::Dock,
        _ => Page::Interface,
    }
}
fn label(id: &str) -> String {
    if id == "panelFamily" {
        return strings::SHELL_FAMILY.get().into();
    }
    if id == "language.ui" {
        return strings::LANGUAGE.get().into();
    }
    if strings::turkish() {
        let tr = match id {
            "appearance" => "Görünüm",
            "extraBackgroundTint" => "Ek arka plan rengi",
            "fakeScreenRounding" => "Ekran köşelerini yuvarla",
            "enable" => "Etkinleştir",
            "bottom" => "Alta yerleştir",
            "vertical" => "Dikey",
            "cornerStyle" => "Köşe biçimi",
            "bar" => "Çubuk",
            "battery" => "Pil",
            "notifications" => "Bildirimler",
            "policies" => "İzinler",
            "time" => "Zaman",
            "sounds" => "Sesler",
            "tray" => "Sistem tepsisi",
            "apps" => "Uygulamalar",
            "timeout" => "Zaman aşımı",
            "shadow" => "Gölge",
            "rounding" => "Köşe yarıçapı",
            "border" => "Kenarlık",
            "shadow_range" => "Gölge genişliği",
            "blur_size" => "Bulanıklık",
            "blur_passes" => "Bulanıklık geçişleri",
            "gaps_in" => "İç boşluk",
            "gaps_out" => "Dış boşluk",
            "bar.weather" => "Hava durumu",
            "city" => "Şehir",
            "appearance.palette" => "Renk paleti",
            "accentColor" => "Vurgu rengi",
            "type" => "Tür",
            "appearance.transparency" => "Şeffaflık",
            "backgroundTransparency" => "Arka plan şeffaflığı",
            "contentTransparency" => "İçerik şeffaflığı",
            "appearance.fonts" => "Yazı tipleri",
            "pinnedItems" => "Sabitlenen öğeler",
            "pinnedApps" => "Sabitlenen uygulamalar",
            "height" => "Yükseklik",
            "monochromeIcons" => "Tek renkli simgeler",
            "hoverRegionHeight" => "Kenardaki duyarlı alanın yüksekliği",
            "pinnedOnStartup" => "Başlangıçta sabit",
            "hoverToReveal" => "Alt kenara gelince göster",
            "ignoredAppRegexes" => "Gösterilmeyen uygulamalar (düzenli ifade)",
            "showNumber" => "Numarayı göster",
            "bar.workspaces" => "Çalışma alanları",
            "shown" => "Gösterilen sayı",
            "bar.autoHide" => "Otomatik gizle",
            "format" => "Saat biçimi",
            "secondPrecision" => "Saniyeleri göster",
            "overview" => "Genel bakış",
            "columns" => "Sütunlar",
            "rows" => "Satırlar",
            "scale" => "Ölçek",
            "lock" => "Kilit ekranı",
            "language" => "Dil",
            "language.translator" => "Çeviri",
            "ai" => "Yapay zekâ",
            "systemPrompt" => "Sistem iletisi",
            "resources" => "Kaynaklar",
            "search" => "Arama",
            "updates" => "Güncellemeler",
            "updateInterval" => "Güncelleme aralığı",
            _ => "",
        };
        if !tr.is_empty() {
            return tr.into();
        }
    }
    let mut title = String::new();
    let mut last = false;
    for c in id.chars() {
        if c == '.' {
            title.push_str("  /  ");
            last = false;
            continue;
        }
        if c == '_' || c == '-' {
            title.push(' ');
            last = false;
            continue;
        }
        if last && c.is_uppercase() {
            title.push(' ');
        }
        title.push(if title.is_empty() || title.ends_with("  ") {
            c.to_ascii_uppercase()
        } else {
            c
        });
        last = c.is_lowercase();
    }
    title
}

fn choices(key: &str) -> &'static [(&'static str, &'static str)] {
    match key {
        "bar.topLeftIcon" => &[("spark", "✦"), ("heart", "♥"), ("koon", "Kōon")],
        "panelFamily" => &[("ii", "Illogical Impulse"), ("waffle", "Waffle")],
        "appearance.palette.type" => &[
            ("auto", "Auto"),
            ("scheme-content", "Content"),
            ("scheme-expressive", "Expressive"),
            ("scheme-fidelity", "Fidelity"),
            ("scheme-fruit-salad", "Fruit salad"),
            ("scheme-monochrome", "Mono"),
            ("scheme-neutral", "Neutral"),
            ("scheme-rainbow", "Rainbow"),
            ("scheme-tonal-spot", "Tonal spot"),
        ],
        "language.ui" => &[("auto", "Auto"), ("tr", "Türkçe"), ("en", "English")],
        "policies.ai" => &[("0", "Off"), ("1", "Online + local"), ("2", "Local only")],
        "bar.cornerStyle" => &[("0", "Normal"), ("1", "Floating"), ("2", "Round")],
        "background.widgets.clock.style" => &[("cookie", "Cookie"), ("digital", "Digital")],
        _ => &[],
    }
}

fn control(app: &App, page: &mut Form, key: &'static str, default: &Value, current: &Value) {
    match activation(key) {
        Activation::Stored => page.hint(strings::STORE_ONLY.get()),
        Activation::Startup => page.hint(strings::APPLY_START.get()),
        Activation::OnUse => page.hint(strings::APPLY_USE.get()),
        Activation::Partial => page.hint(strings::PARTIAL.get()),
        Activation::Reload => (),
    }
    let name = key.rsplit('.').next().unwrap_or(key);
    let title = label(if key == "language.ui" { key } else { name });
    let value = impulse::display(current);
    let raw = app
        .drafts
        .get(key)
        .cloned()
        .unwrap_or_else(|| value.clone());
    if let Some(on) = current.as_bool() {
        page.toggle(&title, on, move |on| {
            Message::SaveOption(key, on.to_string())
        });
    } else if !choices(key).is_empty() {
        let opts = choices(key)
            .iter()
            .map(|&(k, label)| option(label, k == value, Message::SaveOption(key, k.to_owned())));
        page.choose(
            if key == "panelFamily" {
                RowKind::Tiles
            } else {
                RowKind::Chips
            },
            &title,
            opts,
        );
    } else {
        let factory = impulse::display(default);
        let invalid = if key.starts_with("effects.") {
            !EFFECTS.iter().any(|&(k, _, lo, hi)| {
                key == k && raw.parse::<u32>().is_ok_and(|v| (lo..=hi).contains(&v))
            })
        } else {
            impulse::parse(key, &raw).is_err()
        };
        let submit = (!invalid && raw != value).then(|| Message::SaveOption(key, raw.clone()));
        let mut buttons = vec![Button::tonal(strings::APPLY.get(), submit.clone())];
        if value != factory {
            buttons.push(Button::outlined(
                strings::RESTORE_VALUE.get(),
                Some(Message::SaveOption(key, factory.clone())),
            ));
        }
        page.field(
            Field {
                title,
                detail: if current.is_array() { "JSON" } else { "" },
                width: if current.is_number() { 128. } else { 0. },
                text: raw,
                placeholder: factory,
                invalid,
                submit,
                buttons,
                ..Default::default()
            },
            move |s| Message::Draft(key, s),
        );
    }
}

/// The options whose names begin with `prefix`, for a page that has more than
/// those.
pub fn options(app: &App, page: &mut Form, prefix: &str, except: &[&str]) {
    for (key, default) in DEFAULTS.iter() {
        if key.starts_with(prefix) && !except.contains(&key.as_str()) {
            control(app, page, key, default, app.config.impulse.value(key));
        }
    }
}

pub fn form(app: &App, page: &mut Form) {
    let query = app.filter.to_lowercase();
    page.card("");
    page.field(
        Field {
            text: app.filter.clone(),
            placeholder: strings::FIND_OPTION.get().into(),
            ..Default::default()
        },
        Message::Filter,
    );
    page.toggle(
        strings::FILTER_INACTIVE.get(),
        app.deferred,
        Message::Deferred,
    );
    let matches = |k: &str| {
        if app.deferred && activation(k) == Activation::Reload {
            return false;
        }
        query.is_empty()
            || k.to_lowercase().contains(&query)
            || label(k).to_lowercase().contains(&query)
            || label(k.rsplit('.').next().unwrap_or(k))
                .to_lowercase()
                .contains(&query)
    };
    if app.page == Page::Quick && matches("panelFamily") {
        control(
            app,
            page,
            "panelFamily",
            &DEFAULTS["panelFamily"],
            app.config.impulse.value("panelFamily"),
        );
    }
    if app.page == Page::Advanced && !app.deferred {
        page.card(strings::EFFECTS.get());
        for (key, n, lo, hi) in EFFECTS {
            if !matches(key) {
                continue;
            }
            let v = app
                .effects
                .get(key)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(n)
                .clamp(lo, hi);
            control(app, page, key, &n.into(), &v.into());
        }
        if matches(SHADOW) {
            control(
                app,
                page,
                SHADOW,
                &true.into(),
                &Value::Bool(app.effects.get(SHADOW).is_none_or(|s| s != "false")),
            );
        }
    }
    let mut last = "";
    for (key, default) in DEFAULTS.iter() {
        let key = key.as_str();
        if key == "panelFamily" || !matches(key) {
            continue;
        }
        let shortcut = match app.page {
            Page::Quick => matches!(
                key,
                "bar.cornerStyle"
                    | "bar.bottom"
                    | "bar.vertical"
                    | "policies.weeb"
                    | "cheatsheet.superKey"
            ),
            Page::Services => key.starts_with("bar.weather."),
            _ => false,
        };
        if section(key) != app.page && !shortcut {
            continue;
        }
        let group = key.rsplit_once('.').map_or(key, |(g, _)| g);
        if group != last {
            page.card(&label(group));
            last = group;
        }
        if key == "background.wallpaperPath" {
            page.hint(strings::PARTIAL.get());
            super::wallpaper(app, page);
        } else {
            control(app, page, key, default, app.config.impulse.value(key));
        }
    }
    if app.page == Page::Quick && matches("background.wallpaperPath") {
        page.card(strings::WALLPAPER.get());
        page.hint(strings::PARTIAL.get());
        super::wallpaper(app, page);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_have_routes_and_round_trip() {
        for (key, v) in DEFAULTS.iter() {
            let page = section(key);
            assert!(Page::ALL[..7].contains(&page) || page == Page::Dock);
            let list = choices(key);
            for (raw, _) in list {
                impulse::parse(key, raw).unwrap();
            }
            assert!(list.is_empty() || list.iter().any(|&(k, _)| k == impulse::display(v)));
        }
        assert!(save("effects.blur_passes", "0").is_err());
        assert!(save("effects.unknown", "1").is_err());
    }
}
