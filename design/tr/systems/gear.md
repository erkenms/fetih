# Ekipman

Nereden gelir: `shops.md` ve `loot.md`. Her sınıf ne giyer: `../classes/README.md`.

## Bir parça ne kadar güçlü

> **1. seviyedeki sayısı x (1 + (seviyesi - 1) / 100) x kalitesi x artısı**

| Parçanın seviyesi | 1 | 20 | 40 | 60 | 80 | 100 | 120 | 140 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Kat | 1 | 1,19 | 1,39 | 1,59 | 1,79 | 1,99 | 2,19 | 2,39 |

| Kalite | Normal | Rafine | Yekta | Elit | Süper |
|---|---:|---:|---:|---:|---:|
| Güç | %100 | %105 | %110 | %115 | %120 |

| Artı | +1 | +2 | +3 | +4 | +5 | +6 | +7 | +8 | +9 | +10 | +11 | +12 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Güç | %103 | %106 | %109 | %112 | %115 | %118 | %121 | %124 | %127 | %130 | %133 | %136 |

- **Güç**, parçanın her sayısını çarpar: saldırı, savunma, büyü savunması, sıyrılma. Ondalıklar sayılır, hiçbir artı boşa gitmez.
- **HP**, orijinaldeki gibi yalnızca dört şeyin artısından gelir: kolye, taoist çantası, tırpan ve fırlatma bıçağı. Her artı 8 HP verir, yani +12'de 96.

Örnek: 100. seviye, +12 süper bir pala 27 x 1,99 x 1,20 x 1,36 = 88 saldırı verir.

## 1. seviyedeki sayılar

| Silah | Saldırı | Oynama | Erim | Ayrıca |
|---|---:|---:|---:|---|
| Pala | 27 | %20 | 2 | |
| Kılıç | 27 | %20 | 2 | |
| Flöre | 27 | %20 | 3 | |
| Katana | 27 | %25 | 2 | |
| Kanca | 24 | %25 | 2 | Kanama |
| Kamçı | 28 | %20 | 2 | Yavaşlatma |
| Gürz | 24 | %50 | 2 | Süpürme |
| Balta | 24 | %50 | 2 | Zırh kırma |
| Tokmak | 28 | %50 | 2 | Yavaşlatma |
| Kral asası | 27 | %50 | 2 | Derin yara |
| Hançer | 24 | %10 | 2 | Arkadan vurma |
| Ninja katanası | 21 | %50 | 2 | |
| Tespih | 26 | %20 | 1 | |
| Meç | 14 | %15 | 2 | 32 büyü saldırısı |
| Kazıklı kılıç (çift elli) | 40 | %25 | 3 | |
| Teber (çift elli) | 36 | %25 | 3 | Kanama |
| Mızrak (çift elli) | 36 | %25 | 3 | Delme |
| Uzun balta (çift elli) | 36 | %60 | 3 | Zırh kırma |
| Uzun tokmak (çift elli) | 36 | %60 | 3 | Süpürme |
| Asa (çift elli) | 38 | %25 | 3 | 26 büyü saldırısı, büyü kırma |
| Tırpan (çift elli) | 38 | %40 | 4 | 15 can |
| Yay | 28 | %10 | uzak | |
| Tabanca | 22 | %25 | uzak | 15 can |
| Fırlatma bıçağı | 22 | %10 | uzak | 15 can |

| Diğer parçalar | Savunma | Büyü savunması | Ayrıca |
|---|---:|---:|---|
| Kalkan | 6 | 3 | 20 can |
| Kolye | 3 | 1 | |
| Küpe | 2 | 2 | 8 büyü saldırısı |
| Yüzük, ağır yüzük | | | 3 ya da 4 saldırı |
| Bilezik, taoist çantası | | | 4 büyü saldırısı |
| Bot | | | %4 sıyrılma |

## Bir silah kendiliğinden ne yapar

**İçinde şans yok.** Her darbe bunu yapar, o silahla kullanılan yetenekler de; ağaçta puan istemez. Buna karşılık sade silahların saldırısı en yüksektir.

| Etki | Silahlar | Bir darbe ne yapar |
|---|---|---|
| Yok | Kılıç, pala, kazıklı kılıç, katana, yay, tespih, flöre, meç | En yüksek saldırı |
| Zırh kırma | Balta, uzun balta | 5 saniyeliğine %4 daha az savunma, en çok beş kez: %20 |
| Büyü kırma | Asa | Aynısı, büyü savunmasıyla |
| Kanama | Kanca, teber | 3 saniyede darbenin %30'u kadar daha; öncekinden kalan eklenir |
| Süpürme | Gürz, uzun tokmak | Her dördüncü düz vuruş 2 adım içindeki herkese vurur |
| Delme | Mızrak | Düz vuruş 3 adım arkaya kadar olanlara da yarı hasarla vurur |
| Arkadan vurma | Hançer | Arkadan her zaman kritik; yalnızca bağışıklık ihtimali engeller |
| Yavaşlatma | Kamçı, tokmak | Düşman 1,5 saniye daha yavaş yürür |
| Derin yara | Kral asası | Düşman 5 saniye %30 daha az iyileşir |

- Eldeki her hançer, karakterin %10 daha hızlı savurmasını sağlar; iki tane %20.
- İki silah iki etkiyi de getirir ama aynı türden ikisi etkiyi bir kez getirir.
- **Birinin sırtı neresidir**: en son gittiği ya da vurduğu yönün tersi.
- Dört silah bunun yerine, pasif ağaçtan alınan bir sınıf yeteneği taşır: tespihin ÜçlüSaldırı'sı, flörenin Fırtına'sı, fırlatma bıçağının KinetikKıvılcım'ı, ninjanın DerinYara'sı.

**Zehirli oklar** vurduğunu zehirler: 2 saniyede bir, kalan HP'nin %2'si.

| Ok | Seviye | Kaç kez | Fiyat |
|---|---:|---:|---:|
| Zehirli | 81 | 3 | 1.000 |
| Zalim | 94 | 4 | 1.500 |
| İzci | 102 | 5 | 2.000 |
| Ölümcül | 114 | 6 | 2.500 |

## Demirci ocağı

Market'teki RüzgarUsta her seviyeden karaktere, istendiği kadar çalışır. **Asla başarısız olmaz.**

| Getir | Neyi yükseltir | Kaç tane |
|---|---|---|
| Meteor | Üstündekinin seviyesini; giyebileceğin ya da meteorların yettiği en yükseğe kadar | Aşağıda |
| EjderTopu | Üstündekinin kalitesini | Rafine 1, yekta 1, elit 2, süper 3 |
| İkinci bir parça ya da taş | Artıyı | Aşağıda |

121\. seviyenin üstündeki ekipman yalnızca buradan çıkar. Kırbaç da EjderTopu alır.

A seviyesinden B seviyesine **meteor**: (B x (40 + B) - A x (40 + A)) / 400, yukarı yuvarlanır.

| Başlangıç | 1 | 15 | 40 | 70 | 100 | 120 | 130 | 1 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Hedef | 15 | 40 | 70 | 100 | 120 | 130 | 140 | 140 |
| Meteor | 2 | 6 | 12 | 16 | 13 | 8 | 8 | 63 |

**Artı.** Aynı tipten iki parça birleştirilir. Ana parça kalır; yan parça harcanır ve puanını verir. Artan puan sonraki artıya sayılır.

| Artı | +0 | +1 | +2 | +3 | +4 | +5 | +6 | +7 | +8 | +9 | +10 | +11 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Sonraki için gereken | 20 | 20 | 80 | 240 | 720 | 2.160 | 6.480 | 19.440 | 58.320 | 2.700 | 5.500 | 9.000 |
| Yan parça olarak verdiği | 0 | 10 | 40 | 120 | 360 | 1.080 | 3.240 | 9.720 | 29.160 | | | |
| Yani +1 parça olarak | | 1 | 4 | 12 | 36 | 108 | 324 | 972 | 2.916 | | | |

- +9'a kadar ana parça, sonraki artı için kendi artısında iki yan parça alır.
- +9'dan itibaren bir parça yalnızca ana parça olabilir. Son üç adım toplam 17.200 puan ister, +9'a çıkan adımın üçte birinden az; sayılar orijinalindir.
- Artısız bir parça yalnızca ana parça olabilir.

| Aynı tip demek | |
|---|---|
| Zırhlar, başlıklar | Aynı sınıfın |
| Silahlar | Aynı sayıda elle tutulan; yaylar yalnızca yaylarla |
| Yüzükler, kolyeler, botlar, sol el eşyaları | Aynı yere takılan herhangi biri |

**Kutsama** her darbeden bir yüzde düşer, Süper Kaplumbağa Cevheri karşılığında:

| Parçanın kutsaması | %1 | %3 | %5 | %7 |
|---|---:|---:|---:|---:|
| Bu adım için cevher | 5 | 1 | 3 | 5 |

**İki takım.** Karakter ikinci bir takım taşıyabilir ve dövüşte ona geçebilir.

## Ne bağlıdır

(B) ile işaretli bağlı eşyalar satılamaz, takas edilemez, tezgâha konamaz ve düşen birinden kimse onları alamaz. Geri kalan her şey serbesttir, **yükseltilmiş ekipman da**.

| Bağlı | Neden |
|---|---|
| Yeni bir karakterin başladıkları | Yoksa yeni karakterler yalnızca bunları satmak için açılırdı |
| İtibarla alınan görünümler | İtibar satın alınamaz |
| Eyerler ve karşılığında verilen binekler | Günün avı kişinin kendisinindir |
| Eğitimcinin verdiği kırbaç | Bir işin ödülü |

Bağlı bir parçayla birleştirilen parça da bağlı olur. Yükseltmek kendi başına hiçbir şeyi bağlamaz.

## Hedef

- Neredeyse her gün bir adım atılan, içinde şans olmayan uzun bir yol: başarısız olabilen bir adım, kaybedilebilen bir gündür.
- *Fikir, karar değil:* süperin ötesine işlerle geçmek (onunla devrilen bir kral, onunla çıkılan yüzüncü kat), böylece parçanın bir geçmişi olur.
