## English

**Kōon OS v1.2.2.5.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look, the welcome window and the optional Deepin layout (`ujust layout-deepin`, or **Kōon OS Deepin** in System Settings > Global Theme). |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.4 (written in Rust) on the labwc compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |
| **GNOME Edition** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | GNOME on Wayland, as in Fedora Silverblue. You create your user account at the first boot (GNOME Initial Setup). |
| **COSMIC Edition** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | The COSMIC desktop (by System76, written in Rust) from Fedora's packages, with its own login screen (cosmic-greeter). The installer asks for your user account. |

### What's new in v1.2.2.5

#### Flatpak setup works on every edition right away
- **Fixed:** in the Shell, GNOME and COSMIC Editions, Kōon Hub's **Gaming Setup** and **Multimedia Codecs** cards (`ujust setup-gaming`, `ujust setup-codecs`) could fail with "remote flathub not found" until the first Flatpak setup after boot had run with a network.
- These editions now add the Flathub remote at boot from a copy in the image, without a network, and both commands add it themselves if it is still missing (in every edition).

#### Audio and video out of the box
- GStreamer's base, good, bad-free and libav plugins are now in every edition: FLAC, AAC and ALAC up to 24-bit / 192 kHz play in GStreamer apps without extra installs.

#### Kōon Hub (koon-apps v0.1.6)
- `.AppImage` files can now be installed too, besides `.tar.gz`, `.tar.xz` and `.tar.zst` archives. An AppImage is extracted, so it needs no FUSE (`libfuse.so.2`).
- Apps installed from a `.tar.gz`, `.tar.xz` or `.tar.zst` archive now get the archive's own menu entry and icon, the desktop and KDE menu caches are refreshed, and uninstalling removes what was copied.
- A new **Nocturne** card in **System & Maintenance** installs, reinstalls or updates Nocturne without a terminal, with live output.

#### Kōon Browser 0.1.1
- It can now tell whether it is the default browser and set itself as one.
- The bookmark bar shows on every tab by default; Ctrl+Shift+B hides it.

#### Audio default
- PipeWire runs at 24-bit / 48 kHz by default and switches up to 192 kHz for Hi-Res sources. `ujust setup-audio` now keeps that 48 kHz default too; if you used it before, run it once more.

#### Nocturne
- New `ujust install-nocturne` installs the latest [Nocturne](https://github.com/egehansimarikk/Nocturne) (a Deezer desktop client) into `~/.local`, without a password. It checks the download against the SHA-256 GitHub records for it. Run it again to reinstall. WebKitGTK 4.1, which Nocturne needs, is now in every edition.

#### Boot menu
- The boot menu is now always shown, for 8 seconds, in every edition, so the previous system image is easy to pick. A `/boot/grub2/custom.cfg` of your own is left alone.

#### Checks
- The Shell Edition's build now fails if its desktop, login or lock screen wallpaper setting names a missing picture.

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

**Kōon OS v1.2.2.5.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü, karşılama penceresi ve isteğe bağlı Deepin düzeni (`ujust layout-deepin` ya da Sistem Ayarları > Global Tema'dan **Kōon OS Deepin**). |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: labwc bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.4; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |
| **GNOME Sürümü** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | Fedora Silverblue'daki gibi Wayland üzerinde GNOME. Kullanıcı hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). |
| **COSMIC Sürümü** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | Fedora paketlerinden COSMIC masaüstü (System76'nın Rust ile yazdığı), kendi giriş ekranıyla (cosmic-greeter). Kurulum aracı kullanıcı hesabınızı sorar. |

### v1.2.2.5 Yenilikleri

#### Flatpak kurulumu her sürümde hemen çalışır
- **Düzeltildi:** Shell, GNOME ve COSMIC Sürümleri'nde Kōon Hub'ın **Oyun Kurulumu** ve **Çoklu Ortam Kodekleri** kartları (`ujust setup-gaming`, `ujust setup-codecs`), açılıştan sonraki ilk Flatpak kurulumu ağ bağlantısıyla çalışana kadar "remote flathub not found" hatasıyla başarısız olabiliyordu.
- Bu sürümler artık Flathub uzak deposunu açılışta, imajdaki kopyasından ve ağ gerektirmeden ekler; iki komut da depo hâlâ yoksa kendisi ekler (tüm sürümlerde).

#### Kutudan çıktığı gibi ses ve video
- GStreamer'ın base, good, bad-free ve libav eklentileri artık tüm sürümlerde: FLAC, AAC ve ALAC, 24 bit / 192 kHz'e kadar, ek kurulum gerektirmeden GStreamer uygulamalarında çalar.

#### Kōon Hub (koon-apps v0.1.6)
- `.tar.gz`, `.tar.xz` ve `.tar.zst` arşivlerinin yanında artık `.AppImage` dosyaları da kurulabilir. AppImage açılarak (extract) kurulur, bu yüzden FUSE (`libfuse.so.2`) gerekmez.
- `.tar.gz`, `.tar.xz` veya `.tar.zst` arşivinden kurulan uygulamalar artık arşivin kendi menü girdisini ve simgesini alır, masaüstü ve KDE menü önbellekleri yenilenir, kaldırırken kopyalananlar silinir.
- **Sistem & Bakım** sekmesindeki yeni **Nocturne** kartı, Nocturne'ü terminalsiz kurar, yeniden kurar veya günceller ve çıktıyı canlı gösterir.

#### Kōon Browser 0.1.1
- Artık varsayılan tarayıcı olup olmadığını anlayabiliyor ve kendini varsayılan yapabiliyor.
- Yer imi çubuğu varsayılan olarak her sekmede gösterilir; Ctrl+Shift+B gizler.

#### Varsayılan ses ayarı
- PipeWire varsayılan olarak 24 bit / 48 kHz'de çalışır ve Hi-Res kaynaklar için 192 kHz'e kadar geçiş yapar. `ujust setup-audio` artık bu 48 kHz varsayılanını korur; daha önce kullandıysanız bir kez daha çalıştırın.

#### Nocturne
- Yeni `ujust install-nocturne`, en son [Nocturne](https://github.com/egehansimarikk/Nocturne) sürümünü (Deezer masaüstü istemcisi) parola sormadan `~/.local` altına kurar. İndirilen dosyayı GitHub'ın kaydettiği SHA-256 ile denetler. Yeniden kurmak için tekrar çalıştırın. Nocturne'ün gerektirdiği WebKitGTK 4.1 artık tüm sürümlerde.

#### Önyükleme menüsü
- Önyükleme menüsü artık tüm sürümlerde her zaman 8 saniye gösterilir; önceki sistem imajını seçmek kolaylaşır. Kendinize ait bir `/boot/grub2/custom.cfg` dosyasına dokunulmaz.

#### Denetimler
- Shell Sürümü'nün masaüstü, giriş veya kilit ekranı duvar kâğıdı ayarı eksik bir resmi gösterirse derleme artık başarısız olur.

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
