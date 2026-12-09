## English

**Kōon OS v1.2.2.8.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look, the welcome window and the optional Deepin layout (`ujust layout-deepin`, or **Kōon OS Deepin** in System Settings > Global Theme). |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.6 (written in Rust) on the labwc compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |
| **GNOME Edition** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | GNOME on Wayland, as in Fedora Silverblue. You create your user account at the first boot (GNOME Initial Setup). |
| **COSMIC Edition** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | The COSMIC desktop (by System76, written in Rust) from Fedora's packages, with its own login screen (cosmic-greeter). The installer asks for your user account. |

### What's new in v1.2.2.8

#### Performance (every edition)
- **Power profiles:** tuned with tuned-ppd offers **Performance**, **Balanced** and **Power Saver** everywhere, including virtual machines and laptops without ACPI platform profiles (many Clevo models). It replaces power-profiles-daemon in the Shell Edition.
- **Responsiveness:** zram swap compressed with zstd, `vm.swappiness=180` and `vm.page-cluster=0`; I/O schedulers by drive type (NVMe `none`, SSD `mq-deadline`, hard disk `bfq`).
- **Bluetooth audio:** SBC-XQ, mSBC (wideband calls) and hardware volume.

#### Video
- **Hardware video decoding:** Firefox and Kōon Browser decode video on the GPU (VA-API); Kōon Browser also runs natively on Wayland. On NVIDIA, the variables nvidia-vaapi-driver needs are set while the driver is loaded.
- **`ujust setup-gpu`:** shows which GPU drives the desktop and what each GPU decodes, and recognises NVIDIA cards older than GTX 16 / RTX 20 (not supported by the open driver) with the command that lets `nouveau` drive them.

#### Shell Edition (koon-shell v0.1.6)
- **One terminal, one file manager:** kitty replaces foot; Nautilus (with File Roller, previews, phones and network shares) replaces PCManFM-Qt, and File Roller replaces LXQt Archiver.
- An instant launcher, a night light (wlsunset), darker title bars, dark GTK theme and Papirus-Dark icons by default; fish, fuzzel, cliphist and JetBrains Mono installed.
- Existing accounts get the new labwc defaults, root menu and window theme through the labwc config migration; edited files are backed up first.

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

**Kōon OS v1.2.2.8.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü, karşılama penceresi ve isteğe bağlı Deepin düzeni (`ujust layout-deepin` ya da Sistem Ayarları > Global Tema'dan **Kōon OS Deepin**). |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: labwc bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.6; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |
| **GNOME Sürümü** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | Fedora Silverblue'daki gibi Wayland üzerinde GNOME. Kullanıcı hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). |
| **COSMIC Sürümü** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | Fedora paketlerinden COSMIC masaüstü (System76'nın Rust ile yazdığı), kendi giriş ekranıyla (cosmic-greeter). Kurulum aracı kullanıcı hesabınızı sorar. |

### v1.2.2.8 Yenilikleri

#### Performans (tüm sürümler)
- **Güç profilleri:** tuned-ppd ile tuned, sanal makineler ve ACPI platform profili olmayan dizüstüler (birçok Clevo modeli) dahil her yerde **Performans**, **Dengeli** ve **Güç Tasarrufu** sunar. Shell Sürümü'nde power-profiles-daemon'ın yerini alır.
- **Tepkisellik:** zstd ile sıkıştırılan zram takası, `vm.swappiness=180` ve `vm.page-cluster=0`; sürücü türüne göre G/Ç zamanlayıcıları (NVMe `none`, SSD `mq-deadline`, sabit disk `bfq`).
- **Bluetooth ses:** SBC-XQ, mSBC (geniş bantlı aramalar) ve donanım ses düzeyi.

#### Video
- **Donanımla video çözme:** Firefox ve Kōon Browser videoyu GPU'da çözer (VA-API); Kōon Browser ayrıca Wayland üzerinde yerel olarak çalışır. NVIDIA'da nvidia-vaapi-driver'ın istediği değişkenler sürücü yüklüyken ayarlanır.
- **`ujust setup-gpu`:** masaüstünü hangi GPU'nun sürdüğünü ve her GPU'nun neleri çözdüğünü gösterir; açık sürücünün desteklemediği GTX 16 / RTX 20 öncesi NVIDIA kartlarını tanır ve `nouveau`'nun onları sürmesini sağlayan komutu yazar.

#### Shell Sürümü (koon-shell v0.1.6)
- **Tek terminal, tek dosya yöneticisi:** foot yerine kitty; PCManFM-Qt yerine Nautilus (File Roller, önizlemeler, telefonlar ve ağ paylaşımlarıyla); LXQt Archiver yerine File Roller.
- Anında açılan başlatıcı, gece ışığı (wlsunset), daha koyu başlık çubukları, varsayılan koyu GTK teması ve Papirus-Dark simgeler; fish, fuzzel, cliphist ve JetBrains Mono kurulu gelir.
- Mevcut hesaplar yeni labwc varsayılanlarını, kök menüyü ve pencere temasını labwc yapılandırma geçişiyle alır; değiştirilmiş dosyalar önce yedeklenir.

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
