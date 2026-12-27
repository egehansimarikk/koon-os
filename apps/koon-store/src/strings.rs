//! Every sentence the app shows, by key, per language.
//!
//! Slint asks for a string with `Strings.t("key")` (see `ui/components.slint`)
//! and Rust code calls [`tr`] or [`tf`], so a new language is one more table
//! here: add it to [`table`] and nothing else changes. A key missing from a
//! table falls back to English, and a key missing from English shows as
//! itself, except a key ending in `.action`: that one is an optional button
//! label, and missing means "no button". Strings of the shared Material
//! components (`koon-m3`: "Close", "Cancel", …) come from `koon-i18n` and are
//! not repeated here.

use koon_i18n::Lang;

type Table = &'static [(&'static str, &'static str)];

const EN: Table = &[
    ("app.title", "Kōon Store"),
    // navigation
    ("nav.discover", "Discover"),
    ("nav.koon", "Kōon Apps"),
    ("koon.title", "Kōon Apps"),
    ("nav.categories", "Categories"),
    ("nav.installed", "Installed"),
    ("nav.settings", "Settings"),
    // sources
    ("source.koon", "Kōon"),
    ("source.flathub", "Flathub"),
    // search
    ("search.placeholder", "Search Kōon apps and Flathub"),
    ("search.label", "Search apps"),
    ("search.clear", "Clear search"),
    ("search.title", "Results for “{query}”"),
    // actions
    ("action.install", "Install"),
    ("action.installed", "Installed"),
    ("action.update", "Update"),
    ("action.update_all", "Update all"),
    ("action.check_updates", "Check for updates"),
    ("action.open", "Open"),
    ("action.uninstall", "Uninstall"),
    ("action.back", "Back"),
    ("action.cancel", "Cancel"),
    ("action.website", "Website"),
    ("action.apply", "Apply"),
    ("action.reset_default", "Reset to default"),
    ("action.clear_cache", "Clear cache"),
    ("action.download_package", "Download package"),
    ("action.unavailable", "Not available"),
    ("action.waiting", "Waiting…"),
    ("action.installing", "Installing…"),
    ("action.updating", "Updating…"),
    ("action.removing", "Removing…"),
    // pages
    ("app.system", "System"),
    ("discover.koon", "From the Kōon ecosystem"),
    ("discover.koon_hint", "Apps made for Kōon OS"),
    ("discover.see_all", "See all"),
    ("discover.popular", "Popular on Flathub"),
    ("discover.popular_hint", "What other people install most"),
    ("koon.intro", "Apps made for Kōon OS, installed in your home folder without a password."),
    // the built-in Kōon apps
    ("builtin.prism.summary", "A fast, private web browser with a built-in content shield"),
    ("builtin.neiro.summary", "A native YouTube Music client for the Linux desktop"),
    ("builtin.nocturne.summary", "A native Deezer desktop client with a 10-band equalizer"),
    ("builtin.koondsp.summary", "Parametric equalizer with automatic headphone correction"),
    ("builtin.koon-notes.summary", "Fast, lightweight Markdown notes for Kōon OS"),
    ("builtin.koon-apps.summary", "Kōon Hub, Audio, Wall, Clip, Capture, Perf and Welcome in one download"),
    ("categories.pick", "Pick a category to see its apps on Flathub."),
    ("installed.up_to_date", "Everything is up to date."),
    ("updates.none", "Installed apps"),
    ("updates.one", "1 update available"),
    ("updates.many", "{n} updates available"),
    // states of a list: loading, 2 not set up, 3 offline, 4 failed, 5 empty
    ("state.loading", "Loading…"),
    ("state.koon.2.title", "No Kōon app source"),
    ("state.koon.2.text", "Reset the Kōon apps source to its default in Settings; Flathub works without it."),
    ("state.koon.2.action", "Open Settings"),
    ("state.koon.3.title", "Can't reach the Kōon apps"),
    ("state.koon.3.text", "You seem to be offline. The Kōon apps appear here as soon as you are back online."),
    ("state.koon.3.action", "Try again"),
    ("state.koon.4.title", "The Kōon apps can't be listed"),
    (
        "state.koon.4.text",
        "GitHub or the manifest gave an answer the store could not use. If you set your own address in Settings, check it or reset it.",
    ),
    ("state.koon.4.action", "Try again"),
    ("state.koon.5.title", "No Kōon apps listed"),
    ("state.koon.5.text", "The list is valid but has no apps yet."),
    ("state.flathub.3.title", "You are offline"),
    ("state.flathub.3.text", "Flathub can't be reached, and nothing is saved from an earlier visit yet."),
    ("state.flathub.3.action", "Try again"),
    ("state.flathub.4.title", "Flathub gave an unexpected answer"),
    ("state.flathub.4.text", "Please try again in a moment."),
    ("state.flathub.4.action", "Try again"),
    ("state.flathub.5.title", "Nothing here yet"),
    ("state.flathub.5.text", "Flathub returned no apps."),
    ("state.category.3.title", "You are offline"),
    ("state.category.3.text", "This category can't be loaded without a connection."),
    ("state.category.3.action", "Try again"),
    ("state.category.4.title", "This category could not be loaded"),
    ("state.category.4.text", "Please try again in a moment."),
    ("state.category.4.action", "Try again"),
    ("state.category.5.title", "No apps in this category"),
    ("state.category.5.text", "Try another category."),
    ("state.search.3.title", "You are offline"),
    ("state.search.3.text", "Flathub can't be searched without a connection."),
    ("state.search.3.action", "Try again"),
    ("state.search.4.title", "Search failed"),
    ("state.search.4.text", "Flathub gave an unexpected answer. Please try again."),
    ("state.search.4.action", "Try again"),
    ("state.search.5.title", "No apps found"),
    ("state.search.5.text", "Try different words, or press Esc to clear the search."),
    ("state.installed.5.title", "Nothing installed yet"),
    ("state.installed.5.text", "Apps you install from Kōon Store appear here, with their updates."),
    ("state.installed.4.title", "The installed apps could not be listed"),
    ("state.installed.4.text", "Please try again."),
    ("state.installed.4.action", "Try again"),
    // detail page
    ("detail.loading", "Loading details…"),
    ("notice.package", "This is a system package (.rpm). Kōon Store only downloads it; you install it yourself."),
    ("notice.no_asset", "No download is offered for this computer's architecture ({arch})."),
    ("notice.system_app", "This copy is installed system-wide. The system updates it; Kōon Store does not remove it."),
    (
        "notice.system_update",
        "The system has an older version. The update goes to your home folder and is used instead, until the system has it too.",
    ),
    ("notice.no_flatpak", "Flatpak is not installed, so this app can't be installed yet."),
    ("notice.no_flathub", "Flathub is not set up for the {scope} installation yet."),
    // tasks
    ("task.title", "Activity"),
    ("task.clear", "Clear finished"),
    ("task.empty", "Nothing is running."),
    ("task.done", "Done"),
    ("task.failed", "Failed"),
    ("task.cancelled", "Cancelled"),
    ("task.queued", "Waiting for other tasks…"),
    ("task.starting", "Starting…"),
    ("task.downloading", "Downloading…"),
    ("task.downloading_of", "Downloading {done} of {total}"),
    ("task.downloading_size", "Downloading {done}"),
    ("task.verifying", "Checking the download…"),
    ("task.unpacking", "Unpacking…"),
    ("task.kind.install", "Installing {name}"),
    ("task.kind.update", "Updating {name}"),
    ("task.kind.uninstall", "Removing {name}"),
    ("task.kind.update_all", "Updating all apps"),
    // settings
    ("settings.appearance", "Appearance"),
    ("settings.theme", "Theme"),
    ("settings.accent", "Accent color"),
    ("settings.accent_hint", "Used on buttons, the active page and focus. “System” follows your wallpaper."),
    ("settings.flatpak", "Flatpak"),
    ("settings.scope", "Install Flatpak apps for"),
    ("settings.scope_hint", "For you only needs no password. For everyone asks for an administrator."),
    ("settings.koon", "Kōon apps"),
    (
        "settings.koon_auto",
        "Kōon apps load by themselves from the Kōon server, with GitHub releases as the fallback. There is nothing to set up.",
    ),
    ("settings.manifest", "Custom manifest address"),
    ("settings.manifest_custom", "Use my own manifest address…"),
    (
        "settings.manifest_hint",
        "Optional. The address of your own apps-manifest.json (https://…) to list Kōon apps from instead of the default list.",
    ),
    ("settings.cache", "Cache"),
    ("settings.cache_size", "Saved pages and icons use {size}."),
    ("settings.cache_empty", "Nothing is cached."),
    ("settings.about", "About"),
    ("settings.about_text", "Kōon Store {version}"),
    ("settings.about_hint", "Kōon apps and Flathub, in one place. Free software, GPL-3.0-or-later."),
    ("theme.system", "System"),
    ("theme.light", "Light"),
    ("theme.dark", "Dark"),
    ("scope.user", "You only"),
    ("scope.system", "Everyone"),
    ("accent.system", "System"),
    ("accent.blue", "Blue"),
    ("accent.violet", "Violet"),
    ("accent.teal", "Teal"),
    ("accent.green", "Green"),
    ("accent.amber", "Amber"),
    ("accent.coral", "Coral"),
    ("accent.slate", "Slate"),
    // flatpak status
    ("flatpak.ready", "Flatpak and Flathub are ready ({scope} installation)."),
    ("flatpak.checking", "Checking Flatpak…"),
    (
        "flatpak.missing",
        "Flatpak is not installed. You can browse Flathub, but installing needs the “flatpak” package.",
    ),
    ("flatpak.no_flathub", "Flathub is not set up for the {scope} installation. Add it with: {command}"),
    (
        "flatpak.flathub_elsewhere",
        "Flathub is set up for the {other} installation, not the {scope} one. Change “Install Flatpak apps for” in Settings, or add it with: {command}",
    ),
    ("flatpak.auto_system", "Flathub is set up for everyone on this computer, so that was chosen for you."),
    ("flatpak.scope.user", "user"),
    ("flatpak.scope.system", "system"),
    ("banner.stale", "You are offline. Showing what was saved earlier."),
    // updates of Kōon Store itself
    ("settings.updates", "Kōon Store updates"),
    ("settings.updates_auto", "Automatically check for Kōon Store updates"),
    ("settings.updates_hint", "Looks at GitHub once an hour at most. Nothing is installed without your say."),
    ("update.installed_as", "Installed as: {method}"),
    ("update.status.unchecked", "Not checked yet."),
    ("update.status.checking", "Checking…"),
    ("update.status.up_to_date", "Kōon Store {version} is up to date."),
    ("update.status.available", "Version {latest} is available (you have {current})."),
    ("update.method.portable", "portable copy"),
    ("update.method.deb", ".deb package"),
    ("update.method.rpm", ".rpm package"),
    ("update.method.immutable", "immutable system (OS image)"),
    ("update.method.dev", "development build"),
    ("update.method.unknown", "unknown"),
    ("update.banner.available", "Kōon Store update: {current} → {latest} · {method}"),
    (
        "update.banner.immutable",
        "Kōon Store {latest} is available (you have {current}). It is part of your system image, so it updates together with the OS.",
    ),
    (
        "update.banner.dev",
        "Kōon Store {latest} is available (you have {current}). This is a development build, so it is never replaced.",
    ),
    (
        "update.banner.other",
        "Kōon Store {latest} is available (you have {current}). Update it the way you installed it.",
    ),
    ("update.banner.downloading", "Downloading Kōon Store {latest}…"),
    ("update.banner.verifying", "Checking the download…"),
    ("update.banner.installing", "Installing Kōon Store {latest}…"),
    ("update.banner.restart", "Kōon Store {latest} is installed. Restart to use it."),
    ("update.banner.failed", "Kōon Store could not be updated to {latest}: {error}"),
    ("update.action.update", "Update now"),
    ("update.action.restart", "Restart"),
    ("update.action.view", "View release"),
    ("update.action.retry", "Try again"),
    ("update.action.check", "Check now"),
    ("update.err.unsupported", "There is no package for this computer."),
    ("update.err.download", "The download failed: {detail}"),
    ("update.err.not_listed", "SHA256SUMS.txt does not list this file, so the update was stopped."),
    (
        "update.err.mismatch",
        "The download does not match the checksum of the release. It was discarded and nothing was installed.",
    ),
    ("update.err.denied", "The administrator password was not given."),
    ("update.err.helper", "The package manager failed: {detail}"),
    ("update.err.replace", "The program could not be replaced: {detail}"),
    ("update.err.offline", "You are offline."),
    ("update.err.rate_limited", "GitHub is limiting requests for now. Try again later."),
    ("update.err.check", "{detail}"),
    ("update.toast.up_to_date", "Kōon Store {version} is up to date"),
    ("update.toast.cannot_check", "Could not check for updates."),
    ("update.toast.restart_failed", "Could not restart: {error}"),
    // confirmations
    ("confirm.uninstall.title", "Uninstall {name}?"),
    ("confirm.uninstall.text", "The app is removed. Its settings and data stay."),
    ("confirm.uninstall.accept", "Uninstall"),
    ("confirm.package.title", "Download {name} as a package?"),
    (
        "confirm.package.text",
        "{name} is offered as a system package (.rpm). Kōon Store never installs system packages: it will save the file in {folder}, and you install it yourself.",
    ),
    ("confirm.package.accept", "Download"),
    // messages
    ("toast.installed", "{name} installed"),
    ("toast.updated", "{name} updated"),
    ("toast.removed", "{name} removed"),
    ("toast.updated_all", "All apps updated"),
    ("toast.cancelled", "{name}: cancelled"),
    ("toast.failed", "{name}: {error}"),
    ("toast.package_saved", "Saved to {path}. Install it with your system's package tool."),
    ("toast.system_app", "{name} is already installed on this system."),
    ("toast.flatpak_checking", "Still checking Flatpak. Try again in a moment."),
    ("toast.no_flatpak", "Flatpak is not installed."),
    ("toast.no_flathub", "Flathub is not set up for this installation."),
    ("toast.no_asset", "{name} has no download for this computer."),
    ("toast.launch_failed", "Could not start {name}: {error}"),
    ("toast.settings_failed", "Could not save settings: {error}"),
    ("toast.settings_problem", "Some saved settings were ignored: {error}"),
    ("toast.cache_cleared", "Cache cleared ({size} freed)"),
    ("toast.manifest_applied", "Custom manifest address saved"),
    ("toast.manifest_reset", "Back to the default Kōon app list"),
    ("toast.manifest_invalid", "The manifest address must start with https://"),
    ("toast.registry_failed", "Could not record the installed app: {error}"),
    ("toast.website_failed", "Could not open the website: {error}"),
    ("toast.manifest_skipped", "{n} entries of the manifest were skipped because they could not be used"),
    // categories of Flathub
    ("cat.audiovideo", "Audio & Video"),
    ("cat.graphics", "Graphics"),
    ("cat.game", "Games"),
    ("cat.development", "Development"),
    ("cat.office", "Office"),
    ("cat.network", "Internet"),
    ("cat.utility", "Utilities"),
    ("cat.education", "Education"),
    ("cat.science", "Science"),
    ("cat.system", "System"),
    ("cat.healthfitness", "Health & Fitness"),
];

const TR: Table = &[
    ("app.title", "Kōon Mağazası"),
    ("source.koon", "Kōon"),
    ("source.flathub", "Flathub"),
    ("nav.discover", "Keşfet"),
    ("nav.koon", "Kōon"),
    ("koon.title", "Kōon Uygulamaları"),
    ("nav.categories", "Kategoriler"),
    ("nav.installed", "Yüklü"),
    ("nav.settings", "Ayarlar"),
    ("search.placeholder", "Kōon uygulamalarında ve Flathub'da ara"),
    ("search.label", "Uygulama ara"),
    ("search.clear", "Aramayı temizle"),
    ("search.title", "“{query}” için sonuçlar"),
    ("action.install", "Yükle"),
    ("action.installed", "Yüklü"),
    ("action.update", "Güncelle"),
    ("action.update_all", "Tümünü güncelle"),
    ("action.check_updates", "Güncellemeleri denetle"),
    ("action.open", "Aç"),
    ("action.uninstall", "Kaldır"),
    ("action.back", "Geri"),
    ("action.cancel", "Vazgeç"),
    ("action.website", "Web sitesi"),
    ("action.apply", "Uygula"),
    ("action.reset_default", "Varsayılana sıfırla"),
    ("action.clear_cache", "Önbelleği temizle"),
    ("action.download_package", "Paketi indir"),
    ("action.unavailable", "Kullanılamıyor"),
    ("action.waiting", "Bekliyor…"),
    ("action.installing", "Yükleniyor…"),
    ("action.updating", "Güncelleniyor…"),
    ("action.removing", "Kaldırılıyor…"),
    ("app.system", "Sistem"),
    ("discover.koon", "Kōon ekosisteminden"),
    ("discover.koon_hint", "Kōon OS için yapılmış uygulamalar"),
    ("discover.see_all", "Tümünü gör"),
    ("discover.popular", "Flathub'da popüler"),
    ("discover.popular_hint", "Başkalarının en çok yüklediği uygulamalar"),
    ("koon.intro", "Kōon OS için yapılmış uygulamalar; parola istemeden ev klasörüne yüklenir."),
    // the built-in Kōon apps
    ("builtin.prism.summary", "Yerleşik içerik kalkanlı, hızlı ve gizlilik odaklı web tarayıcısı"),
    ("builtin.neiro.summary", "Linux masaüstü için yerel bir YouTube Music istemcisi"),
    ("builtin.nocturne.summary", "10 bantlı ekolayzırlı yerel Deezer masaüstü istemcisi"),
    ("builtin.koondsp.summary", "Otomatik kulaklık düzeltmeli parametrik ekolayzer"),
    ("builtin.koon-notes.summary", "Kōon OS için hızlı ve hafif Markdown notları"),
    ("builtin.koon-apps.summary", "Kōon Hub, Audio, Wall, Clip, Capture, Perf ve Welcome tek indirmede"),
    ("categories.pick", "Flathub'daki uygulamalarını görmek için bir kategori seç."),
    ("installed.up_to_date", "Her şey güncel."),
    ("updates.none", "Yüklü uygulamalar"),
    ("updates.one", "1 güncelleme var"),
    ("updates.many", "{n} güncelleme var"),
    ("state.loading", "Yükleniyor…"),
    ("state.koon.2.title", "Kōon uygulama kaynağı yok"),
    ("state.koon.2.text", "Ayarlar'dan Kōon uygulama kaynağını varsayılana sıfırla; Flathub bu olmadan da çalışır."),
    ("state.koon.2.action", "Ayarları aç"),
    ("state.koon.3.title", "Kōon uygulamalarına ulaşılamıyor"),
    ("state.koon.3.text", "Çevrimdışı görünüyorsun. Çevrimiçi olunca Kōon uygulamaları burada görünecek."),
    ("state.koon.3.action", "Yeniden dene"),
    ("state.koon.4.title", "Kōon uygulamaları listelenemiyor"),
    (
        "state.koon.4.text",
        "GitHub ya da bildirim, mağazanın kullanamadığı bir yanıt verdi. Ayarlar'da kendi adresini girdiysen denetle ya da sıfırla.",
    ),
    ("state.koon.4.action", "Yeniden dene"),
    ("state.koon.5.title", "Listelenen Kōon uygulaması yok"),
    ("state.koon.5.text", "Liste geçerli ama henüz uygulama içermiyor."),
    ("state.flathub.3.title", "Çevrimdışısın"),
    ("state.flathub.3.text", "Flathub'a ulaşılamıyor ve önceki bir ziyaretten kaydedilmiş bir şey de yok."),
    ("state.flathub.3.action", "Yeniden dene"),
    ("state.flathub.4.title", "Flathub beklenmedik bir yanıt verdi"),
    ("state.flathub.4.text", "Lütfen birazdan yeniden dene."),
    ("state.flathub.4.action", "Yeniden dene"),
    ("state.flathub.5.title", "Burada henüz bir şey yok"),
    ("state.flathub.5.text", "Flathub hiç uygulama döndürmedi."),
    ("state.category.3.title", "Çevrimdışısın"),
    ("state.category.3.text", "Bu kategori bağlantı olmadan yüklenemez."),
    ("state.category.3.action", "Yeniden dene"),
    ("state.category.4.title", "Bu kategori yüklenemedi"),
    ("state.category.4.text", "Lütfen birazdan yeniden dene."),
    ("state.category.4.action", "Yeniden dene"),
    ("state.category.5.title", "Bu kategoride uygulama yok"),
    ("state.category.5.text", "Başka bir kategori dene."),
    ("state.search.3.title", "Çevrimdışısın"),
    ("state.search.3.text", "Flathub'da bağlantı olmadan arama yapılamaz."),
    ("state.search.3.action", "Yeniden dene"),
    ("state.search.4.title", "Arama başarısız oldu"),
    ("state.search.4.text", "Flathub beklenmedik bir yanıt verdi. Lütfen yeniden dene."),
    ("state.search.4.action", "Yeniden dene"),
    ("state.search.5.title", "Uygulama bulunamadı"),
    ("state.search.5.text", "Başka sözcükler dene ya da aramayı temizlemek için Esc'ye bas."),
    ("state.installed.5.title", "Henüz yüklü bir şey yok"),
    ("state.installed.5.text", "Kōon Mağazası'ndan yüklediğin uygulamalar güncellemeleriyle burada görünür."),
    ("state.installed.4.title", "Yüklü uygulamalar listelenemedi"),
    ("state.installed.4.text", "Lütfen yeniden dene."),
    ("state.installed.4.action", "Yeniden dene"),
    ("detail.loading", "Ayrıntılar yükleniyor…"),
    ("notice.package", "Bu bir sistem paketi (.rpm). Kōon Mağazası yalnızca indirir; yüklemeyi sen yaparsın."),
    ("notice.no_asset", "Bu bilgisayarın mimarisi ({arch}) için indirme sunulmuyor."),
    ("notice.system_app", "Bu kopya tüm sisteme kurulu. Onu sistem günceller; Kōon Mağazası kaldırmaz."),
    (
        "notice.system_update",
        "Sistemdeki sürüm daha eski. Güncelleme ev klasörüne kurulur ve sistem de o sürüme gelene kadar onun yerine kullanılır.",
    ),
    ("notice.no_flatpak", "Flatpak yüklü değil, bu yüzden bu uygulama henüz yüklenemiyor."),
    ("notice.no_flathub", "Flathub, {scope} kurulumu için henüz ayarlanmadı."),
    ("task.title", "Etkinlik"),
    ("task.clear", "Bitenleri temizle"),
    ("task.empty", "Çalışan bir şey yok."),
    ("task.done", "Bitti"),
    ("task.failed", "Başarısız"),
    ("task.cancelled", "Vazgeçildi"),
    ("task.queued", "Diğer işler bekleniyor…"),
    ("task.starting", "Başlıyor…"),
    ("task.downloading", "İndiriliyor…"),
    ("task.downloading_of", "İndiriliyor: {done} / {total}"),
    ("task.downloading_size", "İndiriliyor: {done}"),
    ("task.verifying", "İndirme denetleniyor…"),
    ("task.unpacking", "Açılıyor…"),
    ("task.kind.install", "{name} yükleniyor"),
    ("task.kind.update", "{name} güncelleniyor"),
    ("task.kind.uninstall", "{name} kaldırılıyor"),
    ("task.kind.update_all", "Tüm uygulamalar güncelleniyor"),
    ("settings.appearance", "Görünüm"),
    ("settings.theme", "Tema"),
    ("settings.accent", "Vurgu rengi"),
    ("settings.accent_hint", "Düğmelerde, etkin sayfada ve odakta kullanılır. “Sistem” duvar kâğıdını izler."),
    ("settings.flatpak", "Flatpak"),
    ("settings.scope", "Flatpak uygulamalarını şunun için yükle"),
    ("settings.scope_hint", "Yalnızca sen için olan parola istemez. Herkes için olan yönetici izni ister."),
    ("settings.koon", "Kōon uygulamaları"),
    (
        "settings.koon_auto",
        "Kōon uygulamaları Kōon sunucusundan kendiliğinden yüklenir; yedek olarak GitHub sürümleri kullanılır. Ayarlanacak bir şey yok.",
    ),
    ("settings.manifest", "Özel bildirim adresi"),
    ("settings.manifest_custom", "Kendi bildirim adresimi kullan…"),
    (
        "settings.manifest_hint",
        "İsteğe bağlı. Kōon uygulamalarını varsayılan liste yerine listelemek için kendi apps-manifest.json dosyanın adresi (https://…).",
    ),
    ("settings.cache", "Önbellek"),
    ("settings.cache_size", "Kaydedilen sayfalar ve simgeler {size} yer kaplıyor."),
    ("settings.cache_empty", "Önbellekte bir şey yok."),
    ("settings.about", "Hakkında"),
    ("settings.about_text", "Kōon Mağazası {version}"),
    ("settings.about_hint", "Kōon uygulamaları ve Flathub, tek yerde. Özgür yazılım, GPL-3.0-or-later."),
    ("theme.system", "Sistem"),
    ("theme.light", "Açık"),
    ("theme.dark", "Koyu"),
    ("scope.user", "Yalnızca ben"),
    ("scope.system", "Herkes"),
    ("accent.system", "Sistem"),
    ("accent.blue", "Mavi"),
    ("accent.violet", "Mor"),
    ("accent.teal", "Turkuaz"),
    ("accent.green", "Yeşil"),
    ("accent.amber", "Kehribar"),
    ("accent.coral", "Mercan"),
    ("accent.slate", "Arduvaz"),
    ("flatpak.ready", "Flatpak ve Flathub hazır ({scope} kurulumu)."),
    ("flatpak.checking", "Flatpak denetleniyor…"),
    ("flatpak.missing", "Flatpak yüklü değil. Flathub'a göz atabilirsin ama yüklemek için “flatpak” paketi gerekir."),
    ("flatpak.no_flathub", "Flathub, {scope} kurulumu için ayarlı değil. Şununla ekle: {command}"),
    (
        "flatpak.flathub_elsewhere",
        "Flathub, {scope} kurulumunda değil, {other} kurulumunda ayarlı. Ayarlar'da “Flatpak uygulamalarını şunun için yükle” seçimini değiştir ya da şununla ekle: {command}",
    ),
    ("flatpak.auto_system", "Flathub bu bilgisayarda herkes için ayarlı, bu yüzden bu seçildi."),
    ("flatpak.scope.user", "kullanıcı"),
    ("flatpak.scope.system", "sistem"),
    ("banner.stale", "Çevrimdışısın. Daha önce kaydedilenler gösteriliyor."),
    // updates of Kōon Store itself
    ("settings.updates", "Kōon Mağazası güncellemeleri"),
    ("settings.updates_auto", "Kōon Mağazası güncellemelerini kendiliğinden denetle"),
    ("settings.updates_hint", "En fazla saatte bir GitHub’a bakar. Sen izin vermeden hiçbir şey kurulmaz."),
    ("update.installed_as", "Kurulum türü: {method}"),
    ("update.status.unchecked", "Henüz denetlenmedi."),
    ("update.status.checking", "Denetleniyor…"),
    ("update.status.up_to_date", "Kōon Mağazası {version} güncel."),
    ("update.status.available", "{latest} sürümü hazır (sende {current} var)."),
    ("update.method.portable", "taşınabilir kopya"),
    ("update.method.deb", ".deb paketi"),
    ("update.method.rpm", ".rpm paketi"),
    ("update.method.immutable", "değiştirilemez sistem (OS imajı)"),
    ("update.method.dev", "geliştirme derlemesi"),
    ("update.method.unknown", "bilinmiyor"),
    ("update.banner.available", "Kōon Mağazası güncellemesi: {current} → {latest} · {method}"),
    (
        "update.banner.immutable",
        "Kōon Mağazası {latest} çıktı (sende {current} var). Sistem imajının parçası olduğu için işletim sistemiyle birlikte güncellenir.",
    ),
    (
        "update.banner.dev",
        "Kōon Mağazası {latest} çıktı (sende {current} var). Bu bir geliştirme derlemesi, bu yüzden hiç değiştirilmez.",
    ),
    (
        "update.banner.other",
        "Kōon Mağazası {latest} çıktı (sende {current} var). Hangi yolla kurduysan onunla güncelle.",
    ),
    ("update.banner.downloading", "Kōon Mağazası {latest} indiriliyor…"),
    ("update.banner.verifying", "İndirilen dosya denetleniyor…"),
    ("update.banner.installing", "Kōon Mağazası {latest} kuruluyor…"),
    ("update.banner.restart", "Kōon Mağazası {latest} kuruldu. Kullanmak için yeniden başlat."),
    ("update.banner.failed", "Kōon Mağazası {latest} sürümüne güncellenemedi: {error}"),
    ("update.action.update", "Şimdi güncelle"),
    ("update.action.restart", "Yeniden başlat"),
    ("update.action.view", "Sürümü gör"),
    ("update.action.retry", "Yeniden dene"),
    ("update.action.check", "Şimdi denetle"),
    ("update.err.unsupported", "Bu bilgisayar için kurulacak bir paket yok."),
    ("update.err.download", "İndirilemedi: {detail}"),
    ("update.err.not_listed", "SHA256SUMS.txt bu dosyayı listelemiyor, bu yüzden güncelleme durduruldu."),
    ("update.err.mismatch", "İndirilen dosya sürümün sağlama toplamıyla uyuşmuyor. Atıldı ve hiçbir şey kurulmadı."),
    ("update.err.denied", "Yönetici parolası verilmedi."),
    ("update.err.helper", "Paket yöneticisi başarısız oldu: {detail}"),
    ("update.err.replace", "Program değiştirilemedi: {detail}"),
    ("update.err.offline", "Çevrimdışısın."),
    ("update.err.rate_limited", "GitHub şu an istekleri sınırlıyor. Biraz sonra yeniden dene."),
    ("update.err.check", "{detail}"),
    ("update.toast.up_to_date", "Kōon Mağazası {version} güncel"),
    ("update.toast.cannot_check", "Güncellemeler denetlenemedi."),
    ("update.toast.restart_failed", "Yeniden başlatılamadı: {error}"),
    ("confirm.uninstall.title", "{name} kaldırılsın mı?"),
    ("confirm.uninstall.text", "Uygulama kaldırılır. Ayarları ve verileri kalır."),
    ("confirm.uninstall.accept", "Kaldır"),
    ("confirm.package.title", "{name} paket olarak indirilsin mi?"),
    (
        "confirm.package.text",
        "{name} sistem paketi (.rpm) olarak sunuluyor. Kōon Mağazası sistem paketi yüklemez: dosyayı {folder} klasörüne kaydeder, yüklemeyi sen yaparsın.",
    ),
    ("confirm.package.accept", "İndir"),
    ("toast.installed", "{name} yüklendi"),
    ("toast.updated", "{name} güncellendi"),
    ("toast.removed", "{name} kaldırıldı"),
    ("toast.updated_all", "Tüm uygulamalar güncellendi"),
    ("toast.cancelled", "{name}: vazgeçildi"),
    ("toast.failed", "{name}: {error}"),
    ("toast.package_saved", "{path} konumuna kaydedildi. Sisteminin paket aracıyla yükle."),
    ("toast.system_app", "{name} bu sistemde zaten yüklü."),
    ("toast.flatpak_checking", "Flatpak hâlâ denetleniyor. Birazdan yeniden dene."),
    ("toast.no_flatpak", "Flatpak yüklü değil."),
    ("toast.no_flathub", "Flathub bu kurulum için ayarlı değil."),
    ("toast.no_asset", "{name} için bu bilgisayara uygun indirme yok."),
    ("toast.launch_failed", "{name} başlatılamadı: {error}"),
    ("toast.settings_failed", "Ayarlar kaydedilemedi: {error}"),
    ("toast.settings_problem", "Kayıtlı ayarların bir kısmı yok sayıldı: {error}"),
    ("toast.cache_cleared", "Önbellek temizlendi ({size} boşaldı)"),
    ("toast.manifest_applied", "Özel bildirim adresi kaydedildi"),
    ("toast.manifest_reset", "Varsayılan Kōon uygulama listesine dönüldü"),
    ("toast.manifest_invalid", "Bildirim adresi https:// ile başlamalı"),
    ("toast.registry_failed", "Yüklü uygulama kaydedilemedi: {error}"),
    ("toast.website_failed", "Web sitesi açılamadı: {error}"),
    ("toast.manifest_skipped", "Bildirimdeki {n} giriş kullanılamadığı için atlandı"),
    ("cat.audiovideo", "Ses ve Video"),
    ("cat.graphics", "Grafik"),
    ("cat.game", "Oyunlar"),
    ("cat.development", "Geliştirme"),
    ("cat.office", "Ofis"),
    ("cat.network", "İnternet"),
    ("cat.utility", "Araçlar"),
    ("cat.education", "Eğitim"),
    ("cat.science", "Bilim"),
    ("cat.system", "Sistem"),
    ("cat.healthfitness", "Sağlık ve Spor"),
];

fn table(lang: Lang) -> Table {
    match lang {
        Lang::Tr => TR,
        _ => EN,
    }
}

fn find(table: Table, key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// The text for `key` in `lang`.
pub fn tr(lang: Lang, key: &str) -> String {
    match find(table(lang), key).or_else(|| find(EN, key)) {
        Some(text) => text.to_owned(),
        // An optional button label that is not defined: no button.
        None if key.ends_with(".action") => String::new(),
        None => key.to_owned(),
    }
}

/// [`tr`] with `{name}` placeholders filled in.
pub fn tf(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    args.iter().fold(tr(lang, key), |text, (name, value)| text.replace(&format!("{{{name}}}"), value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_english_and_then_to_the_key() {
        assert_eq!(tr(Lang::En, "nav.discover"), "Discover");
        assert_eq!(tr(Lang::Tr, "nav.discover"), "Keşfet");
        assert_eq!(tr(Lang::En, "app.title"), "Kōon Store");
        assert_eq!(tr(Lang::Tr, "app.title"), "Kōon Mağazası");
        // Not translated at all: English.
        assert_eq!(tr(Lang::De, "nav.discover"), "Discover");
        assert_eq!(tr(Lang::En, "no.such.key"), "no.such.key");
    }

    #[test]
    fn a_missing_action_label_means_no_button() {
        assert_eq!(tr(Lang::En, "state.koon.5.action"), "");
        assert_eq!(tr(Lang::En, "state.koon.2.action"), "Open Settings");
    }

    #[test]
    fn placeholders_are_filled() {
        assert_eq!(tf(Lang::En, "toast.installed", &[("name", "Prism")]), "Prism installed");
        assert_eq!(tf(Lang::Tr, "toast.installed", &[("name", "Prism")]), "Prism yüklendi");
        assert_eq!(tf(Lang::En, "updates.many", &[("n", "3")]), "3 updates available");
    }

    #[test]
    fn every_translation_has_an_english_original_and_the_same_placeholders() {
        fn placeholders(s: &str) -> Vec<&str> {
            let mut found: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split('}').next()).collect();
            found.sort_unstable();
            found
        }
        for (key, text) in TR {
            let english = find(EN, key).unwrap_or_else(|| panic!("{key} is missing in English"));
            assert_eq!(placeholders(text), placeholders(english), "{key}");
        }
    }

    #[test]
    fn turkish_covers_everything_english_does() {
        let missing: Vec<_> = EN.iter().map(|(k, _)| *k).filter(|k| find(TR, k).is_none()).collect();
        assert!(missing.is_empty(), "no Turkish text for {missing:?}");
    }

    /// The rail is 88px wide and its labels are cut with an ellipsis beyond that.
    /// "Kategoriler" (11 letters) is the longest that is known to fit.
    #[test]
    fn rail_labels_are_short_enough_to_fit_without_an_ellipsis() {
        for lang in [Lang::En, Lang::Tr] {
            for key in ["nav.discover", "nav.koon", "nav.categories", "nav.installed", "nav.settings"] {
                let label = tr(lang, key);
                assert!(label.chars().count() <= 11, "{lang:?} {key}: {label:?} would be cut in the rail");
            }
        }
        // The pages themselves have room for the full names.
        assert_eq!(tr(Lang::Tr, "koon.title"), "Kōon Uygulamaları");
    }

    #[test]
    fn keys_are_unique() {
        for table in [EN, TR] {
            let mut keys: Vec<_> = table.iter().map(|(k, _)| *k).collect();
            keys.sort_unstable();
            let len = keys.len();
            keys.dedup();
            assert_eq!(keys.len(), len);
        }
    }

    /// Every `Strings.t("key")` of the window is defined, so no key shows as itself.
    #[test]
    fn every_key_the_window_asks_for_exists() {
        // Keys of the shared components come from koon-i18n.
        let shared = ["common.close", "common.cancel"];
        let mut checked = 0;
        for source in [include_str!("../ui/main.slint"), include_str!("../ui/components.slint")] {
            // Comments mention `Strings.t("key")` as an example.
            let code: String =
                source.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            for part in code.split("Strings.t(\"").skip(1) {
                let key = part.split('"').next().unwrap_or("");
                assert!(find(EN, key).is_some() || shared.contains(&key), "{key} is not in the English table");
                checked += 1;
            }
        }
        assert!(checked > 40, "found only {checked} keys: has the markup changed?");
    }

    /// The keys of a list's states are built in Slint as `state.<scope>.<n>.<part>`.
    #[test]
    fn every_state_a_list_can_be_in_has_its_text() {
        let states = [
            ("koon", [2, 3, 4, 5].as_slice()),
            ("flathub", &[3, 4, 5]),
            ("category", &[3, 4, 5]),
            ("search", &[3, 4, 5]),
            ("installed", &[4, 5]),
        ];
        for (scope, numbers) in states {
            for n in numbers {
                for part in ["title", "text"] {
                    let key = format!("state.{scope}.{n}.{part}");
                    assert!(find(EN, &key).is_some(), "{key}");
                }
            }
        }
    }
}
