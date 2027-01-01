# Karakter: seviyeler, puanlar, rütbeler

Her sınıfın her seviyede neye sahip olduğu `../classes/README.md` sayfasında. Sayıların neden böyle olduğu `growth.md` sayfasında.

## Seviyeler

Kaptan günde bir kez, tek bir canavar türünün ruhları için bir küp verir. Tecrübenin neredeyse tamamı ondan gelir, birazı da darbelerden.

### İlk işler

Yeni bir karakter İkiz Şehir'in güney kapısında, Kaptanın önünde başlar. Her görevli onu sıradakine gönderir; hiçbiri atlanamaz ve sonuncusundan önce kaptanda günlük küp yoktur.

| Kim | Ne ister | Verdiği seviye | Karaktere ne gösterir |
|---|---|---:|---|
| <!-- icon menu_quest -->Kaptan | 30 sülün | 3,5 | Nerede avlanılacağını ve küpü |
| <!-- icon kind/blade -->Demirci | Bir selam | 0,5 | Silahların yerini |
| <!-- icon kind/potion -->Eczacı | 40 üveyik | 3 | İksirleri |
| <!-- icon save -->Depocu | 45 kızılgerdan | 2,5 | Depoyu |
| <!-- icon tab_status_on -->Sınıfın ustası | Bir selam | 0,5 | Rütbelerin kapısını |

Kimin beklediğini sohbet ve Görev penceresi söyler, pencere oraya götürür.

### Günün küpü

| | |
|---|---|
| Kim verir | Beş şehrin her birinin kapısındaki kaptan; geri vermek için herhangi biri olur |
| Ne sıklıkta | Hesap başına günde bir, İstanbul saatiyle gece yarısından itibaren. Kaçan gün gider; alınan küp sonra da doldurulabilir |
| Canavarı | Karakterin seviyesinin hemen altındaki iki türden biri, sırayla birer gün. Elitleri, yaverleri, ulakları ve kralları da sayılır |
| Kaç ruh alır | 1. seviyede 90, düzenli artarak 40. seviyeden itibaren 300 |
| Ne verir | Dörtte üçünü ruh ruh, kalanını ve (50 + seviye) x ruh x 2 / 5 gümüşü kaptandan |
| Ruh kimin küpüne girer | Canavara vuranların ve yakındaki yaşayan takım arkadaşlarının |

Tecrübe **karakterin** seviyesine göredir. Güçlü bir arkadaş küpü daha çabuk doldurur ama o gün ikincisi yoktur.

### Bir darbe

> Bir darbe **E x (canın aldığı bölümü) / (1 + (D / 5)^2)** verir. E = 90 + 10 x canavarın seviyesi, D = karakterin kaç seviye üstünde ya da altında olduğu.

40\. seviyede, karakterin kendi seviyesindeki bir canavar toplam 490 verir; beş seviye uzaktaki yarısını.

| D | 0 | 3 | 5 | 10 | 20 | 120 |
|---|---:|---:|---:|---:|---:|---:|
| E'nin payı | %100 | %74 | %50 | %20 | %6 | %0,2 |

- Vuran, tecrübesini anında alır. Son darbe diğerlerinden değerli değildir ve takım bunu paylaşmaz.
- En yüksek av yeri olan 103'ün üstündeki karakterler 103 sayılır.

| E şunlarda daha yüksek | Ulak | Yaver | Elit | Kral, boss |
|---|---:|---:|---:|---:|
| Kat | 1,3 | 3,2 | 3,7 | 11-24 |

### Bir seviye ne ister

> Öldürme olarak: **100 x 200^((L - 1) / 39)**, 40. seviyeden itibaren 20.000. L seviyesinin E'siyle çarpımı tecrübesidir.

> Günün küpü 40'ın altında **5 - 1,5 x (L - 1) / 39** seviye, sonra her seviyede sekizde bir daha az, 60'tan itibaren 1 seviye verir.

| Seviye | O seviyede E | Yalnız öldürerek | Sonraki için tecrübe | Günün küpünün verdiği seviye | Ruh | Gümüşü | Ağaç puanı |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100 | 100 | 10.000 | 5,00 | 90 | 1.836 | 12 |
| 5 | 140 | 172 | 24.080 | 4,85 | 111 | 2.442 | 17 |
| 10 | 190 | 339 | 64.410 | 4,65 | 138 | 3.312 | 23 |
| 15 | 240 | 669 | 160.560 | 4,46 | 165 | 4.290 | 32 |
| 20 | 290 | 1.321 | 383.090 | 4,27 | 192 | 5.376 | 38 |
| 30 | 390 | 5.140 | 2.004.600 | 3,88 | 246 | 7.872 | 51 |
| 40 | 490 | 20.000 | 9.800.000 | 3,50 | 300 | 10.800 | 66 |
| 50 | 590 | 20.000 | 11.800.000 | 2,25 | 300 | 12.000 | 79 |
| 70 | 790 | 20.000 | 15.800.000 | 1,00 | 300 | 14.400 | 107 |
| 100 | 1.090 | 20.000 | 21.800.000 | 1,00 | 300 | 18.000 | 147 |
| 120 | 1.290 | 20.000 | 22.400.000 | 1,00 | 300 | 20.400 | 175 |

Hepsi oynanırsa her günün sonundaki seviye; ilk gün işler ve bir küple:

| Gün | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 20 | 40 | 96 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Seviye | 16 | 20 | 24 | 28 | 32 | 36 | 40 | 63 | 83 | 140 |

Yalnız öldürerek, 40. seviyeden itibaren dakikada 30'la: üç saat bir seviyenin çeyreği, bir botun bütün günü yaklaşık iki seviyedir.

## Beden

Her sınıf için aynıdır. Ekipman, ağaç ve alt sınıflar üstüne gelir: önce düz sayılar, sonra yüzdeler.

| | 1. seviyede | Her seviye | 140. seviyede |
|---|---|---|---|
| Can | 600 | +5 | 1.295 |
| Mana | 40 | +5 | 735 |
| Saldırı | 40-44 | 4 seviyede +1 | 74-78 |

Taoistin manası daha çoktur: 40. seviyeye kadar bunun 3 katı, sonra 5-8 katı; her rütbede artar.

## Rütbeler

Karakteri sınıfının ustası terfi ettirir. Her rütbe 3 puan verir.

| Seviye | Ne ister |
|---|---|
| 15 | Hiçbir şey |
| 40 | Hiçbir şey |
| 70 | <!-- icon item/Emerald -->Bir zümrüt |
| 100 | <!-- icon item/Meteor -->Bir meteor |
| 110 | <!-- icon item/MoonBox -->Bir ay kutusu |

## Ağaç

| | |
|---|---|
| <!-- icon round_plus -->Puanlar | 1. seviyede 12; her seviyede bir, her dördüncüde iki; her rütbede 3. 140. seviyede 200 |
| Düğümler | 694. Sadesi az, altını fazla, kırmızısı bir bedel karşılığı çok verir: örneğin -%18 cana karşı +%15 saldırı |
| <!-- icon tab_tree_on -->Yetenekler | Her seviyesi bir puan. Bir sınıfın altı tuşu son seviyelerinde 30-37 puan tutar |
| Yerler | Her sınıf bir halka üstünde kendi yerinde başlar, yetenekleri kendi dalındadır. Orta herkese açıktır; dış halka sınıfların arkasından, birinden diğerine uzanır |
| Alma | Tıklama bir puanı planlar, sağ tık planlananı geri alır. **Onayla** kalıcı kılar; Geri Al ya da pencereyi kapatmak siler |
| Yeniden seçme | Yalnızca Market'teki BilgeDede'de, bir EjderTopu karşılığında. Tüm puanlar bir anda geri gelir |

- Bir bonus buçuklu olabilir. Toplamlarının tam kısmı sayılır.
- Puanlar 120'den 200'e çıkınca her bonus beşte üçüne indi; yani dolu bir ağaç eskisi kadar güçlüdür: bulduğunun en iyisini alan bir betiğe göre, hasar ve can birlikte, ağaçsız bir karakterin 3-6 katı.
- Ağacı seviyesinin verdiğinden fazla tutan bir karakter tüm puanlarını ücretsiz geri alır ve girişte bir satır bunu söyler.

## İlk dakika

| Neyi var | Nerede durur |
|---|---|
| Sınıfının silahı (ninjanın iki tane), bir yüzük, giysi, 10 iksir, okçuya 200 ok | İkiz Şehir'in güney kapısında, Kaptanın önünde |

Puan varken boş bir tuş "+" gösterir. Ona tıklamak, o tuşun yeteneklerini ağaçta altın rengiyle işaretler. İlk yetenek tuşuna kendiliğinden gider.

## Alt sınıflar

70'ten itibaren her seviye 1.000 öğrenim puanı verir, toplam 70.000. Onları herhangi bir alt sınıf ustası alır.

| Alt sınıf | Son seviyesi olan 9'da | Öğrenim puanı |
|---|---|---:|
| <!-- icon subclass_martial_artist -->Savaş Ustası | Bir darbenin 1,5 kat vurması için %15 ihtimal | 30.800 |
| <!-- icon subclass_warlock -->Büyücü | Bir büyünün 2 kat vurması için %15 ihtimal | 30.800 |
| <!-- icon subclass_chi_master -->Ki Ustası | Düşmanın bu ihtimallerinden %15 düşer | 60.800 |
| <!-- icon subclass_sage -->Bilge | Büyüler büyü savunmasının %15'ini aşar | 40.800 |
| <!-- icon subclass_apothecary -->Şifacı | %72 daha az zehir | 16.300 |
| <!-- icon subclass_performer -->Gösterici | +50 saldırı ve danslar | 40.800 |
| <!-- icon subclass_wrangler -->Terbiyeci | +240 can, daha hızlı bir binek | 40.800 |

## Hedef

- Her seviye bir armağandır: en azından ağaç için bir puan.
- Ağaçtaki bir seçim üstünde düşünülecek bir seçimdir ve asla çıkmaz sokak değildir.

## İçimize sinmeyenler

- 15 ile 40. seviye arasında puan getiren 5.700 öldürme vardır ama yeni başka bir şey yoktur.
- 70.000 öğrenim puanı bir iki alt sınıfı doldurur. Son seviyede henüz daha fazlasını veren bir şey yok.
- Dış halkada diğerleriyle aynı türden bonuslar vardır: daha çok, ama yeni değil.
- Bir alt sınıf bir sayıyı değiştirir, karakterin nasıl oynandığını asla.
