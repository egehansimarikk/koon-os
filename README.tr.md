# Kōon OS

[English](README.md) · **Türkçe**

![Kōon OS duvar kâğıdı](files/system/usr/share/wallpapers/KoonOS/contents/screenshot.png)

Geliştiriciler, oyuncular ve Hi-Res ses dinleyicileri için değiştirilemez (immutable), günlük kullanıma yönelik bir Linux masaüstü. [BlueBuild](https://blue-build.org) ile Fedora Atomic üzerine kurulur.

| Sürüm      | İmaj                                         | Taban                                                          |
|------------|----------------------------------------------|----------------------------------------------------------------|
| KDE Plasma | `ghcr.io/egehansimarikk/koon-os-kde:latest`  | `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open`    |

## Özellikler

- **Değiştirilemez ve atomik:** imaj tabanlı güncellemeler ve geri alma.
- **NVIDIA:** imajın çekirdeği için derlenmiş açık çekirdek modülleri; RTX 50 dahil GTX 16 serisi, RTX 20 serisi ve üzeri için. Daha eski kartlar desteklenmez. CUDA, VA-API ve 32 bit kitaplıklar dahildir. `nouveau` engellenir ve Wayland modesetting açıktır.
- **Hi-Res ses:** PipeWire ile 44,1–192 kHz arasında örnekleme hızı geçişi ve 256 veya 512 örnek olarak değiştirilebilen arabellek. EasyEffects ve JamesDSP kurulu gelir.
- **Oyun:** GameMode, MangoHud ve Steam oyun kolu/VR kuralları imaja dahildir.
- **Çevre birimleri:** QMK/VIA/Vial, ATK, FGG ve Wooting dahil seçili fare ve klavye üreticileri için root gerektirmeyen WebHID erişimi.
- **Geliştirme:** Distrobox, Podman, Git, ripgrep, fd, btop, fastfetch ve Zsh; ayrıca tek komutla kurulan Rust, C# ve Node.js konteyneri.
- **Masaüstü:** Kōon Dark renkleri ve Papirus-Dark simgeleriyle Breeze, yüzen panel, Kōon Konsole profili, tek tıkla açma, kısa pencere animasyonları, açık NumLock ve Kōon fastfetch düzeni.
- **Görsel kimlik:** Kōon önyükleme menüsü, açılış ekranı, giriş ekranı, kilit ekranı ve Sistem Hakkında sayfası; ayrıca yedi Kōon duvar kâğıdı.
- **Karşılama penceresi:** sistem özeti ve tek tıkla kurulum kartları; Türkçe ve İngilizce.
- **Uygulamalar:** Flatseal, EasyEffects, JamesDSP ve Vesktop, açılıştan sonra Flatpak olarak kurulur. Sistem uzak deposu filtresiz, tam Flathub'dır; Steam, Discord ve OBS Studio gibi uygulamalar hemen kurulabilir.
- **Daha küçük imaj:** ek Plasma duvar kâğıtları, KDE PIM veritabanı sunucusu (Akonadi ve MariaDB) ile AWS Python kitaplıkları kaldırılmıştır. Varsayılan Breeze, Fedora ve Kōon duvar kâğıtları durur. Flathub'dan kurulan KDE PIM uygulamaları bu paketlerden bağımsızdır; ana sistemde Akonadi bekleyen yazılımlar onu bulamaz.
- **İmzalı:** derleme iş akışı, yayımlanan imajları cosign ile imzalar.

## Kurulum

İki yol vardır: [ISO ile sıfırdan kurulum](#iso-ile-kurulum) veya mevcut bir sistemden rebase.

Rebase için x86_64 üzerinde çalışan bir **Fedora Atomic** sisteminiz olmalı (ör. [Fedora Kinoite](https://fedoraproject.org/atomic-desktops/kinoite/)). Geleneksel (atomik olmayan) bir dağıtımdan rebase yapılamaz. Silverblue gibi farklı masaüstü kullanan bir sürümden geçiş önerilmez.

### 1. Secure Boot

Secure Boot kapalıysa bu adımı atlayın. Çekirdek ve NVIDIA modülleri BlueBuild anahtarıyla imzalıdır. Bu anahtarı Kōon OS ile yeniden başlatmadan **önce** kaydetmeniz gerekir.

```bash
curl -fsSLo /tmp/akmods-blue-build.der \
  https://github.com/blue-build/base-images/raw/refs/heads/main/files/base/etc/pki/akmods/certs/akmods-blue-build.der
sudo mokutil --import /tmp/akmods-blue-build.der
```

Tek kullanımlık bir parola belirleyin. Sonraki açılışta **Enroll MOK** seçeneğini seçip bu parolayı girin.

### 2. Doğrulanmamış imaja rebase

Bu ilk adım imza anahtarını ve politikasını kurar.

```bash
rpm-ostree rebase ostree-unverified-registry:ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 3. İmzalı imaja rebase

```bash
rpm-ostree rebase ostree-image-signed:docker://ghcr.io/egehansimarikk/koon-os-kde:latest
systemctl reboot
```

### 4. Kurulumu tamamlayın

**İlk komutu atlamayın.** `rpm-ostree rebase`, `nouveau` sürücüsünü devre dışı bırakanlar dahil imajın çekirdek parametrelerini uygulamaz.

```bash
ujust koon-kargs      # eksik çekirdek parametrelerini ekler
ujust koon-defaults   # isteğe bağlı: Kōon masaüstü, panel ve fastfetch ayarları
systemctl reboot
```

Yeni kullanıcı hesapları masaüstünün tamamını ve karşılama penceresini kendiliğinden alır. Önceden var olan hesaplar, siz `ujust koon-defaults` çalıştırana kadar kendi panel ve duvar kâğıdını korur. Komutu Plasma içindeki bir terminalden çalıştırın. **Temanızı, panellerinizi, masaüstü bileşenlerinizi ve duvar kâğıdınızı değiştirdiği** için önce onay ister. Değiştireceği dosyaları önce `~/.config/koon-backup-*` dizinine yedekler.

Açılış ekranı, giriş ekranı, kilit ekranı varsayılanı ve Sistem Hakkında sayfası tüm sistem için geçerlidir. Kendi temasını veya simgelerini hiç seçmemiş bir hesap, Kōon renklerini ve simgelerini kendiliğinden de alabilir.

## Görünüm

| Nerede | Ne görürsünüz |
|---|---|
| Önyükleme menüsü | Açılış ekranıyla aynı renklerde, Kōon logolu koyu bir GRUB teması. Bkz. [Önyükleme menüsü](#önyükleme-menüsü). |
| Açılış | Kōon logosu ve ses seviyesi animasyonu içeren bir Plymouth teması. Aygıt yazılımı (firmware) ve Fedora logoları çizilmez. |
| Giriş | Kōon Dark renkleriyle, Kōon logolu masaüstü duvar kâğıdı. |
| Masaüstü | **Kōon OS Dark** genel teması: Kōon Dark renkleri (mor ve camgöbeği vurgulu Breeze Dark), Papirus-Dark simgeleri ve 4K dalga duvar kâğıdı. |
| Duvar kâğıtları | **Sistem Ayarları → Duvar Kâğıdı** içinde altı tane daha: Kutup Işığı, Ufuk, Halkalar, Spektrum, Sade ve Alacakaranlık (açık renkli). |
| Panel | Altta, yüzen: başlatıcı, Dolphin, Konsole, varsayılan tarayıcınız, Sistem Ayarları, EasyEffects, ses denetimi hep görünen sistem tepsisi ve saat. |
| Konsole | **Kōon** profili ve renk şeması. |
| Sistem Hakkında | Kōon logosu, adı ve proje bağlantısı. |

EasyEffects paneldeki simgesi, Flatpak kurulumu bitene kadar yer tutucu olarak görünebilir.

Kōon OS, Fedora Kinoite 45 gibi **Plasma Login Manager** kullanır. SDDM kurulu değildir. Giriş ekranında sistem genelinde varsayılan bir profil resmi ayarlanamaz; resminizi **Sistem Ayarları → Kullanıcılar** bölümünden seçebilirsiniz. Kōon profil resmi de seçenekler arasındadır. Giriş arka planını **Sistem Ayarları → Giriş Ekranı** bölümünden değiştirebilirsiniz.

### Önyükleme menüsü

Fedora, başarılı bir açılıştan sonra önyükleme menüsünü gizler. Görmek için bilgisayar açılırken **Esc** veya **F8** tuşuna basın (ya da **Shift** tuşunu basılı tutun).

`/boot` imajla gelmez, kurulum programı tarafından oluşturulur. `koon-grub-theme.service` her açılışta temayı oraya kopyalar ve `/boot/grub2/console.cfg` dosyasını yazar. Bu yüzden menü, kurulumdan, rebase'den ya da temayı değiştiren bir güncellemeden sonraki ikinci açılıştan itibaren temalı görünür. Servis önyükleme girdilerine dokunmaz ve `grub2-mkconfig` çalıştırmaz. Secure Boot açıkken Fedora'nın GRUB'u başka yazı tipi yüklemediği için menü yazıları GRUB'un daha küçük yerleşik yazı tipiyle görünür.

Düz metin menüsüne dönmek için:

```bash
sudo systemctl disable koon-grub-theme.service
sudo /usr/libexec/koon/grub-theme remove
```

## Karşılama penceresi

Yeni hesaplarda girişte açılır; `tr_*` yerel ayarlarında Türkçe, diğerlerinde İngilizcedir. İmaj sürümünü, çekirdeği, işlemciyi, belleği ve şunları gösterir:

- hangi ekran kartının etkin olduğu ve NVIDIA sürücüsünün yüklü olup olmadığı (Intel veya AMD ekran kartında `nvidia-open` gerekmediğini söyler)
- Secure Boot'un açık olup olmadığı ve Kōon OS anahtarının kayıtlı olup olmadığı; kayıtlı değilse **Anahtarı kaydet** düğmesi
- eksik çekirdek parametresi olup olmadığı
- PipeWire Hi-Res örnekleme hızı geçişinin kullanılabilir olup olmadığı
- WebHID kurallarının yerinde olup olmadığı ve bağlı aygıtlardan hangilerini bir tarayıcının açabileceği

Alt çubuktaki **TR / EN** düğmesi pencerenin dilini anında değiştirir. Pencere yine sistem dilinizle açılır.

Kartlar `koon-gaming`, `koon-audio`, `koon-dev` ve `koon-kargs` komutlarını teker teker bir Konsole penceresinde çalıştırır. **Anahtarı kaydet** düğmesi `ujust koon-secureboot` komutunu aynı şekilde çalıştırır. Ardından her kart, komutunun tamamlandığını, başarısız olduğunu veya erken kapatıldığını gösterir. Pencerede bu deponun, belgelerin, [Ko-fi](https://ko-fi.com/egehansimarikk) ve [Kreosus](https://kreosus.com/egehansimarikk) sayfalarının bağlantıları da vardır.

Girişte açılmasını durdurmak için **Başlangıçta göster** işaretini kaldırın. Seçim `~/.config/koon-os/welcome.conf` dosyasına kaydedilir. Pencereyi istediğiniz zaman `ujust koon-welcome` ile veya uygulama menüsünden yeniden açabilirsiniz. Terminalde `koon-welcome --status` sistem denetimlerini yazdırır.

## Komutlar

Tüm komutları görmek için `ujust` yazın. Komutların ekran çıktıları İngilizcedir.

| Komut | Ne yapar |
|---|---|
| `ujust koon-welcome` | Karşılama penceresini açar. |
| `ujust koon-audio` | Düşük gecikmeli (256) ve güvenli (512) arabellek arasında geçiş yapar; ardından PipeWire ayarlarını, çıkışları, çalan her ses kartının örnekleme hızını ve bir `pw-top` anlık görüntüsünü gösterir. Seçim, yeniden başlatmalardan sonra da korunur. |
| `ujust koon-audio status` | Hiçbir şeyi değiştirmeden aynı bilgileri gösterir. `low` ve `safe` ile mod doğrudan seçilir. |
| `ujust koon-dev` | Rust, .NET (C#) ve Node.js içeren bir `koon-dev` Distrobox konteyneri oluşturur. Varsayılan Fedora'dır; `ujust koon-dev arch` Arch kullanır. Yeniden çalıştırmak eksik araçları kurar (Arch'ta konteyneri de günceller). |
| `ujust koon-gaming` | Sizi `gamemode` grubuna ekler ve MangoHud ayar dosyanız yoksa oluşturur. Steam Flatpak kuruluysa MangoHud katmanını da ayarlar. |
| `ujust koon-audio-eq` | Gerekirse EasyEffects'i Flathub'dan kurar ve kulak içi monitörler için başlangıç noktası olarak düz, 10 bantlı `Koon IEM Flat` ön ayarını yazar. Var olan bir ön ayarın üzerine yazmaz. AutoEQ düzeltmenizi bunun üzerine aktarın; örnekleme hızını `ujust koon-audio status` ile denetleyin. |
| `ujust koon-secureboot` | Kōon OS Secure Boot anahtarını `koonos` parolasıyla kayıt sırasına alır. Sonraki açılışta **Enroll MOK** seçin. Secure Boot kapalıysa veya anahtar zaten kayıtlıysa bir şey yapmaz. |
| `ujust koon-update` | `rpm-ostree upgrade` ve `flatpak update -y` komutlarını çalıştırır. |
| `ujust koon-kargs` | İmajdaki henüz uygulanmamış çekirdek parametrelerini ekler. |
| `ujust koon-defaults` | Onay aldıktan sonra Kōon temasını, panelini, duvar kâğıdını ve ayarlarını hesabınıza uygular. `ujust koon-defaults yes` onay sormaz. |
| `ujust layout-deepin` | İsteğe bağlı "Deepin Style" masaüstü: ortalanmış yüzen dock, bulanıklık, Magic Lamp küçültme efekti, Papirus simgeleri ve Kvantum bileşen stili. Önce KDE ayarlarınızı `~/.config/koon-backup-default/` dizinine yedekler (yalnızca bir kez; özgün yedek asla ezilmez), ardından oturumu kapatmadan `plasmashell`'i yeniden başlatır. Kōon masaüstü her hesap için varsayılan olarak kalır. Plasma içindeki bir terminalden çalıştırın. |
| `ujust layout-default` | Bu yedekten Kōon masaüstüne geri döner. Yedek yoksa `ujust koon-defaults yes` gibi Kōon varsayılanlarını uygular. |

`koon-dev`, ev dizininizi ana sistemle paylaşır. Konteynere `distrobox enter koon-dev` ile girin.

`koon-gaming` Steam'i kurmaz. Eklemek için `flatpak install flathub com.valvesoftware.Steam` komutunu, ardından yeniden `ujust koon-gaming` komutunu çalıştırın. Oyunun başlatma seçeneklerine `gamemoderun mangohud %command%` yazın.

## NVIDIA

Sürücü [BlueBuild taban imajından](https://github.com/blue-build/base-images) gelir: kendi çekirdeği için derlenmiş ve BlueBuild Secure Boot anahtarıyla imzalanmış açık çekirdek modülleri. `files/scripts/koon-nvidia.sh` aynı sürümdeki 32 bit kitaplıkları ekler; çekirdek modülü ile kullanıcı alanı sürümleri farklıysa derlemeyi durdurur. Tam o sürüm bulunamazsa derleme başarısız olur ve yayımlanmış imaj olduğu gibi kalır; sonraki günlük derlemelerden biri daha yeni tabanı alır.

- **Servisler:** `nvidia-persistenced` ve `nvidia-powerd` `disabled` görünür. Bu bilinçlidir: udev kuralları onları bir NVIDIA görüntü aygıtı varsa başlatır; böylece sanal makineler başarısız birim olmadan açılır.
- **Steam:** Steam Flatpak, Flatpak'in kendi NVIDIA kitaplıklarını kullanır. İmajdaki 32 bit kitaplıklar, ana sistemin kitaplıklarıyla çalışan yazılımlar içindir.
- **Başka bir NVIDIA çekirdek modülü eklemeyin** (ör. `ublue-os/akmods`). Bu çekirdekle ve kaydedilen Secure Boot anahtarıyla uyuşmaz.

## Performans ayarları

Ayarlar `/etc/sysctl.d/99-koon-tuning.conf` dosyasındadır.

| Ayar | Değer | Neden |
|---|---|---|
| `vm.max_map_count` | `2147483642` | Proton ile çalışan bazı oyunlar çok sayıda bellek eşlemesi ister. SteamOS bu değeri kullanır. |
| `vm.swappiness` | `150` | Fedora'nın RAM içindeki sıkıştırılmış takas alanı zram'e uygundur. Aşağıdaki nota bakın. |
| `fs.inotify.max_user_watches` | `524288` | IDE, Node.js, Rust ve .NET araçlarının dosya izleyicileri. |
| `net.ipv4.tcp_congestion_control` | `bbr` | Özellikle kayıplı bağlantılarda, daha çok bilgisayarınızın gönderdiği veriyi etkiler. |
| `net.core.default_qdisc` | `cake` | Adil kuyruklama. Bant genişliği sınırı ayarlanmadığı için modem bağlantınızı şekillendirmez. |

**Swappiness hakkında:** Fedora, diskten çok daha hızlı olan zram'i (sıkıştırılmış RAM) takas alanı olarak kullanır. [Çekirdek belgeleri](https://docs.kernel.org/admin-guide/sysctl/vm.html#swappiness) bellek içi takas için 100'ün üzerindeki değerlerin uygun olabileceğini söyler. `150` değerinde çekirdek, boşta duran uygulama belleğini zram'e daha erken taşır ve daha fazla dosya önbelleği tutar. Diske takas alanı eklerseniz bu değeri düşürün.

Bu ayarlar Kōon OS üzerinde kıyaslama testinden geçirilmedi.

## Güncelleme ve geri alma

Güncellemeler arka planda indirilir ve bir sonraki yeniden başlatmada uygulanır. Hemen güncellemek için `ujust koon-update` komutunu çalıştırın. Komut eksik çekirdek parametresi bildirirse `ujust koon-kargs` çalıştırın. Bu yolla yapılan güncelleme *yeni* çekirdek parametrelerini kendiliğinden eklemez; bu yüzden yeniden başlattıktan sonra da `ujust koon-kargs` çalıştırın.

İmajlar yeniden parçalanır (rechunk): katmanlar son sistem dosyalarından yeniden oluşturulur ve zstd ile sıkıştırılır. Bu değişiklikten önce yayımlanan bir imajdan yapılan ilk güncelleme, imajın neredeyse tamamını bir kez indirir.

Bir güncelleme sorun çıkarırsa:

```bash
rpm-ostree rollback
systemctl reboot
```

**`rpm-ostree install` kullanmaktan kaçının.** Sisteme bir paket eklendiğinde (layering) `bootc` güncellemeyi reddeder ve arka plan güncellemeleri durur. Bunun yerine Flatpak veya Distrobox kullanın. `rpm-ostree reset`, eklenen paketleri ve diğer yerel değişiklikleri kaldırır.

## ISO ile kurulum

### GitHub Releases'ten indirin (önerilir)

[Sürümler sayfasını](https://github.com/egehansimarikk/koon-os/releases) açın ve **tüm** `.iso.part*` dosyalarını ile `SHA256SUMS.txt` dosyasını aynı klasöre indirin. GitHub sürüm dosyalarını 2 GB ile sınırladığı için ISO bölünmüştür. Parçaları birleştirip doğrulayın (`<tag>` yerine dosya adlarındaki sürümü yazın):

```bash
# Linux / macOS (macOS'ta: shasum -a 256 -c SHA256SUMS.txt)
cat koon-os-kde-<tag>.iso.part* > koon-os-kde-<tag>.iso && sha256sum -c --ignore-missing SHA256SUMS.txt
```

```powershell
# Windows (PowerShell); özeti SHA256SUMS.txt ile karşılaştırın
cmd /c copy /b koon-os-kde-<tag>.iso.part* koon-os-kde-<tag>.iso
Get-FileHash koon-os-kde-<tag>.iso -Algorithm SHA256
```

Sürüm, bir `v*` etiketi (örneğin `v0.1.0`) gönderildiğinde veya **build-iso** elle `release_tag` ile çalıştırıldığında yayımlanır.

### Ya da ISO'yu kendiniz oluşturun

1. `build` iş akışının imajı yayımladığından ve paketin herkese açık olduğundan emin olun.
2. GitHub'da **Actions → build-iso → Run workflow** yolunu izleyin. Yalnızca artifact istiyorsanız `release_tag` alanını boş bırakın.
3. Tamamlanan çalıştırmadan artifact'i indirin. GitHub'da oturum açmanız gerekir; artifact, seçtiğiniz gün sayısı sonunda silinir.
4. Arşivi açın ve `sha256sum -c koon-os-kde-latest.iso.sha256` ile doğrulayın.

### ISO'yu USB belleğe yazın

**[Fedora Media Writer](https://fedoraproject.org/workstation/download)** kullanın (Windows, macOS ve Linux; Linux'ta ayrıca `flatpak install flathub org.fedoraproject.MediaWriter`). Başlangıç ekranının altındaki **Select .iso file** seçeneğini seçin. Kōon OS için en uyumlu araçtır. Hibrit OSTree/bootc kurulum ortamı, dosya kopyalama modunda yazan araçlarla çalışmayabilir; Rufus ile **DD Image modunu** seçmelisiniz. Ventoy önerilmez.

Secure Boot açıksa kurulum aracı anahtarı kayıt sırasına alır. Sonraki açılışta **Enroll MOK** seçeneğini seçip `koonos` parolasını girin.

Kurulu bir Kōon OS'ta anahtarı `ujust koon-secureboot` ile veya karşılama penceresindeki **Anahtarı kaydet** düğmesiyle (parola `koonos`) yeniden sıraya alabilirsiniz. Temel imajın `ujust enroll-secure-boot-key` komutu da çalışır; parolası `bluebuild`'dir.

İlk açılıştan sonra karşılama penceresi eksik çekirdek parametresi olup olmadığını gösterir. **Çekirdek parametreleri** kartını kullanın (veya `ujust koon-kargs` çalıştırın), ardından yeniden başlatın.

## Notlar

- **Ses:** örnekleme hızı, ses grafiği boştayken değişir. Ses kartınızın kullandığı hızı görmek için bir şey çalarken `ujust koon-audio status` komutunu çalıştırın. Cızırtı duyarsanız `ujust koon-audio safe` kullanın.
- **WebHID:** Chromium tabanlı bir tarayıcı kullanın. Flatpak tarayıcılara ayrıca Flatseal üzerinden aygıt erişimi ("All devices") vermeniz gerekir. Bu, tarayıcının korumalı alanını (sandbox) genişletir. Aygıtınız algılanmazsa kimliğini `/etc/udev/rules.d/99-webhid.rules` dosyasına ekleyin.
- **Aygıt güvenliği:** taban imaj, tüm klavyeler dahil her `hidraw` aygıtını her kullanıcının okuyup yazabilmesine izin veren bir `92-viia.rules` dosyası içerir. Kōon OS, `/etc/udev/rules.d/` içindeki aynı adlı boş bir dosyayla bunu devre dışı bırakır. Bu dosyayı silmek geniş erişimi geri getirir; önerilmez.

## Geliştirme

```
recipes/common.yml            tüm sürümlerin ortak çekirdeği
recipes/koon-kde.yml          KDE Plasma sürümü: uygulamalar, Flatpak'ler, çekirdek parametreleri
files/system/                 / dizinine kopyalanan dosyalar (etc, usr)
files/scripts/                derleme adımları (NVIDIA, açılış ekranı, sistem adı)
branding/                     görsel üretici ve duvar kâğıdı kaynağı
.github/workflows/build.yml      derleme, imzalama ve yayımlama
.github/workflows/build-iso.yml  isteğe bağlı kurulum ISO'su
.github/scripts/              hazır ISO'da kurulum programının adını değiştirir
```

Hyprland gibi yeni bir sürüm eklemek için:

1. `name: koon-os-hyprland` ve uygun bir taban imajla `recipes/koon-hyprland.yml` dosyasını oluşturun.
2. Masaüstüne ait modülleri ekleyin, `- from-file: common.yml` satırını **en sona** koyun.
3. `.github/workflows/build.yml` dosyasındaki matrix listesine `koon-hyprland.yml` ekleyin.

Her sürüm ayrı bir imaj olarak yayımlanır: `ghcr.io/egehansimarikk/koon-os-hyprland:latest`. Masaüstüne özel dosyaları `files/hyprland/` gibi ayrı bir klasörde tutun. `files/system/` içindeki KDE ayarlarını yalnızca KDE programları okur.

Ortak çekirdek, `bootc` ve `blujust` komutları gibi BlueBuild taban imajlarının sağladığı bileşenlere ihtiyaç duyar.

Görseller kodla üretilir. `branding/generate.py` dosyasını düzenleyip SVG ve PNG dosyalarını yeniden oluşturmak için `branding/render.sh` çalıştırın (`python3` ve `rsvg-convert` gerekir).

Göndermeden (push) önce tarifi doğrulayın. Doğrulayıcı, dahil edilen `common.yml` dosyasını da denetler.

```bash
bluebuild validate recipes/koon-kde.yml
```

Bir imajı bu deponun klonundan doğrulamak için:

```bash
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-kde:latest
```
