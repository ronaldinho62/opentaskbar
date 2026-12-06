# DURUM

Güncelleme: 2026-12-06

## Bitti (local master, fork'a gönderildi: 07e04850)
- Takvim hatırlatıcıları + toast (2da1311e)
- Yapışkan Notlar widget'ı (36351708); başlık + tiklenebilir, sürüklenebilir maddeler (4f5f7ec3)
- Hızlı Ayarlar: tek ikon ızgarası, tema geri alma (0d739da2); çıkış cihazı seçici, otomatik gizleme modu satırı (9d50685a)
- Sığmayan döşeme etiketleri üzerine gelince kayıyor (e2eea916)
- Hatırlatıcı gelince dock'u kaplayan, nabız atan bulanık uyarı bandı (07e04850); ekranda denendi, çalışıyor

## Yarım / açık
- Saat saniyesinin ara sıra atlaması: ölçümde (7 dk) UI gecikmesi ya da sistem saati sıçraması görülmedi; neden bulunamadı, düzeltme yapılmadı
- 10:16'da Explorer yeniden başlamadan bir TaskbarCreated geldi; yeniden kayıtta SETPOS başarısız olunca dock yerel taskbar'ı geri bıraktı ve tekrar denemedi (yerel taskbar alttan açılıyordu). Yeniden başlatma düzeltti; kalıcı çözüm yapılmadı
- Çok monitörde her dock'un ayrı hatırlatıcı kopyası var (yinelenen bildirim / veri ezme riski); tek monitörde sorun yok

## Sıradaki adım
- TaskbarCreated + SETPOS hatasında geri bırakmak yerine yeniden deneme (session.rs reconcile)
- Saniye atlaması tekrar görülürse saatini not alıp log'a bakmak
- Bilinen alakasız test hatası: xtask target_dir symlink testi
