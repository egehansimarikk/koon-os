## English

**Kōon OS v1.2.2.6.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look, the welcome window and the optional Deepin layout (`ujust layout-deepin`, or **Kōon OS Deepin** in System Settings > Global Theme). |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.4 (written in Rust) on the labwc compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |
| **GNOME Edition** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | GNOME on Wayland, as in Fedora Silverblue. You create your user account at the first boot (GNOME Initial Setup). |
| **COSMIC Edition** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | The COSMIC desktop (by System76, written in Rust) from Fedora's packages, with its own login screen (cosmic-greeter). The installer asks for your user account. |

### What's new in v1.2.2.6

#### Shell Edition login
- **Fixed:** after the password, the login screen came back instead of the Kōon Desktop.

#### Kōon Hub (koon-apps v0.1.6)
- **Install apps from files:** `.AppImage` files and `.tar.gz`, `.tar.xz` and `.tar.zst` archives, with a menu entry, an icon and uninstall. An AppImage is extracted, so it needs no FUSE (`libfuse.so.2`).
- **Update notices:** it checks for system and Flatpak updates in the background and notifies you, with a tray icon where the desktop has a tray. This starts at login in the KDE, GNOME and COSMIC Editions, not in the Shell Edition.
- **Certificates:** it installs a certificate into the system and into your browsers (Firefox, Chromium and Kōon Browser). `nss-tools`, which the browsers' part needs, is now in every edition.

#### Kōon Browser 0.1.2
- **Fixed:** **Make default** in its settings works, and system settings now offer it as a default browser.

#### Boot menu
- The entries are taller and further apart, so they do not overlap.

#### Audio
- The `ujust setup-audio` profile now runs at 24-bit / 48 kHz by default instead of 192 kHz, still switching up to 192 kHz for Hi-Res sources. If you used it before, run it once more.

#### fastfetch
- A fuller layout and a new Kōon OS logo, which image updates now keep current. An account that already has `~/.config/fastfetch/config.jsonc` keeps its old layout until that file is removed.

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

**Kōon OS v1.2.2.6.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü, karşılama penceresi ve isteğe bağlı Deepin düzeni (`ujust layout-deepin` ya da Sistem Ayarları > Global Tema'dan **Kōon OS Deepin**). |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: labwc bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.4; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |
| **GNOME Sürümü** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | Fedora Silverblue'daki gibi Wayland üzerinde GNOME. Kullanıcı hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). |
| **COSMIC Sürümü** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | Fedora paketlerinden COSMIC masaüstü (System76'nın Rust ile yazdığı), kendi giriş ekranıyla (cosmic-greeter). Kurulum aracı kullanıcı hesabınızı sorar. |

### v1.2.2.6 Yenilikleri

#### Shell Sürümü'nde oturum açma
- **Düzeltildi:** parola girildikten sonra Kōon Masaüstü yerine giriş ekranı geri geliyordu.

#### Kōon Hub (koon-apps v0.1.6)
- **Dosyadan uygulama kurma:** `.AppImage` dosyaları ile `.tar.gz`, `.tar.xz` ve `.tar.zst` arşivleri; menü girdisi, simge ve kaldırma desteğiyle. AppImage açılarak (extract) kurulur, bu yüzden FUSE (`libfuse.so.2`) gerekmez.
- **Güncelleme bildirimleri:** sistem ve Flatpak güncellemelerini arka planda denetleyip bildirim gönderir; sistem tepsisi olan masaüstlerinde tepsi simgesi de gösterir. KDE, GNOME ve COSMIC Sürümleri'nde girişte başlar, Shell Sürümü'nde başlamaz.
- **Sertifikalar:** bir sertifikayı sisteme ve tarayıcılarınıza (Firefox, Chromium ve Kōon Browser) kurar. Tarayıcı kısmının gerektirdiği `nss-tools` artık tüm sürümlerde.

#### Kōon Browser 0.1.2
- **Düzeltildi:** ayarlarındaki **Varsayılan yap** artık çalışır ve sistem ayarları onu varsayılan tarayıcı olarak sunar.

#### Önyükleme menüsü
- Girdiler daha yüksek ve daha aralıklı, üst üste binmez.

#### Ses
- `ujust setup-audio` profili artık varsayılan olarak 192 kHz yerine 24 bit / 48 kHz'de çalışır, Hi-Res kaynaklar için 192 kHz'e kadar geçiş sürer. Daha önce kullandıysanız bir kez daha çalıştırın.

#### fastfetch
- Daha ayrıntılı bir düzen ve yeni bir Kōon OS logosu; artık imaj güncellemeleriyle güncel kalır. Zaten `~/.config/fastfetch/config.jsonc` dosyası olan bir hesap, dosya silinene kadar eski düzeni korur.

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
