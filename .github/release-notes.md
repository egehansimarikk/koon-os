## English

**Kōon OS v1.2.2.4.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look, the welcome window and the optional Deepin layout (`ujust layout-deepin`, or **Kōon OS Deepin** in System Settings > Global Theme). |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.4 (written in Rust) on the labwc compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |
| **GNOME Edition** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | GNOME on Wayland, as in Fedora Silverblue. You create your user account at the first boot (GNOME Initial Setup). |
| **COSMIC Edition** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | The COSMIC desktop (by System76, written in Rust) from Fedora's packages, with its own login screen (cosmic-greeter). The installer asks for your user account. |

### What's new in v1.2.2.4

#### Kōon Hub in all four editions
- **Kōon Hub** (`koon-hub`, from koon-apps v0.1.2) is now in the KDE, Shell, GNOME and COSMIC Editions.
- Its **System & Maintenance** tab shows the running, staged and previous system images, updates the system, rolls it back and queues the Secure Boot key, without a terminal.
- Its **Apps & Gaming** tab installs and uninstalls Steam, Heroic Games Launcher, Lutris and ProtonUp-Qt from Flathub. Uninstalling keeps games, saves and settings.
- Kōon Hub and Kōon Browser speak English, Turkish, German, Russian, French, Spanish and Japanese. The last five have not been reviewed by native speakers.

#### Kōon Browser in all four editions
- **Kōon Browser** 0.1.0, a Chromium-based browser with WebHID for keyboard and mouse configurators (VIA, QMK, Wooting and others). Firefox stays available.
- **Before you use it:** it has no Google Safe Browsing (no phishing or malware warnings), plays no H.264 or AAC (so no Twitch) and has no Google account sign-in or sync.
- Widevine for DRM video is not included; install it on request from Kōon Hub.
- It updates only with the OS image, security fixes included.

#### Error and health alerts
`koon-hub --watch-errors` starts at login. A notification and a window tell you what is wrong, with a button that tries to fix it:

| Problem | Button |
|---|---|
| A network, Bluetooth, audio or NVIDIA power service failed | **Restart Service** (system services ask for your password) |
| A background update failed | **Retry Update** or **Rollback OS** |
| Disk space is running low | **Clean Caches** (unused Flatpak runtimes and old system logs; not your files) |
| Secure Boot rejected the NVIDIA driver | **Enroll Secure Boot Key** |
| The NVIDIA driver fails for another reason | **Rollback OS** |

It also warns about overheating, nearly exhausted memory (both as notifications only) and drive health problems.

#### Updates and rollback
- New `ujust koon-rollback` returns to the previous image; `ujust koon-update` now uses `bootc upgrade`.
- Background updates only download and stage. The system never reboots by itself.

#### Shell Edition: labwc settings follow updates
- Existing accounts now get new labwc defaults at login (schema 2), including the error watcher.
- **If you edited these files:** each one is first saved as `<name>.bak.<date>-<time>` in `~/.config/koon/labwc/`, then replaced, and a notification says where. Copy your changes back from the backup.
- Coming from v1.2.2.3, this applies to an edited `autostart` and an edited `rc.xml`. If your account already got version 1 from an update since then, only `autostart` changes.
- Pointer and touchpad settings from Kōon Settings are kept. Symbolic links are left alone: add `koon-hub --watch-errors &` to a linked `autostart` yourself.

#### Fixed
- Secure Boot key enrolment: in v1.2.2.3, `ujust koon-secureboot` could not read the key and reported it as missing.

Installed systems receive these changes through background updates; reboot to apply them. Changes made in earlier versions are described on the [Releases page](https://github.com/egehansimarikk/koon-os/releases).

### In every edition
- Fedora @FEDORA@ atomic base (immutable, updates through `bootc`, easy rollback).
- Kōon Hub for maintenance without a terminal, with error alerts.
- Kōon Browser.
- Pre-signed `nvidia-open` drivers (GTX 16-series / RTX 20-series and newer), with the 32-bit libraries.
- Kōon GRUB2 theme, Plymouth boot splash and wallpapers.
- PipeWire Hi-Res audio tuning, WebHID rules, and `ujust` commands for gaming, audio, development and kernel arguments.

### Download and reassemble
GitHub limits release files to 2 GB, so each ISO is split into `.part-NN` files. Download **all** parts of the edition you want and its `.sha256` file into one folder. The examples use the KDE Edition; for another edition, use its ISO name instead (`@SHELL_ISO@`, `@GNOME_ISO@` or `@COSMIC_ISO@`).

Linux / macOS:
```bash
cat @KDE_ISO@.part-* > @KDE_ISO@ && sha256sum -c --ignore-missing @KDE_ISO@.sha256
```
(On macOS use `shasum -a 256 -c @KDE_ISO@.sha256` instead of `sha256sum`; it also reports the parts.)

Windows (PowerShell):
```powershell
cmd /c copy /b @KDE_ISO@.part-* @KDE_ISO@
Get-FileHash @KDE_ISO@ -Algorithm SHA256
```
Compare the hash with the `@KDE_ISO@` line in `@KDE_ISO@.sha256`.

### Recommended USB flashing tool
Use **[Fedora Media Writer](https://fedoraproject.org/workstation/download)** (Windows, macOS, Linux; Flathub: `org.fedoraproject.MediaWriter`). Choose "Select .iso file" at the bottom of its start screen. This is the most compatible tool for Kōon OS. The hybrid OSTree/bootc installer can fail when a tool writes it in file-copy mode. With Rufus you must pick **DD Image mode**. Ventoy is not recommended for atomic OSTree installers.

### Secure Boot
With Secure Boot on, enrol the key once: at the next boot select **Enroll MOK** > **Continue** > **Yes** and enter `@PASSWORD@`. Every edition uses the same key and password.

---

## Türkçe

**Kōon OS v1.2.2.4.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü, karşılama penceresi ve isteğe bağlı Deepin düzeni (`ujust layout-deepin` ya da Sistem Ayarları > Global Tema'dan **Kōon OS Deepin**). |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: labwc bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.4; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |
| **GNOME Sürümü** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | Fedora Silverblue'daki gibi Wayland üzerinde GNOME. Kullanıcı hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). |
| **COSMIC Sürümü** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | Fedora paketlerinden COSMIC masaüstü (System76'nın Rust ile yazdığı), kendi giriş ekranıyla (cosmic-greeter). Kurulum aracı kullanıcı hesabınızı sorar. |

### v1.2.2.4 Yenilikleri

#### Dört sürümün hepsinde Kōon Hub
- **Kōon Hub** (`koon-hub`, koon-apps v0.1.2 paketinden) artık KDE, Shell, GNOME ve COSMIC Sürümleri'nin hepsinde bulunur.
- **Sistem & Bakım** sekmesi çalışan, sıradaki ve önceki sistem imajlarını gösterir; terminal kullanmadan sistemi günceller, geri alır ve Secure Boot anahtarını sıraya alır.
- **Uygulamalar ve Oyun** sekmesi Steam, Heroic Games Launcher, Lutris ve ProtonUp-Qt'yi Flathub'dan kurar ve kaldırır. Kaldırmak oyunları, kayıtları ve ayarları silmez.
- Kōon Hub ve Kōon Browser İngilizce, Türkçe, Almanca, Rusça, Fransızca, İspanyolca ve Japonca konuşur. Son beşini ana dili konuşanlar gözden geçirmedi.

#### Dört sürümün hepsinde Kōon Browser
- **Kōon Browser** 0.1.0: klavye ve fare yapılandırıcıları (VIA, QMK, Wooting ve diğerleri) için WebHID destekli, Chromium tabanlı tarayıcı. Firefox kullanılmaya devam edilebilir.
- **Kullanmadan önce:** Google Güvenli Tarama yoktur (kimlik avı ve kötü amaçlı yazılım uyarısı verilmez), H.264 ve AAC oynatmaz (Twitch çalışmaz), Google hesabıyla oturum açma ve eşitleme yoktur.
- DRM video için Widevine dahil değildir; isterseniz Kōon Hub'dan kurun.
- Güvenlik düzeltmeleri dahil yalnızca sistem imajıyla güncellenir.

#### Hata ve sistem sağlığı uyarıları
`koon-hub --watch-errors` girişte başlar. Bir bildirim ve bir pencere sorunu anlatır; pencerede sorunu gidermeyi deneyen bir düğme bulunur:

| Sorun | Düğme |
|---|---|
| Ağ, Bluetooth, ses veya NVIDIA güç servisi hata verdi | **Hizmeti Yeniden Başlat** (sistem servisleri parolanızı sorar) |
| Arka plan güncellemesi başarısız oldu | **Güncellemeyi Yeniden Dene** veya **Sistemi Geri Al** |
| Disk alanı azalıyor | **Önbellekleri Temizle** (kullanılmayan Flatpak çalışma zamanları ve eski sistem günlükleri; dosyalarınız değil) |
| Secure Boot NVIDIA sürücüsünü reddetti | **Secure Boot Anahtarını Kaydet** |
| NVIDIA sürücüsü başka bir nedenle çalışmıyor | **Sistemi Geri Al** |

Ayrıca aşırı ısınma, tükenmek üzere olan bellek (ikisi yalnızca bildirim olarak) ve disk sağlığı sorunları için uyarır.

#### Güncelleme ve geri alma
- Yeni `ujust koon-rollback` önceki imaja döner; `ujust koon-update` artık `bootc upgrade` kullanır.
- Arka plan güncellemeleri yalnızca indirir ve hazırlar. Sistem kendiliğinden asla yeniden başlamaz.

#### Shell Sürümü: labwc ayarları artık güncellemeleri izler
- Var olan hesaplar yeni labwc varsayılanlarını girişte alır (şema 2); hata izleyicisi de buna dahildir.
- **Bu dosyaları değiştirdiyseniz:** her biri önce `~/.config/koon/labwc/` içinde `<ad>.bak.<tarih>-<saat>` olarak kaydedilir, sonra değiştirilir; bir bildirim yedeğin yerini söyler. Değişikliklerinizi yedekten geri kopyalayın.
- v1.2.2.3'ten geliyorsanız bu, değiştirilmiş `autostart` ve değiştirilmiş `rc.xml` için geçerlidir. Hesabınız o sürümden sonraki bir güncellemeyle sürüm 1'i aldıysa yalnızca `autostart` değişir.
- Kōon Ayarları'ndaki fare ve dokunmatik yüzey ayarları korunur. Sembolik bağlantılara dokunulmaz: bağlantı olan `autostart` dosyasına `koon-hub --watch-errors &` satırını kendiniz ekleyin.

#### Düzeltildi
- Secure Boot anahtar kaydı: v1.2.2.3'te `ujust koon-secureboot` anahtarı okuyamıyor ve bulunamadığını bildiriyordu.

Kurulu sistemler bu değişiklikleri arka plan güncellemeleriyle alır; uygulanması için yeniden başlatın. Önceki sürümlerdeki değişiklikler [Sürümler sayfasında](https://github.com/egehansimarikk/koon-os/releases) anlatılır.

### Tüm sürümlerde
- Fedora @FEDORA@ atomic tabanı (değiştirilemez sistem, `bootc` ile güncelleme, kolay geri alma).
- Terminalsiz bakım ve hata uyarıları için Kōon Hub.
- Kōon Browser.
- 32 bit kitaplıklarıyla önceden imzalanmış `nvidia-open` sürücüleri (GTX 16 serisi / RTX 20 serisi ve üstü).
- Kōon GRUB2 teması, Plymouth açılış ekranı ve duvar kâğıtları.
- PipeWire Hi-Res ses ayarları, WebHID kuralları; oyun, ses, geliştirme ve çekirdek argümanları için `ujust` komutları.

### İndirme ve birleştirme
GitHub sürüm dosyalarını 2 GB ile sınırladığı için her ISO `.part-NN` dosyalarına bölünmüştür. İstediğiniz sürümün **tüm** parçalarını ve `.sha256` dosyasını aynı klasöre indirin. Örnekler KDE Sürümü içindir; başka bir sürüm için onun ISO adını kullanın (`@SHELL_ISO@`, `@GNOME_ISO@` ya da `@COSMIC_ISO@`).

Linux / macOS:
```bash
cat @KDE_ISO@.part-* > @KDE_ISO@ && sha256sum -c --ignore-missing @KDE_ISO@.sha256
```
(macOS'ta `sha256sum` yerine `shasum -a 256 -c @KDE_ISO@.sha256` kullanın; parçaları da denetler.)

Windows (PowerShell):
```powershell
cmd /c copy /b @KDE_ISO@.part-* @KDE_ISO@
Get-FileHash @KDE_ISO@ -Algorithm SHA256
```
Çıkan özeti `@KDE_ISO@.sha256` içindeki `@KDE_ISO@` satırıyla karşılaştırın.

### Önerilen USB yazdırma aracı
**[Fedora Media Writer](https://fedoraproject.org/workstation/download)** kullanın (Windows, macOS, Linux; Flathub: `org.fedoraproject.MediaWriter`). Başlangıç ekranının altındaki "Select .iso file" seçeneğini seçin. Kōon OS için en uyumlu araçtır. Hibrit OSTree/bootc kurulum ortamı, dosya kopyalama modunda yazan araçlarla çalışmayabilir. Rufus ile **DD Image modunu** seçmelisiniz. Atomic OSTree kurulum ortamları için Ventoy önerilmez.

### Secure Boot
Secure Boot açıksa anahtarı bir kez kaydedin: sonraki açılışta **Enroll MOK** > **Continue** > **Yes** seçeneklerini seçip `@PASSWORD@` parolasını girin. Tüm sürümler aynı anahtarı ve parolayı kullanır.
