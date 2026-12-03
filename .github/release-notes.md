## English

Kōon OS comes in two editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look, the welcome window and the optional Deepin layout (`ujust layout-deepin`, or **Kōon OS Deepin** in System Settings > Global Theme). |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.2 (written in Rust) on the labwc compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |

### Shell Edition: koon-shell v0.1.2
- **System tray** in the panel: icons of background apps that use StatusNotifierItem/AppIndicator (Steam, Discord, VPN clients…), with their menus on right click.
- **Welcome window** (`koon-welcome`) at first login: language and keyboard layout, a shortcut guide, Secure Boot key enrolment and Flathub. Reopen it with `ujust koon-welcome`.
- **Locked-down login screen**: labwc runs koon-greeter with a kiosk configuration that has no shortcuts, so **Super+Enter** or the root menu can no longer open a terminal on the login screen. If you edited `/etc/greetd/config.toml` yourself, set its command to `labwc -c /usr/share/koon/labwc-greeter.xml -s koon-greeter`.
- **One look from power-on to desktop**: the login screen, lock screen and desktop show the Kōon OS wallpaper, on the same night colour as the boot menu and boot splash.
- **Everyday apps**: FeatherPad (text), LXImage-Qt (images), mpv (music and video), LXQt Archiver (archives, with zip and 7-Zip) and qps (processes), next to Firefox and PCManFM-Qt.

### KDE Edition: Kōon OS Deepin, redesigned
- **Kōon Dark glass** instead of light colours: Kōon Dark colours, Papirus-Dark icons, the dark KvGnomeDark Kvantum theme, blur behind the dock and popups, rounded Breeze windows and Magic Lamp.
- **A 46 px floating, translucent dock** with a compact Kickoff menu in place of the full-screen launcher.
- **Applies at once**: picking **Kōon OS Deepin** in System Settings > Global Theme sets the Kvantum theme and KWin effects without logging out.

### New commands (both editions)
- `ujust setup-gaming`: installs Steam (Flatpak) with the NVIDIA GL/Vulkan extension for your driver, larger kept shader caches, GameMode and MangoHud.
- `ujust setup-audio`: Hi-Res profile for USB DACs (up to 24-bit / 192 kHz, low latency); `ujust setup-audio off` removes it.
- `ujust setup-dev`: the `koon-dev` Distrobox with Rust, C#/.NET and Node.js.

### In both editions
- Fedora @FEDORA@ atomic base (immutable, updates through `bootc`, easy rollback).
- Pre-signed `nvidia-open` drivers (GTX 16-series / RTX 20-series and newer), with the 32-bit libraries.
- Kōon GRUB2 theme, Plymouth boot splash and wallpapers.
- PipeWire Hi-Res audio tuning, WebHID rules, and `ujust` commands for gaming, audio, development and kernel arguments.

### Download and reassemble
GitHub limits release files to 2 GB, so each ISO is split into `.part-NN` files. Download **all** parts of the edition you want and its `.sha256` file into one folder. The examples use the KDE Edition; for the Shell Edition, use `@SHELL_ISO@` instead.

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
With Secure Boot on, enrol the key once: at the next boot select **Enroll MOK** > **Continue** > **Yes** and enter `@PASSWORD@`. Both editions use the same key and password.

---

## Türkçe

Kōon OS iki sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü, karşılama penceresi ve isteğe bağlı Deepin düzeni (`ujust layout-deepin` ya da Sistem Ayarları > Global Tema'dan **Kōon OS Deepin**). |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: labwc bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.2; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |

### Shell Sürümü: koon-shell v0.1.2
- Panelde **sistem tepsisi**: StatusNotifierItem/AppIndicator kullanan arka plan uygulamalarının (Steam, Discord, VPN istemcileri…) simgeleri; sağ tıkla menüleri.
- İlk girişte **karşılama penceresi** (`koon-welcome`): dil ve klavye düzeni, kısayol rehberi, Secure Boot anahtar kaydı ve Flathub. `ujust koon-welcome` ile yeniden açılır.
- **Kilitli giriş ekranı**: labwc, koon-greeter'ı kısayolsuz bir kiosk yapılandırmasıyla çalıştırır; giriş ekranında **Super+Enter** veya kök menü artık terminal açamaz. `/etc/greetd/config.toml` dosyasını kendiniz düzenlediyseniz komutunu `labwc -c /usr/share/koon/labwc-greeter.xml -s koon-greeter` yapın.
- **Açılıştan masaüstüne tek görünüm**: giriş ekranı, kilit ekranı ve masaüstü, önyükleme menüsü ve açılış ekranıyla aynı gece renginde Kōon OS duvar kâğıdını gösterir.
- **Günlük uygulamalar**: Firefox ve PCManFM-Qt'nin yanında FeatherPad (metin), LXImage-Qt (resim), mpv (müzik ve video), LXQt Archiver (zip ve 7-Zip ile arşivler) ve qps (süreçler).

### KDE Sürümü: Kōon OS Deepin yenilendi
- Açık renkler yerine **Kōon Dark cam görünümü**: Kōon Dark renkleri, Papirus-Dark simgeleri, koyu KvGnomeDark Kvantum teması, dock ve açılır pencerelerin arkasında bulanıklık, yuvarlak köşeli Breeze pencereleri ve Magic Lamp.
- Tam ekran başlatıcı yerine kompakt Kickoff menülü **46 px yüzen, yarı saydam dock**.
- **Anında uygulanır**: Sistem Ayarları > Global Tema'da **Kōon OS Deepin** seçilince Kvantum teması ve KWin efektleri oturumu kapatmadan ayarlanır.

### Yeni komutlar (iki sürümde de)
- `ujust setup-gaming`: Steam'i (Flatpak) sürücünüze uygun NVIDIA GL/Vulkan eklentisi, daha büyük ve korunan gölgelendirici önbellekleri, GameMode ve MangoHud ile kurar.
- `ujust setup-audio`: USB DAC'ler için Hi-Res profili (24 bit / 192 kHz'e kadar, düşük gecikme); `ujust setup-audio off` kaldırır.
- `ujust setup-dev`: Rust, C#/.NET ve Node.js içeren `koon-dev` Distrobox konteyneri.

### İki sürümde de
- Fedora @FEDORA@ atomic tabanı (değiştirilemez sistem, `bootc` ile güncelleme, kolay geri alma).
- 32 bit kitaplıklarıyla önceden imzalanmış `nvidia-open` sürücüleri (GTX 16 serisi / RTX 20 serisi ve üstü).
- Kōon GRUB2 teması, Plymouth açılış ekranı ve duvar kâğıtları.
- PipeWire Hi-Res ses ayarları, WebHID kuralları; oyun, ses, geliştirme ve çekirdek argümanları için `ujust` komutları.

### İndirme ve birleştirme
GitHub sürüm dosyalarını 2 GB ile sınırladığı için her ISO `.part-NN` dosyalarına bölünmüştür. İstediğiniz sürümün **tüm** parçalarını ve `.sha256` dosyasını aynı klasöre indirin. Örnekler KDE Sürümü içindir; Shell Sürümü için `@SHELL_ISO@` adını kullanın.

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
Secure Boot açıksa anahtarı bir kez kaydedin: sonraki açılışta **Enroll MOK** > **Continue** > **Yes** seçeneklerini seçip `@PASSWORD@` parolasını girin. İki sürüm de aynı anahtarı ve parolayı kullanır.
