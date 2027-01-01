# Sesler ve varışlar

Oyuncunun ne duyduğu ve bir şehre inerken parşömenin ne gösterdiği.

## Şu an

**Tek bir tavan.** Oyun her sesi ilk gerektiğinde ölçer: kulağın tarttığı gibi, en yüksek 0,4 saniyesini. Hiçbir efekt -15 LUFS'tan yüksek çalmaz; bu, kulakla ayarlanan Volkan ve Hortum'un yüksekliğidir. Daha sessiz sesler olduğu gibi kalır. Eski kayıtlar arasında 25 desibele varan fark vardır ve 10'u yaklaşık iki kat yüksek duyulur.

Başkalarının yaptıkları bunun çeyreği kadar duyulur. Yeni bir ses, tavandan sessiz olması gerekmedikçe kendi sayısına ihtiyaç duymaz.

**Ne ses çıkarır.** Orijinaldeki her yeteneğin, orijinalin verdiği sesi vardır, başkası değil. Yapay zekâ araçları duyamaz: tahminle asla ses eklenmez ya da değiştirilmez.

| Ne zaman | Ne duyulur | Nereden |
|---|---|---|
| Bir yetenek yapılınca ve indiği yerde | Kendi iki sesi, bazılarının yalnızca bir | `MagicEffect.ini` |
| Bir silah savrulunca | Kendi sesi, her seferinde en çok %3 tiz ya da pes | `ActionSound.ini` |
| Tabanca ateşlenince | `PreciseShot`, patladığı anda | `ActionSound.ini`, 674.403 |
| Tabanca dolunca | `SpeedRldin`, hazır olduğunda bir kez | `MagicEffect.ini`, korsanın Adrenaline Rush yeteneği |
| Bir darbe inince | Başka bir şey yok | |
| Bir canavar ölünce | Çığlığı, birlikte ölenlerin hepsi için bir kez | `ActionSound.ini` |
| Bize ait bir yetenek | Orijinalin ona uyan sesleri, `skill.rs` içinde `dress` ile seçilir | |

**Müzik.** Her haritanın bir parçası vardır; her biri tüm uzunluğu boyunca, tam kaydırıcıda -23 LUFS'a, efektlerin 8 desibel altına ayarlanır. Haritada yürümek onu baştan başlatmaz.

| Parça | Nerede |
|---|---|
| `music` | Açılış, karakter seçimi |
| `WeddingMarch` | Düğünler |
| `music03`, sonra `Centralplains` | İkiz Şehir; salonlar |
| `Shore` | İkiz Şehir'in kırları, Yıldız Diyarı |
| `Land-loop` | Doğuş Köyü |
| `Jianan` | Market, evler, bahçe |
| `Mountain` | Maymun Şehri, Ejder Mağarası |
| `DeadorHealth` | Kaplan Mağarası, kulenin karanlık ve yanan katları |
| `Snow` | Anka Kalesi, arena, kulenin buzlu katları |
| `Desert` | Çöl Şehri, Mistik Kale, Kilin Mağarası |
| `BigMap` | Kuş Adası, kodes |

**Varışlar.** Bir şehir parşömeni bir uçuş gösterir; geçitler ve Kondüktörler göstermez. Her birinin, tavana 2 desibel yakın, yüksek tek bir sesi vardır. Rüzgârlar yumuşak bir başlangıçla kaydedilmiştir, bu yüzden en yüksek yerlerinin hemen öncesinden girerler. Karakter bu sırada hep hareket edebilir. Sonuncusu da geçince şehrin adı belirir; tek bir harita içindeki uçuştan sonra da.

| Şehir | Ne geçer | Sesi | Zemin kaç saniyede açılır |
|---|---|---|---|
| İkiz Şehir | Bir ejderin böğrü | Kükremesi | 1,1 sn |
| Çöl Şehri | Kum | Kum | 1,0 sn |
| Anka Kalesi | Güneşte yapraklar | Rüzgâr | 1,1 sn |
| Kuş Adası | Bulut ve tüyler | Kuşlar | 1,2 sn |
| Maymun Şehri | Zemin bir boşluğun üstünde kırılır | Gümbürtüsü | 1,3 sn; çatlaklar 1,8'de kapanır |

## Hedef

- Bir akşamda belki on parşömen vardır. Varış, iki yer arasında bir nefestir, asla bir bekleyiş değil.
- Yüksek ses, nadir ya da önemli olan içindir: bir rütbe, bir kral, kendi ultin. Bugün yalnızca yüksek kaydedilmiş olanda var.

## İçimize sinmeyenler

- Bir ulti ana darbeden yüksek değil, bazı sınıflarda daha bile sessiz.
- Henüz kimse tamamını dinlemedi; sayılar ölçüldü, duyulmadı.
