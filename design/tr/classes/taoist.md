# Taoist

Büyü. Taoist 40. seviyede yok etmek için ateşi ya da başkalarını yaşatmak için suyu seçer.

## Temel değerler

1\. seviyede; 1 + (seviye - 1) / 100 ile çarp. Tüm sınıflar yan yana, 15, 40 ve 140. seviyelerde: [README.md](README.md).

| | |
|---|---|
| Silahlar | Meç ya da asa |
| Saldırı | 14 (meç), 38 (asa) |
| Büyü saldırısı | 32 (meç), 26 (asa); ayrıca cübbe 6, başlık 8, küpe 8, çanta 4, bilezik 4 |
| Zırh: savunma / büyü savunması | 6 / 7 |
| Başlık: savunma / büyü savunması | 4 / 2 |
| Can, mana, kendi saldırısı | 600, 120, 40-44; ayrıntısı `../systems/hero.md` |

Asa, meçten biraz daha az büyü saldırısı verir; çünkü darbeleri daha serttir.

## Onu özel kılan

- Yetenekleri çok mana isteyen tek sınıf. Gençlerin manası diğerlerinin 3 katı, ateş ile suyun 5-8 katıdır; her rütbede artar.
- Büyüler nişan alındıkları yeri vurur ve kimse şansla sıyrılamaz; yalnızca büyü savunması işe yarar.
- **Her sayısı büyü saldırısının bir payıdır**: verdiği hasar da, şifası da, kalkanı da. Bu yüzden daha iyi bir meç, bir cübbe ya da ağaçtaki bir puan ona da diğerlerine olduğu kadar değer katar ve yaptığı hiçbir büyü eskimez.

## İkisinin de yetenekleri

| Tuş | Yetenek | Ne yapar | Bekleme |
|---|---|---|---|
| Q | Yıldırım | En çok 9-14 adım uzaktaki bir düşmana vurur. Büyü saldırısının %135-171'i, canavarlara bunun %280'i; bununla ölen canavar manasının %10'unu geri verir. | 2-1,55 sn |
| W | Yayılım | Bir noktanın 5 adım çevresindeki tüm düşmanlara vurur. %220-260, canavarlara bunun %170'i. | 5-4 sn |
| E | Görünmezlik | Düşmanlar 3-7 saniye seni göremez ve sana vuramaz. Saldırmak ya da büyü yapmak bunu bitirir. | 25-19 sn |

İki yol da Yayılım ile Görünmezlik'i geride bırakır: terfide puanları hemen geri gelir.

## Ateş

| Tuş | Yetenek | Ne yapar | Bekleme |
|---|---|---|---|
| W | Hortum | 10-14 adım ileri bir hortum gönderir: yolundaki tüm düşmanlara vurur ve her birinde bir alev bırakır. %175-215. | 7-5 sn |
| E | AlevAdımı | Kaybolur ve en çok 8 adım ötede belirirsin. Durduğun yer 3 saniye yanar, her saniye 3 adım içindeki tüm düşmanlara vurur ve her birinde alevini bırakır. %140-180. | 16-11 sn |
| R | CennetKılıcı | Işıktan bir kılıç en çok 10-15 adım uzaktaki bir düşmana vurur ve üstündeki alevlerini yutar. %480-640. | 80-60 sn |
| R | Volkan | 9 adım içindeki tüm düşmanlara vurur ve her birinde bir alev bırakır. %310-410. | 80-60 sn |
| D | AteşDuvarı | En çok 8 adım ötede, iki yana 3-5 adım uzanan, 5 saniyelik bir ateş duvarı kurar. Her saniye içindeki tüm düşmanlara vurur ve her birinde alevini bırakır. %110-150. | 12-9 sn |
| F | AteşMeteoru | En çok 10-14 adım uzaktaki bir düşmana bir meteor düşer ve üstündeki alevlerini yutar. %270-350. | 14-10 sn |

**Alevler.** Alev bırakan bir büyü hasarının yarısını hemen verir. Alev ise 6 saniye boyunca her saniye büyünün tüm hasarının onda birini verir.

- Dört büyünün her biri bir düşmanda kendine ait tek bir alev tutar; yani 4 alev dört tuş ister. Yeniden yapılınca yalnızca kendininkini tazeler.
- Yanan bir düşman ölünce alevleri 4 adım içindeki en yakın düşmana sıçrar ve yeniden 6 saniye yanar.
- AteşMeteoru ve CennetKılıcı onları yutar: her alev, kalan her saniyesi için bir anda %7 verir; yani tazeyken %42, oysa kendi hâline bırakılsa %60 verirdi. Büyü isabet etmezse alevler kalır.
- Sükûnet ve GökmavisiKalkan onları siler. Onun vuramayacağı bir yere gitmek de siler: gözden ya da haritadan çıkmak, Görünmezlik ile kaybolmak.
- O ölünce yanmayı sürdürürler ama artık sıçramazlar.
- O, kendi alevlerinin sayısını görür; diğerleri oradaki en yüksek sayıyı görür.

## Su

| Tuş | Yetenek | Ne yapar | Bekleme |
|---|---|---|---|
| W | ŞifaYağmuru | En çok 9 adım uzağa yağmur yağar ve orada, her yöne 5 adım, 6 saniye kalır. İçindeki kendisi ve takım arkadaşları her saniye %39-67 can kazanır. | 14-10 sn |
| E | Gelgit | En çok 8 adım bir dalganın üstünde gider. Yolundaki tüm düşmanlara vurur ve onları sürükler. %190-230. Kendisi ve rastladığı takım arkadaşları %125-245 can kazanır. Geçtiği yol, iki yana 3 adım, 6 saniye ıslak kalır. | 15-11 sn |
| R | Dua | 12 adım içindeki düşmüş bir karakteri diriltir. Hâlâ ayakta olan birinde, kendisi dahil, 8 saniye bekler: öldürecek darbe canın dörtte birini bırakır. Böyle korunanın üstündeki yeşil halkayı herkes görür. | 120-60 sn |
| D | Şifa | Kendisine ya da 12 adım içindeki başka bir karaktere %350-590 can verir. | 18-12 sn |
| F | GökmavisiKalkan | Kendisindeki ya da başka bir karakterdeki kalkan 5-9 saniye boyunca %310-550 hasar emer ve tüm dertler silinir. Sersemlemişken de yapılabilir. | 20-14 sn |

**Su iletir.** Onun ya da takımının suyunda duran bir düşmana atılan Yıldırım, 10 adım içinde böyle bir suda duran diğer hepsine hasarının %60'ıyla sıçrar.

- Su kendi başına bir düşmana hiçbir şey yapmaz ve çıkan hemen kurur. Karşı taraf kenarını kırmızı görür.
- Aynı anda iki yağmuru ve bir dalgası yerde durabilir.
- O ölünce ya da haritadan ayrılınca su yok olur.
- Arenada Dua ne ölüde ne diride işe yarar.

## Hedef

**Gençken, iki yolda da:** Q'da Yıldırım, W'da Yayılım, E'de Görünmezlik. Sınıfı öğrenmek için üç tuş yeter. 40. seviyede yol, Yayılım ile Görünmezlik'in yerini alır ve puanlarını hemen geri verir. Yıldırım ömür boyu Q'da kalır: bu sınıfın sesi odur.

### Ateş: onu beslemeyi ne zaman bırakıyorsun?

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| Yıldırım | Hortum | AlevAdımı | CennetKılıcı ya da Volkan | AteşDuvarı | AteşMeteoru |

- **Ateş dokunduğunun üstünde kalır**, ölüden yayılır ve yutulabilir: yukarıdaki "Alevler" bölümü. Alevler ve tuşlar yapıldı.
- **Yutulan alev yayılmaz.** Yani yakmak kamp için, yutmak bir öldürme ya da düello içindir.
- Seviyesindeki sıradan bir canavar iki ateş yeteneğine dayanabilmeli, yoksa hiçbir alevin önemi kalmaz. İki ateş taoistinin bir düşmanda ayrı ayrı alevleri olur.
- Yıldırım yakmaz. Beklerken yapılacak iştir ve onunla vurulan son darbe manayı öder.
- **R bir seçimdir.** Volkan besler: 9 adım içindeki herkese bir alev. CennetKılıcı yutar: tek düşman, tek sefer. Volkan kamp içindir, CennetKılıcı kral ya da düello için.
- FireCircle kalktı, ateş için Yayılım da: FireofHell ile aynı yetenektiler ve onun yerinde artık AteşDuvarı var; düşmanlar içine yürür ya da savrulur.
- Alevler düşmanın üstünde, küçük ve orijinalin kendi alevleridir, sayılabilsinler diye. Tüm ekranı kaplayan bir parıltı yok.
- Ateşe verilecek cevap: alevleri sil (Sükûnet, bir su taoisti) ya da yanan dostundan uzaklaş.

### Su: su nerede duruyor?

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| Yıldırım | ŞifaYağmuru | Gelgit | Dua | Şifa | GökmavisiKalkan |

- **Aynı su dostlarını iyileştirir ve şimşeğini taşır.** Yani bütün soru onu nereye serdiğidir: takımının altına mı, düşmanın altına mı? Sayılar yukarıda, "Su" bölümünde.
- **Yıldırım hep Q'da.** Şifa'nın son seviyesi AdvancedCure gibi görünür; beklemesi kısa olsaydı asla ölmezdi.
- **Diriye edilen Dua** yalnızken cesaretidir.
- Suya verilecek cevap: kuru yerde dövüş, kimi kurtaracağını ona seçtir ve yeşil halkanın bitmesini bekle.

## Zayıf yanları

Ateşin görüntüleri kötü anlamda eski duruyor. Hortum kendi başına hâlâ az şey ister; onu geride bıraktığı alev taşımalı.

Tek başına bir su taoisti, 40. seviyede mağaza ekipmanıyla, yedi haydutluk kamplara karşı, tuşlarda bir betikle: beşi 30 saniyede ve tek mana iksiriyle düşüyor; eskiden 40 saniyede hiçbirini öldüremiyordu. Yakına hiç gelmeyen önder ve ulağı 30 saniye daha, çoğu zaman ikinci bir iksir ister. Canının neredeyse tamamını korur; ateş yaklaşık aynı hızdadır ve yarısına yakınını kaybeder. Henüz kimse bir insanın onu oynadığını görmedi.

Aynı anda üç sıradan canavara karşı genç bir taoist, diğerleri gibi dakikada 24-52 öldürür; Yıldırım mana geri vermeden önce on büyüden sonra boş kalıyor ve 14-28 öldürüyordu. 47-102. seviye ateş 28-34, su 26-30 öldürür, okçudan biraz fazla. Bunlar mağaza ekipmanlı, puanları dağıtılmış betiklerdi.

Betikli düelloların su 40. seviyede %38'ini, 70'te %44'ünü, 120'de %77'sini kazanır; ateş %27, %59 ve %62'sini.

Dua 280 mana ister ve 40. seviyede 1.175 manası vardır. Yukarıdaki dövüşler 705 manası varken yapıldı, yani artık daha az iksire ihtiyaç duymalı.

---

%150-210 gibi bir aralık, yeteneğin ilk seviyesinden sonuncusuna kadardır. Adımlar karedir.
