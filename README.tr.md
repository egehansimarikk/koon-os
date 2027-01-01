# Kōon OS

[English](README.md) · **Türkçe** · [İndirme Portalı](https://koon-os.duckdns.org) · [Sürümler](https://github.com/egehansimarikk/koon-os/releases)

![Kōon OS duvar kâğıdı](files/system/usr/share/wallpapers/KoonOS/contents/screenshot.png)

Geliştiriciler, oyuncular ve Hi-Res ses dinleyicileri için değiştirilemez (immutable), günlük kullanıma yönelik bir Linux masaüstü. [BlueBuild](https://blue-build.org) ile Fedora Atomic üzerine kurulur.

Kōon OS, her birinin kendi imajı ve kurulum ISO'su olan dört sürümle gelir. Taban sistem, Kōon çekirdeği, NVIDIA sürücüleri, ses ayarları, önyükleme teması ve `ujust` komutlarının çoğu ortaktır; yalnızca masaüstü farklıdır.

| Sürüm | Masaüstü | İmaj | Taban |
|---|---|---|---|
| **KDE Sürümü** | KDE Plasma 6 (Wayland) | `ghcr.io/egehansimarikk/koon-os-kde:latest` | `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open` |
| **Shell Sürümü** | Kōon Masaüstü: Hyprland üzerinde [koon-shell](apps/koon-shell) ve tüm [Kōon uygulamaları](#kōon-uygulamaları). KDE veya GNOME içermez. | `ghcr.io/egehansimarikk/koon-os-shell:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |
| **GNOME Sürümü** | Fedora Silverblue'daki gibi GNOME (Wayland) | `ghcr.io/egehansimarikk/koon-os-gnome:latest` | `ghcr.io/blue-build/base-images/fedora-silverblue-nvidia-open` |
| **COSMIC Sürümü** | COSMIC (Wayland): System76'nın Rust ile yazdığı masaüstü, Fedora paketlerinden | `ghcr.io/egehansimarikk/koon-os-cosmic:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |

Her sürümde ayrıca [Kōon Hub](#kōon-hub-bakım-ve-hata-uyarıları) (görsel `bootc` bakımı ve hata uyarıları), [Kōon Karşılama](#karşılama-penceresi-ve-kōon-hub), [Kōon DSP](apps/koon-dsp), [Kōon Store](apps/koon-store) ve [Prism](#prism) tarayıcısı bulunur.

## Son Sürüm: v1.2.3.2

- **Steam** tüm sürümlerde GameMode, MangoHud, oyun kolu kuralları ve 32 bit grafik kitaplıklarıyla birlikte RPM olarak gelir. Mevcut Flatpak kurulumları ve verileri korunur.
- **Shell Sürümü** Hyprland 0.57.2, Kōon Shell 0.1.13 ve greetd kullanır. Başlatıcı boşluk içeren Steam simgelerini bulur. Panel, kullanıcı uygulamalarından önce sistem tepsisini başlatır.

Eski sürümler ve ayrıntılı geçiş notları için [CHANGELOG.md](CHANGELOG.md) dosyasına veya [Sürümler sayfasına](https://github.com/egehansimarikk/koon-os/releases) bakın.

## Özellikler

- **Değiştirilemez ve atomik:** imaj tabanlı güncellemeler ve geri alma.
- **Bakım için terminal gerekmez:** [Kōon Hub](#kōon-hub-bakım-ve-hata-uyarıları) sistemi `bootc` ile günceller ve geri alır; bir sorun olduğunda sizi uyarır.
- **Kōon çekirdeği:** BORE zamanlayıcısı, 1000 Hz tik, tam kesintililik (full preemption), NTSYNC ve `sched_ext` içeren, Kōon OS'un kendi Secure Boot anahtarıyla imzalanmış Fedora çekirdeği. Bkz. [Çekirdek ve NVIDIA](#çekirdek-ve-nvidia).
- **NVIDIA:** imajın çekirdeği için derlenmiş açık çekirdek modülleri (RTX 50 dahil GTX 16, RTX 20 ve üzeri). Daha eski kartlar ilk açılışta kendiliğinden açık `nouveau` sürücüsüne geçer. CUDA, VA-API ve 32 bit kitaplıklar dahildir.
- **Hi-Res ses:** PipeWire varsayılan olarak 48 kHz'de çalışır (destekleniyorsa 24 bit veya üstü), çalana uymak için 44,1–192 kHz arasında geçiş yapar; 256/512 örnek olarak değiştirilebilir arabellek. AutoEQ destekli sistem geneli parametrik ekolayzer [Kōon DSP](apps/koon-dsp) dahildir.
- **Oyun:** Steam RPM, GameMode, MangoHud ve oyun kolu kuralları hazırdır. `ujust setup-gaming` Heroic, ProtonPlus ve Vesktop'u ekler.
- **Çevre birimleri:** QMK/VIA/Vial, ATK, FGG ve Wooting aygıtları için root gerektirmeyen WebHID erişimi.
- **Web:** WebHID destekli, Chromium tabanlı [Prism](#prism) her sürümde varsayılan tarayıcıdır.
- **Geliştirme:** Distrobox, Podman, Git, ripgrep, fd, btop, fastfetch ve Zsh; tek komutla Rust, .NET (C#) ve Node.js konteyneri (`ujust koon-dev`).
- **Güç ve tepkisellik:** `tuned` + `tuned-ppd` (**Performans**, **Dengeli**, **Güç Tasarrufu**), zstd sıkıştırmalı zram (`vm.swappiness=180`), diske göre G/Ç zamanlayıcıları ve SBC-XQ/mSBC Bluetooth ses.
- **İmzalı:** imajlar `cosign` ile, çekirdek ve NVIDIA modülleri Secure Boot için imzalanır.

## ISO ile Kurulum

Güncel ISO'ları doğrudan [Kōon OS İndirme Portalı](https://koon-os.duckdns.org)'ndan veya [GitHub Releases](https://github.com/egehansimarikk/koon-os/releases) sayfasından indirebilirsiniz.

### GitHub Releases'ten indirme

GitHub sürüm dosyalarını 2 GB ile sınırladığı için her ISO `.part-*` parçalarına bölünmüştür. İstediğiniz sürümün (`koon-kde`, `koon-shell`, `koon-gnome` veya `koon-cosmic`) **tüm** parçalarını ve `.sha256` dosyasını aynı klasöre indirip birleştirin ve doğrulayın:

```bash
# Linux / macOS (macOS'ta: shasum -a 256 -c koon-kde-45-x86_64.iso.sha256)
cat koon-kde-45-x86_64.iso.part-* > koon-kde-45-x86_64.iso && sha256sum -c --ignore-missing koon-kde-45-x86_64.iso.sha256
```

```powershell
# Windows (PowerShell); özeti .sha256 dosyasındaki .iso satırıyla karşılaştırın
cmd /c copy /b koon-kde-45-x86_64.iso.part-* koon-kde-45-x86_64.iso
Get-FileHash koon-kde-45-x86_64.iso -Algorithm SHA256
```

### USB belleğe yazma

**[Fedora Media Writer](https://fedoraproject.org/workstation/download)** kullanın (**Select .iso file**). Rufus kullanacaksanız **DD Image modunu** seçmelisiniz. Ventoy önerilmez.

- **Secure Boot:** kurulum aracı Kōon OS anahtarını kendiliğinden sıraya alır. Sonraki açılışta **Enroll MOK** seçip `koonos` yazın.
- **Kullanıcı hesabı:** Shell ve COSMIC Sürümleri'nde hesabınızı kurulum aracında oluşturun. KDE ve GNOME Sürümleri'nde ilk açılışta oluşturulur. Hesapsız bir Shell/COSMIC kurulumunda ilk açılışta konsoldan hesap oluşturulur (yalnızca ağ hesapları için `koon-firstboot-user.service` birimini maskeleyin).
- İlk açılıştan sonra eksik çekirdek parametresi varsa `ujust koon-kargs` çalıştırıp yeniden başlatın.

## Fedora Atomic'ten Rebase

Aynı masaüstüne sahip mevcut bir **x86_64 Fedora Atomic** sisteminden rebase yapabilirsiniz ([Kinoite](https://fedoraproject.org/atomic-desktops/kinoite/) → KDE, [Silverblue](https://fedoraproject.org/atomic-desktops/silverblue/) → GNOME, [COSMIC Atomic](https://fedoraproject.org/atomic-desktops/cosmic/) → COSMIC). **Shell Sürümü** için ISO ile sıfırdan kurulum önerilir.

Aşağıdaki `koon-os-kde` yerine seçtiğiniz sürümü (`koon-os-shell`, `koon-os-gnome`, `koon-os-cosmic`) yazın.

### 1. Secure Boot (kapalıysa atlayın)

Kōon çekirdeği ve NVIDIA modülleri Kōon OS anahtarıyla imzalıdır. Yeniden başlatmadan **önce** anahtarı kaydedin:

```bash
curl -fsSLo /tmp/koon-os.der \
  https://github.com/egehansimarikk/koon-os/raw/refs/heads/main/files/system/etc/pki/akmods/certs/koon-os.der
sudo mokutil --import /tmp/koon-os.der
```

### 2. Doğrulanmamış imaja rebase

```bash
rpm-ostree rebase ostree-unverified-registry:ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 3. İmzalı imaja rebase

```bash
rpm-ostree rebase ostree-image-signed:docker://ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 4. Kurulumu tamamlama

```bash
ujust koon-kargs      # zorunlu: eksik çekirdek parametrelerini ekler
ujust koon-defaults   # isteğe bağlı (KDE Sürümü): Kōon masaüstü, panel ve fastfetch ayarları
systemctl reboot
```

## Sürümler ve Görünüm

### KDE Sürümü

- **Varsayılan tema:** **Kōon OS Dark** (`#0b0e17` gece yüzeyleri, `#38bdf8` gök mavisi vurgu, Papirus-Dark simgeleri), yüzen alt panel, bulanıklık, yarı saydam Konsole, çift tıkla açma ve açık NumLock.
- **Kısayollar:** **Meta+Space** KRunner, **Meta+E** Dolphin, **Ctrl+Alt+T** Konsole.
- **İsteğe bağlı temalar:** **Kōon OS Deepin** (`ujust layout-deepin`) ve **macOS 26 Koyu / Açık** (MacTahoe tabanlı; bulanık Kvantum pencereler, üst menü çubuğu, otomatik gizlenen yüzen dock ve KDE/GTK uygulamalarında solda trafik ışığı düğmeleri).
- **Giriş ve önyükleme:** Plasma Login Manager (SDDM yoktur), koyu GRUB teması (8 saniye süre), Plymouth ses seviyesi animasyonu ve 12 ek duvar kâğıdı.
- **Daha küçük imaj:** ek Plasma duvar kâğıtları, Akonadi/MariaDB ve AWS Python kitaplıkları çıkarılmıştır.

### Shell Sürümü

[Hyprland](https://hypr.land) üzerinde Rust ile yazılmış **Kōon Masaüstü**'nü ([koon-shell](apps/koon-shell)) çalıştırır; KDE veya GNOME içermez. Görünümü ve yüzeyleri [end-4'ün illogical-impulse](https://github.com/end-4/dots-hyprland) düzenini izler; ikinci bir panel ailesi, Waffle da var (**Ctrl+Super+P**). Ayrıntılar [kendi README'sinde](apps/koon-shell/README.tr.md).

- **Bileşenler:** `koon-panel` (sistem tepsili), `koon-dock`, Genel Bakış'taki arama (**Super**), `koon-notify` (**Super+N**), `koon-lock` (**Super+L**), `koon-settings` ve kilitli `koon-greeter` giriş ekranı (`greetd` ile).
- **Günlük uygulamalar:** kitty (**Super+Enter**), Nautilus (Sushi önizleme, MTP ve SMB) + **Kōon Dosyalar**, File Roller, FeatherPad, LXImage-Qt, mpv, qps, btop, fish ve [Prism](#prism) (artı Firefox Flatpak).
- **Temel kısayollar:** **Alt+Tab** pencere değiştirici, **Super+Tab** genel bakış, **Super+/** bütün kısayollar, **Super+1…0** çalışma alanı, **Super+Q** kapat, **Super+A** sağ kenar çubuğu, **Super+B** sol kenar çubuğu, **Super+V** pano geçmişi, **Print** alan ekran görüntüsü (**Shift+Print** tam ekran, açıksa **Super+Shift+R** anlık tekrar).
- **Ayar dosyaları:** `~/.config/koon/impulse.json` (seçeneklerin çoğu), `~/.config/koon/shell.toml` ve `~/.config/koon/hyprland/` (`settings.ini`, `autostart`, `environment`).

### GNOME ve COSMIC Sürümleri

İkisi de Fedora'nın varsayılan görünümünü ve giriş ekranlarını (GNOME için GDM, COSMIC için `cosmic-greeter`) korurken Kōon OS tabanını, çekirdeğini, NVIDIA sürücülerini, ses ayarlarını, `ujust` komutlarını, Kōon Hub, Kōon Karşılama, Kōon DSP, Kōon Store ve Prism'i içerir.

### Kōon uygulamaları

[`apps/`](apps/AGENTS.md) içinden derlenir ve sistem imajıyla güncellenir:

| Uygulama | Sürümler | Amaç |
|---|---|---|
| **Kōon Hub** (`koon-hub`) | Tümü | Sistem güncelleme, geri alma, `ujust` komutları, Flatpak oyun başlatıcıları, hata ve donanım sağlığı izleyicisi |
| **Kōon Karşılama** (`koon-welcome`) | Tümü | İlk giriş sistem özeti ve hızlı kurulum kartları |
| **Kōon DSP** (`koondsp`) | Tümü | AutoEQ kulaklık düzeltmeli sistem geneli parametrik ekolayzer |
| **Kōon Store** (`koon-store`) | Tümü | Kōon uygulamaları ve Flathub için yazılım merkezi |
| **Kōon Performance** (`koon-perf`) | Shell | Güç profilleri ve canlı sistem ölçümleri |
| **Kōon Capture** (`koon-capture`) | Shell | Ekran görüntüsü ve anlık tekrar |
| **Kōon Clipboard** (`koon-clip`) | Shell | Pano geçmişi ve hızlı notlar (**Super+V**) |
| **Kōon Wallpapers** (`koon-wall`) | Shell | Dinamik vurgu renkli duvar kâğıdı galerisi |
| **Kōon Dosyalar** (`koon-files`) | Shell | Liste/ızgara görünümlü hızlı dosya yöneticisi (İngilizce; varsayılan Nautilus) |
| **Kōon Disk** (`koon-disk`) | Shell | Disk sağlığı (SMART) ve bölüm yöneticisi (Türkçe) |

## Prism

**[Prism](https://github.com/egehansimarikk/prism)** tüm sürümlerde varsayılan tarayıcıdır (Chromium/CEF üzerinde Slint arayüzü); profiller, reklam/izleyici/çerez engelleyici, Chrome Web Mağazası uzantıları, WebHID ve Firefox/Chrome/Brave'den içe aktarma sunar.

**Önemli sınırlar:**
- **Google Güvenli Tarama** ve Google hesabı eşitlemesi yoktur.
- **Widevine L3** otomatik olarak `~/.local/share/prism/WidevineCdm` klasörüne indirilir (veya kurulu Chrome/Brave/Edge/Vivaldi/Chromium'dan alınır).
- **H.264 ve AAC** isteğe bağlıdır: **Settings → General → H.264 and AAC → Download…** yolundan açabilirsiniz (`koon-os.duckdns.org` üzerinden ~120 MB, SHA-256 doğrulamalı).

Güncellemeler günlük imajla veya daha hızlı olarak Kōon Store'un **Yüklü** sayfasından gelir. Profiller `~/.local/share/prism/` altındadır.

## Karşılama Penceresi ve Kōon Hub

- **Kōon Karşılama** (`koon-welcome`) tüm sürümlerde ilk girişte açılır (Türkçe, İngilizce, Almanca, Rusça, Fransızca, İspanyolca, Japonca); Kōon DSP, Oyun Araçları, Ekran Kartı Kontrolü, Secure Boot Anahtarı (`koonos`), WebHID kuralları, Tarayıcı Verilerini İçe Aktar, Geliştirici Araçları ve Kōon Hub kartlarını içerir.
- **Kōon Hub** (`koon-hub`) grafiksel `bootc upgrade`, `bootc rollback`, katmanlanmış paket uyarıları, Flatpak oyun başlatıcıları, salt okunur **Medya ve Kodek Durumu** ile **Grafik ve GPU Sürücüleri** görünümleri ve arka plan hata izleyicisi (`koon-hub --watch-errors`: çöken servisler, güncellemeler, düşük disk alanı, 90 °C üzeri ısınma, bellek baskısı ve SMART uyarıları) sunar.

## Komutlar

Tüm listeyi görmek için `ujust` yazın. **KDE** ile işaretli komutlar yalnızca KDE Sürümü içindir.

| Komut | Ne yapar |
|---|---|
| `ujust koon-welcome` | [Kōon Karşılama](#karşılama-penceresi-ve-kōon-hub) penceresini açar. |
| `ujust koon-audio [status\|low\|safe]` | PipeWire arabelleğini `256` (düşük) ve `512` (güvenli) arasında değiştirir ve hızları gösterir. |
| `ujust setup-audio [off\|status]` | USB DAC için Hi-Res PipeWire profilini yazar (48 kHz taban, 44,1–192 kHz geçiş). |
| `ujust koon-audio-eq` | `koondsp-daemon.service` birimini açar ve Kōon DSP'yi başlatır. |
| `ujust setup-gaming` | Heroic, ProtonPlus, Vesktop ve gerekli NVIDIA Flatpak uzantılarını kurar, `vm.max_map_count` değerini denetler ve `ujust koon-gaming` çalıştırır. |
| `ujust koon-gaming` | Sizi `gamemode` grubuna ekler ve MangoHud ayarını oluşturur. |
| `ujust setup-codecs` | VLC Flatpak'ini kurar. |
| `ujust setup-gpu` | Salt okunur GPU, sürücü, VA-API ve hibrit grafik kontrolü. |
| `ujust koon-dev [arch]` / `ujust setup-dev` | `koon-dev` Distrobox konteynerini oluşturur/günceller (Rust, .NET, Node.js). |
| `ujust install-nocturne` | [Nocturne](https://github.com/egehansimarikk/Nocturne) (Deezer istemcisi) sürümünü `~/.local` altına kurar/günceller. |
| `ujust koon-secureboot` | Kōon OS Secure Boot anahtarını sıraya alır (parola `koonos`). `ujust enroll-secure-boot-key` de aynısıdır. |
| `ujust koon-update` | `bootc upgrade` ve `flatpak update -y` çalıştırır. |
| `ujust koon-rollback [yes]` | Bir sonraki açılışta önceki sistem imajına döner. |
| `ujust koon-kargs` | İmajdaki eksik çekirdek parametrelerini ekler. |
| `ujust enable-nouveau` / `disable-nouveau` | Turing öncesi NVIDIA kartlarını `nouveau` ve NVIDIA modülleri arasında geçirir. |
| `ujust koon-defaults [yes]` | **KDE.** Kōon temasını, paneli, duvar kâğıdını ve fastfetch ayarlarını uygular. |
| `ujust layout-deepin` / `layout-default` | **KDE.** Kōon OS Deepin ve varsayılan Kōon masaüstü arasında geçiş yapar. |

## Çekirdek ve NVIDIA

- **[Kōon çekirdeği](https://github.com/egehansimarikk/koon-kernel):** Copr (`egehansimarikk/koon-kernel`) üzerinde **BORE** zamanlayıcısı (`sched_bore=1`), **1000 Hz** tik, **tam kesintililik**, **NTSYNC** ve **`sched_ext`** ile derlenir. Temel x86-64 hedeflenir (AVX gerekmez). Etkin `.koon` sürümünü görmek için `uname -r` çalıştırın.
- **NVIDIA:** açık çekirdek modülleri etkin Kōon çekirdeği için derlenir; uyumlu 32 bit kitaplıklar ve NVDEC/VA-API (`NVD_BACKEND=direct`) dahildir. Turing öncesi kartlar (GTX 10 ve öncesi) ilk açılışta `koon-legacy-gpu.service` ile kendiliğinden `nouveau`'ya geçer (sonraki yeniden başlatmada etkinleşir). `ublue-os/akmods` gibi harici NVIDIA akmod paketleri eklemeyin.

## Güncelleme ve Geri Alma

Arka plan güncellemeleri (`bootc-fetch-apply-updates.timer` ve `koon-auto-update.timer`) en yeni imajı indirip hazırlar ve bildirim gönderir; sistemi **asla kendiliğinden yeniden başlatmaz**.

```bash
ujust koon-rollback
systemctl reboot
```

`rpm-ostree install` kullanmaktan kaçının; katmanlanmış paketler `bootc` güncellemelerini durdurur. Bunun yerine Flatpak veya Distrobox kullanın.

## Önyükleme Menüsü ve Notlar

- **GRUB önyükleme menüsü:** Kōon temasıyla her zaman 8 saniye gösterilir (`koon-grub-theme.service`). Kapatmak için: `sudo systemctl disable koon-grub-theme.service && sudo /usr/libexec/koon/grub-theme remove`.
- **WebHID:** Prism kullanın veya Flatpak tarayıcılara Flatseal'den aygıt izni verin. Özel aygıt kimliklerini `/etc/udev/rules.d/99-webhid.rules` dosyasına ekleyin.
- **Aygıt güvenliği:** Kōon OS, taban imajdaki aşırı geniş izinli `92-viia.rules` dosyasını `/etc/udev/rules.d/` içindeki boş bir dosyayla devre dışı bırakır.

## Geliştirme

```text
recipes/common.yml            tüm sürümlerin ortak çekirdeği
recipes/koon-{kde,shell,gnome,cosmic}.yml
files/system/                 ortak / katmanı
files/{kde,shell,gnome,cosmic}/
files/firstboot/              ilk hesap koruması (Shell ve COSMIC)
files/scripts/                derleme adımları (çekirdek, initramfs, NVIDIA, uygulamalar, Prism, görsel kimlik)
apps/                         Kōon uygulamaları Cargo workspace'i (bkz. apps/AGENTS.md)
files/apps/                   apps/build.sh çıktıları (Git dışında)
branding/                     görsel üretici (generate.py, render.sh)
.github/workflows/            build.yml, build-iso.yml, promote-stable
```

### Yayın kanalları ve CI

- `main` gönderimleri, günlük derlemeler ve çekirdek tetiklemeleri `testing` kanalını günceller.
- Dört sürüm test edildikten sonra `main` üzerinde **promote-stable** çalıştırılır (yeniden derlemeden `stable` ve `latest` etiketlerine kopyalanıp **build-iso** tetiklenir).
- Sürüm ve `stable` çalıştırmaları bölünmemiş ISO'ları indirme sunucusuna yükler (`VDS_SSH_KEY` gerekir).
- GitHub Releases, `v*` etiketleriyle veya `release_tag` verilen elle **build-iso** çalıştırmalarıyla yayımlanır.

### Doğrulama

```bash
bluebuild validate recipes/koon-kde.yml
bluebuild validate recipes/koon-shell.yml
bluebuild validate recipes/koon-gnome.yml
bluebuild validate recipes/koon-cosmic.yml

cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-kde:latest
```

Yerelde derlemek için önce bir `fedora:45` konteynerinde `apps/build.sh` çalıştırın (glibc imajla uyumlu olsun diye).

## Lisans

`apps/` içindeki her şey **GPL-3.0-or-later** ile lisanslanmıştır. Deponun geri kalanı [Apache-2.0](LICENSE) ile lisanslanmıştır.
