## English

**Kōon OS v1.2.3.1.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

| Edition | ISO | Image | Desktop |
|---|---|---|---|
| **KDE Edition** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | KDE Plasma 6 on Wayland, with the Kōon Dark look and optional global themes in System Settings > Global Theme: **Kōon OS Deepin** (also `ujust layout-deepin`) and **macOS 26 Dark / Light**. |
| **Shell Edition** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | The Kōon Desktop: koon-shell v0.1.7 (written in Rust) on the Wayfire compositor, with its own graphical login screen (koon-greeter, run by greetd). No KDE or GNOME. |
| **GNOME Edition** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | GNOME on Wayland, as in Fedora Silverblue. You create your user account at the first boot (GNOME Initial Setup). |
| **COSMIC Edition** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | The COSMIC desktop (by System76, written in Rust) from Fedora's packages, with its own login screen (cosmic-greeter). The installer asks for your user account. |

### ⚠️ Upgrading with Secure Boot on? Enrol the new key first
The kernel and NVIDIA modules are now signed with **Kōon OS's own key**. Run these on your installed system **before you restart into the update**, choose a one-time password, restart, then select **Enroll MOK** and enter it:

```bash
curl -fsSLo /tmp/koon-os.der \
  https://github.com/egehansimarikk/koon-os/raw/refs/heads/main/files/system/etc/pki/akmods/certs/koon-os.der
sudo mokutil --import /tmp/koon-os.der
```

If the new system already does not start, pick the previous one in the boot menu, run the same commands there and restart. A system updating straight from v1.2.2.9 or earlier gets no reminder. `ujust koon-secureboot` on such a system still queues the old key, so use the commands above. Nothing to do with Secure Boot off, or for a fresh install from these ISOs (see the Secure Boot section below the downloads).

### What's new in v1.2.3.1

- **[Prism](https://github.com/egehansimarikk/prism) 0.1.4 replaces Kōon Browser** as the default browser in all four editions. Kōon Browser's bookmarks, history and logins do not move over; its files stay in your home folder. A macOS 26 dock you already have keeps a dead Kōon Browser icon: remove it and pin Prism.
- **Protected video:** Prism's Chromium downloads Widevine from Google by itself, without asking.
- **H.264 and AAC:** off by default. Prism's settings can download a Chromium build that has them from `koon-os.duckdns.org`.
- Prism has no Google Safe Browsing and no Google account sync.
- **koon-apps v0.2.1:** Kōon Hub no longer installs Widevine and has read-only media/codec and graphics cards; Kōon Welcome has an **Import Browser Data** card.
- **[Kōon Store](https://github.com/egehansimarikk/Koon-Store) v0.1.2** is now part of every edition.

Installed systems receive these changes through background updates; reboot to apply them.

**Shell Edition update.** Dock intelli-hide now follows overlapping windows, including tiles. The next login adds `ipc` and `ipc-rules` to the stock Wayfire plugin list. If you customised the list, add both to `[core] plugins` in `~/.config/koon/wayfire/wayfire.ini` and log in again.

### In every edition
- Fedora @FEDORA@ atomic base (immutable, updates through `bootc`, easy rollback).
- The Kōon kernel (BORE, 1000 Hz, full preemption, NTSYNC, sched_ext).
- Kōon Welcome, a first-login overview with setup cards, and Kōon Hub for maintenance without a terminal, with error alerts.
- Kōon DSP, a system-wide equalizer with headphone correction.
- Prism, the default web browser.
- Kōon Store, a software center for Kōon apps and Flathub apps.
- `nvidia-open` drivers, signed with the Kōon OS key (GTX 16-series / RTX 20-series and newer), with the 32-bit libraries.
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

**Kōon OS v1.2.3.1.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

| Sürüm | ISO | İmaj | Masaüstü |
|---|---|---|---|
| **KDE Sürümü** | `@KDE_ISO@` | `ghcr.io/egehansimarikk/koon-os-kde` | Wayland üzerinde KDE Plasma 6; Kōon Dark görünümü ve Sistem Ayarları > Global Tema'da isteğe bağlı genel temalar: **Kōon OS Deepin** (ayrıca `ujust layout-deepin`) ve **macOS 26 Koyu / Açık**. |
| **Shell Sürümü** | `@SHELL_ISO@` | `ghcr.io/egehansimarikk/koon-os-shell` | Kōon Masaüstü: Wayfire bileşik yöneticisi üzerinde Rust ile yazılmış koon-shell v0.1.7; kendi grafik giriş ekranıyla (greetd'nin çalıştırdığı koon-greeter). KDE veya GNOME içermez. |
| **GNOME Sürümü** | `@GNOME_ISO@` | `ghcr.io/egehansimarikk/koon-os-gnome` | Fedora Silverblue'daki gibi Wayland üzerinde GNOME. Kullanıcı hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). |
| **COSMIC Sürümü** | `@COSMIC_ISO@` | `ghcr.io/egehansimarikk/koon-os-cosmic` | Fedora paketlerinden COSMIC masaüstü (System76'nın Rust ile yazdığı), kendi giriş ekranıyla (cosmic-greeter). Kurulum aracı kullanıcı hesabınızı sorar. |

### ⚠️ Secure Boot açıkken yükseltiyorsanız önce yeni anahtarı kaydedin
Çekirdek ve NVIDIA modülleri artık **Kōon OS'un kendi anahtarıyla** imzalı. **Güncellemeyle yeniden başlatmadan önce** kurulu sisteminizde bu komutları çalıştırın, tek kullanımlık bir parola belirleyin, yeniden başlatın, **Enroll MOK** seçeneğini seçip parolayı girin:

```bash
curl -fsSLo /tmp/koon-os.der \
  https://github.com/egehansimarikk/koon-os/raw/refs/heads/main/files/system/etc/pki/akmods/certs/koon-os.der
sudo mokutil --import /tmp/koon-os.der
```

Yeni sistem zaten başlamıyorsa açılış menüsünden öncekini seçin, aynı komutları orada çalıştırıp yeniden başlatın. Doğrudan v1.2.2.9 veya daha eskisinden güncellenen bir sistem hatırlatma almaz. Böyle bir sistemde `ujust koon-secureboot` hâlâ eski anahtarı sıraya alır; bu yüzden yukarıdaki komutları kullanın. Secure Boot kapalıysa veya bu ISO'larla sıfırdan kuruyorsanız yapmanız gereken bir şey yoktur (bkz. aşağıdaki Secure Boot bölümü).

### v1.2.3.1 Yenilikleri

- **[Prism](https://github.com/egehansimarikk/prism) 0.1.4, Kōon Browser'ın yerini aldı:** dört sürümde de varsayılan tarayıcı. Kōon Browser'ın yer imleri, geçmişi ve parolaları taşınmaz; dosyaları ev dizininizde kalır. Daha önce oluşmuş bir macOS 26 dock'unda çalışmayan bir Kōon Browser simgesi kalır: onu kaldırıp Prism'i sabitleyin.
- **Korumalı video:** Prism'in Chromium'u Widevine'i sormadan Google'dan indirir.
- **H.264 ve AAC:** varsayılan olarak kapalı. Prism'in ayarlarından, bunları içeren bir Chromium derlemesi `koon-os.duckdns.org` adresinden indirilebilir.
- Prism'de Google Güvenli Tarama ve Google hesabı eşitlemesi yoktur.
- **koon-apps v0.2.1:** Kōon Hub artık Widevine kurmaz; yalnızca okuyan medya/kodek ve ekran kartı kartları geldi. Kōon Karşılama'da **Tarayıcı Verilerini İçe Aktar** kartı var.
- **[Kōon Store](https://github.com/egehansimarikk/Koon-Store) v0.1.2** artık her sürümde.

Kurulu sistemler bu değişiklikleri arka plan güncellemeleriyle alır; uygulanması için yeniden başlatın.

**Shell Sürümü güncellemesi.** Akıllı gizleme açıkken dock artık yan yana yerleştirilmiş pencerelerle de çakıştığında gizlenir. Sonraki oturum açılışında varsayılan Wayfire eklenti listesine `ipc` ve `ipc-rules` eklenir. Listeyi özelleştirdiyseniz iki eklentiyi de `~/.config/koon/wayfire/wayfire.ini` dosyasında `[core] plugins` listesine ekleyip yeniden oturum açın.

### Tüm sürümlerde
- Fedora @FEDORA@ atomic tabanı (değiştirilemez sistem, `bootc` ile güncelleme, kolay geri alma).
- Kōon çekirdeği (BORE, 1000 Hz, tam kesintililik, NTSYNC, sched_ext).
- İlk girişte kurulum kartlarıyla sistem özetini gösteren Kōon Karşılama; terminalsiz bakım ve hata uyarıları için Kōon Hub.
- Kulaklık düzeltmeli, sistem geneli ekolayzer Kōon DSP.
- Varsayılan web tarayıcısı Prism.
- Kōon uygulamaları ve Flathub uygulamaları için yazılım merkezi Kōon Store.
- 32 bit kitaplıklarıyla, Kōon OS anahtarıyla imzalı `nvidia-open` sürücüleri (GTX 16 serisi / RTX 20 serisi ve üstü).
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
