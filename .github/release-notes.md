## English

**Kōon OS v1.2.3.0.** Kōon OS comes in four editions. Each has its own image and its own installer ISO; pick one.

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

### What's new in v1.2.3.0

#### Kōon kernel (every edition)
- Fedora's kernel is replaced by the [Kōon kernel](https://github.com/egehansimarikk/koon-kernel) **7.3.8-300.koon.fc45**: **BORE** scheduler, **1000 Hz** tick, **full preemption**, **NTSYNC** (for Wine and Proton versions that use it) and **sched_ext** (the image ships no `scx` scheduler).
- NVIDIA's open kernel modules (620.85.02) are rebuilt for exactly this kernel. It has not been benchmarked on Kōon OS.

#### Secure Boot
- Kernel and modules are signed with the Kōon OS key; the ISO installer and `ujust koon-secureboot` enrol it.
- On systems that received the interim image carrying only the certificate: a notification asks you to enrol, background updates pause until you do, and `sudo bootc upgrade` and `ujust koon-update` warn.
- **Fix:** `ujust koon-secureboot` now notices an already enrolled key.

#### Apps and sound
- **Kōon Welcome** (koon-apps v0.2.0) is now one window in all four editions, with setup and check cards. It and **Kōon Hub** have a new Material You interface. In the Shell Edition, the keyboard layout is in Kōon Settings.
- **Kōon DSP**, a system-wide parametric equalizer with headphone correction, replaces **EasyEffects** and **JamesDSP**. Turn it on with `ujust koon-audio-eq`. The system-wide Flatpaks of the old two are removed once after the update; their presets stay in `~/.var/app/`.

#### Older NVIDIA cards
- Cards older than Turing (GTX 10 series and earlier) now switch to `nouveau` by themselves, working from the second boot. By hand: `ujust enable-nouveau` / `ujust disable-nouveau`.

#### KDE Edition: macOS 26 Dark and Light
- Frosted-glass windows through the MacTahoe Kvantum widgets.
- A new floating Plasma dock with your apps and the Trash, which hides while a window is maximised or moved onto it. It replaces the Crystal Dock that came with an interim image update.
- GTK 3 and 4 apps also get the title bar buttons on the left.

Installed systems receive these changes through background updates; reboot to apply them.

### In every edition
- Fedora @FEDORA@ atomic base (immutable, updates through `bootc`, easy rollback).
- The Kōon kernel (BORE, 1000 Hz, full preemption, NTSYNC, sched_ext).
- Kōon Welcome, a first-login overview with setup cards, and Kōon Hub for maintenance without a terminal, with error alerts.
- Kōon DSP, a system-wide equalizer with headphone correction.
- Kōon Browser.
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

**Kōon OS v1.2.3.0.** Kōon OS dört sürümle gelir. Her birinin kendi imajı ve kendi kurulum ISO'su vardır; birini seçin.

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

### v1.2.3.0 Yenilikleri

#### Kōon çekirdeği (tüm sürümler)
- Fedora çekirdeğinin yerini [Kōon çekirdeği](https://github.com/egehansimarikk/koon-kernel) **7.3.8-300.koon.fc45** aldı: **BORE** zamanlayıcısı, **1000 Hz** tik, **tam kesintililik** (full preemption), **NTSYNC** (bunu kullanan Wine ve Proton sürümleri için) ve **sched_ext** (imaj `scx` zamanlayıcısı içermez).
- NVIDIA'nın açık çekirdek modülleri (620.85.02) tam bu çekirdek için yeniden derlenir. Kōon OS üzerinde henüz ölçülmedi.

#### Secure Boot
- Çekirdek ve modüller Kōon OS anahtarıyla imzalı; ISO kurulum aracı ve `ujust koon-secureboot` bu anahtarı kaydeder.
- Yalnızca sertifikayı taşıyan ara imajı almış sistemlerde: bir bildirim anahtarı kaydetmenizi ister, kaydedene kadar arka plan güncellemeleri duraklar, `sudo bootc upgrade` ve `ujust koon-update` uyarır.
- **Düzeltme:** `ujust koon-secureboot` artık zaten kayıtlı anahtarı fark ediyor.

#### Uygulamalar ve ses
- **Kōon Karşılama** (koon-apps v0.2.0) artık kurulum ve denetim kartlarıyla dört sürümde de aynı penceredir. O ve **Kōon Hub** yeni bir Material You arayüzü kullanır. Shell Sürümü'nde klavye düzeni Kōon Ayarları'ndadır.
- Kulaklık düzeltmeli, sistem geneli parametrik ekolayzer **Kōon DSP**, **EasyEffects** ve **JamesDSP**'nin yerini aldı. `ujust koon-audio-eq` ile açılır. Eski ikisinin sistem geneli Flatpak'leri güncellemeden sonra bir kez kaldırılır; ön ayarları `~/.var/app/` içinde kalır.

#### Eski NVIDIA kartları
- Turing öncesi kartlar (GTX 10 serisi ve öncesi) artık kendiliğinden `nouveau`'ya geçer; ikinci açılıştan itibaren çalışır. Elle: `ujust enable-nouveau` / `ujust disable-nouveau`.

#### KDE Sürümü: macOS 26 Koyu ve Açık
- MacTahoe Kvantum bileşenleriyle buzlu cam pencereler.
- Uygulamalarınızı ve Çöp Kutusu'nu taşıyan, bir pencere ekranı kapladığında veya üzerine taşındığında gizlenen yeni bir yüzen Plasma dock. Ara bir imaj güncellemesiyle gelen Crystal Dock'un yerini alır.
- GTK 3 ve 4 uygulamalarında da pencere düğmeleri solda.

Kurulu sistemler bu değişiklikleri arka plan güncellemeleriyle alır; uygulanması için yeniden başlatın.

### Tüm sürümlerde
- Fedora @FEDORA@ atomic tabanı (değiştirilemez sistem, `bootc` ile güncelleme, kolay geri alma).
- Kōon çekirdeği (BORE, 1000 Hz, tam kesintililik, NTSYNC, sched_ext).
- İlk girişte kurulum kartlarıyla sistem özetini gösteren Kōon Karşılama; terminalsiz bakım ve hata uyarıları için Kōon Hub.
- Kulaklık düzeltmeli, sistem geneli ekolayzer Kōon DSP.
- Kōon Browser.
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
