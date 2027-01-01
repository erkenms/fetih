# Dövüş

Bir karakterin yaptıkları. Canavarlar için `monsters.md`; her sınıfın yetenekleri için `../classes/README.md`.

## Tuşlar

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| Ana darbe | Yardımcı | Atılma ya da çekme | Ulti | Bir tane daha | Bir tane daha |

T boştur. Her yeteneğin bekleme süresi vardır; dayanıklılık yoktur.

## Adım adım bir darbe

| | Adım | Silahlar, çoğu yetenek | Büyüler |
|---:|---|---|---|
| 1 | Güç | En düşük ile en yüksek saldırı arası, yeteneğin yüzdesiyle çarpılır | Büyü saldırısı, yeteneğin yüzdesiyle çarpılır |
| 2 | Kritik | 1,5 kat | 2 kat |
| 3 | Şans Zamanı | %5 ihtimalle ikiye katlanır | |
| 4 | Savunma | x 100 / (100 + savunma) | x 100 / (100 + büyü savunması) |
| 5 | Blok | Yarısı | |
| 6 | Kutsama | Yüzdesi kadar eksik | Yüzdesi kadar eksik |

Kritik darbeyi, orijinaldeki gibi, yakındaki herkes vurulanın üstünde görür: bir parlama, kırmızı "Critical Strike" yazısı ve büyük beyaz bir sayı. Kendine ait bir sesi yoktur.

| Sayı | Renk |
| --- | --- |
| Başkasına inen darbe | Beyaz, kim vurursa vursun |
| Sana inen darbe | Kırmızı |
| Zehir, kimde olursa olsun | Yeşil; ZehirliSis'in damarları rakamların içinde ağır ağır süzülür; kenarı koyu, sendeyse koyu kırmızıdır. Ne kadar küçük ya da ne kadar yüksekte olursa olsun bedenin ortası hizasında, her ısırıkta biraz başka bir noktada durur; bir darbeden küçüktür, sıçramaz ve sonraki ısırıktan önce kaybolur |
| Verilen can | Açık yeşil |
| Kalkanın emdiği | Mavi |

Başkalarının canavarlara vurduğu darbeler, kritik değilse sayı göstermez: dolu bir kamp seninkileri gizlerdi.

| Savunma | 0 | 25 | 50 | 100 | 200 | 300 |
|---|---:|---:|---:|---:|---:|---:|
| Geçen | %100 | %80 | %67 | %50 | %33 | %25 |

*Örnek:* 50 savunmaya 200'lük bir darbe: 133. %10 kutsaması olan bir oyuncuya: 133 x 0,9 = 120.

## Sınırlar

| Kural | Sayı |
|---|---|
| Düz vuruş | Saniyede bir |
| Zıplama | En çok 16 kare, uzunluğuna göre 0,7-1,6 saniye. Yolda duvar ya da ev varsa aynı sürede daha yüksek |
| Sıyrılma | Canavarlara ve oyunculara karşı en çok %60. Yalnızca düz vuruşlar ıskalar: yetenekler, büyüler, işaretli darbeler ve muhafızlar hep isabet eder. Bot en çok %15 verir |
| İksir | 5 saniyede iyileştirir, 20 saniyede bir |
| Oyuncular arasında | Canavarlara karşı olanla aynı: hiçbir darbe, tutma, şifa ya da iksir eksik sayılmaz |
| Ölüm | 23 saniye sonra kalkılır, 5 saniye hasar alınmaz. Başka bir oyuncunun elinden olmadıkça hiçbir şey kaybettirmez (`pk.md`) |

## Bir düello ne kadar sürer

Dengi karşısında kıpırdamadan duran (dükkân ekipmanı, iyi dağıtılmış puanlar, ultisiz) şu sürede düşer:

| Kime karşı | Saniye |
|---|---:|
| Truvan, suikastçı, rahip, korsan | 6-10 |
| 8 adımdan okçu, ninja, ateş taoisti | 9-14 |
| Savaşçı | 12-15 |
| Su taoisti | 21-29 |

Betiklerle ölçüldü ve eskidir: 2026-12-30 düzenlemesinden önce, oyuncular arası darbeler hâlâ eksik sayılırken. Düellolar artık daha kısa.

## Hedef

- **Bir yetenek bir sayı değil, bir karardır.** Oyuncuya bir şey sorar (ne zaman, nerede, kime, neyin ardından) ve düşmanın bir cevabı vardır.
- **Yetenekler birbiriyle konuşur.** İyi oynamak, hazır olana basmaktan fazlasıdır.
- **Her sınıfa tek bir soru,** oynayarak bulunan. Açıklama gerekiyorsa tasarım yanlıştır.
- **Yalnızken de.** Bir sınıfın dostları için yaptığı, kampta tek başınayken de o tuşa değer.
- **Herkese E'de bir atılma,** en geç 40. seviyeden itibaren.
- **Aynı tuşta iki yetenek** dövüşten önce yapılan bir seçimdir. Hiçbir tasarım ikisine birden ihtiyaç duymamalı.
- **Cevap verecek zaman**, herkesin gördüğü sayılardan gelir: can, savunma, bekleme süreleri. Bir darbenin yapacağına gizli bir sınır yok.
- **Oynandığı kadar iyi görünür ve duyulur.** Bilinen yetenekler adını, görüntüsünü ve hissini korur.

## İçimize sinmeyenler

- Son değişikliklerden önce, 40, 70 ve 120. seviyelerde betiklerin kazandığı düelloların payı. Bir betik, mesafesini bir insan gibi korumaz.

| Suikastçı | Savaşçı | Korsan | Truvan | Rahip | Ninja | Okçu | Ateş | Su |
|---|---|---|---|---|---|---|---|---|
| %67-73 | %47-52 | %36-59 | %34-55 | %33-52 | %33-44 | 81, 50, %39 | 22, 55, %62 | 36, 42, %75 |
