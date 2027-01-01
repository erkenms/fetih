# Truvan

İki silah, her şeyin ortasında, hep hareket hâlinde.

## Temel değerler

1\. seviyede; 1 + (seviye - 1) / 100 ile çarp. Tüm sınıflar yan yana, 15, 40 ve 140. seviyelerde: [README.md](README.md).

| | |
|---|---|
| Silahlar | İki tek elli silah (pala, kılıç, gürz, balta, kanca, hançer); ikincisi 40. seviyeden itibaren |
| Saldırı | 27 (pala) |
| Zırh: savunma / büyü savunması | 12 / 6 |
| Başlık: savunma / büyü savunması | 6 / 1 |
| Can, mana, kendi saldırısı | 600, 40, 40-44; ayrıntısı `../systems/hero.md` |

## Onu özel kılan

- Silahıyla seçer: en yüksek saldırı için pala ya da kılıç, çok düşman için gürz, zırha karşı balta, kanatmak için kanca, arkadan vurmak için hançer (`../systems/gear.md`).
- **Kalbi KanBorcu'dur.** 4 saniye boyunca kaybettiği canı aklında tutar, sonra bunu çevresine hasar, kendine şifa olarak geri öder. Kalabalık içindeki uzun dövüşleri kazanır, tek bir büyük darbeye yenilir.

## Yetenekler

| Tuş | Yetenek | Ne yapar | Bekleme |
|---|---|---|---|
| Q | HızlıPala | Palayla: 6-10 adımlık bir hattaki tüm düşmanlara %150-210 hasar verir. | 4-3 sn |
| Q | EsintiKılıcı | Kılıçla: 6-10 adımlık bir hattaki tüm düşmanlara %150-210 hasar verir. | 4-3 sn |
| Q | ÖlümcülHaç | SüperKasırga sürerken: uçup sana geri dönen bir Haç Kılıcı fırlatır. Dokunduğu her düşmana gidişte de dönüşte de %160-240 hasar verir. | 3,5-2,5 sn |
| W | ÖlümDarbesi | En çok 5-7 adımdan bir düşmanın üstüne sıçrar ve %120-180 hasar verir; düşmanın HP'si ne kadar azsa o kadar çok, en fazla iki katı. Düşman ölürse ÖlümDarbesi yeniden hazır olur. | 10-8 sn |
| E | EjderGirdabı | Düşmanlarının içinden en çok 12 adım atılır, sonra döner. Atılım ve her dönüş %40-60 hasar verir; dönüşler, nereye yürürsen yürü 3-5 adım içindeki tüm düşmanlara ulaşır. | 13-9 sn |
| R | SüperKasırga | 30 saniyeliğine silahların Haç Kılıcı olur: daha hızlı hareket eder ve vurursun, %120-140 hasarla. ÖlümcülHaç, AlacakaranlıkDansı ve ÖlümcülDarbe onunla, onun seviyesinde gelir. | 120-90 sn |
| D | Herkül | Döner ve 3-6 adım içindeki tüm düşmanlara %160-240 hasar verir. | 11-8 sn |
| D | AlacakaranlıkDansı | SüperKasırga sürerken: önünde yerden, her biri öncekinden güçlü 3 dalga bıçak çıkarır. Her düşmanı bir kez havaya savururlar; hemen önünde duranları ıskalarlar. | 9-7 sn |
| F | KanBorcu | 4 saniye boyunca kaybettiğin HP'yi aklında tutarsın. Sonra 5 adım içindeki tüm düşmanlara %100 hasarla birlikte o HP'nin %50-90'ı kadar vurur, vurduğun her düşman için %20'sini, en çok %50-90'ını geri kazanırsın. | 18-14 sn |

**Kendiliğinden**

- **NefesOdağı**: Iskalayan bir yeteneğin manasının yarısı %50-70 ihtimalle geri gelir.
- **ÖlümcülDarbe**: SüperKasırga sürerken darbelerin %25-45 ihtimalle önündeki tüm düşmanlara %200-300 hasar verir.

## Hançerler

**Kimin sırtını görüyorsun?** Ayrı bir sınıf değil, onun kendine özgü bir biçimi: elinde hançer varken bu dördüne sahiptir, Herkül ile KanBorcu da kalır. Buradaki her sayı bir ilk tahmindir.

| Tuş | Yetenek | Ne yapar | Bekleme |
|---|---|---|---|
| Q | SekenHançer | Elindeki hançeri en çok 9 adım uzaktaki bir düşmana %120-180 hasarla fırlatır. Yakındaki 2 düşmana daha seker, sonra sonuncunun 4 adım arkasına düşer ve orada 6 saniye kalır. | 11-7 sn |
| W | KırlangıçDönüşü | Elindeki hançeri havaya atar ve bir saniye boyunca, giderek azalan şekilde %50-90 daha hızlı koşarsın. 1 saniye sonra durduğun yere düşer; yapılışından 6 saniye sonra eline döner. | 16-12 sn |
| E | Pusu | En çok 12 adımdan bir düşmanın arkasına sıçrar ve inerken bir kez vurur; ya da kendi hançerlerinden birinin çemberinde gösterdiğin yere. | 14-10 sn |
| R | GömülüHançer | En çok 12 adımdan gölge gibi bir düşmanın arkasına atılır ve %40-60 hasarla sırtına sihirli bir hançer bırakır. 8 saniye boyunca canı, her saniye bir o kadar, durmadan akar ve %50 daha az iyileşir. | 80-60 sn |

- Yerdeki bir hançere 2 adım yaklaşınca onu alır: yürüyerek, zıplayarak ya da Pusu ile. Pusu, çemberinin üstünden geçtiği her hançeri de yakalar ve uçarken döner. Hâlâ havada olanı alamaz ama tam o düşerken inecek şekilde sıçrayabilir.
- SekenHançer ve KırlangıçDönüşü gerçek hançerleri fırlatır. Önce sağ eldeki gider, soldaki sağa geçer; ikisi de dışarıdayken yalnızca yumrukları kalır. İlk dönen sağ ele gider. Kuşandıkları değişmez ve bu sırada silah değiştiremez.
- Eli boşken de Pusu ve GömülüHançer çalışır: Pusu onu hançerlerine götüren yoldur, GömülüHançer'inki ise sihirlidir, kendisininkilerden değildir. O hep aynı güçtedir. Geri kalan her şey elindeki hançerlerin gücündedir: SekenHançer fırlattığı andaki, dönüş ise hançer ele geldikten sonraki güçle.
- Bu sırada verilen hiçbir emir, Pusu'dan sonraki darbeyi ya da GömülüHançer'in saplanışını iptal etmez; oraya ondan sonra gider.
- Yerde bırakılan hançer süresi dolunca eline döner, yani onu asla kaybetmez.
- Birini alırken bir kez döner; bıçakları 3 adım içinde, koştuğu yol boyunca da, rastladıklarını %60-100 hasarla keser ve Pusu yeniden hazır olur.
- Böylece Q ardından E, Q'nun vurduğu düşmana yine ulaşabilir: çemberin ona bakan kenarına in. Pusu için çember, farenin yalnızca yakınında durduğu bir düşmandan önce gelir.
- Hançerler dik durur ve bir çember nereden alınabileceklerini hep gösterir: kendi tarafı için mavi, diğerleri için kırmızı.
- Arkadan her hançer darbesi kritiktir, yetenekler de; GömülüHançer'in tüm kanaması da arkadansa kritiktir (`../systems/gear.md`). Pusu'dan sonra bir canavarın dönmesi bir saniye sürer, yani tek başınayken de sırt bulur.
- R tek bir düşman ve onun sırtı içindir. İçinde dönüş ya da hançer yağmuru yok: hançer başındaki dönüş zaten Katarina'nındır.
- Yerdeki ve havadaki hançerler elindekinin aynısıdır, sırttaki sihirli hançer kırmızıdır ve dönüşte her bıçağın ışığı kendi hançerinin rengindedir. Tek hançer uzun tek bir ışık çizer.
- Yalnızca GömülüHançer'in saplanışı sayı gösterir. Sonrasında, içeride kaldığı sürece hançerden kan damlar.
- Ninja olduğu yere *geri döner*, suikastçı bıçaklarını *çağırır*, o ise hançerlerinin yattığı yere gider.
- Hançerleri herkes görür. Cevaplar: yerdekinin üstünde dur, sırtını bir duvara ver, sırtındakini temizlet ve yüzünü ona dön.
- Gizlenme ve soyma yok: bunlarla birlikte fazla olurlardı.

## Hedef

Altı tuşla oynar, KanBorcu birçok düşmanın arasında geri ödesin diye dövüşün içinde canını ortaya koyar.

- Bir kampta KanBorcu'nu büyük darbeden sonra değil, hemen önce açar. 42. seviye bir truvanla, yeteneğin son seviyesinde ölçüldü: tek haydudun yanında 50 kaybedip 10 geri aldı, üçünün arasında 175'e 105, yedisinin arasında 491'e 441.
- **Ona verilecek cevap**: o hatırlarken uzaklaş ya da onu tek darbede öldür.

## Zayıf yanları

- Betiklerle yapılan düellolarda hâlâ sondan ikinci: 40 ile 120. seviyeler arasında diğer sekizine karşı %33-39.

HızlıPala ile EsintiKılıcı ikizdir ama eski oyuncular için bu oyunun kalbidirler ve kalırlar.

32\. seviyede mağaza ekipmanıyla bir haydut kampını (bir yaver, bir elit, bir ulak ve dört haydut daha) 19-21 saniyede temizler; okçuya 30-40, ninjaya 35-50 saniye gerekir. Ultisi olmadan, bir betikle.

İki silah ona ikisinin etkisini birden verir. Bunun her dövüşte savaşçının çift elli silahından daha değerli olmadığı kontrol edilmeli.

---

%150-210 gibi bir aralık, yeteneğin ilk seviyesinden sonuncusuna kadardır. Adımlar karedir.
