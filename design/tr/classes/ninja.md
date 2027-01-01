# Ninja

Birden ortaya çıkar, bir yara açar ve yok olur.

## Temel değerler

1\. seviyede; 1 + (seviye - 1) / 100 ile çarp. Tüm sınıflar yan yana, 15, 40 ve 140. seviyelerde: [README.md](README.md).

| | |
|---|---|
| Silahlar | İki katana ya da 4 kareye ulaşan bir tırpan |
| Saldırı | Her biri 21 (katana), 38 (tırpan) |
| Zırh: savunma / büyü savunması | 10 / 5 |
| Başlık: savunma / büyü savunması | 5 / 1 |
| Can, mana, kendi saldırısı | 600, 40, 40-44; ayrıntısı `../systems/hero.md` |

## Onu özel kılan

- İçinden geçen daha derin keser: bir düşmanın içinden geçen ninja, sonraki Q'suyla onda bir yara açar. Bunu yapabildiği sürece Q tuşu parlar.
- Yara, kalan canın bir payını alır; yani en çok canı olana en ağırdır ve en iyi ilk darbede işe yarar.
- Gölgesi geldiği yerde durur ve cevap gelmeden oraya dönebilir.

## Yetenekler

| Tuş | Yetenek | Ne yapar | Bekleme |
|---|---|---|---|
| Q | İkiliKılıç | İki katanayla: bir düşmana iki kez %75-115 hasar verir. ÖlümcülVuruş sürerken SüperİkiliKılıç olur: 3 adım içinde iki kez %80-120 ya da 5 adıma kadar bir kez %100-140, 3-2,4 saniyede bir. | 3,5-2,5 sn |
| Q | KanlıTırpan | Tırpanla: onu çevresinde savurur. Ağzının dokunduğu her düşmana, en çok 5 adım uzakta, %130-190 hasar verir. | 4-3 sn |
| W | ZehirliSis | Bir noktanın 4 adım çevresindeki tüm düşmanları zehirler: 6-10 kez, her saniye HP'lerinin %2-6'sını kaybederler. | 15-11 sn |
| W | ZehirYıldızı | En çok 10 adım uzaktaki bir düşman oyuncuyu vurur ve 4-8 saniye iksir kullanmasını engeller. | 16-12 sn |
| E | GölgeAdımı | Fareye doğru en çok 8 adım atılır, yolundaki herkese %80-120 hasar verir ve gölgeni geride bırakır. 1 saniye sonrasından 8 saniye dolana kadar yeniden kullanırsan, ne kadar uzak olursa olsun ve ne yapıyor olursan ol hemen gölgene dönersin; sersemlemiş ya da silahsız kalmış değilsen. YıldızGirdabı seninle birlikte dönmeyi sürdürür ve geçtiğin portaldan da geri dönebilirsin. Henüz isabet etmemiş vuruş ya da Q boşa gider. | 25 sn |
| R | ÖlümcülVuruş | 30 saniyeliğine silahların efsanevi olur ve darbelerin seni en çok 18 adım uzaktaki düşmanların yanına ışınlayıp %200-300 hasar verir; her düşman için 5 saniyede bir. | 120-90 sn |
| D | OkçuKabusu | En çok 15 adım uzaktaki bir düşmanı vurup kalan HP'sinin %10-18'ini alır ve uçuşunu bitirir. Canavarlara karşı hasar, normal bir darbenin %200-300'üyle sınırlıdır. | 18-14 sn |
| D | CanKancası | Tırpanla: onu en çok 7-11 adım fırlatır. Dokunduğu ilk düşmanı %100-160 hasarla kancalar ve arkana savurur. | 14-10 sn |
| F | YıldızGirdabı | Döner ve çevrene 4-8 kez ninja yıldızı fırlatırsın. Dokundukları her düşmana %30-50 hasar verirler. Her dönüşte bıçakların yanındakilere %10 hasar verir. Bu sırada darbeler sana neredeyse işlemez. | 40-30 sn |

**Kendiliğinden**

- **ÖlümcülDönüş**: ÖlümcülVuruş sürerken her üçüncü düz vuruş, vurduğun yöne en çok 10 adım ileri bir bıçak çarkı gönderir. Seni bir düşmanın yanına ışınlayan darbeler sayılmaz. Uçar, orada yarım saniye döner ve dokunduğu her düşmana bir kez %200-300 hasar verir.
- **DerinYara**: Bir düşmanın içinden GölgeAdımı ile geçtikten sonra 2 saniye içinde ona vurduğun ilk İkiliKılıç ya da KanlıTırpan, HP'sinin %16-28'ini de alır. Canavardan en az normal bir darbe kadar, kraldan ya da kulede en çok üç darbe kadar alır.

## Hedef

**Kimi vuracaksın ve nasıl çıkacaksın?** İçeri, tek bir yara ve cevap gelmeden dışarı.

| | Q | W | E | R | D | F |
|---|---|---|---|---|---|---|
| Katana | İkiliKılıç | ZehirliSis / ZehirYıldızı | GölgeAdımı | ÖlümcülVuruş | OkçuKabusu | YıldızGirdabı |
| Tırpan | KanlıTırpan | ZehirliSis / ZehirYıldızı | GölgeAdımı | ÖlümcülVuruş | OkçuKabusu / CanKancası | YıldızGirdabı |

- **Kalbi GölgeAdımı'dır.** Asıl yetenek dönüş yoludur: vur, kırmızıyı bekle ve olduğun yerde ol.
- **İçinden geçen daha derin keser.** Yara, her darbedeki %30'luk bir şansla değil, adımla kazanılır: eskiden öyleydi ve 35. seviye bir kralı yalnızca şansla 25 saniyede devirmişti.
- **Tırpan kalabalık içindir**: CanKancası birini sise çeker, KanlıTırpan aralarında döner.
- Ona verilecek cevap: gölgenin nerede durduğunu unutma ve orada bekle.

## Zayıf yanları

Zayıf bir canavarı İkiliKılıç'ın iki kesiği çoğu zaman yara açılmadan öldürür. Çevresini saran bir sürüye karşı elinde az şey vardır: kralıyla birlikte bir kampa tek başına girerse, kendi seviyesindeki bir truvan gibi o da düşer.

---

%150-210 gibi bir aralık, yeteneğin ilk seviyesinden sonuncusuna kadardır. Adımlar karedir.
