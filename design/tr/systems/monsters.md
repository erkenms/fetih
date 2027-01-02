# Canavarlar

Ne bıraktıkları `loot.md`, ne kazandırdıkları `hero.md`, dünyada nasıl durdukları `camps.md` sayfasında.

Bir kampla dövüşmek, bir oyuncuyla dövüşmek gibi olmalı: onu izlersin, hareket edersin, yeteneklerini ne zaman kullanacağını seçersin.

## Kim kimdir

| | Ne yapar | Canı, sıradanın katı | Tek başına |
|---|---|---:|---|
| Sıradan | Sıkıştırır ve çevreler | 1 | Kolay |
| Ulak | Geride durur. 3 saniyede bir altında 2 karelik, 900 ms görünen bir daire; her şimşek bir canavar daha gönderir | 1,45 | Önce ona ulaş |
| Yaver | Önderlik eder, 6-7 saniyede bir işaretli darbesi vardır. Düşen altı yaver krallarını getirir | 3,1 | Iskalamasını bekle, sonra vur |
| Elit | Sırayla iki işaretli darbe | 3,6 | |
| Kral, boss | Yaklaşık 4 saniyede bir işaretler; canı yarının altındayken çifter çifter | 8-20 | Yarım ile bir buçuk dakika arası |

## Ne kadar güçlüler

Tüm seviyeler için tek bir eğri (`crates/data/src/tower.rs` içinde `plain`); `data/monsters.toml` onu izler. **Karakterlerin kazandığını değiştirirsen bu da izlemelidir.** Sıradan bir canavar düz vuruşlarla 1. seviyede 3,5, 40. seviyeden itibaren 5,6 saniyede düşer.

| Tür | Seviye | Can | Saldırı | Yaverin canı | Yaverin saldırısı | Kralın canı | Kralın saldırısı |
|---|---:|---:|---:|---:|---:|---:|---:|
| Sülünler | 1 | 222 | 13-14 | | | 3.810 | 27-28 |
| Üveyikler | 7 | 258 | 13-15 | | | 3.390 | 19-22 |
| Kızılgerdanlar | 12 | 290 | 14-15 | | | 4.410 | 22-25 |
| Tayflar | 17 | 330 | 14-16 | | | 6.030 | 22-23 |
| Hortlaklar | 22 | 360 | 15-16 | 1.130 | 16-18 | 6.370 | 29-32 |
| Kanatlı yılanlar | 27 | 410 | 15-17 | 1.260 | 17-18 | 6.210 | 30-33 |
| Haydutlar | 32 | 450 | 16-17 | 1.410 | 23-24 | 6.880 | 30-32 |
| Sıçanlar | 37 | 500 | 16-18 | 1.560 | 20-22 | 6.520 | 33-36 |
| Ateş ruhları | 42 | 550 | 17-18 | 1.700 | 21-23 | 6.520 | 35-38 |
| Makaklar | 47 | 580 | 18-20 | 1.800 | 20-22 | 6.800 | 32-36 |
| Dev maymunlar | 52 | 610 | 20-22 | 1.900 | 22-24 | 7.300 | 35-39 |
| Gürleyen maymunlar | 57 | 650 | 21-23 | 2.010 | 23-26 | 7.480 | 38-42 |
| Yılan adamlar | 62 | 690 | 23-25 | 2.120 | 25-28 | 8.110 | 41-45 |
| Kum canavarları | 67 | 720 | 25-27 | 2.240 | 27-30 | 8.150 | 45-49 |
| Tepe canavarları | 72 | 760 | 27-30 | 2.360 | 30-33 | 8.620 | 49-54 |
| Kaya canavarları | 77 | 800 | 29-32 | 2.490 | 32-35 | 8.610 | 52-57 |
| Kılıç hayaletleri | 82 | 850 | 31-35 | 2.620 | 35-38 | 9.260 | 57-63 |
| Kuş adamlar | 87 | 890 | 34-38 | 2.760 | 37-41 | 9.370 | 61-68 |
| Doğan krallar | 92 | 940 | 37-41 | 2.900 | 40-44 | 10.240 | 66-73 |
| Soyguncular | 97 | 980 | 40-44 | 3.050 | 44-48 | 10.330 | 71-79 |
| Kabir yarasaları | 102 | 1.030 | 43-47 | 3.200 | 47-52 | 26.500 | 72-79 |

Kral türün kendi kralıdır, en çok üç seviye yüksek olur. Bunların yanında dünyada duran bosslar da vardır.

## Can barları

| | Barı |
|---|---|
| Sıradan, ulak | Koyu kenarlı, küçük bir bar |
| Yaver, elit: canı sıradanın iki katı ve üstü | Daha uzun, ince pirinç kenarlı |
| Kral, canı 10.000'in altındaki boss | Sade pirinç kenarlı, adı barın içinde, canı hemen üstünde, iki küçük pençenin arasındaki gölgede |
| 10.000 candan itibaren | Aynısı, daha uzun ve kenarı daha kalın |
| 20.000 candan itibaren | Uçlarını canavar başları ısırır. Bundan süslüsü yok |

Yalnızca kralların ve bossların barında can küresinin akan sıvısı vardır, ötekiler sade ve durgundur. Her canavarın adı ve barı hep görünür. Başkalarınınkiyle üst üste gelse de hep başının hemen üstünde durur. Senin için önemli olan öndedir: farenin altındaki, sonra kendininki, en son vurduğun, son 5 saniyede sana vuranlar, takımın, öteki oyuncular, bosslar, yaverler ve elitler. Yakınlaştırınca da uzaklaştırınca da boyları aynı kalır. Hasar sayıları hepsinin önünden geçer.

## Nasıl davranırlar

| | |
|---|---|
| Vuruş | 1,5 saniyede bir. Darbe 0,28 saniye sonra iner: yalnızca sıyrılma işe yarar |
| Adım | 0,5 saniyede bir kare. Adımdan sonra vurmadan önce 0,2 saniye bekler |
| Yakında kimse yokken | 2,5-7 saniyede bir adım, yuvasından en çok 5 kare |
| Önünü görür (iki yana 90°) | Görüşünün tamamı: çoğunda 15-22 kare |
| Yanlarını görür (90-120°) | Görüşünün %80'i |
| Arkasını görür | Görüşünün %55'i |
| Seni arkasında fark ederse | 0,2-0,45 saniye sonra döner, sonra seni izler |
| Son 10 saniyede onunla dövüştüysen | Hemen saldırır ve seni her yönde görür |
| Kime saldırır | Gördüğü en yakın karaktere. Görünmez olan güvendedir |
| Vazgeçme | Yuvasından ya da kampının kenarından 20 kare uzakta. Kampı yoksa, sen 36 kare uzaklaşınca da |
| Ulağın çağrısı | Her şimşekte, 12 kare içindeki en yakın boş canavar |
| Kralın gelişi | Altıncı yaver öldükten 2,5 saniye sonra. 5 dakika dövüşmezse gider |

Her canavarın bir huyu vardır. Görüşü, menzili ve huyu, tüm canavarlar listesindeki kartındadır.

| Huy | Önce seni izler | Sonra şu uzaklıkta saldırır | Dövüşü ya da zıplamayı duyar |
|---|---:|---:|---|
| Saldırgan | 0,3-0,6 sn | Gördüğünün %100'ü | Görüşünün 4 kare ötesinden |
| Ölçülü | 0,5-0,9 sn | %85'i | Görüşünün 2 kare ötesinden |
| Temkinli | 0,8-1,4 sn | %50'si | Yalnızca görüşü içinde |
| Uysal | Dövüşü hiç başlatmaz | Yalnızca ona vurana | |

Bu paydan daha uzaktaysan seni yalnızca izler.

## İşaretli darbeler

Önce yerde gösterilir, sonra orada durana vurur.

| | |
|---|---|
| Darbeye kadar | Kıpırdamaz. Öldür, sersemlet ya da savur: darbe iptal olur |
| Darbeden sonra | 0,6 saniye dinlenir |
| Canı yarının altında | Darbeler çifter çifter gelir |
| Bir karakterin üstündeki işaret | En çok 2 |
| Boss bir daireyi | En çok 10 kare uzağa koyar |

| | İçinde duranın kaybı |
|---|---|
| Yaverin ya da elitin | Cana puan vermemişte canın beşte biri, çok vermişte onda biri |
| Kralın ya da bossun | Onda biri ile dörtte biri; cana puan vermemiş bir okçunun yarısına kadar |

**Her türe bir numara.** Elitin ilki yaverinkidir.

| Tür | Yaver | Elitin ikincisi | Kral ya da boss |
|---|---|---|---|
| Kuşlar | | | 12 adımlık, savuran bir hat; bir daire |
| Hayaletler | Yavaşlatan soğuk bir halka | Bir yelpaze | Halka; bir daire |
| Kanatlı yılanlar, yılan adamlar | 9-10 adımlık, zehirleyen bir hat | 3 kez yakan bir birikinti | 3 saniye kalan zehir; bir hat |
| Haydutlar, soyguncular | 12 adımlık hatta bir ağ, 2 saniye tutar | Savuran bir yelpaze | Aynı ikisi |
| Sıçanlar | 8 adımlık yanan bir hat | 2 adımlık yanan bir daire | Aynı ikisi |
| Ateş ruhları | 5 adımlık yanan bir yelpaze | 2'den 6 adıma yanan bir halka | Aynı ikisi |
| Periler | | | Yanan bir halka; yanan küçük bir daire |
| Makaklar, maymunlar | Savuran geniş bir yelpaze | Bir daire | Durduğun yere bir sıçrayış; yelpaze |
| Kum canavarları | Seni içine çeken bir halka | Hemen ardından geniş bir yelpaze | Aynı ikisi |
| Tepe canavarları | Bir halka: yakında ya da uzakta dur | Bir daire | Aynı ikisi |
| Kaya canavarları | İki kez kırılan bir halka | Bir daire | Aynı ikisi |
| Kılıç hayaletleri | Uzun bir hat | Kısa bir yelpaze | Aynı ikisi |
| Kuş adamlar, doğanlar | Seni uzağa iten bir rüzgâr | Bir hat | Aynı ikisi |
| Yarasalar | 3 kez vuran bir daire | Yavaşlatan bir halka | Aynı ikisi |

Yerdeki ateş birer saniye arayla üç dört kez vurur.

## İyi bir işaretli darbenin kuralları

- Çizilen neyse vuran odur.
- Zaman tanır: yaklaşık 900 ms, asla 600'den az değil.
- Konduğu yerde kalır.
- Canın yaklaşık dörtte birini alır. Bir değil üç hata derstir.
- Herkes, yeteneksiz, yürüyerek çıkabilir. Uç bir sığınak değildir.
- Beden de gösterir: kalkan kollar, geri atılan bir adım.

## Adil tut

- Bir karakterin üstünde en çok iki işaret.
- Ekranın dışından hiçbir şey vurmaz.
- Her sınıf kendi seviyesinde kazanabilir. Zorluk daha çok candan değil, birleşen numaralardan gelir.

## Bir işaret nasıl görünür

Kenarı kor gibi, kararmış zemin. Kaynağından bir dalga yayılır ve darbe indiği anda kenara ulaşır; sonra zemin alev alır ya da yıldırım düşer. Kenar, üstünde duranların önünden hafifçe görünür. Yerdeki bir işarettir; kumda, çimende ve taşta nettir, asla parlayan bir oyun tahtası değildir.

## Sınav

- Kampın seviyesinde olup yalnızca saldırı tuşunu basılı tutan bir karakter, 17. seviyeden itibaren **ölür**.
- Kaçınan ve yeteneklerini kullanan aynı karakter, iksirsiz, canının üçte biri ya da fazlasıyla kazanır.

## İçimize sinmeyenler

- İşaretler 2026-12-30 düzenlemesinden önce ayarlandı. O zamandan beri yalnızca düz avlar, betiklerle oynandı.
- Yeri yakan dördü (iki peri, FareKral, TayfKral) en zorlarıydı: betikler 64'te 41 kazandı.
