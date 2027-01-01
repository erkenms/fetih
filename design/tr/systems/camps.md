# Av yerleri ve kamplar

## Hissi

Yoldan çıkarsın. Ağaçların arkasında bir kamp görürsün: yedi haydut, biri daha iri, biri geride asasıyla. Seni görmediler. Zemine bakar, bir yan seçer ve içeri atlarsın. Bir dakikaya yakın gerçek bir dövüşün içindesindir. Sonra sessizlik olur, iksirini içersin ve uzakta sıradaki dumanı görürsün.

Canavar dolu bir tarlada yürümezsin. **Bir kampa** saldırırsın ve kamp seninle birlikte dövüşür.

## Şu an

**Anka Kalesi'nin haydutlarının, sıçanlarının ve ateş ruhlarının kampları var; diğer tüm av yerleri kendininkini bekliyor.**

| Kampı olmayan av yeri | |
|---|---|
| Canavar | Yaklaşık 4.000, sürüler hâlinde |
| Sıradaki sürüye boş kare | Çoğunlukla 8 |
| Bir canavar görür, daha uzağı duyar | 15-22 kare, en çok 4 kare fazlası |
| Sonuç | Bütün sürüler tek dövüşe katılır. Maymun Şehri'nde 277 canavar birbirine bağlıdır |

`data/spawns.toml` içinde aynı `camp` adını taşıyan canavarlar:

| | |
|---|---|
| Uyanır | Biri bir karakteri görünce ya da darbe alınca, hepsi yarım saniye içinde |
| Dövüşü sürdürür | Onlarla dövüşen biri kampın kenarından 20 kare içinde oldukça; sonra hepsi eve döner ve iyileşir |
| Geri gelir | Sonuncusu düştükten 90 saniye sonra hepsi birden; bossun kampı 10 dakika sonra. Bıraktığın bir dövüşte düşenler o zamana kadar yerde kalır |
| Durur | Sonraki kamptan 40 boş kare uzakta, yoksa oyun başlamaz; arasında duvar olan bir çift dosyada belirtilir |

Dünya düzenleyicisinde bir kampın çerçevesi, adı ve ortasında bir işareti vardır: onu sürükle, bütün kamp taşınır. Adı orada, tamamı için değiştirilir.

### Haydutlar

| | |
|---|---|
| Kamp | 13, kara gölün çevresinde ve güneyinde |
| Her birinde haydut | 5-8 |
| Aralarında | Boş arazi |
| Yol bulma nereye götürür | İlk kampa |

Yaya ya da binekte, bir av yerine giden yol:

| | |
|---|---|
| Durduğun yer | İlk canavardan 30 kare önce, onlara dönük. Seni oradan göremez ve duyamazlar |
| Sülünler ve diğer ürkek hayvanlar | 12 kare önce |
| Orada yolu yeniden istersen | Canavarların yanına kadar yürürsün |
| Yoldaki diğer sürüler | Çok uzatmıyorsa, gördükleri yerin çevresinden dolaşırsın |

| Kamp | Kim | Yeri |
|---|---|---|
| north_shore | Yaver, 5 | Şehrin altındaki açık kıyı, ilki ve en basiti |
| old_stump | Yaver, ulak, 5 | Gölün doğusunda eski bir kütüğün yanı |
| west_shore | Yaver, ulak, 5 | Gölün başladığı yerdeki akçaağaçlar |
| reeds | Elit, 4 | Bir saz öbeğinin yanındaki açık çimen |
| narrows | Yaver, ulak, 5 | İki su arasındaki dar yol |
| dark_wood | 2 ulak, 5 | Önderi yok ama iki yandan şimşek |
| isle_path | 8 | Kalabalık, başlarında kimse yok |
| bay | Reis, ulak, 4 | Güney kıyısı; 10 dakika sonra döner ve takım içindir |
| maple_bay | Yaver, ulak, 5 | Büyük akçaağaçların altında gizli |
| hollow | Yaver, ulak, 5 | Kuzeyi ve batıyı kapatan bir uçurumun altı |
| pond | Elit, ulak, 4 | Bir göletin yanı |
| far_wood | Yaver, 2 ulak, 5 | Güneydeki son orman |
| clearing | Yaver, ulak, 5 | Gölün uzak ucunda bir açıklık |

### Sıçanlar

| | |
|---|---|
| Kamp | 10, Anka Kalesi'nin doğusundaki sonbahar ormanından istila edilmiş köye kadar |
| Her birinde sıçan | 5-8 |
| Boş arazi | Güney köprüsüne giden orta çayır |
| Yol bulma nereye götürür | `east_glade` |

| Kamp | Kim | Yeri |
|---|---|---|
| east_glade | Yaver, 5 | Şehir kapısının doğusunda açık bir çayırlık; ilk kamp, ulak yok |
| river_bend | Yaver, ulak, 5 | Nehrin yukarı kıvrımındaki kızıl akçaağaçlar |
| maple_hollow | Yaver, ulak, 5 | Kızıl ve altın akçaağaçlarla çevrili açıklık |
| crimson_grove | AteşFaresi, 4 | Köprü yolunun batısında sonbahar akçaağaçları |
| north_bank | 2 ulak, 5 | Yüksek nehir kıyısı; iki yandan şimşek |
| two_pines | Yaver, ulak, 5 | Orman göletinin doğusunda yeşil çamlar |
| burn_trail | 8 | Ormanın derininde taşlık zemin; hızlı bir sürü, önder yok |
| amber_wood | AteşFaresi, ulak, 4 | Köy yolundaki sarı akçaağaçlar |
| high_bank | Yaver, 2 ulak, 5 | Nehrin güney kıvrımlarının üstünde yüksek kıyı |
| overrun_village | MaviPeri, ulak, 5 | En uçtaki sazdan damlı köy; 10 dakikada bir döner |

### Ateş ruhları

| | |
|---|---|
| Kamp | 10, güneydeki ahşap köprüden yanan kıyı boyunca PeriKral'a kadar |
| Her birinde ateş ruhu | 5-8 |
| Köprüyü geçince | Seni hiçbir canavar görmez. `bridge_glade` önündedir |

| Kamp | Kim | Yeri |
|---|---|---|
| bridge_glade | Yaver, 5 | Ahşap köprünün güneyinde açık bir çayırlık; ulak yok |
| river_bluff | Yaver, ulak, 5 | Turkuaz nehrin yarı boyunca batıda |
| east_meadow | Yaver, ulak, 5 | Köprünün doğusunda açık akçaağaç çayırı |
| ash_bank | Elit, 4 | Göletlerin doğusunda açıklık; ateş halkasını tanıtır |
| twin_ponds | Yaver, ulak, 5 | Yosunlu iki göletin arası |
| ember_hollow | 2 ulak, 5 | Batıdaki aşağı gölet; iki yandan şimşek |
| cinder_shore | Elit, ulak, 4 | Nehrin doğu kıyısı boyunca |
| far_cape | Yaver, 2 ulak, 5 | Uzak kuzeydoğudaki akçaağaçlı burun |
| south_pond | 8 | Güney göletinin yanında sık bir sürü, önder yok |
| elf_corner | PeriKral, ulak, 5 | Akçaağaçlarla çevrili güney köşesi; 10 dakikada bir döner |

### Ne kadar zorlar

Betikle oynanan karakterler, dükkân ekipmanı, dolu yetenekler, iksirsiz, kamp başına 42 saniye, 2026-12-30 düzenlemesinden önce:

| Av yeri | Seviye | Truvan temizledi | Okçu | Taoist | Yalnızca vuran kaç saniyede düşer |
|---|---:|---:|---:|---:|---:|
| Haydutlar | 32 | 10'da 9 | 10'da 5 | 10'da 2 | 8-12 sn |
| Sıçanlar | 37 | 9'da 9 | 9'da 2 | 9'da 7 | 4-7 sn |
| Ateş ruhları | 42 | 9'da 9 | 9'da 1 | 9'da 7 | 4-7 sn |

Diğerleri çoğunlukla 1-3 düşman kalmış hâlde hâlâ dövüşüyordu.

## Hedef

### Bir kamp

- **Tek bir rakip.** 6-10 canavar; genellikle önderlik eden bir yaver, geride bir ulak ve diğerleri. Her kampta aynı kişiler gerekmez: yaver yerine bir elit, iki ulak, yalnızca küçük ve hızlılardan bir kamp.
- **Birlikte uyanır, birlikte düşer.** Birine saldır, hepsi gelir. Sonuncusu düştükten yaklaşık 90 saniye sonra bütün olarak döner.
- **Bırakır.** 20 kareden uzağa çekersen eve döner ve iyileşir. Onu teker teker ayıramazsın.
- Hareket eden ve yeteneklerini kullanan, seviyesindeki bir karakter için **40-50 saniye sürer**. Yalnızca düz vuruşlar kaybeder.
- **Bir yeri vardır.** Bir harabe, nehrin bir kıvrımı, kayalar arasında bir çukur. Oyuncu "yıkık köprünün oradaki kamp" diyebilmeli.
- **Bir girişi vardır,** çoğu zaman da önce bakana daha iyi bir ikincisi.

### Kampların arası

- Bir kampın kenarından sonrakinin kenarına **40 boş kare**. En uzak göz ve kulak 26'ya ulaşır, sıradan bir ekran 25 gösterir: bir kampla dövüşürken başkasını ne görür ne uyandırırsın. Mağarada bu işi duvarlar görebilir ama canavarlar bugün duvarın ötesini fark ediyor, kontrol edilmeli.
- Aradaki arazi bilerek boştur. İki üç zıplama, bir nefes, nereye gidileceğinin seçimi.
- Yollar, kapılar ve geçitler her canavarın gözünden uzak kalır.
- Üç dört kamp bir tur eder: sonuncuyu bitirdiğinde ilki geri gelmiştir.

### Bir av yeri

- Şimdiki gibi her av yerine tek bir canavar türü, eski oyuncuların bildiği arazide.
- Seviyeler şehirden uzaklaştıkça yükselir. İlk kamplar açık ve basittir; derindekilerin zemini daha kötü, kalabalığı daha çetindir.
- Uzak ucu boss tutar. Krallar yerleştirilmez: düşen her altıncı yaver birini getirir, yani bir kamp turu bir krala çıkar.
- Oyuncuların boşunu bulacağı kadar kamp: arazi alıyorsa her tür için yaklaşık 10. Almıyorsa daha az kamp yapılır. Boşluklar asla küçültülmez.
- İlk kuşlar (1-15. seviyeler) elleri alıştıran küçük, dağınık sürülerdir. Tehlikeyi değil boşlukları izlerler.

### Dikkat

- Kampları ızgaraya dizme, aynı şekli yineleme. Çizilmiş haritaya bak ve araziye seçtir.
- Çizilmiş haritaları, şehirleri ya da Market'i değiştirme.
- Boş bir yeri boş diye doldurma.

## İçimize sinmeyenler

- Haydutların yerini tek başına oynayan yaklaşık beş altı karakter doldurur, çünkü her biri üç kamplık bir tur atar. Dağınık haydutlar bunun iki katından fazlasını beslerdi. Çok kişi oynadığında önce buraya bakılmalı.
- Kamplar yol ilerledikçe çok az zorlaşıyor.
