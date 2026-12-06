# DURUM
Güncelleme: 2026-12-06

## Bitti (local master, fork'a gönderildi: 07e04850)
- Takvim hatırlatıcıları + toast (2da1311e)
- Yapışkan Notlar widget'ı (36351708); başlık + tiklenebilir, sürüklenebilir maddeler (4f5f7ec3); tik sağda, biten madde yeşil, madde silme butonu, uzun yazıda kutu sona kayıyor, alttaki ipucu kaldırıldı, uzun madde satırı büyüyüp tamamı görünüyor
- Hızlı Ayarlar: tek ikon ızgarası, tema geri alma (0d739da2); çıkış cihazı seçici, otomatik gizleme modu satırı (9d50685a)
- Hatırlatıcı gelince dock'u kaplayan, nabız atan bulanık uyarı bandı (07e04850); artık dock animasyonları kapalıyken de 60 sn belirgin yanıp sönüyor (yalnız Windows animasyonları kapalıysa durur)
- Taskbar sağlamlığı: yalnız Explorer'ın taskbar'ı kabul ediliyor (test casusu reddedilir), kayıt hatasında geri bırakmak yerine yeniden deneme, oturum temel durumu bellekte (çıkışta otomatik gizleme kalmıyor). Kullanıcı durumu 0'a onarıldı, çalışma alanı dock'un üstünde bitiyor
- Arka plan uygulamaları: casus Shell_TrayWnd, Explorer taskbar'ı öne aldığında WinEvent kancasıyla tekrar en üste çıkıyor (sonradan açılan tepsi uygulamaları artık listede)
- Saat penceresi açıkken dock saati donuyordu: pencerenin tiki artık dock saatini de güncelliyor, tik saniye sınırına hizalı
- Saat çipindeki gökyüzü noktası (güneş/ay motifi) saniyeye göre yanıp sönüyordu; genişlik artık rakamdan bağımsız ölçülüyor
- Saniye atlaması: zamanlayıcı hassas saatle, çip kaba GetLocalTime ile ölçülüyordu; artık ikisi aynı saat
- Claude widget'ı: CLAUDE_CONFIG_DIR (kayıt defterinden canlı) hesabını okuyor, yoksa ~/.claude
- Tepsi casusu açılıştan 3 sn sonra TaskbarCreated'ı tekrar yayınlıyor (hızlı yanıt veren OBS/Claude Hesap kaçıyordu)
- Hız testi sunucusu yalnız widget ayarında: varsayılan Otomatik (en düşük ping); pencere sadece sunucuyu yazıyor (0b7df6e1)
- Meiro medya kontrolleri: casus Shell_TrayWnd'de TaskbandHWND yoktu, ITaskbarList::HrInit E_NOTIMPL veriyordu; artık kopyalanıyor (db5ebe83)
- Cam okunurluğu kaydırıcısı (Tema > Cam, varsayılan %50): koyu camda x-k·x² eğrisiyle parlak arka planı kısar, koyu/orta tonları korur (37d2b56a; TableTransfer ve ağaç olmayan grafik Composition'da reddediliyor, hata log.txt'ye yazılır)
- Temalar alt boşluğa dokunmuyor, geri alma kullanıcının kendi görünümünü (extra.ShellPresetRestore) geri getiriyor (6e008958; upstream #356'ya birleştirildi, #357-#362 yeniden kuruldu)
- Ses kaydırıcısı bırakılınca Varsayılan Bip (59662393); upstream #369 birleşti
- GPU widget'ı ara ara %100: PDH art arda iki kez okunup büyüğü alınıyordu (~0 ms aralık); artık tek okuma, yalnız ilk sorgu 500 ms bekliyor
- Tam ekran uygulamada Win+Shift+S / Fn+P: dock alıntıda gizli kalıyor (c9123741), tam ekrandan çıkınca anında geliyor (59754624)

## Yarım / açık
- Çok monitörde her dock'un ayrı hatırlatıcı kopyası var (yinelenen bildirim / veri ezme riski); tek monitörde sorun yok

## Sıradaki adım
- 12 upstream PR'ın hepsi açıldı: #351 #352 #353 (bağımsız) + #354-#362 üst üste (sırayla birleşmeli). Maintainer yorumlarını takip et. Ayrıntı: C:/Users/gs__y/src/OpenTaskbar-worktrees/PR-PLAN.md
- PR dışında kalan: HWiNFO CPU sıcaklığı + ölçü sırası (istenirse ayrı PR)
- Ekranda dene: uyarı bandının yanıp sönmesi (gerçek hatırlatıcıyla), notlarda yeni satır düzeni
- Upstream #350/#351/#363/#365/#369 birleşti; #352 (casus artık live_tray/spy.rs) ve #356-#362 (locale anahtar sayıları, model.rs) çakışıyor, yeniden kurulmalı (onay bekleniyor)
