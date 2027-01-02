# Gümüş ve ticaret

## Gümüş

| Nereden gelir | Bak |
|---|---|
| <!-- icon silver -->Haydutların, soyguncuların ve önderlerinin keseleri | `loot.md` |
| Herhangi bir dükkâna satılan hayvan parçaları | `loot.md` |
| <!-- icon tab_equipment_on -->Dükkâna satılan ekipman | `shops.md` |
| Diğer oyuncular | aşağıda |

| Nereye gider | Ne kadar |
|---|---|
| <!-- icon tab_equipment_on -->Ekipman, iksir, binek, görünüm | `shops.md` |
| <!-- icon booth_sign -->Market | Her tezgâh satışının %5'i |
| <!-- icon save -->Depo | Her ek sekme için 25.000 |
| <!-- icon broadcast_scroll -->Genel yayın | 2.500, en üst sıra için 7.500; dakikada bir |
| <!-- icon nob_infante32 -->Asalet | 5.000'den başlayan bağışlar (`friends.md`) |
| <!-- icon menu_pk -->Seni öldüren | Üstündekinin %10-30'u (`pk.md`) |

## Ne takas edilebilir

| Serbest | Bağlı |
|---|---|
| Meteor, EjderTopu, taşlar, cevherler | Yeni bir karakterin başladıkları |
| Ekipman; sade, düşmüş **ya da yükseltilmiş** | İtibarla alınan görünümler |
| Hayvan parçaları, iksirler, giysiler, gümüş | Eyerler ve binekleri, eğitimcinin kırbacı |

Yani bitmiş bir silahın bir fiyatı vardır ve başka sınıfın +1 zırhını bulan onu satar.

## Nasıl

| Yol | Nasıl işler |
|---|---|
| <!-- icon menu_trade -->Takas penceresi | Yüz yüze. Açıldıktan sonra süre yok |
| <!-- icon booth_sign -->Tezgâh | Market'te, çantadan ya da depodan en çok 96 kare, kendi seslenişinle. Bayrağının başında durursun; pencere gizlenebilir |
| <!-- icon menu_items -->Yer | Bıraktığını herkes alır |
| <!-- icon save -->Depo | 8 sekme, bir hesabın tüm karakterleri paylaşır |

Bir eşyanın boyutu değişirse sonraki giriş önce kayıtlı yerini, sonra çantadaki ilk boş yeri, sonra yeri olan ilk depo sekmesini dener. Hiçbiri almazsa giriş durur ve kayıtlı eşyalara dokunulmaz.

T'ye bas ya da Takas'a tıkla, sonra başka bir oyuncuya tıkla. Takas isteği 30 saniye sürer. Aynı oyuncuya ancak bundan sonra, bir takasın ardından ise hemen yeniden istek gönderilebilir.

**Kimse ekipten biri gibi görünemez.** Yeni bir karakterin adı GMAli, Adm1n ya da OyunYöneticisi olamaz; RüzgarUsta gibi bir görevlinin adı da olamaz.

**Moderatörler susturur ve atar.** Sohbete `/mute AD DAKİKA` (yazılmazsa 10, 0 bitirir), `/unmute AD` ya da `/kick AD` yazarlar; atılan oyuncu hemen dönebilir. İkisi de ekibin kendisinde işlemez ve bir karakterin moderatöre ait olduğunu hiçbir şey göstermez. Oyun yöneticisi ikisini de yapabilir ve hesap men edebilir (`/ban AD`, `/unban AD`); kendine has bir görünümü yoktur, herkes gibi oynar ve [GM] yazısını yalnızca oyun adına konuşurken gösterir.

**Oyun yöneticilerinin sitede bir paneli vardır** (`/admin`, "Hesabım" altındaki bağlantı). Başkaları için bu sayfa yoktur. Hesapları, karakterleri, sohbeti, olayları, işlemleri, gümüşü, bot olabilecekleri ve sunucunun durumunu gösterir. Karakterin sayfası oyunun kendi pencerelerini gösterir: kuşandıklarını, çantasını ve yetenek ağacını. Oyun yöneticisi orada şunları yapabilir:

| Emir | Ne yapar |
|---|---|
| Sustur, susturmayı kaldır | Sohbetteki gibi, 1 dakikadan bir haftaya kadar |
| Men et, men cezasını kaldır | Sohbetteki gibi. Karakterler 5 saniye içinde oyundan çıkar |
| Moderatör yap, oyuncu yap | Rolü verir ya da alır |
| Tüm oturumları kapat | Sitede ve oyunda. Dünyadaki karakter orada kalır |
| E-postayı değiştir | Yeni adresin onaylanması gerekir ve bunun için bir bağlantı alır. Eski bağlantılar artık işlemez |
| Bağlantı gönder | Yeni parola için ya da adresi onaylamak için |

Oradaki hiçbir şey bir oyun yöneticisine işlemez ve orada kimse oyun yöneticisi olamaz: bunu yalnızca makinedeki `--role` yapar. Her emir ve nedeni günlükte saklanır. Panel karakterleri, eşyaları ya da gümüşü değiştirmez: bunu oyundaki F12 yapar.

## Hedef

Ticaret serbest kalır. Neyin satılabileceğini asla değil, bir karakterin ne kadar alabileceğini sınırlarız (`../game.md`, "Botlar").

## İçimize sinmeyenler

- Henüz kimse gerçekten ticaret yapmadı.
- Yükseltilmiş ekipman serbest olduğundan gümüş satan biri bitmiş bir karakterin ekipmanını da satabilir. Bunu tutan şey farkın küçük olmasıdır: süper ve +12, bir parçayı sadesinin 1,6 katı yapar.
- Ekipmanını tamamlamış bir karakter için gümüşün, görünümler dışında gideceği yer yok: 232'sinin tamamı 607 milyon tutar. Evler daha fazlasını alabilir.
