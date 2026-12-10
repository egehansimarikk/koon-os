## English

**Kōon OS v1.2.2.10.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look, the welcome window and optional global themes in System Settings > Global Theme: **Kōon OS Deepin** (also `ujust layout-deepin`) and **macOS 26 Dark / Light**. |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.7 (written in Rust) on the Wayfire compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |
| **GNOME Edition** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | GNOME on Wayland, as in Fedora Silverblue. You create your user account at the first boot (GNOME Initial Setup). |
| **COSMIC Edition** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | The COSMIC desktop (by System76, written in Rust) from Fedora's packages, with its own login screen (cosmic-greeter). The installer asks for your user account. |

### What's new in v1.2.2.10

#### KDE Edition: macOS 26 Dark and Light
- **Optional global themes** built on the MacTahoe themes (Plasma style, colours, window decoration, Kvantum widgets, icons and cursors). Pick one in System Settings > Global Theme with **Desktop and window layout** ticked to get a 28 px translucent menu bar with the global menu, title bar buttons on the left, blur and Magic Lamp. Kōon OS Dark stays the default.
- **Glass windows:** the MacTahoe Kvantum widgets (MacTahoe Dark for the dark theme) with see-through, blurred windows; Dolphin's sidebar and file view look like frosted glass, and its menus sit in the top bar.
- **Animated dock:** Crystal Dock replaces the Plasma dock panel, with icons that zoom under the pointer, launchers that bounce while their app starts, a translucent rounded glass shelf, and hiding when a window covers it. It runs only under the macOS 26 themes; picking Kōon OS Dark or Deepin stops it and removes it from autostart. If you already use a macOS 26 theme, apply it again with **Desktop and window layout** ticked to replace the old Plasma dock.
- **Traffic-light buttons in GTK apps:** GTK 3 and 4 apps get close, minimise and maximise on the left under these themes, and back on the right with Kōon OS Dark.
- Picking **Kōon OS Dark** with its layout puts the title bar buttons back on the right after Deepin or macOS 26.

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

**Kōon OS v1.2.2.10.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü, karşılama penceresi ve Sistem Ayarları > Global Tema'da isteğe bağlı genel temalar: **Kōon OS Deepin** (ayrıca `ujust layout-deepin`) ve **macOS 26 Koyu / Açık**. |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: Wayfire bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.7; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |
| **GNOME Sürümü** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | Fedora Silverblue'daki gibi Wayland üzerinde GNOME. Kullanıcı hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). |
| **COSMIC Sürümü** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | Fedora paketlerinden COSMIC masaüstü (System76'nın Rust ile yazdığı), kendi giriş ekranıyla (cosmic-greeter). Kurulum aracı kullanıcı hesabınızı sorar. |

### v1.2.2.10 Yenilikleri

#### KDE Sürümü: macOS 26 Koyu ve Açık
- MacTahoe temalarına (Plasma stili, renkler, pencere dekorasyonu, Kvantum bileşenleri, simgeler ve imleçler) dayanan **isteğe bağlı genel temalar**. Sistem Ayarları > Global Tema'dan birini **Masaüstü ve pencere düzeni** işaretliyken seçince global menülü 28 px yarı saydam menü çubuğu, solda pencere düğmeleri, bulanıklık ve Magic Lamp gelir. Varsayılan yine Kōon OS Dark'tır.
- **Cam pencereler:** hafif saydam, arkası bulanık pencerelerle MacTahoe Kvantum bileşenleri (koyu temada MacTahoe Dark); Dolphin'in kenar çubuğu ve dosya görünümü buzlu cam gibi görünür, menüleri üst çubukta yer alır.
- **Animasyonlu dock:** Plasma dock panelinin yerini Crystal Dock alır: simgeler imlecin altında büyür, açılan uygulamanın simgesi zıplar, zemini yarı saydam yuvarlatılmış camdır ve bir pencere üstüne gelince çekilir. Yalnızca macOS 26 temalarında çalışır; Kōon OS Dark veya Deepin'i seçmek onu durdurur ve otomatik başlatmadan kaldırır. Zaten bir macOS 26 teması kullanıyorsanız, eski Plasma dock'un yerine geçmesi için temayı **Masaüstü ve pencere düzeni** işaretliyken yeniden uygulayın.
- **GTK uygulamalarında trafik ışığı düğmeleri:** bu temalarda GTK 3 ve 4 uygulamalarında da kapat, küçült ve büyüt solda olur; Kōon OS Dark ile yeniden sağa geçer.
- **Kōon OS Dark**'ı düzeniyle seçmek, Deepin veya macOS 26'dan sonra pencere düğmelerini sağa geri getirir.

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
