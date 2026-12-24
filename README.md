<div align="center">

![Logo](README_CARD.jpeg)

**Русский** | [English](README.en.md)

Видеоплеер и просмотрщик фото в одном приложении для Linux. Написан на Rust, интерфейс на GTK4 и libadwaita, видео воспроизводит libmpv.

![GTK](https://img.shields.io/badge/gtk-icon?style=for-the-badge&logo=gtk&logoColor=white&labelColor=%236DA252&color=%236DA252)
![Rust](https://img.shields.io/badge/rust-icon?style=for-the-badge&logo=rust&logoColor=white&labelColor=%23B44514&color=%23B44514)

Проект в разработке. Проверяется на Arch Linux с Wayland (композитор niri) и видеокартой AMD.

![Wayland](https://img.shields.io/badge/wayland-icon?style=for-the-badge&logo=wayland&logoColor=white&labelColor=%23FF8800&color=%23FF8800)
![I use Arch btw](https://img.shields.io/badge/archlinux-icon?style=for-the-badge&logo=archlinux&logoColor=white&labelColor=%231793D1&color=%231793D1)


Приложение на 90% написана ИИ, в силу моего плохого знания Rust

![Claude](https://img.shields.io/badge/claude-icon?style=for-the-badge&logo=claudecode&logoColor=white&labelColor=%23D97757&color=%23D97757)
![VibeCode](https://img.shields.io/badge/vibecode-icon?style=for-the-badge&logo=OpenCode&logoColor=white&labelColor=%23262261&color=%23262261)

</div>

## Возможности

### Видео

- Все форматы и кодеки, которые поддерживают mpv и FFmpeg
- Аппаратное декодирование через VA-API
- Выбор аудиодорожек и субтитров, подключение внешних субтитров
- Выбор кодировки для старых субтитров (Windows-1251, KOI8-R)
- Продолжение с места остановки и автопереход к следующему файлу
- Информация о файле: кодек, разрешение, битрейт, пропущенные кадры
- Список видео из текущей папки

### Фото и анимации

- JPEG, PNG, GIF, WebP, AVIF, HEIC, JPEG XL, SVG, TIFF и другие через glycin
- RAW с камер (CR2, CR3, NEF, ARW, DNG, RAF и другие), PSD, XCF и ещё ряд форматов через ImageMagick в изолированной песочнице
- Масштабирование, перемещение, поворот, анимация

### Редактор фото

- Перо, маркер, стрелка и рамка; свой цвет и толщина
- Отмена и повтор действий, поворот
- Сохранение в PNG, JPEG или WebP; по умолчанию рядом с оригиналом, под именем `имя-edited`
- Перед переходом к другому файлу и закрытием приложение спрашивает про несохранённое

Рисовать — левой кнопкой мыши. Увеличенное фото двигается средней кнопкой или с зажатым `Ctrl`.

В сохранённой копии нет EXIF (даты съёмки и геометки), глубина цвета — 8 бит, а из анимации сохраняется только текущий кадр.

### Настройки

- Декодирование: режим аппаратного ускорения, потоки, деинтерлейс
- Видео: алгоритмы масштабирования, deband, тонмаппинг HDR, яркость, контраст, насыщенность, гамма
- Звук: устройство вывода, каналы, passthrough, выравнивание громкости, эквалайзер
- Субтитры: шрифт, размер, цвет, положение, предпочитаемые языки
- Свой `mpv.conf` для любых других опций mpv

### Язык интерфейса

Русский и английский. По умолчанию берётся язык системы, изменить можно в настройках на странице «Общие».

## Ограничения

- Настоящего вывода HDR нет: HDR-видео преобразуется в SDR.
- Интерполяции кадров нет.
- Открывается по одному файлу, папки пока не открываются.
- Картинки, которые идут через ImageMagick, ограничены 16 000 пикселями по стороне.

## Установка (Arch Linux, x86_64)

### Одной командой

```bash
curl -fsSL https://raw.githubusercontent.com/jalioba/PrismCodec/master/install.sh | bash
```

Скрипт соберёт пакет из исходников и установит его через `pacman`. По пути он спросит пароль `sudo` и подтверждения. Сборка занимает несколько минут.

Если хотите сначала прочитать скрипт:

```bash
curl -fsSL https://raw.githubusercontent.com/jalioba/PrismCodec/master/install.sh -o install.sh
```

```bash
less install.sh
```

```bash
bash install.sh
```

### Вручную через makepkg

```bash
git clone https://github.com/jalioba/PrismCodec.git
```

```bash
cd PrismCodec/packaging/arch
```

```bash
makepkg -si
```

### Дополнительные форматы

Для RAW, PSD, XCF и фото в формате HEIC:

```bash
sudo pacman -S --needed --asdeps imagemagick libraw libheif
```

### Обновление и удаление

Чтобы обновить приложение, запустите установку ещё раз. Удаление:

```bash
sudo pacman -R prismcodec
```

## Запуск из исходников без установки

```bash
sudo pacman -S --needed rust base-devel gtk4 libadwaita mpv glycin bubblewrap mesa
```

Если у вас уже стоит `rustup`, пакет `rust` не нужен.

```bash
git clone https://github.com/jalioba/PrismCodec.git
```

```bash
cd PrismCodec
```

```bash
cargo run --release -- путь/к/файлу
```

## Горячие клавиши(работают и в русской раскладке)

| Клавиша | Действие |
|---|---|
| `Ctrl+O` | Открыть файл |
| `Ctrl+,` | Настройки |
| `F` или двойной щелчок | Полный экран |
| `Esc` | Выйти из полного экрана |
| `Q` | Закрыть |
| `Page Up` / `Page Down` | Предыдущий / следующий файл |

В видео:

| Клавиша | Действие |
|---|---|
| `Пробел` | Пауза |
| `←` / `→` | Перемотка на 5 секунд |
| `↑` / `↓` | Громкость |
| `M` | Выключить звук |
| `I` | Информация о файле |

В фото:

| Клавиша | Действие |
|---|---|
| `←` / `→` или `Пробел` | Предыдущее / следующее фото |
| `+` / `-` | Увеличить / уменьшить |
| `0` | По размеру окна |
| `1` | Настоящий размер |
| `R` | Повернуть |
| `E` | Рисовать на фото |

В редакторе:

| Клавиша | Действие |
|---|---|
| `Ctrl+Z` | Отменить |
| `Ctrl+Y` или `Ctrl+Shift+Z` | Вернуть |
| `Ctrl+S` | Сохранить как |
| `Esc` | Закончить редактирование |

## Файлы приложения

| Путь | Что там |
|---|---|
| `~/.config/prismcodec/settings.toml` | Настройки из окна |
| `~/.config/prismcodec/mpv.conf` | Свои опции mpv |
| `~/.local/state/prismcodec/` | Запомненные позиции |

Опции из `mpv.conf` сильнее настроек из окна и применяются после перезапуска.

## Планы

- Публикация в AUR

## Лицензия

[Apache License 2.0](LICENSE)
