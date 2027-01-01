[English](README.md) | [Türkçe](README.tr.md)

# Kōon Shell

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![CI](https://github.com/egehansimarikk/koon-os/actions/workflows/build.yml/badge.svg)](https://github.com/egehansimarikk/koon-os/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/egehansimarikk/koon-shell)](https://github.com/egehansimarikk/koon-shell/releases)

Kōon OS için saf Rust ile yazılmış, modüler ve hafif bir Wayland masaüstü kabuğu.

Pencereleri Hyprland 0.57.2 yönetir. Kōon, Slint panelini, dock’u, başlatıcıyı, bildirimleri, kilit ve giriş ekranlarını ve duvar kâğıdından üretilen Material You paletini korur.

v0.1.1 ile birlikte kabuk dış masaüstü yardımcılarına ihtiyaç duymaz: mako yerine `koon-notify`, swaylock yerine `koon-lock`, SDDM/GDM yerine `koon-greeter` (greetd için) gelir.

## Kısaca kabuk

Görünüm ve yüzeyler [end-4'ün illogical-impulse](https://github.com/end-4/dots-hyprland/tree/cbd6bd02f80547431d0e68b095f1d3ae4aeab201) düzenininkiler; Rust ve Slint ile baştan yazıldı. İki panel ailesi var. Aralarında `Ctrl+Super+P` ile veya Kōon Ayarları'nın **Hızlı** sayfasından geçiş yapabilirsiniz.

| | Illogical Impulse | Waffle |
|---|---|---|
| Çubuk | çalışma alanları, kaynaklar, medya, araç düğmeleri, saat, tepsi; her kenarda, kavrayan, yüzen veya köşeli | sabitlenen programlar, pencere önizlemeleri ve menülerle görev çubuğu |
| Paneller | sol kenar çubuğu (yapay zekâ, çeviri, resim panoları), sağ kenar çubuğu (hızlı düğmeler, bildirimler, takvim, görevler, sayaçlar) | işlem merkezi, bildirim merkezi, başlat menüsü |
| Pencereler | aramalı genel bakış, ayrı dock | görev görünümü |
| Ortak | ekran göstergesi, bildirimler, kilit ekranı, oturum menüsü, kısayol listesi, ekran klavyesi, medya denetimi, araç kaplaması (nişangâh, notlar, karıştırıcı, kaydedici, yüzen resim), duvar kâğıdı seçici, bölge araçları (alıntı, yazı tanıma, çeviri, Google Lens, kayıt), duvar kâğıdında saat ve hava durumu, ekran köşeleri | |

**Her ayarın tek kaynağı var.** Kōon Ayarları, kabuğun bütün seçeneklerini Türkçe ve İngilizce adlarıyla listeler. Yalnızca [varsayılanlardan](assets/config/impulse.json) farklı olanlar `~/.config/koon/impulse.json` dosyasına kaydedilir. `shell.toml` içinde eski bir anahtarı olanlar (terminal, yazı tipi, cam opaklığı, saat ve tarih biçimi, OSD süresi) yeni yerinde değiştirilene kadar oradan alınır. Pencere efektleri `hyprland/settings.ini` dosyasının `[effects]` bölümündedir. Her dosya kilitlenir, atomik olarak yazılır ve yanında `.dosyaadı.koon-original` ile `.dosyaadı.koon-previous` yedekleri tutulur. Seçeneklerin çoğu hemen etkilidir; olmayanlar bunu belirtir, hepsi [bu listede](assets/config/impulse-activation.json). Yalnızca `background.thumbnailPath` etkisizdir: video duvar kâğıdı yok.

**Tek palet.** Duvar kâğıdından üretilir; kabuğa, Hyprland kenarlıklarına, GTK 3 ve 4'e, Qt'ye (`qt6ct`), kitty'ye, fuzzel'e ve anahtarı varsa VS Code'un *Material Code* temasına ulaşır.

**Bilgisayardan çıkanlar:** Hava durumu, çeviri, yapay zekâ, resim panoları ve Google Lens, kullandığınızda veya açtığınızda başka sunuculara sorar. API anahtarları anahtarlıkta tutulur. Yapay zekâyı ve panoları `policies.ai` ve `policies.weeb` tümüyle kapatır; bu bilgisayardaki bir yapay zekâ (Ollama) da çalışır.

Paneli derledikten sonra bu dizinde `scripts/test-tray-xembed.sh` ile sistem tepsisini sınayabilirsiniz. Betik özel D-Bus ve başsız labwc oturumu açar, sahipsiz kaydın reddini ve X11 nm-applet uygulamasını xembedsniproxy üzerinden kontrol eder. Steam, Beam, gerçek Hyprland oturumu ve fiziksel ekranlar için canlı doğrulama gerekiyor.

## v0.1.12’deki yenilikler

Kabuğun tamamı için yeni bir görünüm ve bir parçası aksadığında kendini toparlayan bir oturum. Kōon Shell’i zaten kullanıyorsanız [Mevcut kurulumu güncelleme](#mevcut-kurulumu-güncelleme) bölümüne bakın.

- **Kōon'un kendi yönetici penceresi.** `koon-polkit-agent` artık Kōon tasarımlı bir polkit kimlik doğrulama aracısı: ne çalışacağını, hangi programın istediğini ve kimin onayladığını gösterir; parola alanında göster/gizle düğmesi, Enter/Esc desteği, açık hata iletileri, tek kullanımlık kod ve parmak izi yönlendirmeleri vardır. `polkit-kde` ve `procps` artık gerekmez; yalnızca tek aracı kurulu olsun diye `polkit-kde` paketini imajdan çıkarın. Var olan `wayfire.ini` içindeki `polkit =` satırı çalışmaya devam eder. Başka bir aracı kullanmak için `~/.config/koon/wayfire/environment` dosyasına `KOON_POLKIT_AGENT=/aracı/yolu` yazın.
- AccountsService profil resimleri (uzantısı olmayan dosyalar) yeniden görünür.
- Yeni ev dizinlerinde `~/Masaüstü`, `~/İndirilenler`… klasörleri oturum açılırken oluşturulur (`xdg-user-dirs-update`).
- **Yeni görünüm.** Nötr koyu yüzeyler, tek vurgu rengi, ince kenar çizgileri, daha kısa animasyonlar ve Inter yazı tipi (Inter kurulu değilse Cantarell ya da Noto Sans; seçim günlüğe yazılır). Vurgu renginin üzerindeki yazı her zaman okunur, görünmeyecek kadar koyu bir vurgu rengi açılır.
- `shell.toml` içinde **yeni görünüm ayarları**: `accent` artık her `#rrggbb` değerini kabul eder, `blur = false` yalnızca bulanıklığı kapatır (yüzeyler neredeyse opak olur), `font` arayüz yazı tipini seçer. Varsayılan `glass_opacity` 0.78 oldu; duvar kâğıdı rengi yokken `auto`, `#38bdf8` yerine `#8ab4f8` kullanır. Kendi değerleriniz geçerliliğini korur.
- Duvar kâğıdı vurgusu dosya değişikliği olaylarıyla izlenir; önceden her bileşen dosyayı 2 saniyede bir denetliyordu.
- **Yeniden çizilen dock.** 54 px'lik çubukta 42 px simgeler ve altında 8 px boşluk (62 px yer ayırır, ekranı kaplayan pencereler dock'un üstünde biter); çalışan uygulamalar için nokta, odaktaki için vurgu renginde çizgi, daha sakin bir fare dalgası ve tek kısa başlatma sıçraması. Orta tık yeni pencere açar. Dock artık yalnızca başlığı değişen pencereler için yeniden çizilmez (boştaki masaüstünde işlemci kullanımının nedeni buydu) ve kartın yanındaki tıklamalar arkadaki pencereye ulaşır. `icon_size` varsayılanı 42 oldu (önceden 44).
- **Yeniden çizilen üst çubuk ve Hızlı Ayarlar.** Ağ, ses ve pil, Hızlı Ayarlar'ı açan tek bir kapsülde toplandı; Wi-Fi simgesi sinyal gücünü, pil simgesi doluluğu gösterir, adlar ve sayılar Hızlı Ayarlar'dadır. Güç düğmesi de oraya taşındı. Çubuktaki her hedef 28 px, Hızlı Ayarlar'daki düğmeler 36 px yüksekliğindedir. Ses / parlaklık OSD'si küçüldü, yumuşakça belirip kaybolur ve yeni seviyeye kayar.
- **Panel artık yoklama yapmaz.** Saat, ses, ağ ve pil olaylarla izlenir (`timerfd`, `pactl subscribe`, NetworkManager ve UPower sinyalleri). Önceden her saniye yeniden çizilir ve 3 saniyede bir `wpctl` başlatırdı. `status_interval_secs` yalnızca `pactl` yokken geçerlidir.
- **Wayfire'da daha az bulanıklık.** `wayfire.ini` yalnızca panelin, dock'un ve başlatıcının arkasını bulanıklaştırır; hiçbir pencere animasyonu 240 ms'den uzun değildir. Var olan `~/.config/koon/wayfire/wayfire.ini` kendi değerlerini korur; uymak için `[blur]` altında `blur_by_default = app_id is "koon-panel" | app_id is "koon-dock" | app_id is "koon-launcher"` yazın.
- **Panel, dock ve başlatıcı için tek cam.** Üçü de vurgu rengiyle hafifçe renklendirilmiş, yukarıdan aydınlanan aynı yüzeyi kullanır: üst kenarı parlaktır, dock ve başlatıcıda yumuşak bir gölge de vardır. Başlatıcıda vurgu renginde hafifçe parlayan daha büyük bir arama kutusu, başlıklar altında gruplanan sonuçlar (Frequent, All apps, Actions), simge karoları ve tuşları gösteren bir alt şerit var.
- **Başlatıcı ve bildirimler yeniden çizildi.** Başlatıcı varsayılan olarak 600×480 (önceden 720×540; `[launcher]` ile hâlâ ayarlanır) ve ekranın üstünden %28 aşağıdadır. Bir sonuç, fareyle ancak işaretçi hareket edince seçilir. Bildirim baloncukları 340 px genişliğinde, metinleri kadar yüksek ve panelin 12 px altındadır; süre çubuğu kaldırıldı, bekleyen baloncuk artık saniyede on kez yeniden çizilmez. Çekmece içeriği kadar yüksektir.
- **Tek parola formu.** Kilit ekranı, giriş ekranı ve kimlik doğrulama penceresi aynı 420 px kartı, parola alanını ve durum satırını (hata, Caps Lock, PAM soruları) kullanır. Saat 64 px'tir. Kilit ekranı saati, pili, ağı ve medya oynatıcılarını her saniye yoklamak yerine olaylarla izler.
- **Kōon Ayarları:** bulanıklık için bir anahtar, kendi vurgu renginiz için bir alan, 36 px denetimler ve satırın herhangi bir yerine tıklayınca değişen anahtarlar. Görünüm, panel ve dock değişiklikleri çalışan kabuğa anında yansır; art arda yapılan değişiklikler artık birbirini ezmez. Görünüm sayfasında vurgu rengi, cam ve animasyonlar başta gelir; duvar kâğıdı önizlemeleri yüklenirken sayfa artık kaymaz.
- **Karşılama penceresi** Kōon Ayarları ile aynı yazı boyutlarını, boşlukları ve denetimleri kullanır. Paneldeki çalışma alanı noktalarının her biri 28×28 px tıklama alanına sahiptir ve işaretçi üzerindeyken belirginleşir.
- **Yanlış parola artık giriş ekranını kilitlemez.** greetd başarısız girişi iptal edilene kadar tutar; bu yüzden sonraki her deneme "a session is already being configured" yanıtını alıyordu. `koon-greeter` artık her hatadan sonra ve yeniden bağlandığında bu girişi iptal ediyor.
- **Oturumu koruyan parçalar çökünce yeniden başlatılır.** Kilit ekranı bir alt süreçte çalışır; oturum kilitliyken ölürse `koon-lock` yenisini başlatır. Önceden ekran kilitli kalıyor, kilidi açacak bir şey olmuyordu. Giriş ekranı, `koon-polkit-agent` ve `swayidle` da yeniden başlatılır (`start-koon-desktop --supervise PROGRAM`) ve artık hiçbir bileşenden beş çökmeden sonra vazgeçilmez. Eski oturumdan kalan bir program sonraki oturumda yeniden başlatılmaz; imaj geri alındığında da Wayfire dosyalarınız normal bir oturum başlatmaya devam eder.
- **Yoğun D-Bus sinyalleri artık paneli dondurmaz.** Tek bir yoğun veya donmuş uygulama (yüzlerce kez değişen bir tepsi simgesi, yanıt vermeyen bir medya oynatıcı) panelin tüm D-Bus çağrılarını kalıcı olarak durdurabiliyordu: ağ, pil, Bluetooth, tepsi. Sinyaller artık yol açtıkları sorgulardan bağımsız okunur; 10 saniye içinde yanıt vermeyen hizmet başarısız sayılır (önce parola girmeniz gerekebilecek işlemlerde 5 dakika).
- **Monitör çıkarıldığında panel ve dock geri gelir.** Bulundukları monitör kapatılınca veya çıkarılınca, monitör geri gelse bile bir sonraki oturuma kadar kayboluyorlardı. Artık birkaç saniye içinde kalan bir monitörde yeniden görünüyorlar.
- **Kilitleme artık sessizce başarısız olmaz.** Ekran kilitlenemezse, `Super+L`, Hızlı Ayarlar, başlatıcı veya boşta kilitleme fark etmeksizin kritik bir bildirim bunu söyler. `koon-lock --wait-locked` kilit açıldıktan hemen sonra da kilitler; önceden zaman aşımına uğruyordu. Kilit ekranı PAM'in neyi beklediğini gösterir (örneğin okuyucuda parmak) ve takılan bir denetimden 5 saniye sonra `Esc` ile vazgeçip parolayı yeniden girebilirsiniz; parola denetimi ayrı bir süreçte çalışır ve o anda sonlandırılır, bu yüzden başarısız giriş sayılmaz (`pam_faillock`). Çok fazla yanlış paroladan sonra hesabın kilitli olduğunu söyler. Parmak iziyle giriş açık Fedora'da `[lock]` altındaki `pam_service = "password-auth"` okuyucuyu atlar.

### Mevcut kurulumu güncelleme

Güncelleme bu dosyaların sizdeki kopyalarına dokunmaz. Siz değiştirene kadar her şey çalışmaya devam eder, ancak polkit aracısı, `swayidle` ve giriş ekranı çökünce yeniden başlatılmaz.

1. `~/.config/koon/wayfire/wayfire.ini`, `[autostart]` bölümü: `polkit =` satırını değiştirin (başka bir aracı başlatıyorsanız kendi satırınızı koruyun).

   ```ini
   polkit = exec ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
   ```

2. `~/.config/koon/wayfire/autostart`: `swayidle -w \` satırını aşağıdakiyle değiştirin; sonraki satırlar aynı kalır.

   ```sh
   ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} swayidle -w \
   ```

3. `/etc/greetd/wayfire-greeter.ini`: yeni dosyayı üzerine kopyalayın.

   ```sh
   sudo cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini
   ```

Ardından oturumu kapatıp yeniden açın; giriş ekranı yeni dosyasını greetd onu bir sonraki başlatışında kullanır. Yeni dosyalar `/usr/share/koon-shell/wayfire/` içindedir. İki satır da eski bir sürüme geri dönüldüğünde çalışır.

## v0.1.11’deki yenilikler

Kōon artık `koon-portals.conf` dosyasını kuruyor. Tarayıcıda ekran paylaşımı ve ekran görüntüsü alma işlemleri için wlr kullanılıyor. Flatpak uygulamalarındaki dosya seçimi ve ayarlar için varsayılan arka uç GTK.

Fedora/Kōon OS ve Debian/Ubuntu üzerinde oturum için gerekli `xdg-desktop-portal`, `xdg-desktop-portal-wlr` ve `xdg-desktop-portal-gtk` paketlerini kurun, ardından oturumu kapatıp yeniden açın. Bir arka uç bulunamazsa oturum açılışı devam eder ve `$XDG_RUNTIME_DIR/koon-desktop.log` (veya `$KOON_LOG`) dosyasına uyarı yazılır.

## v0.1.10’daki yenilikler

Kōon OS Fedora imajına `polkit-kde` paketini ekleyin. Debian, Ubuntu veya PikaOS üzerinde `polkit-kde-agent-1` paketini kurun. Oturum açıldığında `koon-polkit-agent`, önce `pgrep` (procps) ile çalışan bir aracı olup olmadığını denetler. Ardından sırasıyla KDE, LXQt, GNOME ve MATE aracılarını arar. Her biri için `PATH` ve dağıtıma özgü dizinleri kontrol eder. Seçilen programı veya uyarıları görmek için `$XDG_RUNTIME_DIR/koon-desktop.log` (veya `$KOON_LOG`) dosyasında `[koon-polkit]` ifadesini arayın.

**Mevcut kurulumlar** — `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/wayfire.ini` dosyasının `[autostart]` bölümünde yalnızca eski `polkit = for a in ...` satırını aşağıdaki satırla değiştirin. Kendi aracınızı zaten başlatıyorsanız özel komutunuzu koruyun. Oturumu kapatıp yeniden açın.

```ini
polkit = exec "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
```

## v0.1.9’daki yenilikler

Otomatik kilitleme için **logind destekli `swayidle`** kurun. On dakika işlem yapılmadığında, askıya almadan önce ve `loginctl lock-session` çağrıldığında `swayidle -w`, `koon-lock --wait-locked` komutunu çalıştırır. Komut yalnızca Wayfire kilidi onayladığında başarılı olur. Hata veya dört saniyelik zaman aşımı günlüğe kaydedilir ve komut sıfırdan farklı bir kodla çıkar. Logind bekleme süresi dolduğunda sistemi yine de askıya alabilir. Elle çalıştırılan `koon-lock`, kilit açılana kadar ön planda kalır.

**v0.1.8’den yükseltme** — `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/autostart` dosyasında yalnızca `# Idle handling` ile başlayıp `fi` ile biten bölümü, `/usr/share/koon-shell/wayfire/autostart` dosyasındaki `# Idle locking` ile başlayıp `fi` ile biten bölümle değiştirin (kurulum dizininiz farklıysa yolu uyarlayın). Diğer girdilerinizi ve özel zaman aşımı ayarınızı koruyun. Oturumu kapatıp yeniden açın.

## v0.1.8'deki yenilikler

- **Eksiksiz Kōon Ayarları:** Türkçe ve İngilizce on bir sayfa (`--page network|display|sound|power|input|appearance|panel|dock|startup|shortcuts|about`). Yeni gelenler: ses, güç, gece ışığı, dokunmatik yüzey, koyu / açık uygulama stili, başlangıç uygulamaları, bağlantı ayrıntıları ve Wi-Fi ağını unutma.
- **TuneD güç profilleri:** üç profil, `/sys/firmware/acpi/platform_profile` olmayan eski dizüstülerde de çalışır (`throughput-performance`, `balanced`, `powersave`).
- **Eski donanım için PipeWire tamponu:** otomatik, 256 ve 512'nin yanında 1024 (dengeli) ve 2048 örnek. Hemen uygulanır ve yeniden başlatınca korunur.
- **Performans / Eski Donanım Modu:** Görünüm sayfasındaki tek anahtar blur'u ve pencere animasyonlarını kapatır, solmaları 1 ms'ye indirir. Kapatınca kendi değerleriniz geri gelir.
- **Monitör ayarları `wayfire.ini` içinde:** çözünürlük ve ölçek, `kanshi` olmadan `[output:AD]` bölümüne kaydedilir. Mevcut `autostart` dosyanızdaki [`kanshi` satırını silin](#monitör-düzeni).
- **Daha az bellek:** Görünüm sayfası, çözülen tam boy duvar kâğıtlarının belleğini artık tutmaz.
- **Düzeltildi:** oturum Türkçe yerel ayarda (`tr_TR`) başlamıyordu.

## v0.1.7'deki yenilikler: Wayfire

- **labwc'nin yerini Wayfire aldı.** Oturum `wayfire -c ~/.config/koon/wayfire/wayfire.ini` ile başlar ve labwc'ye ait tüm dosyalar kaldırıldı (`rc.xml`, `menu.xml`, `themerc`, labwc giriş ekranı yapılandırması). Yeni `assets/wayfire/wayfire.ini` yalnızca `wayfire` paketiyle gelen eklentileri yükler. Zoom açılış/kapanış ve squeezimize küçültme animasyonlarını (200 ms, açılışta 300 ms), pencerelerin ve Kōon panel, dock, açılır pencereler ve başlatıcının arkasında Kawase blur'u (2 tur, ofset 4), 250 ms'lik çalışma alanı (`vswitch`) ve `expo` geçişlerini ve Kōon paletindeki başlık çubuklarını ayarlar. İsteğe bağlı `pixdecor` ve `winshadows` eklentileri kuruluysa ilk girişte yuvarlak köşeler ve pencere gölgeleri için bunlara geçilir.
- **Kısayollar artık Wayfire bağlamaları:** başlatıcı için `Super`'e dokunun. `Super+Tab` tüm çalışma alanlarını (`expo`), `Super+W` tüm pencereleri (`scale`) gösterir, `Alt+Tab` 3B değiştiriciyi açar, `Super+Ctrl+←/→` çalışma alanını değiştirir. Kōon Ayarları'nın **Kısayollar** sayfası `wayfire.ini` içindeki `[command]` bağlamalarını ve eklenti tetikleyicilerini listeler ve yeniden atar. Wayfire dosyayı izlediği için değişiklikler yeniden yükleme komutu olmadan hemen uygulanır. Fare ayarları ve klavye düzeni de aynı yolla `[input]` bölümüne yazılır.
- **Oturum:** masaüstü girdisi artık `koon-shell.desktop` (oturum kimliği `koon-shell`). Oturumu Kapat, Wayfire'a SIGTERM gönderir (`$KOON_WAYFIRE_PID`). Giriş ekranı kiosk modunda bir Wayfire içinde çalışır (`wayfire-greeter.ini`: yalnızca `autostart`, kısayol yok). Eski `~/.config/koon/labwc/environment` dosyanız (dil, duvar kâğıdı) ilk Wayfire girişinde taşınır.
- **Animasyonlar:** başlatıcı kartı ve Hızlı Ayarlar 130 ms'de (ease-out) tam opaklıkta kayarak açılır, bu yüzden hayalet görüntü (ghosting) oluşmaz. Anında kapanırlar ve klavye ile fare odağını hemen bırakırlar. Başlatıcıdaki seçim vurgusu satırlar arasında kayar. Dock'un üzerine gelince büyüme ve açılışta zıplama animasyonları korunur.
- **Hafif mod:** yazılımsal çizimde (llvmpipe/softpipe, `LIBGL_ALWAYS_SOFTWARE`, GPU render düğümü yok) veya `power-saver` profilinde kabuk animasyonlarını hızlı (azaltılmış hareket) saatle oynatır ve dock'un dalga ile zıplama efektlerini atlar. Panel ayrıca Wayfire'ın blur'unu ve pencere animasyonlarını kapatır, sonra sizin değerlerinizi geri yükler.
- **Bilinen eksik:** Wayfire 0.11'de `ext-workspace-v1` yok; bu yüzden çalışma alanı hapları gizli kalır.

## v0.1.6'daki yenilikler

- **Başlatıcı daemon'u:** `koon-launcher --daemon` (autostart başlatır) `.desktop` kayıtları ve simgeler önbellekte, gizli olarak bellekte kalır; `Super` yalnızca kartı gösterir. Uygulama dizinleri yalnızca değişince yeniden okunur; `SIGUSR1` de aç/kapat yapar.
- **Kitty ve Nautilus varsayılanları:** `Super+Enter` `kitty`, `Super+E` `nautilus` açar. Kōon renklerinde bir `kitty.conf` (JetBrains Mono Nerd Font, %92 opaklık, vurgu renginde imleç ve seçim) yoksa ilk girişte `~/.config/kitty/` altına kopyalanır.
- **Koon-Dark pencere teması:** `#0b0e17` başlık çubuğu ve `#38bdf8` aktif pencere kenarlığı.
- **Ekran görüntüsü, pano ve gece ışığı:** koon-apps kurulu değilse `Print` alanı seçip `satty`'de açar (`grim` + `slurp`); `Super+V` `cliphist` seçicisine (fuzzel / wofi / bemenu) döner; autostart `cliphist store` ve `wlsunset` çalıştırır.
- **Hibrit grafik:** `WLR_DRM_DEVICES` tanımlı değilse oturum açılış GPU'sunda (tümleşik `i915` / `amdgpu`) çizim yapar.
- **Panel:** değişmeyen durum okumaları artık yeniden çizim tetiklemez.

## v0.1.5'teki yenilikler

- **Boşta ekran kapatma:** 15 dakika boşta kalınca `swayidle`, `wlopm` ile ekranları kapatır (herhangi bir giriş uyandırır); ekran 10 dakikada kilitlenir.
- **Düşük pil uyarısı:** pil %15'in altına düşünce bir kez kritik bildirim (şarjda ya da %20 üstünde yeniden devreye girer).
- Kōon Ayarları'nda **Kısayollar sayfası:** `rc.xml` kısayolları okunur tabloda; geçerlilik ve çakışma denetimiyle yerinde tuş değiştirme, ardından `labwc --reconfigure`.
- Hızlı Ayarlar **Çıkış** satırında **örnekleme hızı** (`48 kHz`, `192 kHz`…).

## v0.1.4'teki yenilikler

- **[koon-apps](#koon-apps-entegrasyonu) entegrasyonu:** performans, ses, güncelleme ve anlık tekrar için panel rozetleri; tüm kabukta duvar kâğıdı vurgu rengi (yeni varsayılan `accent = "auto"`).
- **Yeni kısayollar:** `Print` seçili alan, `Shift+Print` tam ekran görüntüsü alır; `Super+V` pano geçmişini açar, `Super+Shift+R` tekrarı kaydeder; labwc'yi yeniden yükleme `Super+Ctrl+R` oldu.
- **[Monitör düzeni](#monitör-düzeni) kalıcı:** Ekran sayfası düzeni `kanshi` profili olarak kaydeder.

## v0.1.3'teki yenilikler

- **Yeni `koon-settings` uygulaması (Kōon Ayarları).** Kōon Dark cam tasarımlı, sol kenar çubuğunda yedi sayfası olan bir pencere. Hızlı Ayarlar başlığındaki **dişli** ikonundan, launcher'dan ya da dock'tan (`koon-settings.desktop`) veya `koon-settings --page <appearance|panel|dock|display|shortcuts|network|about>` komutuyla açılır. Zaten açıksa ikinci başlatma açık pencereyi öne getirir.
  - **Görünüm:** `/usr/share/backgrounds`, `/usr/share/wallpapers` ve `~/.local/share/wallpapers` klasörlerindeki duvar kağıtlarının küçük önizlemeleri, dosya seçici (`zenity` / `kdialog`) veya elle yazılan yol. Duvar kağıdı anında değişir (`swaybg`) ve `KOON_WALLPAPER` olarak kaydedilir. Ayrıca vurgu rengi paletleri (Kōon Sky `#38bdf8`, Indigo, Emerald, Rose, Amber), cam opaklığı (%50–95) ve animasyon modu (Akıcı, Hızlı, Azaltılmış hareket).
  - **Panel ve Bildirimler:** 24/12 saat, saniye ve tarih gösterimi; üst çubuk modül anahtarları (çalışma alanları, sistem tepsisi, pil yüzdesi, ağ, ses); Rahatsız Etme; bildirim ekranda kalma süresi (3–10 sn) ve bildirim köşesi (sağ üst / sağ alt).
  - **Dock:** simge boyutu (36–64 px), dalga büyütmesi, akıllı gizlenme ve sabitlenmiş uygulamalar (yukarı / aşağı taşı, kaldır).
  - **Kısayollar:** labwc `rc.xml` içindeki `<keybind>` tanımları okunaklı bir tabloda (`Super + Shift + 1` → eylem); **Düzenle** bir tuşu yerinde değiştirir (yorumlar ve geri kalan her şey olduğu gibi kalır) ve `labwc --reconfigure` çalıştırır.
  - **Ekran ve Giriş:** `wlr-randr` ile monitör başına çözünürlük, yenileme hızı ve ölçek (çalışan oturum için); klavye düzeni (TR / US); doğal kaydırma ve fare hızı (labwc `rc.xml`).
  - **Ağ ve Bluetooth:** Wi-Fi aç/kapat, mevcut bağlantı, şifre sorulan ağ listesi; Bluetooth aç/kapat, eşleşmiş cihazlar (bağlan / bağlantıyı kes / unut) ve eşleştirmeli 30 sn'lik cihaz arama.
  - **Hakkında:** Kōon OS ve `koon-shell` sürümü, donanım özeti (sistem, çekirdek, işlemci, ekran kartı, bellek), Secure Boot MOK kartı (şifre `koonos`; tek tıkla terminalde `ujust enroll-secure-boot-key` çalışır) ve GitHub / Ko-fi / Kreosus bağlantıları.
- **Canlı yapılandırma yenileme.** Ayarlar `~/.config/koon/shell.toml` dosyasına anahtar anahtar yazılır (yorumlarınız korunur), ardından oturum D-Bus'ında `org.koon.Shell.ReloadConfig` sinyali yayınlanır. Çalışan panel, dock ve bildirim merkezi değişikliği yeniden oturum açmadan hemen uygular. Elle yaptığınız bir değişikliği uygulamak için `busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig` ya da `koon-panel --ctl reload-config` çalıştırın.
- **Rahatsız Etme uçtan uca çalışıyor.**
  - `koon-notify` artık kendi D-Bus adını **`org.koon.Notify`** (`/org/koon/Notify`) her zaman alır. Bu arayüzde `GetDoNotDisturb`, `SetDoNotDisturb`, `ToggleDoNotDisturb` metotları ve `DoNotDisturbChanged` sinyali var.
  - `org.freedesktop.Notifications` adını başka bir sunucu (plasmashell, mako…) tutuyorsa koon-notify artık kapanmıyor: Rahatsız Etme ve çekmece çalışmaya devam eder, diğer sunucu çekilince bildirimleri devralır.
  - Panel servisi canlı izler (ad sahibi değişiklikleri ve sinyaller). Bu yüzden Hızlı Ayarlar kutucuğu *Unavailable* yerine Açık / Kapalı gösterir; koon-notify sonradan başlasa ya da yeniden başlasa da öyle kalır.
  - Rahatsız Etme açıkken üst çubukta hafif vurgu parıltısı üzerinde üstü çizili bir zil görünür. Yeni bildirimler yalnızca çekmeceye gider; kritik olanlar yine açılır.
  - Durum, oturumlar arasında `~/.local/state/koon-shell/dnd-state.json` dosyasında saklanır.
  - Oturum betiği koon-notify'ı panelden önce başlatır.
- **Her yerde akıcı 60–144 FPS animasyonlar.** Yeni ortak animasyon motoru (`koon_core::anim`), değerleri **sönümlü yay fiziğiyle** (sertlik/sönüm; gerçek kare süresi üzerinden kapalı formda çözülür) ve yumuşak `cubic-bezier(0.22, 1, 0.36, 1)` eğrisiyle hareket ettirir; açılış, kapanış ve boyut geçişleri yaklaşık 280–360 ms'de oturur. Hareket 60 Hz ve 144 Hz ekranlarda birebir aynıdır (kare atlansa bile), hareket sırasında hedef değişirse ivme korunur ve hiçbir yerde sabit 16 ms adım varsayılmaz. Kare aboneliği yalnızca bir değer hâlâ hareket ederken çalışır ve sonra kendiliğinden durur; boştaki kabuk animasyon için **%0 CPU/GPU** harcar.
  - **Panel:** Yeni çalışma alanı hapları (`ext-workspace-v1`); çalışma alanı değişince tek bir vurgu hapı yuvadan yuvaya akarak kayar (konum ve genişliği yayla). Sağdaki kapsüllerin dolgusu, kenar parlaklığı ve hafif ışıltısı fare üzerine gelince 240 ms'de yumuşakça belirir.
  - **Dock:** Fareyi izleyen bir büyütme dalgası: imlecin altındaki simge 1.24× büyüyüp 6 px kalkar, komşuları 1.12× ve 1.04× olur, fare dock'tan çıkınca hepsi yaylanarak 1.0×'a döner; uygulama başlatılınca simge vurgu rengiyle parlayıp zıplar; çalışan uygulama göstergesi noktalardan odaktaki uygulama için geniş bir vurgu çizgisine akıcı biçimde uzar.
  - **Başlatıcı:** Arka plan kararırken kart tek bir ~300 ms yay ile ölçeklenir (0.94 → 1.0), 14 px yükselir ve belirir; daha hızlı bir yayla kapanır. Seçim vurgusu ok tuşlarını sert ve yağ gibi akan bir yayla izler.
  - **Bildirimler:** Baloncuklar ~320 ms'lik yaylarla sağ kenardan kayarak ve belirerek gelir, kapatılınca veya süresi dolunca kayarak çıkar; alttaki kartlar boşluğu akıcı şekilde doldurur.
  - **Kilit ekranı ve giriş ekranı:** Giriş kartı yaylanarak (~310 ms) açılır, şifre kutusunun odak halkası yavaşça parlar, hatalı şifrede kart kısa ve zarif bir şekilde titrer.
- **Yeniden tasarlanan kilit ekranı (`koon-lock`).**
  - Duvar kâğıdı (ya da Kōon gradyanı) yumuşak koyu bir katmanın altında durur; merkezin arkasında çok hafif, yavaşça nefes alan gök mavisi `#38bdf8` / çivit `#6366f1` bir ortam ışığı parlar (her karede değil saniyede 10 kez çizilir; kilitli ekran az kaynak harcar).
  - Üstte büyük, ince ve hafif harf aralıklı saat (80 px) ile altında yumuşak gri tarih; sağ üst köşede pil, klavye düzeni ve ağ için parlak kenarlı cam kapsüller.
  - Halkalı avatar (resminiz ya da gök mavisinden çivide geçen rozette baş harfiniz), adınız ve şifre kutusu ortalanmış `rgba(15, 20, 34, 0.78)` cam bir kartta durur: 1 px parlak kenarlık ve derin, yumuşak gölge. Şifre kutusunda göster/gizle göz düğmesi var; PAM doğrularken gönder oku dönen bir yükleme halkasına dönüşür, Caps Lock uyarısı hemen altında çıkar, hatalı şifrede kart yine titrer.
  - Altta küçük cam bir güç çubuğu: **Uyku**, **Yeniden Başlat** ve **Kapat**. İlk tıklamada düğme kırmızıya döner ve "Click again to …" (onaylamak için tekrar tıklayın) yazar; yalnızca 4 sn içindeki ikinci tıklama eylemi yapar (`Esc` iptal eder).
  - Giriş ekranı da yeni şifre kutusunu (göz düğmesi, yükleme halkası) ve ortam ışığını kullanır.
- **Hızlı Ayarlar'da Bluetooth cihaz tarama ve eşleştirme.**
  - Bluetooth görünümü açılınca adaptör açıksa BlueZ taraması (`StartDiscovery`) başlar; 30 sn sonra, geri okuna basınca ve Hızlı Ayarlar kapanınca durur (`StopDiscovery`). Başlıktaki **Tara** düğmesi tarama sürerken döner ve yeni bir tur başlatır.
  - **Cihazlarım (My Devices):** Eşleşmiş cihazlar; tıklayınca bağlanır ya da bağlantı kesilir, bağlı cihazların yanında pil yüzdesi (`org.bluez.Battery1`) görünür, ⋮ düğmesi **Unut** (`RemoveDevice`) seçeneğini açar.
  - **Kullanılabilir Cihazlar (Available Devices):** Yeni keşfedilen, gerçek bir adı olan cihazlar (yalnızca MAC adresi olan isimsiz sinyaller gizlenir), en güçlü sinyal en üstte. Tek tıklamayla satırda *Pairing…* / *Connecting…* görünür; arka planda `Pair()`, `Trusted = true` ve `Connect()` çalışır, cihaz ardından Cihazlarım listesine geçer. Hata olursa listenin altında kısa bir uyarı çıkar.
  - Cihaz ikonları BlueZ'nin `Icon` ipucunu izler: kulaklık-mikrofon, kulaklık, fare, klavye, oyun kolu, telefon.
  - PIN ya da şifre onayı isteyen cihazlar henüz panelden eşleştirilemez (eşleştirme ajanı yok); bunlar için `bluetoothctl` kullanın.
- **Yenilenen `koon-launcher`.**
  - Raycast tarzı cam düzen: Odaklanınca vurgu rengiyle parlayan geniş arama kutusu, mod rozeti ve temizleme butonu; ikon, kalın uygulama adı, soluk açıklama ve kategori / `Enter` rozetinden oluşan sonuç kartları; klavye kısayollarını gösteren ince durum çubuğu.
  - Kategori sekmeleri (**All, Frequent, Internet, Development, Multimedia, System** — Tümü, Sık Kullanılanlar, İnternet, Geliştirme, Multimedya, Sistem); `Tab` / `Shift+Tab` ile aralarında geçilir.
  - `Name`, `GenericName`, `Keywords` ve `Comment` alanlarında bulanık (fuzzy) arama; sonuçlar **frecency**'ye (açılma sayısı × yakınlık, `~/.local/state/koon-shell/launcher-history.json` dosyasında tutulur) göre sıralanır. Arama boşken en çok açtığınız uygulamalar en üstte görünür.
  - **Hesap makinesi:** `128 * 4`, `(1920 - 40) / 2` veya `15% of 240` yazınca canlı bir sonuç kartı çıkar; `Enter` sonucu `wl-copy` ile panoya kopyalar.
  - **Komut çalıştırıcı:** `> htop`, `> btop`, `> ujust update` komutu doğrudan ya da terminalde çalıştırır (terminal Enter'a basana kadar açık kalır).
  - **Sistem eylemleri:** Ekranı Kilitle (`koon-lock`), Oturumu Kapat, Uyku, Yeniden Başlat ve Bilgisayarı Kapat doğrudan sonuçlarda.
  - Karartılmış arka plana tıklayınca veya `Esc` ile animasyonlu kapanır; `↑`/`↓`, `Ctrl+N`/`Ctrl+P` ve `PageUp`/`PageDown` seçimi taşır.
- **Rafine Kōon Dark cam tasarım.** Bütün bileşenler artık `#0b0e17` taban, `rgba(15, 20, 34, 0.82)` cam, 1 px `rgba(148, 163, 184, 0.16)` kenar çizgisi ve gök mavisi `#38bdf8` / çivit `#6366f1` vurgu renklerini paylaşır (labwc `themerc` dosyası ve logo da güncellendi).
- **Panel:** Sistem tepsisi, zil, ses, ağ, pil ve güç modülleri iç boşluklu kapsüllerden oluşan tek bir yuvarlak grupta. Ses kapsülü üzerinde fare tekerleği sesi değiştirir; pil kapsülü yüzdeyi ve şarj ikonunu gösterir.
- **Dock:** Belirgin cam kenarlık ve sabitlenmiş uygulamalarla diğer açık pencereler arasında 1 px dikey ayırıcı.
  - **Cam derinliği:** Üst kenarda, ışık yukarıdan vuruyormuş hissi veren 1 px'lik iç parlama çizgisi ve katmanlı yumuşak gölge (dar temas gölgesi ile geniş ortam gölgesi).
  - **Çalışma göstergeleri:** Arka plandaki uygulamalarda soluk 6×3 px çizgi, odaktaki uygulamada hafifçe parlayan yuvarlatılmış 14×3 px vurgu ışık çizgisi.
  - **"Tüm uygulamalar" kapsülü:** 9 noktalı başlatıcı düğmesi kendi yuvarlak cam kapsülünde durur, üzerine gelince vurgu rengiyle parlar.
  - **İsim baloncuğu:** Bir simgenin üzerine gelince uygulamanın adı simgenin üstünde koyu cam bir baloncukta görünür; yayla belirip hafifçe yükselir, fare dock boyunca gezerken yatay olarak yeni simgenin üzerine kayar.
  - **Sağ tık menüsü:** *New Window* (Yeni Pencere), *Pin to Dock* / *Unpin from Dock* (Sabitle / Sabitlemeyi Kaldır) ve *Close* (uygulamanın pencerelerini kapatır). Sabitlemeler `~/.config/koon-shell/dock-pins.json` dosyasına kaydedilir; bu dosya oluştuktan sonra `[dock].pinned` yerine o kullanılır.
  - **Akıllı gizlenme** (`[dock] intelli_hide = true`): Boyutu değiştirilmiş veya ekranın yarısına yerleştirilmiş bir pencere dâhil, herhangi bir pencere dock ile çakıştığında dock kayarak gizlenir. Çakışma sona erince veya işaretçi dock’un altındaki en alt 2 px’e değince geri gelir. Varsayılan Wayfire eklenti listesine oturum açıldığında `ipc` ve `ipc-rules` eklenir. `~/.config/koon/wayfire/wayfire.ini` dosyasındaki `[core] plugins` listesini özelleştirdiyseniz iki eklentiyi de ekleyip yeniden oturum açın. Pencere konumları alınamazsa dock yalnızca odaktaki pencere büyütülmüş veya tam ekranken gizlenir.
- **`koon-welcome`:** Secure Boot adımı artık şifre seçmenizi istemek yerine Kōon OS imajının gerçek MOK kayıt şifresini, **`koonos`**, açıkça gösterir.
- `.github/FUNDING.yml` (Ko-fi ve Kreosus).

## v0.1.2'deki yenilikler

- **Sistem tepsisi** (`koon-panel`). Panel artık oturumun `org.kde.StatusNotifierWatcher` servisi ve tepsi sunucusudur (host). StatusNotifierItem / AppIndicator kullanan arka plan uygulamalarının (Steam, Discord, Tailscale, VPN istemcileri…) ikonları bildirim zilinin solunda görünür. Sol tık uygulamayı etkinleştirir, orta tık ikincil eylemini çalıştırır, sağ tık uygulamanın menüsünü (DBusMenu) Kōon Dark cam efektli bir açılır pencerede gösterir. Bu adı başka bir watcher zaten almışsa panel ona host olarak bağlanır.
- **`koon-welcome`**: İlk girişte açılan, üç sayfalı karşılama penceresi:
  - **Dil ve Klavye:** Dil (`TR`/`EN`) ve klavye düzeni (`tr`/`us`) seçilir. Seçim `~/.config/koon/labwc/environment` dosyasına kaydedilir; klavye düzeni hemen değişir, dil bir sonraki girişte uygulanır.
  - **Kısayollar:** Klavye kısayolları rehberi.
  - **Sistem ve Sürücüler:** NVIDIA sürücüleri için tek tıkla Secure Boot (MOK) anahtarı kaydı (terminalde `ujust enroll-secure-boot-key` çalıştırır; Kōon OS imajının MOK şifresi **`koonos`**), ayrıca yazılım merkezi ve Flathub kısayolları.

  **Başlangıçta göster** işareti kaldırılana kadar `start-koon-desktop` onu her girişte açar. İşaret kaldırılınca `~/.config/koon/welcome-shown` dosyası oluşturulur. Pencereyi başlatıcıdan (**Welcome to Kōon**) yeniden açabilirsiniz.
- **Kilitli giriş ekranı.** `assets/greeter/labwc-greeter.xml`, giriş ekranında labwc'nin bütün varsayılan klavye ve fare kısayollarını devre dışı bırakır. Böylece giriş ekranından terminal (`Super+Enter`), kök menü veya pencere değiştirici açılamaz. greetd örneği artık `labwc -c /etc/greetd/labwc-greeter.xml -s koon-greeter` komutunu çalıştırır.

## v0.1.1'deki yenilikler

- **`koon-notify`**: Yerel bildirim merkezi. D-Bus üzerinde `org.freedesktop.Notifications` sunucusu olarak çalışır. Bildirimleri sağ üst köşede baloncuk olarak gösterir: aynı anda en fazla üç tane, her birinde ikon, aksiyon butonları ve zaman aşımı çubuğu bulunur. Geçmiş çekmecesinde **Tümünü Temizle** ve **Rahatsız Etme** seçenekleri yer alır.
- **Hızlı Ayarlar** (`koon-panel`): Wi-Fi (ağ seçici dahil), Bluetooth (eşleşmiş cihazlar), Rahatsız Etme, güç profili, ses kaydırıcısı ve çıkış cihazı seçici, parlaklık kaydırıcısı, MPRIS2 medya kartı, pil durumu ve güç menüsü. Panelin sağ üst köşesinden yaylanarak açılır, kapanırken aynı animasyonu tersine oynatır; kutucuklar açık/kapalı arasında yumuşakça renk değiştirir, fare üzerine gelince parlar ve basılınca hafifçe içe göçer, çıkış cihazı listesi ile güç menüsü yaylanarak açılır ve kaydırıcılar yumuşakça kayar (fare tekerleği de çalışır). Tepsi menüleri ve bildirim çekmecesi de aynı şekilde açılıp kapanır.
- **Mini OSD**: Ses veya parlaklık tuşlarına basıldığında dock'un üzerinde 1,5 saniye görünen gösterge.
- **`koon-lock`**: `ext-session-lock-v1` kilit ekranı. Gerçek kullanıcı şifresini PAM üzerinden doğrular. Caps Lock uyarısı, medya kontrolleri, pil durumu ve güç butonları içerir.
- **`koon-greeter`**: Aynı görsel dille tasarlanmış greetd giriş ekranı. Kullanıcı seçici, oturum seçici (varsayılan Kōon Desktop) ve klavye düzeni göstergesi içerir.
- **`koon-core`**: MPRIS2, ses çıkış cihazı, parlaklık, Wi-Fi, BlueZ, güç profili, PAM, kullanıcı hesabı ve oturum keşfi modülleri ile ortak widget'lar (kutucuklar, kaydırıcılar, saat başlığı, avatar, medya kartı) eklendi.
- Belgeler artık iki dilli: İngilizce `README.md` ve Türkçe `README.tr.md`.

## Bileşenler

| Crate | Tür | Görev |
|---|---|---|
| `koon-wayland` | kütüphane | `wlr-layer-shell` ve `ext-session-lock-v1` yüzeylerinde yazılımla çizilen Slint pencereleri |
| `koon-core` | kütüphane | Kabuğun görünümü (palet, cam opaklığı, animasyon modu) ve programların ortak pencere parçaları; sembolik ikonlar ve ikon teması çözümleme; `.desktop` ve Wayland oturumu ayrıştırma; süreç başlatma; `shell.toml` yapılandırması (okuma ve yorumları koruyan düzenleme); Unix soket IPC; D-Bus (NetworkManager, UPower, logind, BlueZ, power-profiles-daemon, MPRIS2, bildirim merkezi, StatusNotifierItem sistem tepsisi, canlı yapılandırma yenileme); ses seviyesi ve çıkış cihazları; ekran parlaklığı; monitörler (`wlr-randr`); sistem bilgisi; çalışma zamanında yüklenen PAM; kullanıcı hesapları ve avatarlar; `wlr-foreign-toplevel` pencere takibi; oturum ayarları (dil, klavye, duvar kağıdı, fare, karşılama bayrağı); Hyprland (`settings.ini` düzenleme, kısayollar, oturumu kapatma) ve hafif mod. Vurgu rengi, cam opaklığı ve animasyon modu çalışırken değiştirilebilir |
| `koon-panel` | program (arka plan) | Çubuk veya görev çubuğu ve ondan açılan her şey: kenar çubukları, genel bakış ve görev görünümü, işlem ve bildirim merkezi, başlat menüsü, oturum menüsü, kısayol listesi, medya denetimi, ekran klavyesi, araç kaplaması, duvar kâğıdı seçici, OSD, tepsi menüleri; duvar kâğıdındaki saat ve hava durumu, ekran köşeleri |
| `koon-dock` | program (arka plan) | Illogical Impulse ailesinin dock'u: sabitlenen ve çalışan programlar, pencerelerinin önizlemeleri, hep görünür tutan düğme. Sabit değilken alt kenara gelince çıkar |
| `koon-launcher` | program | Paneldeki aramayı açar veya kapatır: genel bakışta çalışma alanlarının üstündeki tek satır, Waffle ailesinde başlat menüsü. `--query METİN` bir şey yazılmış olarak açar. Sonuçlar ancak yazınca görünür: programlar ve kendi eylemleri, hesap makinesi, komutlar, pano, emojiler, web ve kabuğun eylemleri; her birinin öneki var (`>`, `=`, `$`, `;`, `:`, `?`, `/`). `~/.config/koon/actions` içindeki programlar eylem olur |
| `koon-notify` | program (arka plan) | Bildirim sunucusu (`org.freedesktop.Notifications`): gruplanmış baloncuklar, panelin gösterdiği geçmiş ve Rahatsız Etme; `org.koon.Notify` üzerinden |
| `koon-lock` | program | Oturum kilidi (`ext-session-lock-v1`), PAM ile, her monitörde ayrı yüzey: saat, şekilli parola, pil, klavye düzeni, medya ve güç düğmeleri; panel ailesinin görünümünde |
| `koon-greeter` | program | greetd giriş ekranı: kullanıcı seçici, oturum seçici, klavye düzeni göstergesi, güç menüsü |
| `koon-polkit-agent` | program (arka plan) | polkit kimlik doğrulama aracısı: yönetici parolası penceresi |
| `koon-settings` | program | Kōon Ayarları (normal pencere): ağ ve Bluetooth, ekran ve gece ışığı, ses, güç, tarih ve saat, fare ve klavye, görünüm, panel ve bildirimler, dock, başlangıç, kısayollar, hakkında. Türkçe ve İngilizce; değişiklikler canlı uygulanır |

### Sistem entegrasyonu

| Bilgi | Kaynak |
|---|---|
| Ağ durumu, Wi-Fi aç/kapat, tarama, bağlanma | NetworkManager, sistem D-Bus'ı (değişikliklere polkit izin verir) |
| Bluetooth gücü, tarama, eşleştirme, eşleşmiş cihazlar, cihaz pili | BlueZ (`org.bluez`), sistem D-Bus'ı |
| Pil | UPower, sistem D-Bus'ı (`DisplayDevice`) |
| Güç profili | power-profiles-daemon (`org.freedesktop.UPower.PowerProfiles`, yoksa `net.hadess.PowerProfiles`), o da yoksa TuneD (`com.redhat.tuned`, ardından `tuned-adm`) |
| Askıya alma / yeniden başlatma / kapatma | systemd-logind (yetkiyi polkit verir) |
| Ses seviyesi, sessize alma, çıkış cihazları | PipeWire `wpctl`, yoksa PulseAudio `pactl`. Dizüstünün hoparlörü ve kulaklık girişi gibi birden çok bağlantı noktası olan bir aygıt, bağlantı noktalarına göre listelenir (`pactl set-sink-port`). PipeWire'ın standart bir D-Bus ses API'si olmadığı için bu kısım D-Bus kullanmaz. Panel değişiklikleri `pactl subscribe` ile izler |
| Ses tamponu | `pw-metadata` PipeWire quantum değerini hemen ayarlar; `~/.config/pipewire/pipewire.conf.d/99-koon-quantum.conf` kalıcı kılar |
| Gece ışığı | `wlsunset`; Kōon Ayarları'nda açılana kadar kapalıdır, `settings.ini` `[autostart]` bölümündeki `nightlight` ile başlar |
| Başlangıç uygulamaları | `~/.config/koon/hyprland/autostart` sonunda işaretli bir bölüm; kendi satırlarınız korunur |
| Uygulama stili (koyu / açık) | `gsettings` (`org.gnome.desktop.interface`) |
| Parlaklık | `/sys/class/backlight`'tan okunur, logind `Session.SetBrightness` ile yazılır (yedek: `brightnessctl`). Arka ışığı olmayan makinelerde kaydırıcı gizlenir |
| Medya | MPRIS2 (`org.mpris.MediaPlayer2.*`), oturum D-Bus'ı |
| Bildirimler | `koon-notify`, `org.koon.Notify` adını her zaman alır; `org.freedesktop.Notifications` adını da alır ya da onun için sırada bekler. Panel ve koon-settings Rahatsız Etme, sayaç ve geçmiş için `org.koon.Notify` kullanır |
| Canlı yapılandırma yenileme | Oturum D-Bus'ında `org.koon.Shell.ReloadConfig` sinyali (`koon-settings` gönderir); panel, dock, başlatıcı ve bildirim merkezi dinler |
| Duvar kağıdı | `koon-settings`, oturumun `environment` dosyasına `KOON_WALLPAPER` yazar ve `swaybg`'yi yeniden başlatır |
| Monitörler | Değişiklikleri `wlr-randr` (wlr-output-management) uygular; `settings.ini` içindeki `[output:AD]` kalıcı kılar |
| Saat dilimi, otomatik saat, şimdi eşitleme, saati ayarlama, donanım saati UTC ya da yerel saat | D-Bus üzerinden `systemd-timedated` (`org.freedesktop.timedate1`); polkit parola sorabilir. **Şimdi eşitle** çalışan zaman hizmetini (chrony) yeniden başlatır; hizmet de çok sapmış bir saati düzeltir |
| Fare ve dokunmatik yüzey hızı, doğal kaydırma, dokunarak tıklama | `koon-settings`, `settings.ini` dosyasının `[input]` bölümünü düzenler (Hyprland hemen uygular) |
| Sistem tepsisi | StatusNotifierItem: oturum D-Bus'ında `org.kde.StatusNotifierWatcher` adını `koon-panel` alır; menüler `com.canonical.dbusmenu` üzerinden okunur |
| Dil, klavye düzeni | `koon-settings`, oturumun `environment` dosyasına `LANG` / `XKB_DEFAULT_LAYOUT`, `settings.ini` dosyasına da `[input] xkb_layout` yazar (anında) |
| Kilitleme | `koon-lock`: `ext-session-lock-v1` + `koon-lock` PAM servisi |
| Giriş | `koon-greeter` ↔ greetd (`$GREETD_SOCK`) |
| Pencereler | `zwlr_foreign_toplevel_manager_v1` |
| Çalışma alanları, pencerelerin yeri ve resimleri | Hyprland'ın soketleri, `hyprland-toplevel-export-v1` |
| Başlatıcı geçmişi | `~/.local/state/koon-shell/launcher-history.json` (`$XDG_STATE_HOME`) |
| Oturumu kapatma | Hyprland'a SIGTERM (`$KOON_HYPRLAND_PID`) |
| Hafif mod | yazılımsal çizim veya `power-saver` profili: daha hızlı kabuk animasyonları, dock dalgası yok, Hyprland blur'u ve pencere animasyonları kapalı |
| Pencere kenarlıkları | `settings.ini` → `[decoration]` |

## Gereksinimler

### Derleme

- Rust **1.97+** (2024 edition). Kurulum: `rustup`
- `pkg-config` ve **libxkbcommon** geliştirme dosyaları

**v0.1.1 yeni bir derleme bağımlılığı getirmez.** PAM, Wayland, xkbcommon ve EGL/Vulkan gibi çalışma zamanında `libpam.so.0`'dan yüklenir (`koon_core::pam`). Bu yüzden `libpam0g-dev`, `pam-devel` veya libclang gerekmez ve tüm programlar yalnızca `libc`'ye bağlanır. GTK veya Qt de gerekmez.

| Dağıtım | Komut |
|---|---|
| PikaOS / Debian / Ubuntu | `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev` |
| Fedora / Kōon OS (Atomic) | `sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel` |
| Arch | `sudo pacman -S --needed base-devel pkgconf libxkbcommon wayland` |

### Çalışma zamanı

| Paket | Neden | Zorunlu mu? |
|---|---|---|
| `hyprland` 0.57.2 | compositor; giriş ekranını da çalıştırır | evet |
| `xdg-desktop-portal`, `xdg-desktop-portal-hyprland`, `xdg-desktop-portal-gtk` | Masaüstü portalları, ekran paylaşımı, ekran görüntüsü, genel kısayollar ve dosya seçimi | gerekli |
| `xembedsniproxy`, `libayatana-appindicator-gtk3` | XEmbed → SNI, AppIndicator | Shell Sürümü |
| PAM (`libpam0g` / `pam`) | `koon-lock` şifre doğrulaması (her dağıtımda kurulu gelir) | evet |
| Mesa (Vulkan veya GL) | Hyprland'ın çizimi için. Kabuğun kendi pencereleri GPU gerektirmez | önerilir |
| `wireplumber` (`wpctl`) ve `pulseaudio-utils` (`pactl`) | ses seviyesi ve çıkış cihazları; değişiklikleri `pactl` bildirir, o yoksa panel sesi 3 saniyede bir okur | önerilir |
| NetworkManager, UPower, systemd-logind | ağ, pil, güç menüsü, parlaklık | önerilir |
| `bluez` | Bluetooth (yoksa gizlenir ya da "Unavailable" görünür) | isteğe bağlı |
| `tuned` veya `power-profiles-daemon` | güç profilleri; `tuned`, `platform_profile` olmayan makineleri de kapsar | isteğe bağlı |
| `pipewire` araçları (`pw-metadata`) | `koon-settings` içinde ses tamponu boyutu | isteğe bağlı |
| `gsettings` (glib) ve GNOME masaüstü şemaları | `koon-settings` içinde koyu / açık uygulama stili | isteğe bağlı |
| `greetd` | giriş ekranı (`koon-greeter`) | isteğe bağlı |
| `swayidle` | Boştayken, askıya almadan önce ve logind üzerinden `koon-lock --wait-locked` ile kilitleme | otomatik kilitleme için gerekli |
| `polkit` | yönetici pencereleri (`koon-polkit-agent`) | önerilir |
| `xdg-user-dirs` | yeni ev dizininde standart klasörler | önerilir |
| `swaybg` | duvar kâğıdı | isteğe bağlı |
| Inter, JetBrains Mono | kabuğun yazı tipleri (Debian `fonts-inter`, `fonts-jetbrains-mono`; Fedora `rsms-inter-fonts`, `jetbrains-mono-fonts`); yoksa Cantarell, Noto Sans ya da DejaVu kullanılır |
| `kitty` (veya `TERMINAL` değişkeni) | terminal kısayolu (`Super+Enter`), `Terminal=true` uygulamalar ve Kōon renklerindeki hazır yapılandırma (`assets/kitty/kitty.conf`; yoksa ilk girişte `~/.config/kitty/` altına kopyalanır; JetBrains Mono Nerd Font) | isteğe bağlı |
| `nautilus` | dosya yöneticisi kısayolu (`Super+E`; yoksa `xdg-open ~`) | isteğe bağlı |
| `grim`, `slurp`, `satty` | `Print`: alan seçilir, satty'de düzenlenir (satty yoksa alan `~/Pictures/Screenshots` içine kaydedilir) | isteğe bağlı |
| `cliphist`, `wl-clipboard` ve `fuzzel`, `wofi` ya da `bemenu` | koon-clip kurulu değilken `Super+V` pano geçmişi (autostart `wl-paste --watch cliphist store` çalıştırır) | isteğe bağlı |
| `wlsunset` | gece ışığı, varsayılan olarak kapalıdır, `koon-settings` içinden açılır (varsayılan konum `KOON_LATITUDE` / `KOON_LONGITUDE`, varsayılan 37.7 / 29.1) | isteğe bağlı |
| [koon-apps](https://github.com/egehansimarikk/koon-apps) | ekran görüntüsü, pano geçmişi, tekrar kaydı, panel rozetleri, duvar kâğıdı vurgu rengi ([ayrıntılar](#koon-apps-entegrasyonu)) | isteğe bağlı |
| `wl-clipboard` (`wl-copy`) | başlatıcıda hesap sonucunu kopyalama | isteğe bağlı |
| `brightnessctl` | logind izin vermezse parlaklık için yedek | isteğe bağlı |
| `playerctl` | oynat, duraklat, durdur, sonraki ve önceki tuşları | isteğe bağlı |
| `ujust` (Universal Blue tabanlı imajlar) | `koon-settings` içinde Secure Boot anahtarı kaydı (yoksa buton devre dışıdır) | isteğe bağlı |
| `wlr-randr` | `koon-settings` içinde monitör çözünürlüğü, yenileme hızı ve ölçek | isteğe bağlı |
| `zenity` veya `kdialog` | `koon-settings` içinde duvar kağıdı için **Choose file…** (yol her zaman elle yazılabilir) | isteğe bağlı |
| `pciutils` (`lspci`) | Hakkında sayfasında ekran kartı adları (yoksa yalnızca üretici gösterilir) | isteğe bağlı |
| Papirus / Adwaita / Breeze ikon teması | uygulama ikonları: önce GTK ikon teması (`gtk-icon-theme-name`) ve onun miras aldığı temalar aranır, `hicolor` ve `pixmaps` yedektir | önerilir |

`mako`, `swaylock` ve SDDM artık gerekli değildir.

## Derleme

Kōon Shell, tüm Kōon uygulamalarının ortak Cargo workspace'inin, yani Kōon OS deposundaki `apps/` klasörünün bir parçasıdır ([rehberi](../AGENTS.md)). Derlenen programlar `../target` altına yazılır:

```sh
git clone https://github.com/egehansimarikk/koon-os.git
cd koon-os/apps/koon-shell
../build.sh koon-shell     # ../target/release/koon-{panel,dock,launcher,notify,lock,greeter,polkit-agent,settings}
cargo test --workspace     # tüm uygulamaları test eder
```

## Yerel test

### 1. Hyprland'ı mevcut oturumda pencere olarak açma (önerilen)

Zaten bir Wayland oturumundaysanız (GNOME, KDE, Sway…) Hyprland **iç içe (nested)** bir pencere olarak açılır. Oturum betiği kaynak klasöründen çalıştırıldığını kendisi algılar:

```sh
cargo build            # tüm uygulamaların debug derlemesi; ya da ../build.sh koon-shell
./assets/session/start-koon-desktop
```

Kaynak klasöründen çalıştırıldığında betik şunları yapar:

- `../target/release` ve `../target/debug` içindeki programları `PATH`'in başına ekler.
- `assets/hyprland/` dosyalarından geçici bir Hyprland yapılandırması üretir: `$XDG_RUNTIME_DIR/koon-dev/hyprland`. Kendi `~/.config` klasörünüze dokunmaz.
- Hyprland’ı başlatır ve `--components` üzerinden paneli, dock’u, bildirimleri, kilit zamanlayıcısını ve Polkit aracısını izler.
- Günlükleri `$XDG_RUNTIME_DIR/koon-desktop.log` dosyasına yazar.

İç içe pencerede `Super` tuşunu host compositor yakalayabilir. Bu durumda `Alt+Space` kullanın. Çıkmak için oturum menüsünden (`Ctrl+Alt+Delete`) **Oturumu Kapat**'ı seçin ya da pencereyi kapatın.

### 2. Tek bir bileşeni çalıştırma

`wlr-layer-shell` destekleyen her compositor'de (Sway, Hyprland, labwc, KDE Plasma) bileşenleri tek tek çalıştırabilirsiniz:

```sh
RUST_LOG=debug cargo run -p koon-panel
cargo run -p koon-panel -- --output DP-1     # paneli belirli bir monitöre sabitle
cargo run -p koon-dock
cargo run -p koon-notify                     # önce mako/dunst'ı kapatın
notify-send -u critical "Merhaba" "koon-notify'dan"
cargo run -p koon-greeter                    # greetd olmadan demo modu; Esc ile çıkılır
cargo run -p koon-polkit-agent -- --demo   # örnek yönetici penceresi; parola: `koon`
cargo run -p koon-settings -- --page dock    # ayarlar (normal pencere, her compositor'de)
```

> **`koon-lock`'a dikkat:** Oturumunuzu gerçekten kilitler ve yalnızca gerçek şifrenizle açılır. İlk denemeyi iç içe Hyprland içinde yapın (`Super+L`).

> GNOME (Mutter) `wlr-layer-shell` ve `ext-session-lock-v1` desteklemez. GNOME altında 1. yöntemi kullanın.

### 3. Gerçek oturum olarak

```sh
../build.sh koon-shell
sudo scripts/install.sh --prefix /usr
```

Oturumu kapatın. Giriş ekranında oturum listesinden **Kōon Desktop**'u seçin. Kaldırmak için: `sudo scripts/install.sh --prefix /usr --uninstall`.

### 4. Kōon giriş ekranı (greetd)

```sh
sudo apt install greetd            # Fedora: sudo dnf install greetd
sudo cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
# dosyadaki `user` değerini dağıtımınızın greeter hesabına göre ayarlayın, sonra:
sudo systemctl disable sddm gdm 2>/dev/null; sudo systemctl enable greetd
```

greetd, Hyprland’ı kısayol içermeyen `/usr/share/koon/hyprland-greeter.conf` ile başlatır.

## Kurulum düzeni

`scripts/install.sh` dosyaları şu yerlere kurar (`--prefix /usr` ile):

```
/usr/bin/{koon-panel,koon-dock,koon-launcher,koon-notify,koon-lock,koon-greeter,koon-polkit-agent,koon-settings}
/usr/bin/start-koon-desktop
/usr/share/wayland-sessions/koon-shell.desktop
/usr/share/xdg-desktop-portal/koon-portals.conf
/usr/lib/systemd/user/koon-session.target   # portalların başlamasını sağlar
/usr/lib/systemd/user/koon-dpms.service
/usr/share/koon-shell/hyprland/{hyprland.conf,settings.ini,autostart,environment,invert.frag}
/usr/share/koon-shell/shell.toml
/usr/share/koon-shell/greeter/greetd.toml
/usr/share/koon/hyprland-greeter.conf
/usr/share/applications/koon-settings.desktop
/usr/share/icons/hicolor/scalable/apps/koon-logo.svg
/usr/share/licenses/koon-shell/LICENSE
/usr/share/doc/koon-shell/{README.md,README.tr.md}
/etc/pam.d/koon-lock                       # --sysconfdir, varsayılan /etc
```

İmaj `hyprland.conf` (Lua) dosyasını sağlar. İlk oturumda desteklenen kısayollar, giriş ayarları, ekran kipleri, ortam ve Kōon Ayarları başlangıç girdileri `~/.config/koon/hyprland/` altına aktarılır. Wayfire dosyaları geri dönüş için kalır. Özel eklentiler ve yönetilen başlangıç bölümü dışındaki kabuk komutları aktarılmaz.

## koon-apps entegrasyonu

Kabuk [koon-apps](https://github.com/egehansimarikk/koon-apps) paketiyle birlikte çalışır. Buradaki her şey isteğe bağlıdır: uygulamalar yoksa hiçbir şey gösterilmez ve hata kaydı yazılmaz.

| Servis | Kabuğun gösterdiği | Tıklayınca açılan |
|---|---|---|
| `org.koon.Perf` | çubukta güç profili ve GPU modu rozeti (yeniden başlatma beklerken uyarı renginde) ve Quick Settings'te *Graphics* satırı | `koon-perf` |
| `org.koon.Hub` | bekleyen güncelleme sayısını gösteren düğme; kabuk bekleyen imajı ve Flatpak güncellemelerini kendisi de sayar (`updates.*`) | `koon-hub` |
| `org.koon.Capture` | anlık tekrar arabelleği kayıttayken kırmızı nokta | `koon-capture` |
| `koon-wall` | `accent = "auto"` iken tüm kabuğun paleti, duvar kâğıdının `~/.config/koon/theme.toml` dosyasındaki renginden | |

`koon-perf` ve `koon-hub` D-Bus servisini yalnızca pencereleri açıkken sunar; rozetleri de o zaman görünür (`koon-hub` kapandıktan sonra son güncelleme sayısı kalır). GPU modu `koon-perf` içinden değiştirilir; kabuk yalnızca gösterir.

Paneldeki *Gelişmiş ses ayarları* Kōon DSP'yi (`koondsp`) açar; kurulu değilse Kōon Settings'in ses sayfasını açar.

Hyprland XDG autostart çalıştırmaz; bu yüzden oturumun `autostart` dosyası, kuruluysa `koon-clip --daemon` ve `koon-wall --restore` komutlarını başlatır. `koon-wall` ile kaydedilen duvar kâğıdı, girişte Kōon Ayarları'nda seçilenin yerini alır; pencere süslemeleri nötr kalır, kilit ekranı ise `[lock] wallpaper` başka birini belirtmedikçe masaüstünün duvar kâğıdını gösterir.


## Monitör düzeni

Ekran sayfasındaki **Uygula**, monitörü `wlr-randr` ile anında değiştirir; ardından `mode` ve `scale` değerlerini `~/.config/koon/hyprland/settings.ini` içindeki `[output:AD]` bölümüne kaydeder. Hyprland bu bölümü girişte ve monitör takılınca okur, bu yüzden ek bir daemon gerekmez. Bölümdeki diğer seçenekler (`position`, `transform`, `vrr`) yazdığınız gibi kalır.


## Yapılandırma

### Kabuk: `~/.config/koon/shell.toml`

Tüm anahtarlar isteğe bağlıdır. Açıklamalı örnek dosya: [`assets/config/shell.toml`](assets/config/shell.toml). **Kōon Ayarları** bu dosyayı sizin yerinize düzenler ve kabuk değişiklikleri canlı uygular; elle düzenledikten sonra `busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig` çalıştırın.

```toml
lock_command = "koon-lock"

[appearance]
accent = "auto"                 # auto (duvar kâğıdı), sky, indigo, emerald, rose, amber, "#rrggbb"
blur = true                     # bulanıklık; kapalıyken yüzeyler neredeyse opak
motion = "smooth"               # smooth, fast, reduced
performance_mode = false        # eski donanım: blur ve pencere animasyonu yok

[panel]
show_date = true
show_workspaces = true          # üst çubuk modülleri
show_tray = true
show_battery_percent = true
show_network = true
show_volume = true
status_interval_secs = 3        # ses yenileme aralığı, yalnızca pactl yokken

[launcher]                      # genel bakıştaki arama
width = 600
height = 480
max_results = 50

[notify]
max_visible = 3                 # aynı anda gösterilen baloncuk
history_limit = 100
do_not_disturb = false          # yalnızca ilk açılış; sonra ~/.local/state/koon-shell/dnd-state.json
position = "top-right"          # veya "bottom-right"

[osd]
step = 5                        # ses/parlaklık tuşu başına %

[lock]
pam_service = "koon-lock"       # /etc/pam.d/koon-lock, yoksa "login"
wallpaper = ""                  # boşsa masaüstünün duvar kâğıdı

[greeter]                       # /etc/xdg/koon/shell.toml'dan okunur
default_session = "koon-shell"
wallpaper = ""
clock_format = "%H:%M"
date_format = "%A, %e %B"
```

Ortam değişkenleri: `KOON_ICON_THEME` (ikon teması; GTK temasının önüne geçer), `KOON_WALLPAPER` (duvar kâğıdı yolu), `TERMINAL`, `RUST_LOG`. Bu değişkenleri `~/.config/koon/hyprland/environment` dosyasına yazabilirsiniz (girişte okunur).

### Kısayollar (`settings.ini`)

| Kısayol | İşlev |
|---|---|
| `Super` (bırakınca), `Alt+Space`, `Super+Space` | Arama |
| `Super+Tab` | Genel bakış |
| `Super+A`, `Super+N` | Sağ kenar çubuğu; Waffle'da işlem ve bildirim merkezi |
| `Super+B` | Sol kenar çubuğu |
| `Super+/` | Bütün kısayolların listesi |
| `Super+M`, `Super+K`, `Super+G`, `Super+J` | Medya denetimi, ekran klavyesi, araç kaplaması, çubuğu göster veya gizle |
| `Ctrl+Alt+Delete`, `Super+L`, `Super+Shift+L` | Oturum menüsü, kilit, uyku |
| `Ctrl+Super+T` (`+Alt`), `Ctrl+Super+Shift+D`, `Ctrl+Super+P` | Duvar kâğıdı (rastgele), açık veya koyu, sonraki panel ailesi |
| `Super+Shift+S` / `X` / `T` / `G` / `C` | Alıntı, yazı tanıma, çeviri, Google Lens, renk seçme |
| `Super+Alt+R`, `Ctrl+Alt+R` | Bölgeyi kaydet, ekranı kaydet (sesli: `Super+Shift+Alt+R`) |
| `Super+V`, `Super+.` | Pano geçmişi, emojiler |
| `Super+Enter`, `Ctrl+Alt+T` / `Super+E` / `Ctrl+Shift+Esc` | Terminal / dosya yöneticisi / görev yöneticisi |
| `Super+Q`, `Super+F`, `Super+H`, `Super+D` | Kapat, tam ekran, simge durumuna küçült, masaüstünü göster |
| `Super`+oklar, `Super+Shift+Space`, `Super+P`, `Super+S` | Yasla veya büyüt, yüzdür veya döşe, sabitle, karalama alanı |
| `Super+1…0`, `Super+Shift+1…0` | Çalışma alanına git / pencereyi oraya taşı |
| `Alt+Tab`, `Super+W` | Pencere değiştir, listeden seç (`fuzzel`) |
| `Print` / `Shift+Print` / `Ctrl+Print` | Bölgenin / ekranın görüntüsü / ekran yalnızca panoya |
| `Super+Shift+R` | Anlık tekrarı kaydet |
| Ses, parlaklık ve medya tuşları | üzerlerinde yazan iş, OSD ile |

### Panel uzaktan kontrolü

`koon-panel --ctl <komut>` komutu çalışan panele iletir. Panel çalışmıyorsa ses ve parlaklık komutları doğrudan uygulanır.

| Komut | Etki |
|---|---|
| `volume-up`, `volume-down`, `volume-mute` | Sesi değiştir, OSD göster |
| `brightness-up`, `brightness-down` | Parlaklığı değiştir, OSD göster |
| `sidebar-left`, `sidebar-right`, `overview`, `session`, `cheatsheet`, `media`, `wallpaper-selector`, `osk`, `overlay` | O yüzeyi aç veya kapat |
| `quick-settings`, `notifications`, `calendar`, `todo`, `pomodoro` | Aynısı, o bölümde |
| `region-screenshot`, `region-text`, `region-translate`, `region-search`, `region-record`, `screen-record`, `pick-color`, `crosshair`, `image` | O aracı başlat |
| `dark-mode`, `panel-family`, `wallpaper-random`, `bar` | Görünümü değiştir |
| `reload-config` | Ayarları yeniden oku (koon-settings bunu D-Bus üzerinden de yayınlar) |

Betikten Rahatsız Etme: `busctl --user call org.koon.Notify /org/koon/Notify org.koon.Notify ToggleDoNotDisturb`.

## Kōon OS entegrasyonu

İmaj [Shell tarifini](../../recipes/koon-shell.yml), [bileşik yönetici paket betiğini](../../files/scripts/koon-hyprland.sh) ve [oturum denetimlerini](../../files/scripts/koon-shell.sh) kullanır.
## Proje yapısı

```
koon-shell/
├── crates/
│   ├── koon-core/src/
│   │   ├── look.rs               # pencerelerin paleti, opaklığı ve hızı; canlı izlenir
│   │   ├── impulse.rs             # seçenekler: varsayılanlar, denetim, kayıt
│   │   ├── theme_sync.rs          # GTK, Qt, kitty, fuzzel ve düzenleyiciler için palet
│   │   ├── finder.rs              # genel bakış ve başlat menüsünün araması
│   │   ├── shelf.rs, previews.rs  # dock ve görev çubuğunun programları ve pencere resimleri
│   │   ├── ai.rs, boards.rs, weather.rs, services.rs # başka sunuculara soranlar
│   │   ├── ui.rs                 # olay döngüsü, katmanlar ve açılır pencereler
│   │   ├── pictures.rs           # yazılım çizicisi için ölçeklenen resimler
│   │   ├── session_screen.rs     # giriş ve kilit ekranının saati, duvar kâğıdı ve durumu
│   │   ├── media.rs              # medya kartı için çalan parça
│   │   ├── art.rs                # dosyadan ve webden albüm kapakları
│   │   ├── icons.rs              # sembolik SVG'ler, ikon teması araması
│   │   ├── desktop.rs            # .desktop keşfi/ayrıştırma/bulanık arama
│   │   ├── history.rs            # başlatıcı frecency geçmişi
│   │   ├── calc.rs               # başlatıcı hesap makinesi
│   │   ├── sessions.rs           # /usr/share/wayland-sessions
│   │   ├── launch.rs             # süreç başlatma
│   │   ├── config.rs             # shell.toml (okuma + yorumları koruyan düzenleme)
│   │   ├── state.rs              # oturumlar arası Rahatsız Etme durumu
│   │   ├── display.rs            # wlr-randr ile monitörler
│   │   ├── sysinfo.rs            # sistem / işlemci / ekran kartı / bellek özeti
│   │   ├── ipc.rs                # Unix soket IPC
│   │   ├── audio.rs              # ses seviyesi + çıkış cihazları (wpctl / pactl)
│   │   ├── brightness.rs         # arka ışık (sysfs + logind)
│   │   ├── pam.rs                # çalışma zamanında yüklenen Linux-PAM
│   │   ├── users.rs              # hesaplar, avatarlar
│   │   ├── keyboard.rs           # Caps Lock, klavye düzeni
│   │   ├── locale.rs             # yerelleştirilmiş tarih
│   │   ├── toplevel.rs           # wlr-foreign-toplevel takibi
│   │   ├── setup.rs              # oturum ortamı, duvar kağıdı, fare
│   │   ├── hyprland.rs            # settings.ini düzenleme, oturumu kapatma, hafif efektler
│   │   ├── keybinds.rs           # settings.ini kısayolları (listeleme, yeniden atama)
│   │   ├── perf.rs               # hafif mod (yazılımsal çizim, power-saver, performans modu)
│   │   ├── night_light.rs        # settings.ini içindeki wlsunset ayarları
│   │   ├── autostart.rs          # autostart betiğindeki başlangıç uygulamaları
│   │   └── dbus/{network,battery,session,bluetooth,power_profiles,mpris,notify_center,shell,tray}.rs
│   ├── koon-core/ui/{shell,ii,session,clock,notes}.slint, icons/
│   ├── koon-wayland/src/         # layer-shell ve session-lock yüzeylerinde Slint
│   ├── koon-panel/src/{main,bar,taskbar,tray,desktop,overlay,osk,osd,tools,upkeep,ctl,…}.rs, views/ (her panel için bir dosya)
│   ├── koon-dock/src/{main,preview}.rs
│   ├── koon-launcher/src/main.rs
│   ├── koon-notify/src/{main,server,notification}.rs
│   ├── koon-lock/src/{main,lock,screens,supervise,readiness}.rs
│   ├── koon-greeter/src/{main,greetd}.rs
│   ├── koon-polkit-agent/src/{main,agent,helper,request}.rs
│   └── koon-settings/src/{main,pages,strings,system,datetime}.rs, pages/{sound,power,datetime,startup}.rs
├── assets/
│   ├── session/{start-koon-desktop,koon-session.target,koon-shell.desktop}
│   ├── portals/koon-portals.conf
│   ├── applications/koon-settings.desktop
│   ├── hyprland/{hyprland.conf,settings.ini,autostart,environment}
│   ├── greeter/{greetd.toml,hyprland-greeter.conf}
│   ├── pam/koon-lock
│   ├── config/shell.toml
│   └── icons/koon-logo.svg
├── scripts/install.sh
└── .github/{FUNDING.yml,release-notes.md,workflows/{ci.yml,release.yml}}
```

## Bilinen sınırlamalar ve yol haritası

- Kabuğun pencereleri yazılımla çizilir. Her karede ölçekleme, döndürme veya yuvarlak kırpma isteyen şeyler yoktur ya da durağandır: açılış yakınlaştırmaları kaymaya dönüşür, Waffle'daki tarama çizgisi kıpırdamaz, dönen saat saniyede bir adım atar.
- Pencere önizlemeleri anlık görüntüdür: dock'ta ve görev çubuğunda saniyede bir, genel bakışta ve görev görünümünde açılırken bir kez ve yalnızca odaktaki ekranda yenilenir.
- Video duvar kâğıdı yok; yüzen resim animasyon oynatmaz.
- Şarkı tanıma `songrec`, alıntıya çizim `satty`, `koon-capture` yoksa renk seçici `hyprpicker` ister; Fedora depolarında bunların hepsi yok.
- Resim panoları yalnızca güvenli olarak derecelendirilenleri gösterir.
- Gece ışığı saate uyar; gücünü göstermez, çünkü `wlsunset` bunu bildirmez.
- Giriş ekranı klavye düzenini gösterir ama henüz değiştiremez. Düzeni `XKB_DEFAULT_LAYOUT` veya `localectl` ile ayarlayın.
- Bluetooth eşleştirmede henüz PIN penceresi yok: yalnızca kod istemeyen aygıtlar eşleşir.
- `org.freedesktop.Notifications` adını başka bir bildirim sunucusu tutarken (ör. KDE içinde iç içe test ederken plasmashell) açılır bildirimleri o sunucu göstermeye devam eder; koon-notify o sunucu çekilince devralır. Geçmiş, oturumlar arasında saklanmaz.
- Şifre ve arama alanlarında giriş yöntemi (IBus, Fcitx) desteği yok. Compose dizileri ve ölü tuşlar çalışır.

## Lisans

Copyright (C) 2026 Egehan Şımarık ([@egehansimarikk](https://github.com/egehansimarikk))

Kōon Shell özgür bir yazılımdır: **GNU General Public License v3.0** ya da (tercihinize bağlı olarak) daha sonraki bir sürümünün koşulları altında dağıtabilir ve/veya değiştirebilirsiniz (`GPL-3.0-or-later`). Tam metin için [LICENSE](LICENSE) dosyasına bakın.

`koon-greeter`, `greetd_ipc` (GPL-3.0-only) kütüphanesine bağlandığı için dağıtılan `koon-greeter` programları GPL-3.0 kapsamındadır.
