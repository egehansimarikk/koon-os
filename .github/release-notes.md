## English

**Kōon OS v0.1.2.2.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look, the welcome window and the optional Deepin layout (`ujust layout-deepin`, or **Kōon OS Deepin** in System Settings > Global Theme). |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.4 (written in Rust) on the labwc compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |
| **GNOME Edition** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | GNOME on Wayland, as in Fedora Silverblue. You create your user account at the first boot (GNOME Initial Setup). |
| **COSMIC Edition** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | The COSMIC desktop (by System76, written in Rust) from Fedora's packages, with its own login screen (cosmic-greeter). The installer asks for your user account. |

### Shell Edition: koon-shell v0.1.4 and the Kōon apps
- **Kōon apps** ([koon-apps](https://github.com/egehansimarikk/koon-apps) v0.1.0): Kōon Hub (updates and setup), Performance, Audio (system-wide equaliser), Capture, Clipboard (history on **Super+V**) and Wallpapers.
- **Kōon Settings** (`koon-settings`): appearance, panel and dock, displays, keyboard, network and Bluetooth, and an About page. An applied display layout is kept at the next login.
- **Accent colour** follows the wallpaper picked in Kōon Wallpapers.
- **Shortcuts changed:** **Print** selects a region, **Shift+Print** takes the whole screen, reloading labwc is **Super+Ctrl+R**. Accounts that already logged in keep their old files; the README shows how to update them.
- **A user account is always there:** the installer shows the account screen, and a system installed without an account asks for one at the first boot.

### KDE Edition: Kōon Dark in koon-shell's colours
- Night `#0b0e17` surfaces and a sky blue `#38bdf8` accent, flat title bars, blur behind panels and menus, a translucent Konsole and double-click to open. **Meta+Space** opens KRunner. For an existing account, run `ujust koon-defaults`.

### Commands and fixes (every edition)
- `ujust setup-gaming` also installs Heroic, ProtonUp-Qt and Vesktop.
- New: `ujust setup-codecs` installs VLC.
- One Secure Boot password: `ujust enroll-secure-boot-key` now uses `koonos`, like the installer.

### In every edition
- Fedora @FEDORA@ atomic base (immutable, updates through `bootc`, easy rollback).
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

**Kōon OS v0.1.2.2.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü, karşılama penceresi ve isteğe bağlı Deepin düzeni (`ujust layout-deepin` ya da Sistem Ayarları > Global Tema'dan **Kōon OS Deepin**). |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: labwc bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.4; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |
| **GNOME Sürümü** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | Fedora Silverblue'daki gibi Wayland üzerinde GNOME. Kullanıcı hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). |
| **COSMIC Sürümü** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | Fedora paketlerinden COSMIC masaüstü (System76'nın Rust ile yazdığı), kendi giriş ekranıyla (cosmic-greeter). Kurulum aracı kullanıcı hesabınızı sorar. |

### Shell Sürümü: koon-shell v0.1.4 ve Kōon uygulamaları
- **Kōon uygulamaları** ([koon-apps](https://github.com/egehansimarikk/koon-apps) v0.1.0): Kōon Hub (güncellemeler ve kurulum), Performance, Audio (sistem geneli ekolayzer), Capture, Clipboard (**Super+V** ile pano geçmişi) ve Wallpapers.
- **Kōon Ayarları** (`koon-settings`): görünüm, panel ve dock, ekranlar, klavye, ağ ve Bluetooth ile bir Hakkında sayfası. Uygulanan ekran düzeni sonraki girişte de korunur.
- **Vurgu rengi**, Kōon Wallpapers'ta seçilen duvar kâğıdını izler.
- **Kısayollar değişti:** **Print** bir alan seçer, **Shift+Print** tüm ekranı alır, labwc'yi yeniden yükleme **Super+Ctrl+R** oldu. Daha önce giriş yapmış hesaplar eski dosyalarını korur; güncelleme adımları README'dedir.
- **Her zaman bir kullanıcı hesabı vardır:** kurulum aracı hesap ekranını gösterir; hesapsız kurulan sistem ilk açılışta bir hesap ister.

### KDE Sürümü: koon-shell renklerinde Kōon Dark
- Gece rengi `#0b0e17` yüzeyler ve gök mavisi `#38bdf8` vurgu, düz başlık çubukları, panel ve menülerin arkasında bulanıklık, yarı saydam Konsole ve çift tıkla açma. **Meta+Space** KRunner'ı açar. Var olan bir hesap için `ujust koon-defaults` çalıştırın.

### Komutlar ve düzeltmeler (tüm sürümlerde)
- `ujust setup-gaming` artık Heroic, ProtonUp-Qt ve Vesktop'u da kurar.
- Yeni: `ujust setup-codecs` VLC'yi kurar.
- Tek Secure Boot parolası: `ujust enroll-secure-boot-key` artık kurulum aracı gibi `koonos` kullanır.

### Tüm sürümlerde
- Fedora @FEDORA@ atomic tabanı (değiştirilemez sistem, `bootc` ile güncelleme, kolay geri alma).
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
