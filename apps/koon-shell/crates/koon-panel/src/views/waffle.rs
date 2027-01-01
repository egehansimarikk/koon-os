//! What the panels of the Waffle family say.

use koon_core::locale::text;
use slint::{ComponentHandle, Global};

use crate::Say;

pub fn fill<'a, W: ComponentHandle>(ui: &'a W)
where
    Say<'a>: Global<'a, W>,
{
    let say = ui.global::<Say>();
    say.set_back(text("Back", "Geri").into());
    say.set_settings(text("Settings", "Ayarlar").into());
    say.set_brightness(text("Brightness", "Parlaklık").into());
    say.set_volume(text("Volume", "Ses düzeyi").into());
    say.set_mute(text("Mute", "Sesi kapat").into());
    say.set_unmute(text("Unmute", "Sesi aç").into());
    say.set_previous(text("Previous", "Önceki").into());
    say.set_next(text("Next", "Sonraki").into());
    say.set_play(text("Play", "Çal").into());
    say.set_pause(text("Pause", "Duraklat").into());
    say.set_more(text("More", "Daha fazla").into());
    say.set_page_up(text("Previous page", "Önceki sayfa").into());
    say.set_page_down(text("Next page", "Sonraki sayfa").into());

    say.set_connected(text("Connected", "Bağlı").into());
    say.set_secured(text("Secured", "Güvenli").into());
    say.set_open(text("Not secured", "Güvenli değil").into());
    say.set_connect(text("Connect", "Bağlan").into());
    say.set_disconnect(text("Disconnect", "Bağlantıyı kes").into());
    say.set_pair(text("Pair", "Eşle").into());
    say.set_refresh(text("Refresh", "Yenile").into());
    say.set_more_internet(text("More Internet settings", "Diğer internet ayarları").into());
    say.set_more_bluetooth(text("More Bluetooth settings", "Diğer Bluetooth ayarları").into());
    say.set_more_volume(text("More volume settings", "Diğer ses ayarları").into());
    say.set_sound_output(text("Sound output", "Ses çıkışı").into());
    say.set_sound_input(text("Sound input", "Ses girişi").into());
    say.set_output_device(text("Output device", "Çıkış aygıtı").into());
    say.set_input_device(text("Input device", "Giriş aygıtı").into());
    say.set_effects(text("Sound effects", "Ses efektleri").into());
    say.set_off(text("Off", "Kapalı").into());
    say.set_mixer(text("Volume mixer", "Ses karıştırıcı").into());
    say.set_eyes(text("Eye protection", "Göz koruması").into());
    say.set_night(text("Night light", "Gece ışığı").into());
    say.set_automatic(text("Automatic", "Otomatik").into());
    say.set_now(text("Enable now", "Şimdi aç").into());
    say.set_now_hint(
        text(
            "More comfortable viewing at night",
            "Gece gözü daha az yorar",
        )
        .into(),
    );
    say.set_intensity(text("Intensity", "Yoğunluk").into());
    say.set_intensity_hint(text("Adjust the color temperature", "Renk sıcaklığını ayarla").into());
    say.set_flash(
        text(
            "Anti-flashbang (experimental)",
            "Parlama önleyici (deneysel)",
        )
        .into(),
    );
    say.set_enable(text("Enable", "Aç").into());
    say.set_flash_hint(
        text(
            "Balance brightness based on content",
            "Parlaklığı içeriğe göre dengele",
        )
        .into(),
    );

    say.set_notifications(text("Notifications", "Bildirimler").into());
    say.set_nothing_new(text("No new notifications", "Yeni bildirim yok").into());
    say.set_one_more(text("notification", "bildirim").into());
    say.set_many_more(text("notifications", "bildirim").into());
    say.set_silent(text("Do not disturb", "Rahatsız etme").into());
    say.set_clear(text("Clear all", "Tümünü temizle").into());
    say.set_fold(text("Calendar", "Takvim").into());
    say.set_shorter(text("5 minutes less", "5 dakika azalt").into());
    say.set_longer(text("5 minutes more", "5 dakika artır").into());
    say.set_focusing(text("Focusing", "Odaklanılıyor").into());
    say.set_focus(text("Focus", "Odaklan").into());
    say.set_end_focus(text("End session", "Oturumu bitir").into());
    say.set_this_month(text("This month", "Bu ay").into());

    say.set_search_apps(text("Search for apps", "Uygulama ara").into());
    say.set_pinned(text("Pinned", "Sabitlenenler").into());
    say.set_all(text("All", "Tümü").into());
    say.set_nothing_found(text("Nothing found", "Bir şey bulunamadı").into());
    say.set_power(text("Power", "Güç").into());
    say.set_account(text("Account", "Hesap").into());
    say.set_close(text("Close", "Kapat").into());
    say.set_on_all_desktops(text("Show on all desktops", "Tüm masaüstlerinde göster").into());
    say.set_cancel(text("Cancel", "İptal").into());
}
