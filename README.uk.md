<p align="center"><img src="assets/logo.svg" width="128" alt=""></p>
<h1 align="center">Хорт</h1>
<p align="center">Файли, текст і повідомлення між Windows, Linux та Android. Без хмари й облікових записів.<br><a href="README.md">In English</a></p>
<p align="center"><a href="https://github.com/bygatodev/khort/releases/latest/download/khort-setup.exe"><img src="docs/download.uk.png" width="380" alt="Завантажити Хорт для Windows"></a><br><a href="https://github.com/bygatodev/khort/releases/latest/download/khort-portable.zip"><img src="docs/get-portable.uk.png" width="380" alt="Завантажити портативну версію"></a> <a href="https://github.com/bygatodev/khort/releases/latest/download/khort-android.apk"><img src="docs/get-android.uk.png" width="380" alt="Завантажити Хорт для Android"></a><br><a href="https://github.com/bygatodev/khort/releases/latest/download/khort_amd64.deb"><img src="docs/get-deb.uk.png" width="380" alt="Завантажити Хорт для Ubuntu, Debian і Mint"></a> <a href="https://github.com/bygatodev/khort/releases/latest/download/khort-x86_64.AppImage"><img src="docs/get-linux.uk.png" width="380" alt="Завантажити Хорт для інших Linux"></a></p>
<p align="center"><a href="#встановлення">Як встановити</a> · <a href="https://github.com/bygatodev/khort/releases">Що нового та всі версії</a></p>

![Хорт із пристроями в мережі](docs/devices.uk.png)

| **Код звіряють один раз, далі ПК з'єднуються самі** | **Самі вибираєте, які файли прийняти** |
| --- | --- |
| ![](docs/code.uk.png) | ![](docs/request.uk.png) |
| **Видно швидкість, шлях і скільки лишилося** | **Маленьке вікно біля годинника й чат** |
| ![](docs/progress.uk.png) | ![](docs/small.uk.png) |

Хорт - собака, яку здавна цінують за швидкість.

## Що вміє

- Надсилає файли, цілі папки, текст і буфер обміну напряму з одного пристрою на інший
- Сам знаходить інші ПК і вибирає найшвидший шлях: кабель, Wi-Fi, VPN чи Bluetooth
- З'єднує ПК поза спільною мережею: через Bluetooth, а якщо його немає, то через власний Wi-Fi
- Продовжує обірвану передачу з того самого місця й перевіряє кожен файл
- Тримає чергу для вимкненого ПК і може його розбудити
- Дає вибрати, які файли прийняти, куди їх зберегти й кому довіряти
- Надсилає одразу на кілька пристроїв або цілій групі
- Працює з меню Провідника, перетягуванням і клавішами
- Має чат із довіреними пристроями в окремому вікні; вимкненому повідомлення дійде, коли він увімкнеться
- У чаті можна відповісти на повідомлення, а своє виправити або видалити в обох
- Паузу може зробити і відправник, і отримувач
- Віддає й приймає файли через браузер за QR-кодом, коли на іншому пристрої немає Хорта (цей шлях не шифрується)
- Сам надсилає нове з вибраної папки
- «Зняти для ПК»: фото й відео з камери телефона одразу з'являються на комп'ютері
- Надсилає знімок екрана з буфера обміну, зокрема в чат через Ctrl+V
- Пояснює, що заважає, коли пристрої не бачать один одного
- Обмінюється файлами через LocalSend (спершу вимкнено)
- Знаходить нові версії та оновлюється однією кнопкою, а у Windows з вашого дозволу й сам; там же можна повернути попередню версію

Перевірено на двох справжніх ПК через Wi-Fi. З'єднання без спільної мережі нове: якщо воно не працює з вашим адаптером, [напишіть про це](https://github.com/bygatodev/khort/issues).

## Встановлення

Усі файли лежать на сторінці [останнього випуску](https://github.com/bygatodev/khort/releases/latest). Windows 10 і 11, Android 8 і новіші, Linux із glibc 2.31 і новішою (Ubuntu 20.04, Debian 11).

| Версія | Файл | Як |
| --- | --- | --- |
| Інсталятор | [khort-setup.exe](https://github.com/bygatodev/khort/releases/latest/download/khort-setup.exe) | Запустіть. Права адміністратора не потрібні; Windows спитає про них один раз, якщо дозволите інсталятору відкрити брандмауер |
| Портативна | [khort-portable.zip](https://github.com/bygatodev/khort/releases/latest/download/khort-portable.zip) | Розпакуйте й запустіть `khort.exe`. Налаштування лишаються в тій самій теці |
| Android | [khort-android.apk](https://github.com/bygatodev/khort/releases/latest/download/khort-android.apk) | Відкрийте на телефоні й дозвольте встановлення |
| Ubuntu, Debian, Mint | [khort_amd64.deb](https://github.com/bygatodev/khort/releases/latest/download/khort_amd64.deb) або [khort_arm64.deb](https://github.com/bygatodev/khort/releases/latest/download/khort_arm64.deb) | `sudo apt install ./khort_amd64.deb` |
| Будь-який Linux | [khort-x86_64.AppImage](https://github.com/bygatodev/khort/releases/latest/download/khort-x86_64.AppImage) або [khort-aarch64.AppImage](https://github.com/bygatodev/khort/releases/latest/download/khort-aarch64.AppImage) | Дозвольте запуск і запустіть |
| Будь-який Linux без AppImage | [khort-linux-x86_64.tar.gz](https://github.com/bygatodev/khort/releases/latest/download/khort-linux-x86_64.tar.gz) або [khort-linux-aarch64.tar.gz](https://github.com/bygatodev/khort/releases/latest/download/khort-linux-aarch64.tar.gz) | Розпакуйте й запустіть `./install.sh` |

Встановіть Хорт на обидва пристрої. Під час першої передачі звірте код на двох екранах, і більше нічого налаштовувати не треба.

Програма ще не має платного сертифіката, тому SmartScreen може показати попередження. Якщо не хочете довіряти готовому файлу, зберіть програму самі, як описано нижче.

## Керування

| Дія | Як |
| --- | --- |
| Надіслати файли | Перетягніть на пристрій або клацніть правою кнопкою у Провіднику |
| Надіслати виділене у Провіднику | Ctrl+Alt+S |
| Надіслати буфер обміну з будь-якої програми | Ctrl+Alt+V |
| Відкрити Хорт | Ctrl+Alt+K |
| Надіслати скопійовані файли чи текст із вікна Хорта | Ctrl+V |
| Довіряти, перейменувати, додати в групу, розбудити | Кнопка ••• біля пристрою |

Три загальні сполучення клавіш можна змінити або прибрати в налаштуваннях.

## Оновлення

Програма раз на добу запитує в GitHub, чи є нова версія. Це єдине її звернення до інтернету: нічого про вас, ваші файли чи пристрої вона не надсилає. Перевірку можна вимкнути, а можна дозволити Хорту встановлювати оновлення самому, коли вікно сховане (Windows, AppImage і встановлення в Linux без прав адміністратора). На Android і для `.deb` спершу спитає система. Інсталятор нової версії запускається, лише якщо його підписано ключем автора, а цього ключа на GitHub немає.

## Безпека

- Усе між пристроями зашифровано (TLS 1.3), а кожен впізнають за його власним ключем
- Перед першою передачею новому пристрою можна звірити шестизначний код на обох екранах. Так між вами ніхто не вклиниться
- Нові пристрої завжди питають дозволу. Після трьох відмов поспіль незнайомця не чути п'ять хвилин
- Ключ, довірені пристрої, історія та черга зашифровані для вашого облікового запису Windows (портативна версія тримає їх без шифрування поруч із програмою). У Linux їх не відкриють інші користувачі цього ПК, а на Android вони зашифровані ключем із системного сховища
- Вміст буфера обміну ніколи не записується на диск
- Жодних серверів і збору даних

LocalSend має власний протокол, де пристрої не звіряють за кодом. Вмикайте його лише в мережі, якій довіряєте.

Знайшли діру? Дивіться [SECURITY.md](SECURITY.md).

## Збірка

На Linux (Ubuntu, Debian або WSL) потрібні Rust (rustup.rs) і mingw-w64:

    rustup target add x86_64-pc-windows-gnu
    sudo apt install gcc-mingw-w64-x86-64
    bash build.sh

Результат у теці `out`: `khort.exe` і `khort-setup.exe`.

Тести й другий «ПК» для проб на одному комп'ютері:

    cargo test --release --workspace
    cargo run --release -p khort-core --example peer -- /tmp/peer "Домашній ПК"

## Код

| Тека | Що всередині |
| --- | --- |
| `app` | Програма: інтерфейс, зв'язок із Windows, оновлення |
| `crates/khort-core` | Пошук, знайомство, шифрування, передачі, черга |
| `crates/setup` | Інсталятор |
| `crates/key` | Програма автора для підпису оновлень |
| `assets/news.txt` | Що нового: для програми, оновлення й випуску |
| `tools` | Ліцензії бібліотек, файли випуску |
| `vendor/eframe` | eframe з [двома невеликими змінами](vendor/eframe/CHANGES.md) |

Усі тексти інтерфейсу лежать в `app/src/words.rs`; тест стежить, щоб нічого не лишилося без перекладу. Як випустити нову версію, описано в [CONTRIBUTING.md](CONTRIBUTING.md).

## Ліцензія

Copyright 2026 gato. [Apache License 2.0](LICENSE). Якщо поширюєте Хорт або змінену версію, збережіть авторство з файлу [NOTICE](NOTICE). Ліцензії бібліотек зібрано в [LICENSES.txt](LICENSES.txt).
