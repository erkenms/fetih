# Mühür Kulesi

Eski krallar öldürülemezdi, çünkü yeniden kalkarlardı. Bu yüzden her biri bir kata mühürlendi ve üstüne sonraki kat yapıldı. Şimdi mühürler aşağıdan yukarıya çözülüyor.

## Kısaca

| | |
|---|---|
| Açılışı | 40. seviyede. KuleBekçisi, İkiz Şehir'de, kuzeydoğu adasındaki sarayın kapısında durur |
| Katlar | 1.000; her zaman kazanmadığın bir sonraki |
| Her gün | 3 yeni kat; en çok 9 bekler. Yani tamamı herkes için 11 ay sürer |
| Kaybedilen kat | Hiçbir şey kaybettirmez: hemen yeniden dene |
| Tek başına | Her karakter kendi odalarında |
| Uzunluk | Kat başına 1-3 dakika |
| Düşmek | 6 saniye sonra girişte kalkılır; kat baştan başlar. Ayrılan için de öyledir |
| Yukarı kapı | Son dövüşün arkasında; bir düşman yaşadıkça ve günün katları bittiğinde mühürlü |

## Bir kat ne eder

> **F katının canavarları 40 + F / 10 seviyededir.** Karakterin kendi seviyesi önemli değildir.

| Kat | 1 | 100 | 200 | 300 | 500 | 700 | 1.000 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Canavarlarının seviyesi | 40 | 50 | 60 | 70 | 90 | 110 | 140 |

| Kazanılan kat | Getirisi |
|---|---|
| Her biri | Bir seviyenin 0,03'ü |
| Her 10. | Bir seviyenin 0,1'i ve kalıcı +3 can |
| Her 50. | Ayrıca kalıcı +1 saldırı ve büyü saldırısı |
| Binin tamamı | +300 can, +20 saldırı |

Kulede öldürmek kendi başına bir şey kazandırmaz.

## Bir kat nasıl yapılır

Bir kural (`crates/data/src/tower.rs`) onu bir oda, bir bölük ve bir düğümden, her karakter için aynı şekilde yapar. Yalnızca on mühürlü kral elle yapıldı.

| Bölüm | |
|---|---|
| Oda | 99'dan biri; bir ile üç salon, iki üç yan yol. Her beş katta başka bir görünüm: koyu kaya, buz, lav. Yüz kattan sonra yeniden gelirler |
| Bölük | On yedi türden biri ya da ikisi, asla önceki katınkiler değil |
| Her 10. kat | Otuz güçlü düşmandan biri, son salonda tek başına |
| Düğüm | Başta tek; 61. kattan itibaren ikisi, 701'den itibaren üçü birleşebilir. Asla önceki katınki değil |

`pack tower` odaları eski labirentlerin ve mezarların parçalarından bir kez yaptı, salonlarını ve kapılarını `data/tower_rooms.toml` dosyasına yazdı.

## Düğümler

Her biri yerde, yürüyerek çıkılabilecek bir işarettir; hiçbir sınıfın bunun için yeteneğe ihtiyacı yoktur.

| Düğüm | Kattan itibaren | Ne olur |
|---|---:|---|
| Korlar | 11 | Bir düşmanın düştüğü yerde bir saniye sonra 3 adım, 3 kez yanar |
| İkizler | 16 | Yalnızca birlikte düşen ikisi: ilki 8 saniye sonra yeniden kalkar |
| Zıplamak yok | 21 | Yürü ya da atılmanı kullan |
| Tılsım | 31 | Taşıyıcının 6 adım yakınındakilere hiçbir şey işlemez. Taşıyıcıyı devir ya da onları dışarı çek |
| Kenar | 41 | Ateş 22 adımdan 10, 8, sonra 6 adımlık güvenli bir göze doğru kapanır |
| Işık | 46 | Hareket eden 6 adımlık bir daire dışında her yer yanar |
| Zincir | 51 | İki elit arasında yanan bir hat. Aralarına girme |
| El | 56 | Salonun dörtte biri yanar, sonra sıradaki. Arkasından yürü |

## Mühürlü krallar

| Kat | Kral | Yer | Dövüşü |
|---:|---|---|---|
| 100 | OyukKral | Bir maden | O ayakta oldukça ölüleri kalkar |
| 200 | Ağabey, KüçükKardeş | Büyük ağacın altı | Aralarında bir zincir; yalnızca birlikte düşerler |
| 300 | BoğulanKral | Su terasları | Sel önce mağaranın bir yarısını, sonra diğerini alır |
| 400 | AkKral | Bir buzul | Zıplamak yok; buz önce yakınında, sonra uzağında kırılır |
| 500 | GökGürültüsüKralı | Bir mağara | Durduğun yere yıldırım; %60'ın altında fırtına mağarayı döner |
| 600 | ZincirliKral | Bir hapishane | Tılsımlı dört zindancı. Onu onlardan kurtar ya da dışarı çek |
| 700 | BinYüzlüKral | Bir bahçe | Ondan dört tane; yeri yalnızca gerçeği işaretler |
| 800 | FırtınaKralı | Deniz kenarı | Kıyıyı dolanan bir rüzgâr bulduğunu savurur |
| 900 | FenerKralı | Lavın üstü | Fenerinin aydınlattığı yer dışında her yer yanar; yarının altında ateş kapanır |
| 1.000 | İlkKral | Sarayı | Deprem ve dalga, sonra sel, ışık, el |

## Diğerleri ne görür

Bir karakterin katı durum penceresinde, ekipmanını gösteren pencerede ve sitenin sıralamalarında yazar. Aynı kattaki iki kişiden oraya ilk varan üstte durur. Hiçbir kat ya da galibiyet duyurulmaz.

## Hedef

"214. kattayım." Herkes anlar ve yarın 217 olabilir. Kimse kat satın alamaz ya da taşınamaz. Bir karakteri durduran kat nedenini söyler: daha iyisini yapabilirim ya da önce büyümeliyim.

## İçimize sinmeyenler

- Henüz hiçbir insan tırmanmadı: betikler on katı ve on kralı oynadı.
