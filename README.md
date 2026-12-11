# Bitrix24 Ringtone Replacer — замена мелодии звонка в Битрикс24

[![Release](https://img.shields.io/github/v/release/RinsenCompany/Bitrix24RingtoneReplacer?label=Release)](https://github.com/RinsenCompany/Bitrix24RingtoneReplacer/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20%7C%20macOS-0284c7.svg)](https://github.com/RinsenCompany/Bitrix24RingtoneReplacer/releases)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

Бесплатная open-source утилита на Rust для **Windows 10/11** и **macOS**, которая позволяет **поменять стандартную мелодию звонка в десктопном Битрикс24 (Bitrix24 Desktop)** на любой свой аудиофайл (`.mp3`, `.wav`, `.ogg`, `.flac`).

Работает и для **входящих** (от коллег), и для **исходящих** (коллегам) звонков с интервалом опроса **~30 мс** — стандартный рингтон Bitrix24 не успевает прозвучать, а сразу после ответа мелодия мгновенно выключается и звук собеседника возвращается.

---

## Возможности
- **Быстрая реакция (~30 мс):** отслеживает живой лог Bitrix24 Desktop (`bitrix24.log`) каждые 30 мс — звонок срабатывает ещё до начала стандартного гудка.
- **Входящие и исходящие звонки:** поддержка отдельных мелодий, плавное нарастание (`Fade-in`), автостоп сразу после ответа (`WebRTC`) или отмены вызова.
- **Авто-глушение Bitrix24 на Windows:** через нативный WASAPI (`ISimpleAudioVolume::SetMute`) глушит только процессы `Bitrix24.exe` на время гудка и мгновенно возвращает звук при ответе.
- **Глобальная горячая клавиша:** `Ctrl + Alt + S` (Windows) / `Cmd + Alt + S` (macOS) для мгновенного сброса звука из любого окна.
- **Малый вес (~4.7 МБ) и изоляция GUI:** один нативный бинарник на Rust без Python/Tkinter; окна настроек и обучения открываются отдельным процессом и не влияют на стабильность фонового демона.
- **Приватность:** при включённом режиме отладки логины (`login=...`) и адреса корпоративных порталов (`*.bitrix24.*`) автоматически маскируются.

## Установка

### Windows 10/11
1. Скачайте `Bitrix24RingtoneReplacer-windows-x64.exe` (и при желании проверьте хэш по `SHA256SUMS.txt`) из раздела [Releases](https://github.com/RinsenCompany/Bitrix24RingtoneReplacer/releases).
2. Запустите файл — в системном трее появится синий колокольчик и откроется короткое обучение.
   > **Если Windows SmartScreen показал предупреждение «Неизвестный издатель»:** это стандартная реакция на новый open-source `.exe` без платной цифровой подписи. Нажмите **Подробнее** → **Выполнить в любом случае** (либо соберите `.exe` самостоятельно из исходников ниже).
3. Выберите любой `.mp3` или `.wav` файл.
4. **Лайфхак (по желанию):** в настройках самого Bitrix24 Desktop (*Настройки → Громкость по типам событий*) можно сдвинуть ползунок **«Звонки» в `0%`**, оставив «Сообщения» и «Уведомления» на `100%`. Тогда стандартный рингтон Bitrix24 гарантированно никогда не проскочит даже на долю секунды, а голос собеседника во время разговора будет слышен как обычно.

### macOS (MacBook Apple Silicon / Intel)
> **Статус:** на реальных MacBook версия **пока не тестировалась** (экспериментальная поддержка — если проверите работу на macOS, будем рады обратной связи в Issues).

1. Скачайте `Bitrix24RingtoneReplacer-macos-arm64.zip` (M1–M4) или `Bitrix24RingtoneReplacer-macos-x64.zip` (Intel) из раздела [Releases](https://github.com/RinsenCompany/Bitrix24RingtoneReplacer/releases).
2. Распакуйте `Bitrix24RingtoneReplacer.app` в `/Applications`.
   > При первом запуске неподписанного приложения: ПКМ → «Открыть» (или `xattr -cr /Applications/Bitrix24RingtoneReplacer.app`).
3. **Важно для macOS:** в отличие от Windows, macOS CoreAudio не позволяет сторонним программам программно приглушить звук отдельного приложения без виртуального аудиодрайвера. В настройках Bitrix24 Desktop (*Громкость по типам событий*) сдвиньте ползунок **«Звонки» в `0%`** — сообщения останутся со звуком, а на звонках будет играть только ваша мелодия.

## Частые вопросы (FAQ)

- **Как изменить звук звонка в Битрикс24 на Windows без прав администратора?**
  Приложение работает в портативном режиме и не требует установки — достаточно скачать `.exe` и запустить его.
- **Слышно ли собеседника сразу после ответа?**
  Да, как только в Bitrix24 запускается голосовой поток (`WebRTC`), программа в ту же миллисекунду останавливает ваш рингтон и возвращает звук `Bitrix24.exe`.
- **Можно ли поставить разные мелодии на входящий и исходящий звонок?**
  Да, в меню «Настройки...» есть отдельные поля для входящих и исходящих звонков.
- **Есть ли телеметрия или доступ к моим звонкам?**
  Нет. Приложение полностью автономно, не имеет сетевых запросов и распространяется с открытым исходным кодом под лицензией MIT.

## Сборка из исходников

```bash
# Требуется Rust 1.80+ (rustup.rs)
cargo test
cargo build --release
```

Готовый файл появится в `target/release/Bitrix24RingtoneReplacer.exe` (Windows) или `target/release/Bitrix24RingtoneReplacer` (macOS).

## Политика подписи кода (Code Signing Policy)
- Бесплатная подпись кода для open-source предоставляется [SignPath.io](https://signpath.io/), сертификат выдаётся [SignPath Foundation](https://signpath.org/).
- **Роли проекта (Committers / Reviewers / Approvers):** `RinsenCompany`.
- **Политика приватности:** приложение не отправляет никаких данных в сеть, не содержит телеметрии и работает исключительно локально с логом `bitrix24.log` и аудиосессиями Windows WASAPI / macOS CoreAudio. Официальные релизы собираются только из открытых исходников этого репозитория.

## Поддержать проект

Если программа сделала ваши рабочие созвоны приятнее — можно угостить автора кофе:

☕ **[На кофе](https://t.tb.ru/pm_short/6Zt1NekmJMA)**

---

## English Summary
**Bitrix24 Ringtone Replacer** is an open-source Rust tray application for Windows 10/11 (and experimental macOS) that replaces the default Bitrix24 Desktop incoming and outgoing call ringtones with any custom `.mp3`, `.wav`, `.ogg`, or `.flac` audio file with low-latency (~30 ms) log detection.

## Лицензия
MIT — см. [LICENSE](LICENSE).
