# Kōon OS

[English](README.md) · **Türkçe**

![Kōon OS duvar kâğıdı](files/system/usr/share/wallpapers/KoonOS/contents/screenshot.png)

Geliştiriciler, oyuncular ve Hi-Res ses dinleyicileri için değiştirilemez (immutable), günlük kullanıma yönelik bir Linux masaüstü. [BlueBuild](https://blue-build.org) ile Fedora Atomic üzerine kurulur.

Kōon OS, her birinin kendi imajı ve kurulum ISO'su olan dört sürümle gelir. Taban sistem, Kōon çekirdeği, NVIDIA sürücüleri, ses ayarları, önyükleme teması ve `ujust` komutlarının çoğu ortaktır; yalnızca masaüstü farklıdır.

| Sürüm | Masaüstü | İmaj | Taban |
|---|---|---|---|
| **KDE Sürümü** | KDE Plasma 6 (Wayland) | `ghcr.io/egehansimarikk/koon-os-kde:latest` | `ghcr.io/blue-build/base-images/fedora-kinoite-nvidia-open` |
| **Shell Sürümü** | Kōon Masaüstü: Wayfire üzerinde [koon-shell](apps/koon-shell) ve tüm [Kōon uygulamaları](#kōon-uygulamaları). KDE veya GNOME içermez. | `ghcr.io/egehansimarikk/koon-os-shell:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |
| **GNOME Sürümü** | Fedora Silverblue'daki gibi GNOME (Wayland) | `ghcr.io/egehansimarikk/koon-os-gnome:latest` | `ghcr.io/blue-build/base-images/fedora-silverblue-nvidia-open` |
| **COSMIC Sürümü** | COSMIC (Wayland): System76'nın Rust ile yazdığı masaüstü, Fedora paketlerinden | `ghcr.io/egehansimarikk/koon-os-cosmic:latest` | `ghcr.io/blue-build/base-images/fedora-base-nvidia-open` |

Her sürümde ayrıca [Kōon Hub](#kōon-hub-bakım-ve-hata-uyarıları) (görsel `bootc` bakımı ve hata uyarıları), Kōon Store ve [Prism](#prism) tarayıcısı vardır.

## Özellikler

- **Değiştirilemez ve atomik:** imaj tabanlı güncellemeler ve geri alma.
- **Bakım için terminal gerekmez:** dört sürümde de bulunan [Kōon Hub](#kōon-hub-bakım-ve-hata-uyarıları) sistemi `bootc` ile günceller ve geri alır; bir şey bozulduğunda bir pencere sizi uyarır.
- **Kōon çekirdeği:** BORE zamanlayıcısı, 1000 Hz tik, tam kesintililik (full preemption), NTSYNC ve `sched_ext` içeren, Kōon OS'un kendi Secure Boot anahtarıyla imzalanmış Fedora çekirdeği. Bkz. [Çekirdek](#çekirdek).
- **NVIDIA:** imajın çekirdeği için derlenmiş açık çekirdek modülleri; RTX 50 dahil GTX 16 serisi, RTX 20 serisi ve üzeri için. Daha eski kartlar açık `nouveau` sürücüsüyle çalışır; sistem buna ilk açılışta kendiliğinden geçer. CUDA, VA-API ve 32 bit kitaplıklar dahildir. `nouveau` engellenir ve Wayland modesetting açıktır. Bkz. [NVIDIA](#nvidia).
- **Hi-Res ses:** PipeWire varsayılan olarak 48 kHz'de çalışır (DAC destekliyorsa 24 bit veya üstü), çalana uymak için 44,1–192 kHz arasında geçiş yapar; 256 veya 512 örnek olarak değiştirilebilen arabellek. Kulaklık düzeltmeli, sistem geneli parametrik ekolayzer [Kōon DSP](apps/koon-dsp) imajla gelir.
- **Oyun:** GameMode, MangoHud ve Steam oyun kolu/VR kuralları imaja dahildir. `ujust setup-gaming` Steam, Heroic, ProtonUp-Qt ve Vesktop'u ekler ve hepsini tek adımda ayarlar.
- **Çevre birimleri:** QMK/VIA/Vial, ATK, FGG ve Wooting dahil seçili fare ve klavye üreticileri için root gerektirmeyen WebHID erişimi.
- **Web:** her sürümde varsayılan tarayıcı [Prism](#prism): klavye ve fare yapılandırıcıları için WebHID destekli, Chromium tabanlı. Google Güvenli Tarama yoktur. Korumalı video için Widevine'i kendiliğinden indirir; H.264 ve AAC isteğe bağlı indirmedir.
- **Geliştirme:** Distrobox, Podman, Git, ripgrep, fd, btop, fastfetch ve Zsh; ayrıca tek komutla kurulan Rust, C# ve Node.js konteyneri.
- **Sistem bilgisi:** `fastfetch`, her sürümde Kōon OS logosunu sistem, masaüstü ve donanım bilgileriyle birlikte gösterir. `~/.config/fastfetch/config.jsonc` dosyası zaten olan bir hesap, dosya silinene kadar eski düzeni korur (KDE Sürümü: `ujust koon-defaults` dosyayı yedekleyip siler).
- **KDE Sürümü masaüstü:** Kōon Dark renkleri (koon-shell paleti: gece rengi `#0b0e17` yüzeyler ve gök mavisi `#38bdf8` vurgu) ve Papirus-Dark simgeleriyle Breeze, yüzen panel, düz başlık çubukları, yarı saydam panel ve menülerin arkasında bulanıklık, yarı saydam Kōon Konsole profili, çift tıkla açma, kısa pencere animasyonları ve açık NumLock. Tam ekran oyunlar daha düşük giriş gecikmesi için yırtılmaya izin verebilir. Kısayollar: **Meta+Space** KRunner (arama ve hesap makinesi), **Meta+E** Dolphin, **Ctrl+Alt+T** Konsole. KDE Connect güvenlik duvarı ayarı gerektirmeden çalışır: Fedora'nın varsayılan bölgesi bağlantı noktalarını zaten açar.
- **Shell Sürümü masaüstü:** Wayfire bileşik yöneticisi üzerinde Rust ile yazılmış panel (sistem tepsisiyle), dock ve başlatıcıdan oluşan Kōon Masaüstü; kilitli grafik giriş ekranı, [Kōon uygulamaları](#kōon-uygulamaları) ve hafif günlük uygulamalar. Bkz. [Shell Sürümü](#shell-sürümü).
- **GNOME ve COSMIC Sürümü masaüstleri:** Fedora Silverblue'nun sunduğu gibi GNOME ve Fedora paketlerinden, kendi giriş ekranıyla COSMIC. İkisi de kendi görünümünü korur. Bkz. [GNOME ve COSMIC Sürümleri](#gnome-ve-cosmic-sürümleri).
- **Görsel kimlik:** tüm sürümlerde Kōon önyükleme menüsü ve açılış ekranı, KDE ve Shell Sürümleri'nde Kōon duvar kâğıtları; KDE Sürümü'nde ayrıca giriş ekranı, kilit ekranı ve Sistem Hakkında sayfası.
- **Kōon Karşılama:** dört sürümün hepsinde ilk girişte açılan, tek tıkla kurulum ve denetim kartları olan sistem özeti. Bkz. [Karşılama penceresi](#karşılama-penceresi).
- **Kōon Store:** her sürümde, Kōon uygulamaları ve Flathub uygulamaları için bir yazılım merkezi olan [Kōon Store](apps/koon-store) bulunur. Sistem imajıyla güncellenir.
- **Uygulamalar:** Flatseal ve Vesktop, açılıştan sonra Flatpak olarak kurulur (Shell Sürümü'ne ayrıca Firefox). Sistem uzak deposu filtresiz, tam Flathub'dır; Steam, Discord ve OBS Studio gibi uygulamalar hemen kurulabilir.
- **Daha küçük imaj (KDE Sürümü):** ek Plasma duvar kâğıtları, KDE PIM veritabanı sunucusu (Akonadi ve MariaDB) ile AWS Python kitaplıkları kaldırılmıştır. Varsayılan Breeze, Fedora ve Kōon duvar kâğıtları durur. Flathub'dan kurulan KDE PIM uygulamaları bu paketlerden bağımsızdır; ana sistemde Akonadi bekleyen yazılımlar onu bulamaz.
- **İmzalı:** derleme iş akışı, yayımlanan imajları cosign ile, çekirdeği ve NVIDIA modüllerini de Secure Boot için imzalar.

## v1.2.3.1 Yenilikleri

- **[Prism](#prism) 0.1.4, Kōon Browser'ın yerini aldı:** dört sürümde de varsayılan tarayıcıdır; Shell Sürümü'nün dock'unda ve KDE Sürümü'nün macOS 26 dock'larında da onun yerindedir. Kōon Browser'ın yer imleri, geçmişi ve parolaları taşınmaz; dosyaları ev dizininizde kalır. Daha önce oluşmuş bir macOS 26 dock'unda çalışmayan bir Kōon Browser simgesi kalır: onu kaldırıp Prism'i sabitleyin.
- **Korumalı video ve kodekler:** Prism, Widevine'i sormadan kendiliğinden indirir. H.264 ve AAC, Prism'in ayarlarından açabileceğiniz bir indirmedir. [Sınırlamalarını](#prism) okuyun.
- **Kōon Hub ve Kōon Karşılama (koon-apps `v0.2.1`):** Kōon Hub artık Widevine kurmaz; yalnızca okuyan **Medya ve Kodek Durumu** ile **Grafik ve GPU Sürücüleri** kartları geldi. Kōon Karşılama'da Prism'i açan bir **Tarayıcı Verilerini İçe Aktar** kartı var.
- **Kōon Store `v0.1.2`** artık her sürümde, varsa masaüstünün kendi yazılım merkezinin yanında gelir.
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.3.1"` yazar.

## v1.2.3.0 Yenilikleri

- **Kōon çekirdeği (tüm sürümler):** Fedora çekirdeğinin yerini BORE zamanlayıcısı, 1000 Hz tik, tam kesintililik (full preemption), NTSYNC ve `sched_ext` içeren [`7.3.8-300.koon.fc45`](https://github.com/egehansimarikk/koon-kernel) aldı. NVIDIA'nın açık modülleri (`620.85.02`) bu çekirdek için yeniden derlenir. Bkz. [Çekirdek](#çekirdek).
- **Yeni Secure Boot anahtarı:** çekirdek ve NVIDIA modülleri artık BlueBuild'in anahtarıyla değil, Kōon OS'un kendi anahtarıyla imzalıdır. **Secure Boot açıksa güncellemeyle yeniden başlatmadan önce anahtarı kaydedin**, yoksa yeni sistem başlamaz. Bkz. [Secure Boot](#1-secure-boot). Yalnızca sertifikayı taşıyan imajı almış sistemlerde bir bildirim bunu hatırlatır ve arka plan güncellemeleri duraklatılır.
- **Kōon Karşılama ve Kōon Hub (koon-apps `v0.2.0`):** ikisi de yeni bir Material You arayüzü kullanır. Kōon Karşılama artık dört sürümde de aynı penceredir; KDE Sürümü'nün önceki penceresinin ve koon-shell'inkinin yerini alır. Shell Sürümü'nde klavye düzeni Kōon Ayarları'ndadır, oturum dili `~/.config/koon/wayfire/environment` dosyasındaki `LANG=` satırıdır.
- **EasyEffects ve JamesDSP'nin yerini Kōon DSP aldı.** İmajın parçasıdır, dock ve panellerde yer alır; `ujust koon-audio-eq` onu açar. Önceki imajların kurduğu iki Flatpak, güncellemeden sonraki ilk açılışta bir kez kaldırılır (`koon-dsp-migration.service`). Ön ayarları `~/.var/app/` içinde kalır, yalnızca kendi hesabınıza kurduğunuz (`--user`) kopyalara dokunulmaz, birini yeniden kurarsanız da silinmez; onu Kōon DSP ile birlikte çalıştırmayın.
- **Shell Sürümü'nde Kōon Audio'nun yerini de Kōon DSP aldı.** Hızlı Ayarlar'daki *Advanced audio settings* onu açar. Kōon Audio'nun açtığı ekolayzır, artık onu kapatabilecek bir şey olmadığı için bir sonraki girişte kaldırılır; ayarları `~/.config/koon/audio-eq.json` dosyasında kalır.
- **Turing öncesi NVIDIA kartları** (GTX 10 serisi ve öncesi) artık kendiliğinden `nouveau`'ya geçer: ilk açılış bunu ayarlar, sonraki yeniden başlatmadan itibaren çalışır. `ujust enable-nouveau` ve `ujust disable-nouveau` aynısını elle yapar. Bkz. [NVIDIA](#nvidia).
- **KDE Sürümü: macOS 26 Koyu ve Açık iyileştirildi.** Bkz. [Görünüm](#görünüm).
  - **Cam pencereler:** iki tema da MacTahoe Kvantum bileşenlerini kullanır (koyu temada MacTahoe Dark); pencereler hafif saydam ve arkası bulanıktır.
  - **Yüzen dock:** simgeleri kadar geniştir, uygulamalarınızı ve Çöp Kutusu'nu taşır; bir pencere ekranı kapladığında veya üzerine taşındığında gizlenir. Crystal Dock'u önceki bir imaj güncellemesiyle aldıysanız artık yoktur: bir sonraki girişinizde Kōon OS onun otomatik başlatma girdisini kaldırır, bir macOS 26 teması kullanıyorsanız ve alt paneliniz yoksa yeni dock'u ekler.
  - **GTK uygulamalarında da trafik ışığı düğmeleri:** bu temalarda GTK 3 ve 4 uygulamalarında da kapat, küçült ve büyüt solda olur; Kōon OS Dark ile yeniden sağa geçer.
- **Düzeltildi:** `ujust koon-secureboot` anahtarın zaten kayıtlı olduğunu fark etmiyordu.
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.3.0"` yazar.

## v1.2.2.9 Yenilikleri

- **Shell Sürümü Wayfire'da (koon-shell `v0.1.7`):** Kōon Masaüstü ve giriş ekranı artık önceki bileşik yöneticinin yerini alan [Wayfire](https://wayfire.org) üzerinde çalışır. Pencereler kısa yakınlaştırma animasyonlarıyla açılıp kapanır, **Alt+Tab** 3B pencere değiştiricidir, **Super+Tab** tüm çalışma alanlarını, **Super+W** bulunduğunuz çalışma alanındaki tüm pencereleri gösterir ve dört çalışma alanı vardır (**Super+1…4**). Ekranlar 15 dakika boşta kalınca Wayfire'ın kendisiyle kapanır, bu yüzden `wlopm` artık kurulu gelmez. Güncellemeden sonraki ilk girişinizde `~/.config/koon/wayfire/` yeni varsayılanlarla oluşturulur; diliniz, klavye düzeniniz, duvar kâğıdınız ve diğer değişkenleriniz eski `environment` dosyasından alınır. Önceki bileşik yöneticinin dosyalarına eklediğiniz kısayollar veya açılış programları taşınmaz: bunları `~/.config/koon/wayfire/wayfire.ini` veya `autostart` dosyasına ekleyin. `/etc/greetd/config.toml` dosyasını düzenlediyseniz bkz. [Shell Sürümü](#shell-sürümü).
- **KDE Sürümü: macOS 26 Koyu ve Açık.** MacTahoe temalarına dayanan iki isteğe bağlı genel tema: global menülü yarı saydam menü çubuğu, pencerelerden çekilen yüzen dock, solda pencere düğmeleri, bulanıklık ve Magic Lamp. Varsayılan yine Kōon OS Dark'tır. Kōon OS Dark'ı düzeniyle seçmek artık pencere düğmelerini de sağa geri getirir; önceden bunu yapmıyordu. Bkz. [Görünüm](#görünüm).
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.2.9"` yazar.

## v1.2.2.8 Yenilikleri

- **Güç profilleri (tüm sürümler):** `tuned` ve `tuned-ppd` her sürümde kurulu ve etkindir; Shell Sürümü'nde power-profiles-daemon'ın yerini alır. **Performans**, **Dengeli** ve **Güç Tasarrufu** profillerinin hepsi sunulur; sanal makinelerde ve ACPI platform profili olmayan dizüstülerde (birçok Clevo modeli) de.
- **Tepkisellik (tüm sürümler):** zram takas alanı zstd ile sıkıştırılır, `vm.swappiness` `180`, `vm.page-cluster` `0` olur. Her sürücü kendisine uyan G/Ç zamanlayıcısını alır: NVMe için `none`, SSD ve SD kartlar için `mq-deadline`, sabit diskler için `bfq`. Bluetooth seste SBC-XQ, mSBC (geniş bantlı aramalar) ve donanım ses düzeyi açılır. Bkz. [Performans ayarları](#performans-ayarları).
- **Donanımla video çözme (tüm sürümler):** Firefox ve Kōon Browser videoyu GPU'da çözer (VA-API); Kōon Browser ayrıca Wayland üzerinde yerel olarak çalışır. NVIDIA'da sürücü yüklüyken `NVD_BACKEND=direct` ve `MOZ_DISABLE_RDD_SANDBOX=1` ayarlanır. Sürücüler (her kodekli Mesa, Intel iHD ve i965, nvidia-vaapi-driver) imajda zaten vardı; derleme artık onları denetler.
- **`ujust setup-gpu`:** masaüstünü ve ekranları hangi GPU'nun sürdüğünü, her GPU'nun donanımda neleri çözdüğünü de gösterir; imajdaki sürücünün desteklemediği Turing (GTX 16 / RTX 20) öncesi NVIDIA kartlarını tanır ve `nouveau`'nun onları sürmesini sağlayan komutu yazar.
- **Shell Sürümü (koon-shell `v0.1.6`):** tek terminal ve tek dosya yöneticisi: foot yerine kitty, PCManFM-Qt yerine Nautilus gelir (File Roller, Sushi önizlemeleri, MTP ile telefonlar ve Windows paylaşımlarıyla); klasörleri Nautilus açar. LXQt Archiver yerine File Roller gelir. Başlatıcı bellekte hazır bekler, **Super** onu anında açar; gece ışığı (wlsunset) gün batımından gün doğumuna kadar çalışır; başlık çubukları daha koyu, kenarlık vurgu rengindedir. GTK uygulamaları varsayılan olarak koyu temayla açılır (adw-gtk3-dark, Papirus-Dark simgeler). fish, fuzzel, cliphist ve JetBrains Mono da kurulu gelir. Mevcut hesaplar yeni kısayolları, açılış programlarını, kök menüyü ve pencere temasını o sürümün bileşik yönetici yapılandırma geçişiyle aldı (şema 4).
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.2.8"` yazar.

## v1.2.2.7 Yenilikleri

- **Güncelleme bildirimi (tüm sürümler):** `koon-auto-update.timer` günde bir kez en yeni imajı, arka plan güncellemesinin zaten yaptığı gibi, hazırlar ve bekleyen bir imaj varsa masaüstü bildirimi gönderir (imaj başına bir kez). Sistemi asla yeniden başlatmaz.
- **Kōon Hub (koon-apps `v0.1.7`):** dosyadan veya GitHub'dan kurduğunuz uygulamaları izler, sürümlerinde güncelleme arar ve yeni sürümü, hata olursa geri alarak yerine koyar. Yeni **Kōon Seçkisi** sekmesi Nocturne ve Neiro'yu tek tıkla kurar. Kaldırma menü girdisini, simgeleri ve kalıntıları siler.
- **Shell Sürümü (koon-shell `v0.1.5`):** ekran 15 dakika boşta kalınca kapanır (bunun için `wlopm` kurulu gelir), pil %15'in altına düşünce uyarı gelir, Kōon Ayarları'nda Kısayollar sayfası vardır ve Hızlı Ayarlar çıkış örnekleme hızını gösterir. Mevcut hesaplar yeni boşta bloğunu o sürümün bileşik yönetici yapılandırma geçişiyle aldı (şema 3).
- **`ujust setup-gpu`:** GPU'nun, NVIDIA sürücüsünün ve hibrit dizüstülerde geçiş araçlarının salt okunur denetimi. `ujust setup-gaming` artık `vm.max_map_count` değerini de denetler.
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.2.7"` yazar.

## v1.2.2.6 Yenilikleri

- **Düzeltildi: Shell Sürümü'nde oturum açma.** Parola girildikten sonra Kōon Masaüstü yerine giriş ekranı geri geliyordu.
- **Kōon Hub (koon-apps `v0.1.6`):**
  - `.AppImage` dosyalarından ve `.tar.gz`, `.tar.xz`, `.tar.zst` arşivlerinden uygulama kurar ve kaldırır. AppImage açılarak (extract) kurulur, bu yüzden FUSE (`libfuse.so.2`) gerekmez. Kurulan uygulamalar menü girdisi ve simge alır.
  - Sistem ve Flatpak güncellemelerini arka planda denetleyip bildirim gönderir; sistem tepsisi olan masaüstlerinde tepsi simgesi de gösterir. KDE, GNOME ve COSMIC Sürümleri'nde girişte başlar, Shell Sürümü'nde başlamaz.
  - Bir sertifikayı sisteme ve tarayıcılarınıza (Firefox, Chromium ve Kōon Browser) kurar. Tarayıcılar için gereken `nss-tools` paketi artık tüm sürümlerde.
- **Kōon Browser 0.1.2:** ayarlarındaki **Varsayılan yap** artık çalışır ve sistem ayarları onu varsayılan tarayıcı olarak sunar.
- **Önyükleme menüsü:** girdiler daha yüksek ve daha aralıklı, üst üste binmez.
- **`ujust setup-audio`:** profili artık varsayılan olarak 192 kHz yerine 24 bit / 48 kHz'de çalışır, 192 kHz'e kadar geçiş sürer. Daha önce kullandıysanız bir kez daha çalıştırın.
- **fastfetch:** daha ayrıntılı bir düzen ve yeni bir Kōon OS logosu; artık imaj güncellemeleriyle güncel kalır. Zaten `~/.config/fastfetch/config.jsonc` dosyası olan bir hesap, dosya silinene kadar eski düzeni korur.
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.2.6"` yazar.

## v1.2.2.5 Yenilikleri

- **Düzeltildi: Shell, GNOME ve COSMIC Sürümleri'nde Flatpak kurulumu.** Kōon Hub'ın **Oyun Kurulumu** ve **Çoklu Ortam Kodekleri** kartları (`ujust setup-gaming`, `ujust setup-codecs`), açılıştan sonraki ilk Flatpak kurulumu ağ bağlantısıyla çalışana kadar "remote flathub not found" hatasıyla başarısız olabiliyordu. Bu sürümler artık Flathub uzak deposunu açılışta, imajdaki kopyasından ve ağ gerektirmeden ekler; iki komut da depo hâlâ yoksa kendisi ekler (tüm sürümlerde).
- **Kutudan çıktığı gibi ses ve video:** GStreamer'ın base, good, bad-free ve libav eklentileri tüm sürümlerde; GStreamer uygulamaları FLAC, AAC ve ALAC'ı 24 bit / 192 kHz'e kadar ek kurulum gerektirmeden çalar.
- **Nocturne:** Kōon Hub'da (**Sistem & Bakım**), Nocturne'ü terminalsiz kuran, yeniden kuran veya güncelleyen yeni bir **Nocturne** kartı var. Kart yeni `ujust install-nocturne` komutunu çalıştırır; komut en son [Nocturne](https://github.com/egehansimarikk/Nocturne) sürümünü (Deezer masaüstü istemcisi) parola sormadan `~/.local` altına kurar. Gerektirdiği WebKitGTK 4.1 artık tüm sürümlerde.
- **Kōon Browser 0.1.1** (ve koon-apps `v0.1.3`): artık varsayılan tarayıcı olup olmadığını anlayabiliyor ve kendini varsayılan yapabiliyor; yer imi çubuğu varsayılan olarak her sekmede gösterilir (Ctrl+Shift+B gizler).
- **Önyükleme menüsü:** tüm sürümlerde gizlenmek veya 1 saniye gösterilmek yerine her zaman 8 saniye gösterilir. Bkz. [Önyükleme menüsü](#önyükleme-menüsü).
- **Derleme denetimi:** Shell Sürümü'nün bir duvar kâğıdı ayarı (masaüstü, giriş veya kilit ekranı) eksik bir resmi gösterirse derleme başarısız olur.
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.2.5"` yazar.

## v1.2.2.4 Yenilikleri

- **Dört sürümün hepsinde Kōon Hub** (KDE, GNOME, COSMIC ve Shell), koon-apps `v0.1.2` paketinden. **Sistem & Bakım** sekmesi çalışan, sıradaki ve önceki sistem imajlarını gösterir; terminal kullanmadan sistemi günceller, geri alır ve Secure Boot anahtarını sıraya alır. Bkz. [Kōon Hub](#kōon-hub-bakım-ve-hata-uyarıları).
- **Hata ve sistem sağlığı uyarıları:** `koon-hub --watch-errors` girişte başlar. Bir bildirim ve bir pencere sorunu anlatır; pencerede sorunu gidermeyi deneyen bir düğme bulunur:
  - hata veren ağ, Bluetooth, ses veya NVIDIA güç servisi: **Hizmeti Yeniden Başlat** (sistem servisleri parolanızı sorar);
  - başarısız arka plan güncellemesi: **Güncellemeyi Yeniden Dene** veya **Sistemi Geri Al**;
  - azalan disk alanı: kullanılmayan Flatpak çalışma zamanlarını ve eski sistem günlüklerini silen, dosyalarınıza dokunmayan **Önbellekleri Temizle**;
  - Secure Boot'un reddettiği NVIDIA sürücüsü: **Secure Boot Anahtarını Kaydet**; başka bir nedenle çalışmayan sürücü: **Sistemi Geri Al**.
- **Oyun başlatıcıları:** Kōon Hub'ın **Uygulamalar ve Oyun** sekmesi Steam, Heroic Games Launcher, Lutris ve ProtonUp-Qt'yi Flathub'dan kurar ve kaldırır.
- **Donanım uyarıları:** izleyici artık aşırı ısınma, tükenmek üzere olan bellek ve disk sağlığı sorunları için de uyarır.
- **Dört sürümün hepsinde Kōon Browser 0.1.0**, Firefox'un yanında. Kullanmadan önce sınırlamalarını okuyun.
- **Diller ve simgeler:** Kōon Hub ve Kōon Browser İngilizce, Türkçe, Almanca, Rusça, Fransızca, İspanyolca ve Japonca konuşur (son beşini ana dili konuşanlar gözden geçirmedi). Her Kōon uygulamasının kendi simgesi var.
- **`ujust` ile güncelleme ve geri alma:** yeni `ujust koon-rollback` önceki imaja döner; `ujust koon-update` artık `bootc upgrade` kullanır. Arka plan güncellemeleri yalnızca indirir ve hazırlar; sistem kendiliğinden asla yeniden başlamaz.
- **Shell Sürümü: var olan hesaplar yeni bileşik yönetici varsayılanlarını alır** (şema 2); hata izleyicisi de buna dahildir. Değiştirdiğiniz dosya önce `<ad>.bak.<tarih>-<saat>` olarak kaydedilir, sonra değiştirilir; bir bildirim yedeğin yerini söyler. Değişikliklerinizi yedekten geri kopyalayın. Kōon Ayarları'ndaki fare ve dokunmatik yüzey ayarları korunur, sembolik bağlantılara dokunulmaz.
- **Düzeltildi: Secure Boot anahtar kaydı.** `v1.2.2.3`'te `ujust koon-secureboot` anahtarı okuyamıyor ve bulunamadığını bildiriyordu.
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.2.4"` yazar.

## v1.2.2.3'teki yenilikler

- **Yeni: GNOME Sürümü** (`koon-os-gnome`): Fedora Silverblue'nun sunduğu gibi GNOME. Hesabınızı ilk açılışta oluşturursunuz (GNOME Initial Setup). Bkz. [GNOME ve COSMIC Sürümleri](#gnome-ve-cosmic-sürümleri).
- **Yeni: COSMIC Sürümü** (`koon-os-cosmic`): Fedora paketlerinden, kendi giriş ekranıyla System76'nın COSMIC masaüstü. Kurulum aracı hesabınızı sorar; hesapsız kurulan sistem ilk açılışta bir hesap ister.
- **Dört kurulum ISO'su:** her yayında her sürüm için bir tane vardır; elle çalıştırıldığında build-iso'nun `edition` girdisi `gnome` ve `cosmic` değerlerini de alır.
- **Sürüm:** `/etc/os-release` artık `IMAGE_VERSION="1.2.2.3"` yazar.

## v0.1.2.2'deki yenilikler

- **Sistemde sürüm bilgisi:** `/etc/os-release`, Kōon OS sürümünü `IMAGE_VERSION="0.1.2.2"` olarak kaydeder. `VERSION_ID` Fedora'nın sürümü olarak kalır.
- **Shell Sürümü: her zaman bir kullanıcı hesabı vardır.** Kurulum aracı hesap ekranını gösterir; hesapsız kurulan sistem ilk açılışta bir hesap ister.
- **Shell Sürümü: koon-shell `v0.1.4`.** **Kōon Ayarları** (`koon-settings`): görünüm, panel ve dock, ekranlar, klavye, ağ ve Bluetooth ile Secure Boot anahtar kaydı içeren bir Hakkında sayfası. Orada uygulanan ekran düzeni sonraki girişte de korunur; vurgu rengi Kōon Wallpapers'ta seçilen duvar kâğıdını izler. Başlatıcıdan kopyalama, ekran ayarları ve kalıcı monitör düzenleri için `wl-clipboard`, `wlr-randr` ve `kanshi` kurulu gelir.
- **Shell Sürümü: [Kōon uygulamaları](#kōon-uygulamaları)** (koon-apps `v0.1.0`): Kōon Hub, Performance, Audio, Capture, Clipboard ve Wallpapers.
- **Shell Sürümü kısayolları değişti:** **Print** artık bir alan seçer, **Shift+Print** tüm ekranı alır (önceden tersiydi), **Super+V** pano geçmişini açar ve bileşik yöneticiyi yeniden yükleme **Super+Ctrl+R** oldu. Daha önce giriş yapmış hesaplar eski dosyalarını korur; güncellemek için bkz. [Shell Sürümü](#shell-sürümü).
- **Tek Secure Boot parolası: `koonos`.** `ujust enroll-secure-boot-key` artık `ujust koon-secureboot` komutunu çalıştırır; böylece her düğme ve komut, kurulum aracıyla aynı parolayı kullanır.
- **build-iso:** elle çalıştırıldığında `edition` girdisi tek bir ISO (`kde` veya `shell`) ya da ikisini (`all`) oluşturur.
- **KDE Sürümü: koon-shell renklerinde Kōon Dark.** Shell Sürümü'nün gece rengi `#0b0e17` yüzeyleri ve gök mavisi `#38bdf8` vurgusu, düz başlık çubukları, panel ve menülerin arkasında bulanıklık, yarı saydam Konsole ve çift tıkla açma. **Meta+Space** KRunner'ı açar. Var olan bir hesaba uygulamak için `ujust koon-defaults` çalıştırın (Meta+Space'i **Sistem Ayarları > Klavye > Kısayollar > KRunner** bölümünden ekleyin).
- **`ujust setup-gaming`** artık Heroic, ProtonUp-Qt ve Vesktop'u da kurar. **İki sürümde de yeni:** `ujust setup-codecs` VLC'yi kurar.

## v0.1.2.1'deki yenilikler

- **Shell Sürümü: koon-shell `v0.1.2`.** Panelde sistem tepsisi (StatusNotifierItem: Steam, Discord, VPN istemcileri…), ilk girişte `koon-welcome` penceresi ve kilitli giriş ekranı: bileşik yönetici karşılama ekranını hiçbir kısayol olmadan çalıştırır, bu yüzden orada **Super+Enter** terminal açamaz. Açılış ekranı, giriş ekranı, kilit ekranı ve masaüstü artık Kōon OS duvar kâğıdını ve onun gece rengini paylaşır. Metin düzenleyici, resim görüntüleyici, medya oynatıcı, arşiv yöneticisi ve süreç izleyici kurulu gelir.
- **KDE Sürümü: Kōon OS Deepin yenilendi.** Cam altında Kōon Dark renkleri: arkası bulanıklaştırılan 46 px yüzen, yarı saydam dock, kompakt Kickoff menüsü, koyu KvGnomeDark Kvantum teması ve Papirus-Dark simgeleri. **Sistem Ayarları > Global Tema** ekranında seçildiğinde Kvantum teması ve KWin efektleri artık oturumu kapatmadan, anında uygulanır.
- **İki sürümde de yeni komutlar:** `ujust setup-gaming`, `ujust setup-audio` ve `ujust setup-dev`. Bkz. [Komutlar](#komutlar).

## Kurulum

İki yol vardır: [ISO ile sıfırdan kurulum](#iso-ile-kurulum) veya mevcut bir sistemden rebase.

Rebase için x86_64 üzerinde çalışan bir **Fedora Atomic** sisteminiz olmalı. Geleneksel (atomik olmayan) bir dağıtımdan rebase yapılamaz. Aynı masaüstünden başlayın: KDE Sürümü için [Fedora Kinoite](https://fedoraproject.org/atomic-desktops/kinoite/), GNOME Sürümü için [Fedora Silverblue](https://fedoraproject.org/atomic-desktops/silverblue/), COSMIC Sürümü için [Fedora COSMIC Atomic](https://fedoraproject.org/atomic-desktops/cosmic/). Farklı bir masaüstünden geçiş önerilmez.

Aşağıdaki komutlar KDE Sürümü içindir. Başka bir sürüm için `koon-os-kde` yerine `koon-os-shell`, `koon-os-gnome` veya `koon-os-cosmic` yazın. Shell Sürümü'ne geçmenin daha temiz yolu ISO ile sıfırdan kurulumdur; rebase, eski masaüstünün ayarlarını ev klasörünüzde bırakır.

### 1. Secure Boot

Secure Boot kapalıysa bu adımı atlayın. [Kōon çekirdeği](#çekirdek) ve NVIDIA modülleri Kōon OS anahtarıyla imzalıdır. Bu anahtarı Kōon OS ile yeniden başlatmadan **önce** kaydetmeniz gerekir.

> **Zaten Kōon OS kullanıyorsanız ve Secure Boot açıksa:** Kōon çekirdeğinden önceki imajlar BlueBuild anahtarıyla imzalıydı. Kōon OS anahtarını Kōon çekirdekli ilk imajla yeniden başlatmadan **önce** kaydedin; yoksa sistem başlamaz. `ujust koon-secureboot` komutunu çalıştırın (veya Kōon Karşılama'da **Anahtarı Kaydet** düğmesine basın), yeniden başlatın, **Enroll MOK** seçeneğini seçip `koonos` yazın; daha eski imajlarda aşağıdaki komutları kullanın. Yeni sistem zaten başlamıyorsa açılış menüsünden öncekini seçip anahtarı orada aşağıdaki komutlarla kaydedin.
>
> Yalnızca yeni sertifikayı taşıyan imajı almış bir sistem, anahtar kaydedilene kadar arka plan güncellemelerini duraklatır (`sudo bootc upgrade` ve `ujust koon-update` bir uyarıyla çalışmaya devam eder). Doğrudan `v1.2.2.9` veya daha eskisinden güncellenen bir sistem **ne hatırlatma alır ne de güncellemeleri duraklatır**.

```bash
curl -fsSLo /tmp/koon-os.der \
  https://github.com/egehansimarikk/koon-os/raw/refs/heads/main/files/system/etc/pki/akmods/certs/koon-os.der
sudo mokutil --import /tmp/koon-os.der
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
ujust koon-defaults   # isteğe bağlı, KDE Sürümü: Kōon masaüstü, panel ve fastfetch ayarları
systemctl reboot
```

KDE Sürümü'nde yeni kullanıcı hesapları masaüstünün tamamını kendiliğinden alır. Önceden var olan hesaplar, siz `ujust koon-defaults` çalıştırana kadar kendi panel ve duvar kâğıdını korur. Komutu Plasma içindeki bir terminalden çalıştırın. **Temanızı, panellerinizi, masaüstü bileşenlerinizi ve duvar kâğıdınızı değiştirdiği** için önce onay ister. Değiştireceği dosyaları önce `~/.config/koon-backup-*` dizinine yedekler.

Açılış ekranı, giriş ekranı, kilit ekranı varsayılanı ve Sistem Hakkında sayfası tüm sistem için geçerlidir. Kendi temasını veya simgelerini hiç seçmemiş bir hesap, Kōon renklerini ve simgelerini kendiliğinden de alabilir.

## Görünüm

Bu bölüm KDE Sürümü'nü anlatır. Önyükleme menüsü ve açılış ekranı tüm sürümlerde, duvar kâğıtları Shell Sürümü'nde de aynıdır; diğer masaüstleri [Shell Sürümü](#shell-sürümü) ve [GNOME ve COSMIC Sürümleri](#gnome-ve-cosmic-sürümleri) bölümlerindedir.

| Nerede | Ne görürsünüz |
|---|---|
| Önyükleme menüsü | Açılış ekranıyla aynı renklerde, Kōon logolu koyu bir GRUB teması. Bkz. [Önyükleme menüsü](#önyükleme-menüsü). |
| Açılış | Kōon logosu ve ses seviyesi animasyonu içeren bir Plymouth teması. Aygıt yazılımı (firmware) ve Fedora logoları çizilmez. |
| Giriş | Kōon Dark renkleriyle, Kōon logolu masaüstü duvar kâğıdı. |
| Masaüstü | **Kōon OS Dark** genel teması: Kōon Dark renkleri (mor ve camgöbeği vurgulu Breeze Dark), Papirus-Dark simgeleri ve 4K dalga duvar kâğıdı. |
| Duvar kâğıtları | **Sistem Ayarları → Duvar Kâğıdı** içinde on iki tane daha: Kutup Işığı, Ufuk, Halkalar, Spektrum, Sade ve Alacakaranlık (açık renkli) ile altı manzara resmi: Kıyı Gelgiti, Ayaz Şafağı, Çayır Sabahı, Sakura Avlusu, Gün Batımı Vadisi ve Alacakaranlık Uçurumu. Shell Sürümü bunları Kōon Wallpapers ve Kōon Ayarları içinde gösterir. |
| Panel | Altta, yüzen: başlatıcı, Dolphin, Konsole, varsayılan tarayıcınız, Sistem Ayarları, Kōon DSP, ses denetimi hep görünen sistem tepsisi ve saat. |
| Konsole | **Kōon** profili ve renk şeması. |
| Sistem Hakkında | Kōon logosu, adı ve proje bağlantısı. |
| Diğer genel temalar | **Sistem Ayarları → Genel Tema** içinde: **Kōon OS Deepin** (bkz. `ujust layout-deepin`), **macOS 26 Koyu** ve **macOS 26 Açık**. |

**macOS 26 Koyu ve Açık**, Vince Liuice'in [MacTahoe](https://github.com/vinceliuice/MacTahoe-kde) temalarına dayanan isteğe bağlı genel temalardır: Plasma stili, renkler, pencere dekorasyonu, Kvantum bileşenleri, simgeler ve imleçler imajda hazır gelir. **Sistem Ayarları → Genel Tema** içinden birini seçip **Masaüstü ve pencere düzeni** kutusunu işaretlediğinizde:

- üstte 28 px yarı saydam bir menü çubuğu: solda başlatıcı ve global menü (odaktaki uygulamanın Dosya, Düzen… menüleri), sağda sistem tepsisi ve saat;
- altta ortalanmış, simgeleri kadar geniş, yüzen bir dock (bir Plasma paneli); uygulamalarınızı ve Çöp Kutusu'nu taşır: bir pencere ekranı kapladığında veya üzerine taşındığında gizlenir, imleç alt kenara değince geri gelir. Temayı kutuyu işaretlemeden seçerseniz yalnızca bu dock eklenir, o da alt paneliniz yoksa;
- arkası bulanık, hafif saydam pencerelerle MacTahoe Kvantum bileşenleri (Dolphin'in kenar çubuğu ve dosya görünümü de dahil);
- başlık çubuğunun solunda, KDE ve GTK uygulamalarında aynı biçimde kapat, küçült ve büyüt düğmeleri, bulanıklık ve Magic Lamp küçültme efekti, oturumu kapatmadan gelir.

Düzen, panellerinizin ve masaüstü bileşenlerinizin yerini alır. KDE ve Qt uygulamaları menülerini menü çubuğunda gösterir; global menüsü olmayan uygulamalar, örneğin çoğu GTK ve Electron uygulaması, kendi menülerini korur. Geri dönmek için aynı kutu işaretliyken **Kōon OS Dark**'ı seçin: alttaki panel, sağdaki düğmeler ve normal küçültme animasyonu geri gelir. Yeni hesaplar yine Kōon OS Dark ile başlar. macOS, Apple Inc.'in ticari markasıdır; Kōon OS'un Apple ile bir bağı yoktur.

KDE Sürümü, Fedora Kinoite 45 gibi **Plasma Login Manager** kullanır. Hiçbir sürümde SDDM kurulu değildir. Giriş ekranında sistem genelinde varsayılan bir profil resmi ayarlanamaz; resminizi **Sistem Ayarları → Kullanıcılar** bölümünden seçebilirsiniz. Kōon profil resmi de seçenekler arasındadır. Giriş arka planını **Sistem Ayarları → Giriş Ekranı** bölümünden değiştirebilirsiniz.

### Önyükleme menüsü

Önyükleme menüsü her zaman 8 saniye gösterilir; böylece her açılışta önceki sistem imajını seçebilirsiniz. Kōon OS bunu `/boot/grub2/custom.cfg` dosyasında ayarlar: önyükleme yapılandırması bootupd'nin sabit yapılandırmasıdır, `/etc/default/grub` yoktur ve `GRUB_TIMEOUT` etkisizdir. Kendinize ait bir `custom.cfg` varsa ona dokunulmaz ve menü bootupd'nin 1 saniyelik süresini korur.

`/boot` imajla gelmez, kurulum programı tarafından oluşturulur. `koon-grub-theme.service` her açılışta temayı oraya kopyalar ve `/boot/grub2/console.cfg` ile `custom.cfg` dosyalarını yazar. Bu yüzden menü, kurulumdan, rebase'den ya da temayı değiştiren bir güncellemeden sonraki ikinci açılıştan itibaren temalı görünür. Servis önyükleme girdilerine dokunmaz ve `grub2-mkconfig` çalıştırmaz. Secure Boot açıkken Fedora'nın GRUB'u başka yazı tipi yüklemediği için menü yazıları GRUB'un daha küçük yerleşik yazı tipiyle görünür.

bootupd'nin 1 saniyelik süresiyle düz metin menüsüne dönmek için:

```bash
sudo systemctl disable koon-grub-theme.service
sudo /usr/libexec/koon/grub-theme remove
```

## Shell Sürümü

Shell Sürümü **Kōon Masaüstü**'nü çalıştırır: [Wayfire](https://wayfire.org) Wayland bileşik yöneticisi üzerinde, bu depodan derlenen [koon-shell](apps/koon-shell). Pencerelerin çevresindeki her şey koon-shell'in Rust ile yazılmış kendi programıdır: sistem tepsili panel, dock, başlatıcı, bildirim merkezi, kilit ekranı, giriş ekranı ve ayarlar uygulaması. KDE Plasma, GNOME veya SDDM içermez; mako, swaylock ve tuigreet de yoktur. KDE Sürümü koon-shell'den etkilenmez ve Plasma masaüstünü değişmeden korur.

**Giriş:** greetd, Kōon giriş ekranı `koon-greeter`'ı Wayfire içinde tam ekran çalıştırır. Hesabınızı seçin, parolanızı yazın ve **Enter**'a basın: Kōon Masaüstü açılır. Oturum seçici (Kōon Masaüstü önceden seçilidir), klavye düzeni göstergesi ve güç menüsü vardır. Giriş ekranı kilitlidir: Wayfire onu koon-shell'in hiçbir kısayol yüklemeyen kiosk yapılandırmasıyla (`/usr/share/koon/wayfire-greeter.ini`) çalıştırır; bu yüzden orada kimse terminal (**Super+Enter**) veya pencere değiştirici açamaz. Kurtarma için **Ctrl+Alt+F1…F12** ile metin konsoluna geçmek yine mümkündür.

`/etc/greetd/config.toml` dosyasını düzenlediyseniz güncelleme sizin kopyanızı korur; o kopya artık kurulu olmayan önceki bileşik yöneticiyi başlatmaya çalışır ve giriş ekranı siyah kalır. **Ctrl+Alt+F2** ile metin konsoluna geçin, giriş yapın ve `command` satırını `sh -c 'KOON_WAYFIRE_PID=$$ exec wayfire -c /usr/share/koon/wayfire-greeter.ini'` olarak değiştirin.

| Ne | Nerede |
|---|---|
| Panel, dock ve başlatıcı | `koon-panel`, `koon-dock`, `koon-launcher` (**Super**) |
| Sistem tepsisi | panelde, bildirim zilinin solunda: arka plan uygulamalarının simgeleri (Steam, Discord veya bir VPN istemcisi gibi StatusNotifierItem/AppIndicator kullananlar). Sol tık uygulamayı, sağ tık menüsünü açar |
| Karşılama penceresi | [Kōon Karşılama](#karşılama-penceresi), diğer sürümlerdekiyle aynı. **Başlangıçta Göster** işaretini kaldırana kadar her girişte açılır. Oturum dili `~/.config/koon/wayfire/environment` dosyasındaki `LANG=` satırıdır |
| Ayarlar | **Kōon Ayarları** (`koon-settings`, başlatıcıda): duvar kâğıdı ve vurgu rengi, panel ve dock, ekranlar (`wlr-randr` ile çözünürlük, yenileme hızı ve ölçek), tarih, saat ve saat dilimi, klavye, işaretçi, ağ ve Bluetooth ile bir Hakkında sayfası. Ekran sayfasındaki **Uygula** düzeni `~/.config/kanshi/config` dosyasına da kaydeder (kendi `kanshi` profilleriniz korunur), böylece sonraki girişte geri gelir |
| Hızlı Ayarlar | panelde (**Super+A** ya da sistem alanına tıklayın): Wi-Fi, Bluetooth, Rahatsız Etmeyin, güç profili, ses düzeyi ve çıkış aygıtı, parlaklık, medya denetimleri, pil, güç menüsü |
| Ses ve parlaklık göstergesi (OSD) | ses veya parlaklık tuşuna basınca dock'un üstünde görünür |
| Bildirimler | `koon-notify`: sağ üst köşede açılır pencereler ve Rahatsız Etmeyin seçeneği olan geçmiş çekmecesi (**Super+N**) |
| Kilit ekranı | `koon-lock` (**Super+L**), parolanızı PAM ile denetler (`/etc/pam.d/koon-lock`); swayidle onu 10 dakika boşta kalınca ve uyku öncesinde başlatır |
| Terminal | kitty (**Super+Enter**), Kōon renkleri ve JetBrains Mono ile; `chsh -s /usr/bin/fish` için fish kurulu gelir |
| Dosyalar | Nautilus (GNOME Dosyalar), klasörlerin varsayılanı: Boşluk tuşu dosyayı önizler (Sushi), telefonlar (MTP) ve Windows paylaşımları (SMB) kenar çubuğunda görünür. **Kōon Dosyalar** (`koon-files`) da başlatıcıdadır |
| Diskler | **Kōon Disk** (`koon-disk`): disk sağlığı ve bölümler. Yönetici parolası ister |
| Tarayıcı | [Prism](#prism) (varsayılan) ve ilk açılıştan sonra Flatpak olarak kurulan Firefox |
| Metin düzenleyici | FeatherPad |
| Resimler | LXImage-Qt |
| Müzik ve video | mpv (Fedora'nın derlemesi ffmpeg-free'deki özgür kodeklerin çözdüklerini oynatır; diğerleri için VLC gibi bir Flatpak oynatıcı kullanın) |
| Arşivler | File Roller (Nautilus ile); zip, unzip ve 7-Zip ile |
| Sistem izleyici | qps (grafik) ve btop (terminalde) |
| Duvar kâğıdı | Kōon OS duvar kâğıdıyla swaybg. Giriş ve kilit ekranları aynı resmi, açılış ekranının gece rengi üzerinde gösterir. Kendi resminiz için `~/.config/koon/wayfire/environment` dosyasına `KOON_WALLPAPER=/resmin/yolu` yazın. **Kōon Wallpapers**'ta seçilen duvar kâğıdı her girişte bunun yerini alır ve vurgu rengini belirler |
| Ekran görüntüsü | **Print** ekranı dondurur ve bir alan seçtirir: **Enter** kaydedip kopyalar, **Ctrl+C** yalnızca kopyalar, **Ctrl+S** yalnızca kaydeder, **Boşluk** tüm ekranı alır, **Esc** vazgeçer. **Shift+Print** tüm ekranı hemen kaydedip kopyalar, **Ctrl+Print** yalnızca kopyalar (Kōon Capture); `~/Pictures/Screenshots` klasörüne kaydedilir |
| Pano geçmişi | **Super+V** (Kōon Clipboard) |
| Gece ışığı | Varsayılan olarak kapalıdır. **Kōon Ayarları > Ekran ve Gece Işığı** sayfasından açın: wlsunset ekranı gün batımından gün doğumuna kadar ya da tüm gün ısıtır. Batı Türkiye'de bir konum kullanır; kendi konumunuzu `~/.config/koon/wayfire/environment` dosyasına `KOON_LATITUDE=` ve `KOON_LONGITUDE=` olarak yazın |
| Pencereler ve çalışma alanları | **Alt+Tab** 3B pencere değiştirici, **Super+Tab** tüm çalışma alanları, **Super+W** bu çalışma alanındaki tüm pencereler, **Super+1…4** çalışma alanı değiştirir (**Super+Shift+1…4** pencereyi de götürür), **Super+oklar** yarım ekrana yerleştirir veya büyütür, **Super+Q** kapatır |

Bluetooth BlueZ'yi, güç profili tuned'ı (tuned-ppd aracılığıyla) kullanır; ikisi de varsayılan olarak çalışır. GTK uygulamaları koyu temayla açılır (`adw-gtk3-dark`, koyu renk şeması, `Papirus-Dark` simgeler; sistem varsayılanları `/etc/dconf/db/local.d/00-koon-shell` dosyasındadır); hesabınız için `gsettings set org.gnome.desktop.interface …` ile değiştirin.

Ayarlar: kabuk için `~/.config/koon/shell.toml` (giriş ekranının `[greeter]` bölümü dahil sistem varsayılanları `/etc/xdg/koon/shell.toml` dosyasındadır), bileşik yönetici için `~/.config/koon/wayfire/` (kısayollar, giriş aygıtları ve efektler için `wayfire.ini`, Wayfire bunu kaydettiğiniz anda uygular; açılış programları için `autostart`; girişte okunan değişkenler için `environment`). Bu klasör ilk girişinizde `/usr/share/koon-shell/wayfire/` klasöründen oluşturulur. Sonraki imaj güncellemeleri onu değiştirmez: yeni varsayılanlar duyuran bir güncellemeden sonra o klasörle karşılaştırın. Varsayılanlara dönmek için klasörü silin (bu, `environment` dosyasında tutulan dil, klavye ve duvar kâğıdı seçimlerini de sıfırlar). Ayrıntılar `/usr/share/doc/koon-shell/README.md` dosyasındadır.

Kōon Ayarları'ndaki Secure Boot düğmesi `ujust enroll-secure-boot-key` komutunu çalıştırır; bu komut Kōon OS'ta, Kōon Karşılama'nın **Anahtarı Kaydet** düğmesi gibi, `ujust koon-secureboot` komutunu çalıştırır: parola `koonos`'tur (diğer yollar için bkz. [ISO ile kurulum](#iso-ile-kurulum)). `ujust koon-defaults`, `layout-deepin` ve `layout-default` KDE Sürümü'ne aittir; burada yalnızca bir not yazar, hiçbir şeyi değiştirmez. Diğer tüm [komutlar](#komutlar) aynı şekilde çalışır.

### Kōon uygulamaları

Kōon uygulamaları bu depodan ([`apps/`](apps/AGENTS.md)) derlenir ve sistem imajıyla güncellenir. Her sürümde [Kōon Hub](#kōon-hub-bakım-ve-hata-uyarıları), [Kōon Karşılama](#karşılama-penceresi), Kōon DSP ve Kōon Store vardır. Shell Sürümü'nde bu tablodaki diğer uygulamalar da bulunur. [Prism](#prism) tarayıcısı ayrıca yayımlanır ve her sürümde bulunur.

| Uygulama | Ne yapar |
|---|---|
| **Kōon Hub** (`koon-hub`) | [Sistem bakımı ve hata uyarıları](#kōon-hub-bakım-ve-hata-uyarıları) ile düğme olarak `ujust` kurulum komutları |
| **Kōon Performance** (`koon-perf`) | Güç profili ve canlı sistem ölçümleri |
| **Kōon Capture** (`koon-capture`) | Ekran görüntüsü |
| **Kōon Clipboard** (`koon-clip`) | Pano geçmişi ve hızlı notlar. **Super+V** ile açılır; başlatıcıda girdisi yoktur |
| **Kōon Wallpapers** (`koon-wall`) | Duvar kâğıdı galerisi; kabuğun vurgu rengi duvar kâğıdını izler |
| **Kōon Dosyalar** (`koon-files`) | Liste ve ızgara görünümlü, hızlı bir dosya yöneticisi. Penceresi İngilizcedir. Klasörlerin varsayılanı Nautilus olarak kalır |
| **Kōon Disk** (`koon-disk`) | Disk sağlığı (SMART) ile bölüm oluşturma, biçimlendirme ve yeniden boyutlandırma. Penceresi Türkçedir |

Pano geçmişi girişten itibaren kaydedilir ve `~/.local/share/koon-clip/` klasöründe tutulur; `koon-clip --clear` sabitlenmiş girdiler dışında siler. Panel uygulamaların durumunu gösterir; Hızlı Ayarlar'dan Kōon Performance ve Kōon DSP (*Advanced audio settings*) açılır.

**Anlık tekrar:** Kōon Capture'da açın; ardından **Super+Shift+R** son 15, 30 veya 60 saniyeyi masaüstünün sesiyle birlikte `~/Videos/Clips` klasörüne kaydeder. Siz açana kadar kapalıdır ve yeniden başlatınca yine kapanır. Tek ekranı, ilkini kaydeder; `~/.config/koon/wayfire/environment` dosyasındaki `KOON_CAPTURE_OUTPUT=DP-1` başka birini seçer.

Bu imajda olmayan: `supergfxctl` gerektiren GPU modu değiştirme (Fedora 45 için paketlenmiyor). İki GPU'lu dizüstülerde masaüstü tümleşik olanda çalışır, NVIDIA GPU bir uygulama kullandığında uyanır; bazı dizüstülerde geçiş BIOS/UEFI ayarlarından da yapılabilir. Tek pencere ekran görüntüsü Hyprland, Sway ve niri'de çalışır, Wayfire'da çalışmaz.

## GNOME ve COSMIC Sürümleri

Bu iki sürüm, masaüstlerini Fedora'nın sunduğu gibi Kōon OS tabanıyla çalıştırır: NVIDIA sürücüleri, ses ayarları, oyun araçları, önyükleme menüsü ve açılış ekranı, Flatpak uygulamaları ve `ujust` komutları. Kōon teması içermezler, Kōon uygulamalarından yalnızca [Kōon Hub](#kōon-hub-bakım-ve-hata-uyarıları), [Kōon Karşılama](#karşılama-penceresi), Kōon DSP ve Kōon Store ile [Prism](#prism) tarayıcısı vardır; kendi duvar kâğıtlarıyla açılırlar; Kōon duvar kâğıtları `/usr/share/wallpapers/` dizinindedir (örneğin `/usr/share/wallpapers/KoonOS/contents/images/3840x2160.png`).

**GNOME Sürümü:** Fedora Silverblue tabanından Wayland üzerinde GNOME; giriş ekranı GDM'dir. İlk açılışta GNOME Initial Setup dilinizi ve klavyenizi sorar ve kullanıcı hesabınızı oluşturur; KDE Sürümü'ndeki plasma-setup gibi.

**COSMIC Sürümü:** System76'nın Rust ile yazdığı COSMIC masaüstü, Fedora'nın kendi paketlerinden ("COSMIC Desktop" paket grubu) kurulur: panel, dock, başlatıcı, çalışma alanları, COSMIC Files, Terminal, Text Editor, Store, Media Player ve Settings. Giriş ekranı COSMIC'in karşılayıcısıdır (`cosmic-greeter.service`; greetd'yi `/etc/greetd/cosmic-greeter.toml` ile çalıştırır). COSMIC Initial Setup bir hesabın ilk girişinde görünüm ve düzen seçenekleri için açılır; hesap oluşturmaz. Hesabınızı bunun yerine kurulum aracında oluşturursunuz (bkz. [ISO ile kurulum](#iso-ile-kurulum)). Bluetooth BlueZ'yi, güç profilleri Fedora'nın COSMIC paketlerindeki gibi tuned-ppd'yi kullanır.

İkisinde de `ujust koon-defaults`, `layout-deepin` ve `layout-default` yalnızca bir not yazar, hiçbir şeyi değiştirmez. Diğer tüm [komutlar](#komutlar), `koonos` parolasıyla Secure Boot anahtar kaydı dahil, aynı şekilde çalışır.

## Prism

Her sürümde varsayılan web tarayıcısı olarak **[Prism](https://github.com/egehansimarikk/prism)** (`prism`, uygulama menüsünde veya başlatıcıda) bulunur. Her imaj derlemesi en son yayımının RPM'ini kurar ve onu o yayımın SHA-256 listesiyle doğrular. Chromium (CEF ile) üzerinde bir Slint arayüzüdür: profiller, yerleşik reklam, izleyici ve çerez bildirimi engelleyici, Chrome Web Mağazası uzantıları, Firefox, Chrome ve Brave'den içe aktarma, kaldığı yerden sürdürülebilen indirmeler, masaüstü medya denetimleri ve uygulama olarak kurulan siteler. Firefox kullanılmaya devam edilebilir; masaüstünüzün ayarlarından yeniden varsayılan yapabilirsiniz.

Prism, Kōon Browser'ın yerini aldı. Kōon Browser'ın profilini (`~/.local/share/koon-browser/`) ve `~/.config/koon-browser-flags.conf` dosyasını okumaz; yer imleri, geçmiş ve parolalar kendiliğinden taşınmaz. Bu dosyalara dokunulmaz.

**Kullanmadan önce bu sınırlamaları bilin:**

- **Google Güvenli Tarama yoktur:** kimlik avı veya kötü amaçlı yazılım siteleri için uyarı verilmez.
- Google hesabıyla oturum açma ve eşitleme yoktur.
- **Widevine sormadan indirilir:** Prism onu içinde getirmez. Açıldıktan birkaç dakika sonra Chromium'u Widevine'i Google'dan `~/.local/share/prism/WidevineCdm` klasörüne indirir; korumalı video sonraki açılıştan itibaren oynar. Kurulu bir Chrome, Brave, Edge, Vivaldi veya Chromium'daki kopya da kullanılır. Widevine L3'tür; onaylı tarayıcı isteyen bir hizmet yine de reddedebilir.
- **H.264 ve AAC varsayılan olarak kapalıdır:** birlikte gelen Chromium VP9, AV1, Opus, FLAC ve MP3 oynatır, bu ikisini oynatmaz. Prism'de **Settings → General → H.264 and AAC → Download…**, bunları içeren bir Chromium derlemesini (yaklaşık 120 MB) `koon-os.duckdns.org` adresinden indirir, boyutunu ve SHA-256 özetini o sunucunun bildirim dosyasıyla doğrular ve yeniden başlatınca kullanır. Tarayıcının içinde çalışan yerel koddur ve sistem imajının parçası değildir. **Turn off** ve **Remove** ile geri alınır.

**Güncellemeler** iki yoldan gelir. Sistem imajı her gün en son Prism yayımıyla yeniden derlenir. Onu beklemek istemezseniz Kōon Mağazası daha yeni bir yayımı **Yüklü** sayfasında gösterir ve bilgisayarı yeniden başlatmadan ev klasörünüze kurar. Menü girdisi, dock ve varsayılan tarayıcı artık o kopyayı açar. İmaj aynı sürüme geldikten sonraki ilk oturum açılışında bu kopya kendiliğinden, Kōon Mağazası'nda kaldırdığınızda ise hemen silinir; profilleriniz kalır. Terminale `prism` yazmak ve Kōon Hoş Geldiniz'deki **Tarayıcı Verilerini İçe Aktar** imajdaki kopyayı açar; önce yeni olanı kapatın ve aynı profilde daha eski bir Prism kullanmaktan kaçının. Bir güncelleme Prism'i daha yeni bir Chromium (CEF) sürümüne geçirirse, indirilmiş H.264 ve AAC derlemesi yeniden indirilene kadar kullanılmaz.

**WebHID** yapılandırıcıları (VIA, QMK, Wooting ve diğerleri) Prism'in kendi aygıt seçicisini kullanır. Listedeki bir aygıtı kullanıcınız açamıyorsa seçici, kopyalayıp terminalde çalıştırabileceğiniz bir udev kuralı komutu gösterir.

Profilleriniz `~/.local/share/prism/` klasöründedir.

## Karşılama penceresi

**Kōon Karşılama** (`koon-welcome`, koon-apps paketinden) dört sürümde de aynı penceredir. Girişte, sistem diliniz Türkçe, İngilizce, Almanca, Rusça, Fransızca, İspanyolca veya Japonca ise o dilde açılır. Sistem sürümünü, çekirdeği, işlemciyi, ekran kartını, belleği ve şu kartları gösterir:

- **Kōon DSP ile Ses Ayarı:** imajla gelen ekolayzeri açar.
- **Oyun Araçları:** `ujust setup-gaming` komutunu çalıştırır.
- **Ekran Kartı Kontrolü:** NVIDIA sürücüsünün veya `nouveau`'nun yüklü olup olmadığı (Intel veya AMD ekran kartında NVIDIA sürücüsü gerekmediğini söyler).
- **Secure Boot Anahtarı (MOK):** Secure Boot'un açık ve Kōon OS anahtarının kayıtlı olup olmadığı; kayıtlı değilse **Anahtarı Kaydet** düğmesi (`ujust koon-secureboot` çalıştırır, parola `koonos`).
- **WebHID ve Kontrolcü Kuralları:** kuralların yerinde olup olmadığı ve bağlı aygıtlardan hangilerini bir tarayıcının açabileceği.
- **Tarayıcı Verilerini İçe Aktar:** başka bir tarayıcıdaki yer imlerinizi, parolalarınızı ve geçmişinizi taşıyabileceğiniz Prism'i açar.
- **Geliştirici Araçları:** `koon-dev` konteynerini oluşturur (`ujust koon-dev`).
- **Güncellemeler ve Uygulamalar:** Kōon Hub'ı açar.

Girişte açılmasını durdurmak için **Başlangıçta Göster** işaretini kaldırın. Seçim `~/.config/koon-os/welcome.conf` dosyasına kaydedilir; KDE Sürümü'nün önceki penceresinde yaptığınız seçim korunur. Pencereyi istediğiniz zaman `ujust koon-welcome` ile veya uygulama menüsünden yeniden açabilirsiniz. Terminalde `koon-welcome --status` sistem özetini yazdırır.

## Komutlar

Tüm komutları görmek için `ujust` yazın. Komutların ekran çıktıları İngilizcedir. **KDE** ile işaretli komutlar yalnızca KDE Sürümü'nde vardır.

| Komut | Ne yapar |
|---|---|
| `ujust koon-welcome` | [Kōon Karşılama](#karşılama-penceresi) penceresini açar. |
| `ujust koon-audio` | Düşük gecikmeli (256) ve güvenli (512) arabellek arasında geçiş yapar; ardından PipeWire ayarlarını, çıkışları, çalan her ses kartının örnekleme hızını ve bir `pw-top` anlık görüntüsünü gösterir. Seçim, yeniden başlatmalardan sonra da korunur. |
| `ujust koon-audio status` | Hiçbir şeyi değiştirmeden aynı bilgileri gösterir. `low` ve `safe` ile mod doğrudan seçilir. |
| `ujust koon-dev` | Rust, .NET (C#) ve Node.js içeren bir `koon-dev` Distrobox konteyneri oluşturur. Varsayılan Fedora'dır; `ujust koon-dev arch` Arch kullanır. Yeniden çalıştırmak eksik araçları kurar (Arch'ta konteyneri de günceller). |
| `ujust koon-gaming` | Sizi `gamemode` grubuna ekler ve MangoHud ayar dosyanız yoksa oluşturur. Steam Flatpak kuruluysa MangoHud katmanını da ayarlar. |
| `ujust setup-gaming` | Tek adımda oyun: gerekirse Steam, Heroic (Epic, GOG, Amazon), ProtonUp-Qt (Proton-GE) ve Vesktop (Discord) Flatpak'lerini kurar, sürücünüze uyan Flatpak NVIDIA GL/Vulkan eklentisini ekler, Steam'in NVIDIA ve Mesa gölgelendirici (shader) önbelleklerinin 10 GB'a kadar büyümesine ve korunmasına izin verir (yeniden derlemeden kaynaklanan takılmalar azalır), ardından `ujust koon-gaming` komutunu çalıştırır. Önbellek ayarlarını `flatpak override --user --reset com.valvesoftware.Steam` ile geri alın. Ayrıca `vm.max_map_count` değerinin Proton için yeterli olduğunu denetler. |
| `ujust setup-audio` | USB DAC'ler için Hi-Res profili: `~/.config/pipewire/pipewire.conf.d/99-koon-hifi.conf` dosyasını yazar (48 kHz saat, müziğe uymak için 44,1–192 kHz arası geçiş, en iyi yeniden örnekleyici) ve PipeWire'ı yeniden başlatır. PipeWire DAC'yi en iyi biçimiyle, 24 veya 32 bit açar. `ujust setup-audio off` dosyayı kaldırır, `status` durumu gösterir. Komutu eski bir imajda çalıştırmış hesaplar, yeniden çalıştırana kadar 192 kHz saati korur. |
| `ujust setup-codecs` | Kendi kodekleriyle gelen ve neredeyse her ses ve video dosyasını oynatan VLC Flatpak'ini kurar. |
| `ujust setup-gpu` | Salt okunur GPU denetimi: ekran aygıtlarını, her ekranın hangi GPU'ya bağlı olduğunu ve donanımın hangisiyle başladığını (masaüstü orada çizilir), her GPU'nun donanımda neleri çözdüğünü (VA-API: H.264, H.265, VP9, AV1), Turing öncesi NVIDIA kartlarını ve onları `nouveau`'nun sürüp sürmediğini, NVIDIA sürücüsünü ve modül imzalayanını, `nvidia-drm` seçeneklerini, NVDEC değişkenlerini, hibrit dizüstülerde `supergfxctl` veya `envycontrol` kurulu mu diye listeler (ikisi de imajda yoktur; paket katmanlamak yerine PRIME offload satırını yazar). Parola gerektirmez. |
| `koon-auto-update.timer` | Günde bir kez (`koon-auto-update.service`) mevcut yalnızca-hazırlayan `bootc` güncellemesiyle en yeni imajı hazırlar; hazır bir imaj varsa oturum açmış grafik oturumlara masaüstü bildirimi gönderir (imaj başına bir kez). Asla yeniden başlatmaz. |
| `ujust install-nocturne` | En son [Nocturne](https://github.com/egehansimarikk/Nocturne) (Deezer masaüstü istemcisi) sürümünü parola sormadan `~/.local` altına kurar: `nocturne-linux-x86_64.tar.gz` dosyasını `/tmp/nocturne-install` klasörüne indirir, GitHub'ın kaydettiği SHA-256 ile denetler, içindeki `install.sh`'yi çalıştırır ve klasörü siler. Yeniden kurmak veya güncellemek için tekrar çalıştırın. Kaldırmak için `~/.local/bin/nocturne-deezer`, `~/.local/share/applications/nocturne-deezer.desktop` ve `~/.local/share/icons/hicolor/256x256/apps/nocturne-deezer.png` dosyalarını silin (ayarları `~/.local/share/Nocturne` içinde kalır). Terminal gerektirmediği için Kōon Hub da çalıştırabilir. |
| `ujust setup-dev` | `ujust koon-dev` ile aynıdır: Rust, .NET (C#) ve Node.js içeren `koon-dev` Distrobox konteynerini oluşturur veya onarır. `ujust setup-dev arch` Arch kullanır. |
| `ujust koon-audio-eq` | Kōon DSP'nin motorunu (`koondsp-daemon.service`) hesabınız için hemen ve her girişte çalışacak şekilde açar, ardından Kōon DSP'yi başlatır. Bir ön ayar seçin veya kulaklığınızı **Parametric > AutoEQ** bölümünden düzeltin. Motoru açana kadar ses değişmez. Kapatmak için: `systemctl --user disable --now koondsp-daemon.service`. |
| `ujust koon-secureboot` | `ujust enroll-secure-boot-key` de aynısıdır. Kōon OS Secure Boot anahtarını `koonos` parolasıyla kayıt sırasına alır. Sonraki açılışta **Enroll MOK** seçin. Secure Boot kapalıysa veya anahtar zaten kayıtlıysa bir şey yapmaz. |
| `ujust koon-update` | `bootc upgrade` ve `flatpak update -y` komutlarını çalıştırır. Yeni sistem imajı bir sonraki yeniden başlatmada açılır. |
| `ujust koon-rollback` | `bootc status` çıktısını gösterir, ardından siz `yes` yazınca `bootc rollback` işlemini sıraya alır: bir sonraki yeniden başlatmada önceki sistem imajı açılır. `ujust koon-rollback yes` onay sormaz. Bkz. [Güncelleme ve geri alma](#güncelleme-ve-geri-alma). |
| `ujust koon-kargs` | İmajdaki henüz uygulanmamış çekirdek parametrelerini ekler. |
| `ujust enable-nouveau` | Turing öncesi bir NVIDIA kartını açık `nouveau` sürücüsünün sürmesini sağlar ve NVIDIA modüllerini engeller. Tüm NVIDIA kartları bu kadar eskiyse sistem bunu kendiliğinden yapar. Daha yeni bir NVIDIA kartı varsa reddeder. Yeniden başlatınca geçerli olur. |
| `ujust disable-nouveau` | İmajın NVIDIA sürücüsüne döner ve `nouveau`'yu yeniden engeller. Yeniden başlatınca geçerli olur. |
| `ujust koon-defaults` | **KDE.** Onay aldıktan sonra Kōon temasını, panelini, duvar kâğıdını ve ayarlarını hesabınıza uygular. `ujust koon-defaults yes` onay sormaz. |
| `ujust layout-deepin` | **KDE.** Kōon Dark cam görünümünde isteğe bağlı "Deepin Style" masaüstü: altta ortalanmış, arkası bulanıklaştırılan 46 px yüzen, yarı saydam dock, kompakt Kickoff menüsü, Magic Lamp küçültme efekti, Papirus-Dark simgeleri ve koyu KvGnomeDark Kvantum teması. Pencere köşelerini Breeze yuvarlatır. Aynı görünüm genel tema olarak da vardır: **Sistem Ayarları > Global Tema** ekranında `Kōon OS Dark` yanında **Kōon OS Deepin** seçilebilir (dock için "Temadaki masaüstü düzenini kullan" kutusunu işaretleyin); Kvantum teması ve KWin efektleri o zaman oturumu kapatmadan, anında uygulanır. Komut önce KDE ayarlarınızı `~/.config/koon-backup-default/` dizinine yedekler (yalnızca bir kez; özgün yedek asla ezilmez), ardından oturumu kapatmadan bu temayı ve dock düzenini uygular. Kōon masaüstü her hesap için varsayılan olarak kalır. Plasma içindeki bir terminalden çalıştırın. |
| `ujust layout-default` | **KDE.** Bu yedekten Kōon masaüstüne geri döner. Yedek yoksa `ujust koon-defaults yes` gibi Kōon varsayılanlarını uygular. |

`koon-dev`, ev dizininizi ana sistemle paylaşır. Konteynere `distrobox enter koon-dev` ile girin.

`koon-gaming` Steam'i kurmaz; `ujust setup-gaming` kurar. Oyunun başlatma seçeneklerine `gamemoderun mangohud %command%` yazın.

## Çekirdek

Her sürüm [Kōon çekirdeğini](https://github.com/egehansimarikk/koon-kernel) çalıştırır: bir zamanlayıcı yaması ve birkaç yapılandırma değişikliği içeren Fedora çekirdek kaynağı; `egehansimarikk/koon-kernel` Copr projesinde derlenir ve `files/scripts/koon-kernel.sh` tarafından taban imajınkinin yerine kurulur. `v1.2.3.0`, `7.3.8-300.koon.fc45` ile gelir; `uname -r` çalışan çekirdeği gösterir, adında `.koon` vardır.

| Özellik | Ne işe yarar |
|---|---|
| **BORE** zamanlayıcısı | Makine meşgulken etkileşimli görevleri öne alır (`cat /proc/sys/kernel/sched_bore` çıktısı `1` olur) |
| **1000 Hz** tik | Masaüstü ve ses için daha hassas zamanlama |
| **Tam kesintililik** (full preemption) | Daha düşük zamanlama gecikmesi |
| **NTSYNC** | Çekirdek içinde Windows eşzamanlaması; bunu kullanan Wine ve Proton sürümleri için |
| **`sched_ext`** | `scx_lavd` gibi BPF zamanlayıcılarını çalıştırabilir; imaj hiçbirini içermez |

Derlemeler AVX gerektirmeyen temel x86-64'ü hedefler. İmaj her gün yeniden derlenir ve en yeni `.koon` çekirdeğini alır; Copr'da o Fedora sürümü için çekirdek yoksa derleme başarısız olur ve yayımlanmış imaj olduğu gibi kalır. Bunların hiçbiri Kōon OS üzerinde ölçülmedi.

## NVIDIA

Sürücü [BlueBuild taban imajından](https://github.com/blue-build/base-images) gelir. `files/scripts/koon-kernel.sh`, tabanın çekirdeğini [Kōon çekirdeğiyle](https://github.com/egehansimarikk/koon-kernel) (bkz. [Çekirdek](#çekirdek)) değiştirir ve NVIDIA'nın açık çekirdek modüllerini tam bu çekirdek için derler. `files/scripts/koon-nvidia.sh` aynı sürümdeki 32 bit kitaplıkları ekler; çekirdek modülü ile kullanıcı alanı sürümleri farklıysa derlemeyi durdurur. Tam o sürüm bulunamazsa derleme başarısız olur ve yayımlanmış imaj olduğu gibi kalır; sonraki günlük derlemelerden biri daha yeni tabanı alır.

- **Servisler:** `nvidia-persistenced` ve `nvidia-powerd` `disabled` görünür. Bu bilinçlidir: udev kuralları onları bir NVIDIA görüntü aygıtı varsa başlatır; böylece sanal makineler başarısız birim olmadan açılır.
- **Steam:** Steam Flatpak, Flatpak'in kendi NVIDIA kitaplıklarını kullanır. İmajdaki 32 bit kitaplıklar, ana sistemin kitaplıklarıyla çalışan yazılımlar içindir.
- **Video çözme (NVDEC):** nvidia-vaapi-driver, Firefox'a ve diğer VA-API programlarına GPU'nun çözücüsünü sunar. Sürücü yüklüyken her oturum `NVD_BACKEND=direct` ve `MOZ_DISABLE_RDD_SANDBOX=1` alır (Firefox'un medya süreci bunun için korumalı alanının kapalı olmasını ister). Diğer sistemler korumalı alanı korur.
- **Eski kartlar** (Maxwell, Pascal, Volta ve öncesi) açık modüllerce desteklenmez ve imaj `nouveau`'yu engeller. Bilgisayardaki tüm NVIDIA kartları Turing öncesiyse `koon-legacy-gpu.service` ilk açılışta `nouveau`'ya geçer: çekirdek parametrelerini değiştirir ve `/etc/modprobe.d/nvidia.conf` dosyasını yazar; kartın sürücüsü **sonraki yeniden başlatmadan itibaren** çalışır. Servis asla kendisi yeniden başlatmaz. Eski ve yeni NVIDIA kartı birlikteyse hiçbir şey değişmez. Elle: `ujust enable-nouveau` ve `ujust disable-nouveau`; `disable-nouveau` sonrasında servis sisteme dokunmaz. `nouveau`'da CUDA ve NVENC yoktur, oyunlarda daha yavaştır.
- **Başka bir NVIDIA çekirdek modülü eklemeyin** (ör. `ublue-os/akmods`). Bu çekirdekle uyuşmaz.

## Performans ayarları

Ayarlar `/etc/sysctl.d/99-koon-tuning.conf` dosyasında, takas ayarları ise `/etc/sysctl.d/99-koon-performance.conf` dosyasındadır.

| Ayar | Değer | Neden |
|---|---|---|
| `vm.max_map_count` | `2147483642` | Proton ile çalışan bazı oyunlar çok sayıda bellek eşlemesi ister. SteamOS bu değeri kullanır. |
| `vm.swappiness` | `180` | Fedora'nın RAM içindeki sıkıştırılmış takas alanı zram'e uygundur. Aşağıdaki nota bakın. |
| `vm.page-cluster` | `0` | zram'den sekiz yerine birer sayfa okur; önden okuma yalnızca disklerde işe yarar. |
| `fs.inotify.max_user_watches` | `524288` | IDE, Node.js, Rust ve .NET araçlarının dosya izleyicileri. |
| `net.ipv4.tcp_congestion_control` | `bbr` | Özellikle kayıplı bağlantılarda, daha çok bilgisayarınızın gönderdiği veriyi etkiler. |
| `net.core.default_qdisc` | `cake` | Adil kuyruklama. Bant genişliği sınırı ayarlanmadığı için modem bağlantınızı şekillendirmez. |

**Swappiness hakkında:** Fedora, diskten çok daha hızlı olan zram'i (sıkıştırılmış RAM) takas alanı olarak kullanır. [Çekirdek belgeleri](https://docs.kernel.org/admin-guide/sysctl/vm.html#swappiness) bellek içi takas için 100'ün üzerindeki değerlerin uygun olabileceğini söyler. `180` değerinde çekirdek, boşta duran uygulama belleğini zram'e daha erken taşır ve daha fazla dosya önbelleği tutar. Diske takas alanı eklerseniz bu değeri düşürün. zram, aynı RAM'e çekirdeğin varsayılanından daha fazlasını sığdıran zstd ile sıkıştırır (`/etc/systemd/zram-generator.conf.d/99-koon-zstd.conf`).

**Diğer varsayılanlar:**

- **G/Ç zamanlayıcıları** (`/etc/udev/rules.d/60-koon-ioschedulers.rules`): NVMe sürücüler için `none`, SSD ve SD kartlar için `mq-deadline`, sabit diskler için büyük kopyalamalarda masaüstünü tepkili tutan `bfq`. Bir sürücüyü `cat /sys/block/<sürücü>/queue/scheduler` ile denetleyin.
- **Güç profilleri:** tuned-ppd ile tuned. **Performans**, **Dengeli** ve **Güç Tasarrufu** masaüstünün güç ayarlarında veya Hızlı Ayarlar'dadır (terminalden `powerprofilesctl` profili gösterir ve değiştirir; arkadaki tuned profilini `tuned-adm active` gösterir); sanal makineler ve birçok Clevo dizüstü gibi ACPI platform profili olmayan sistemlerde de.
- **Bluetooth ses** (`/etc/wireplumber/wireplumber.conf.d/99-koon-bluetooth.conf`): yalnızca SBC destekleyen kulaklıklarda daha iyi ses için SBC-XQ, geniş bantlı aramalar için mSBC ve donanım ses düzeyi.

Bu ayarlar Kōon OS üzerinde kıyaslama testinden geçirilmedi.

## Güncelleme ve geri alma

Güncellemeler arka planda indirilir (`bootc-fetch-apply-updates.timer`: açılıştan bir saat sonra, ardından yaklaşık sekiz saatte bir) ve bir sonraki yeniden başlatmada uygulanır. Sistem **kendiliğinden asla yeniden başlamaz**; oyununuz veya işiniz bölünmez. Hemen güncellemek için `ujust koon-update` komutunu çalıştırın. Komut eksik çekirdek parametresi bildirirse `ujust koon-kargs` çalıştırın. Bu yolla yapılan güncelleme *yeni* çekirdek parametrelerini kendiliğinden eklemez; bu yüzden yeniden başlattıktan sonra da `ujust koon-kargs` çalıştırın. Secure Boot açıksa, sistem [Kōon OS anahtarının](#1-secure-boot) kayıtlı olmadığını anlayabildiği sürece arka plan güncellemeleri de duraklatılır.

İmajlar yeniden parçalanır (rechunk): katmanlar son sistem dosyalarından yeniden oluşturulur ve zstd ile sıkıştırılır. Bu değişiklikten önce yayımlanan bir imajdan yapılan ilk güncelleme, imajın neredeyse tamamını bir kez indirir.

Bir güncelleme sorun çıkarırsa:

```bash
ujust koon-rollback
systemctl reboot
```

Komut kurulu imajları gösterir ve bir şey yapmadan önce onay ister. Geri alma:

- indirilmiş ama henüz uygulanmamış bir güncellemeyi iptal eder;
- `/etc` dizinini önceki imajdaki hâline döndürür; orada sonradan yaptığınız değişiklikler taşınmaz;
- ev dizininizi olduğu gibi bırakır (Shell Sürümü'nde `~/.config/koon/` altındaki bileşik yönetici ayarlarınız kalır);
- yeniden başlatmadan önce komutu tekrar çalıştırırsanız iptal olur.

Önceki imajı açtıktan yaklaşık bir saat sonra arka plan güncellemeleri en yeni imajı yeniden indirir ve ondan sonraki yeniden başlatma onu uygular. Önceki imajda kalmak için yeniden başlattıktan sonra `sudo systemctl disable --now bootc-fetch-apply-updates.timer` komutunu çalıştırın; güncellemeleri daha sonra `sudo systemctl enable --now bootc-fetch-apply-updates.timer` ile yeniden açın.

Sistem komut çalıştırılacak kadar açılamıyorsa açılış menüsünden önceki girdiyi seçin.

**`rpm-ostree install` kullanmaktan kaçının.** Sisteme bir paket eklendiğinde (layering) `bootc` güncellemeyi reddeder ve arka plan güncellemeleri durur. Bunun yerine Flatpak veya Distrobox kullanın. `rpm-ostree reset`, eklenen paketleri ve diğer yerel değişiklikleri kaldırır.

### Kōon Hub: bakım ve hata uyarıları

Dört sürümün hepsinde [koon-apps](apps/koon-apps) paketinden **Kōon Hub** (`koon-hub`, uygulama menüsünde veya başlatıcıda) bulunur; yerel ayarınıza göre İngilizce, Türkçe, Almanca, Rusça, Fransızca, İspanyolca veya Japoncadır (son beş çeviriyi ana dili konuşanlar gözden geçirmedi; komut çıktıları İngilizce kalır). Yukarıdaki komutların yaptığını terminalsiz yapar. Yönetici yetkisi gerekince parola penceresi açılır.

**Sistem & Bakım** sekmesi:

- çalışan, indirilmiş (sıradaki) ve önceki sistem imajlarını gösterir;
- **Güncellemeyi Denetle ve Hazırla** düğmesi `bootc upgrade`, ardından `flatpak update` çalıştırır. Yeni sistem imajı bir sonraki yeniden başlatmada açılır;
- **Önceki Sürüme Geri Dön** düğmesi önce arka plan güncelleme zamanlayıcısını durdurur; böylece siz yeniden başlatmadan bir güncelleme geri almanın yerini alamaz;
- sisteme paket eklenmişse (layering) bunu bildirir, güncellemeyi `rpm-ostree` ile yapar ve eklenen paketleri kaldırmayı önerir;
- Secure Boot anahtarını sıraya alır ve sonraki açılışta ne yapılacağını gösterir (parola `koonos`).

Diğer kartlar `setup-gaming`, `koon-audio`, `setup-codecs` ve `koon-kargs` gibi `ujust` komutlarını çalıştırır. **Kōon Seçkisi**'nde Kōon DSP de listelenir: zaten imajda olduğu için oradan kurmanız gerekmez.

**Uygulamalar ve Oyun** sekmesi:

- Steam, Heroic Games Launcher, Lutris ve ProtonUp-Qt'yi Flathub'dan kurar veya onayınızdan sonra kaldırır ve her birinin kapladığı disk alanını gösterir. Kaldırmak oyunları, kayıtları ve ayarları silmez;
- [Prism](#prism)'in korumalı video ile H.264 ve AAC için neye sahip olduğunu ve sistemde hangi çözücülerin bulunduğunu, hiçbir şeyi değiştirmeden gösterir (**Medya ve Kodek Durumu**).

**Araçlar** sekmesi ayrıca her ekran kartını, sürücüsünü, güç durumunu ve grafik profilini listeler (**Grafik ve GPU Sürücüleri**, yalnızca okur).

**Hata uyarıları:** `koon-hub --watch-errors` girişten itibaren arka planda çalışır. Arka plan güncellemeleri, NetworkManager, Bluetooth, PipeWire veya NVIDIA güç servisi hata verdiğinde, disk alanı azaldığında ya da NVIDIA sürücüsü çalışmadığında bir bildirim ve günlüğü gösteren bir pencere açılır; mümkünse pencerede sorunu gidermeyi deneyen bir düğme de olur. KDE, GNOME ve COSMIC onu `/etc/xdg/autostart/org.koon.Hub.Watch.desktop` dosyasından, Kōon Masaüstü ise Wayfire oturumunun `autostart` dosyasından başlatır.

Donanım sorunlarında da, ne yapılacağına dair öneriyle uyarır:

- **Aşırı ısınma:** CPU veya GPU yaklaşık yarım dakika boyunca 90 °C üzerinde; güç profillerinin bulunduğu yerde **Güç Tasarrufuna Geç** düğmesiyle;
- **Bellek baskısı:** RAM ve takas alanı tükenmek üzere; en çok kullanan program belirtilir;
- **Disk sağlığı:** UDisks2'nin bildirdiği S.M.A.R.T. uyarıları.

Isı ve bellek uyarıları yalnızca bildirimdir, böylece oyunun üstüne pencere açılmaz; **Ayrıntıları Göster** pencereyi açar.

## ISO ile kurulum

### GitHub Releases'ten indirin (önerilir)

`v0.1.2` ve sonraki her sürümde her yayın için bir ISO vardır: `koon-kde-45-x86_64.iso` ve `koon-shell-45-x86_64.iso`; `v1.2.2.3`'ten itibaren ayrıca `koon-gnome-45-x86_64.iso` ve `koon-cosmic-45-x86_64.iso` (45, Fedora sürümüdür). [Sürümler sayfasını](https://github.com/egehansimarikk/koon-os/releases) açın ve istediğiniz sürümün **tüm** `.part-*` dosyalarını ve `.sha256` dosyasını aynı klasöre indirin. GitHub sürüm dosyalarını 2 GB ile sınırladığı için her ISO bölünmüştür. Parçaları birleştirip doğrulayın (başka bir sürüm için `koon-kde` yerine `koon-shell`, `koon-gnome` veya `koon-cosmic` yazın):

```bash
# Linux / macOS (macOS'ta: shasum -a 256 -c koon-kde-45-x86_64.iso.sha256)
cat koon-kde-45-x86_64.iso.part-* > koon-kde-45-x86_64.iso && sha256sum -c --ignore-missing koon-kde-45-x86_64.iso.sha256
```

```powershell
# Windows (PowerShell); özeti .sha256 dosyasındaki .iso satırıyla karşılaştırın
cmd /c copy /b koon-kde-45-x86_64.iso.part-* koon-kde-45-x86_64.iso
Get-FileHash koon-kde-45-x86_64.iso -Algorithm SHA256
```

**Güncelleme kanalları.** main dalına gönderimler, günlük derleme ve başarılı çekirdek bildirimleri yalnızca `testing` kanalını günceller. Acil düzeltme için **build** iş akışını tam Copr sürümüyle (`kernel_version`) çalıştırın. Başarılı derleme özetindeki digest listesini kullanın. Dört sürümü test ettikten sonra main üzerinde **promote-stable** iş akışını başlatın. Güncel imajlar için `source` alanını `testing` olarak bırakın veya `kde`, `shell`, `gnome` ve `cosmic` anahtarlarını test edilen `sha256:…` değerleriyle eşleyen bir JSON nesnesi girin. Eşleşme yoksa işlem durur. İş akışı aynı manifestleri yeniden derlemeden `stable` ve `latest` etiketlerine kopyalar ve `stable` üzerinden **build-iso** iş akışını başlatır.

Sürüm yayımlayan veya `stable` imajlarını kullanan çalıştırmalar, her sürümün bölünmemiş ISO'sunu web sitesinin indirme sunucusuna da yükler: `koon-os-kde-x86_64.iso`, `koon-os-koon-shell-x86_64.iso`, `koon-os-gnome-x86_64.iso` veya `koon-os-cosmic-x86_64.iso` (`VDS_SSH_KEY` secret'ı gerekir).

Sürüm, bir `v*` etiketi (örneğin `v0.1.2`) gönderildiğinde veya **build-iso** elle `release_tag` ile çalıştırıldığında yayımlanır. Tüm sürümlerin ISO'ları yüklenene kadar taslak olarak kalır. `v0.1.2` öncesindeki sürümlerde `.part00` dosyaları ve `SHA256SUMS.txt` ile gelen, `koon-os-kde-<tag>.iso` adlı tek bir KDE ISO'su vardır.

### Ya da ISO'yu kendiniz oluşturun

1. `build` iş akışının imajları yayımladığından ve paketlerin herkese açık olduğundan emin olun.
2. GitHub'da **Actions → build-iso → Run workflow** yolunu izleyin. `edition` alanından sürümü seçin: `all` (tüm sürümler), `kde`, `shell`, `gnome` veya `cosmic`. Etiket gönderildiğinde her zaman hepsi oluşturulur. Yalnızca artifact istiyorsanız `release_tag` alanını boş bırakın.
3. Tamamlanan çalıştırmadan istediğiniz sürümün artifact'ini indirin (`koon-kde-45-x86_64-iso`, `koon-shell-45-x86_64-iso`, `koon-gnome-45-x86_64-iso` veya `koon-cosmic-45-x86_64-iso`). GitHub'da oturum açmanız gerekir; artifact'ler seçtiğiniz gün sayısı sonunda silinir.
4. Arşivi açın ve `sha256sum -c koon-kde-45-x86_64.iso.sha256` (veya sürümünüzün dosyası) ile doğrulayın.

### ISO'yu USB belleğe yazın

**[Fedora Media Writer](https://fedoraproject.org/workstation/download)** kullanın (Windows, macOS ve Linux; Linux'ta ayrıca `flatpak install flathub org.fedoraproject.MediaWriter`). Başlangıç ekranının altındaki **Select .iso file** seçeneğini seçin. Kōon OS için en uyumlu araçtır. Hibrit OSTree/bootc kurulum ortamı, dosya kopyalama modunda yazan araçlarla çalışmayabilir; Rufus ile **DD Image modunu** seçmelisiniz. Ventoy önerilmez.

Secure Boot açıksa tüm sürümlerin kurulum aracı anahtarı kayıt sırasına alır. Sonraki açılışta **Enroll MOK** seçeneğini seçip `koonos` parolasını girin.

Kurulu bir Kōon OS'ta anahtarı `ujust koon-secureboot` ile (tüm sürümlerde) veya Kōon Karşılama'nın **Anahtarı Kaydet** düğmesiyle (parola `koonos`) yeniden sıraya alabilirsiniz. Temel imajın `bluebuild` parolasıyla tanımladığı `ujust enroll-secure-boot-key` komutu Kōon OS'ta `ujust koon-secureboot` komutunu çalıştırır; bu yüzden onun parolası da `koonos`'tur.

**Kullanıcı hesabı:** Shell ve COSMIC Sürümleri'nin kurulum aracında bir **Hesap Oluştur** ekranı vardır; hesabınızı orada oluşturun. KDE ve GNOME Sürümleri'nde ise hesabı ilk açılışta oluşturursunuz (plasma-setup, GNOME Initial Setup). Kurulu bir Shell veya COSMIC Sürümü'nde hiç kullanıcı hesabı yoksa (örneğin yalnızca root parolası belirlediyseniz), giriş ekranından önce metin konsolunda Türkçe veya İngilizce olarak bir kullanıcı adı ve parola sorulur ve bir yönetici hesabı oluşturulur. Eski bir ISO'dan hesapsız kurulmuş bir Shell sistemi, güncellenmiş bir imajı açtığında bu soruyu görür. Yalnızca ağ hesapları kullanıyorsanız `sudo systemctl mask koon-firstboot-user.service` ile kapatın.

İlk açılıştan sonra eksik çekirdek parametresi varsa `ujust koon-kargs` çalıştırın, ardından yeniden başlatın.

## Notlar

- **Ses:** örnekleme hızı, ses grafiği boştayken değişir. Ses kartınızın kullandığı hızı görmek için bir şey çalarken `ujust koon-audio status` komutunu çalıştırın. Cızırtı duyarsanız `ujust koon-audio safe` kullanın.
- **WebHID:** [Prism](#prism) veya Chromium tabanlı başka bir tarayıcı kullanın. Flatpak tarayıcılara ayrıca Flatseal üzerinden aygıt erişimi ("All devices") vermeniz gerekir. Bu, tarayıcının korumalı alanını (sandbox) genişletir. Aygıtınız algılanmazsa kimliğini `/etc/udev/rules.d/99-webhid.rules` dosyasına ekleyin.
- **Aygıt güvenliği:** taban imaj, tüm klavyeler dahil her `hidraw` aygıtını her kullanıcının okuyup yazabilmesine izin veren bir `92-viia.rules` dosyası içerir. Kōon OS, `/etc/udev/rules.d/` içindeki aynı adlı boş bir dosyayla bunu devre dışı bırakır. Bu dosyayı silmek geniş erişimi geri getirir; önerilmez.

## Geliştirme

```
recipes/common.yml            tüm sürümlerin ortak çekirdeği (Kōon Hub, Welcome, DSP, Store ve Prism dahil)
recipes/koon-kde.yml          KDE Sürümü: Plasma, uygulamalar, Flatpak'ler, çekirdek parametreleri
recipes/koon-shell.yml        Shell Sürümü: Wayfire, koon-shell, Kōon Dosyalar ve Disk, greetd, Flatpak'ler, çekirdek parametreleri
recipes/koon-gnome.yml        GNOME Sürümü: Silverblue tabanı, Flatpak'ler, çekirdek parametreleri
recipes/koon-cosmic.yml       COSMIC Sürümü: COSMIC, cosmic-greeter, Flatpak'ler, çekirdek parametreleri
files/system/                 her sürüm için / dizinine kopyalanan dosyalar (etc, usr)
files/kde/, files/shell/,     her sürümün kendi dosyaları
files/gnome/, files/cosmic/
files/firstboot/              Shell ve COSMIC Sürümleri için ilk hesap koruması
files/scripts/                derleme adımları (çekirdek, initramfs, NVIDIA, Kōon uygulamaları, Prism, açılış ekranı, sistem adı)
apps/                         Kōon uygulamalarının kaynak kodu, tek bir Cargo workspace
files/apps/                   derlenmiş uygulamalar; apps/build.sh oluşturur (Git'te yoktur)
branding/                     görsel üretici ve duvar kâğıdı kaynağı
.github/workflows/build.yml      uygulamaların ve tüm sürümlerin imajlarının derlenmesi, imzalanması ve yayımlanması
.github/workflows/build-iso.yml  tüm sürümlerin kurulum ISO'ları ve GitHub sürümü
.github/release-notes.md      sürüm notları şablonu
.github/scripts/              hazır ISO'da kurulum programının adını değiştirir
```

Hyprland gibi yeni bir sürüm eklemek için:

1. `name: koon-os-hyprland` ve uygun bir taban imajla `recipes/koon-hyprland.yml` dosyasını oluşturun.
2. `usr/share/koon-os/edition` (`hyprland`) ve `usr/share/ublue-os/just/61-koon-edition.just` (GNOME ve COSMIC Sürümleri'ndeki yer tutucularla) dosyalarını içeren bir `files/hyprland/` klasörü ekleyin; sürümü `files/scripts/koon-branding.sh` ve `.github/scripts/koon-iso-branding.sh` dosyalarına ekleyin.
3. Masaüstüne ait modülleri ekleyin, `- from-file: common.yml` satırını **en sona** koyun. Masaüstünde ilk kullanıcı hesabını oluşturan bir şey yoksa ayrıca `files/firstboot/` klasörünü kopyalayın, `koon-firstboot-user.service` birimini etkinleştirin (`koon-shell.yml` ve `koon-cosmic.yml` gibi) ve ISO'nun hesap ekranını göstermesini sağlayın (`koon-iso-branding.sh` içindeki `case`).
4. `.github/workflows/build.yml` dosyasındaki matrix listesine `koon-hyprland.yml` ekleyin; sürümü `.github/workflows/build-iso.yml` dosyasına ve sürüm notlarına da ekleyin.

Her sürüm ayrı bir imaj olarak yayımlanır: `ghcr.io/egehansimarikk/koon-os-hyprland:latest`.

Ortak çekirdek, `bootc` ve `blujust` komutları gibi BlueBuild taban imajlarının sağladığı bileşenlere ihtiyaç duyar.

Görseller kodla üretilir. `branding/generate.py` dosyasını düzenleyip SVG ve PNG dosyalarını yeniden oluşturmak için `branding/render.sh` çalıştırın (`python3` ve `rsvg-convert` gerekir).

Kōon uygulamaları Rust programlarıdır. `build.yml` onları tüm sürümler için bir kez, sonra da yalnızca `apps/` içinde bir şey değişince test edip derler; üzerlerinde nasıl çalışılacağını [apps/AGENTS.md](apps/AGENTS.md) (İngilizce) anlatır. İmajı kendiniz derleyecekseniz önce `apps/build.sh` çalıştırın: tarifler programları yalnızca `files/apps/` klasöründen kopyalar. Bunu, glibc sürümü imajınkinden yeni olmayan bir sistemde, örneğin bir `fedora:45` konteynerinde yapın.

Göndermeden (push) önce tarifi doğrulayın. Doğrulayıcı, dahil edilen `common.yml` dosyasını da denetler.

```bash
bluebuild validate recipes/koon-kde.yml
bluebuild validate recipes/koon-shell.yml
bluebuild validate recipes/koon-gnome.yml
bluebuild validate recipes/koon-cosmic.yml
```

Bir imajı bu deponun klonundan doğrulamak için:

```bash
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-kde:latest
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-shell:latest
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-gnome:latest
cosign verify --key cosign.pub ghcr.io/egehansimarikk/koon-os-cosmic:latest
```

## Lisans

Kōon uygulamaları, yani `apps/` içindeki her şey, GPL-3.0-or-later ile lisanslanmıştır; her birinin kendi `LICENSE` dosyası vardır. Deponun geri kalanı [Apache-2.0](LICENSE) ile lisanslanmıştır.
