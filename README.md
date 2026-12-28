# KomaruGram на Rust

Клиент Telegram для Windows x64 с видом Telegram Desktop, AyuGram и materialgram, полностью на Rust и без Qt. Окно рисует [GPUI](https://www.gpui.rs), за сеть пока отвечает [TDLib](https://github.com/tdlib/td).

Работа ещё идёт, часть функций не готова.

## Что где

- `Telegram/rust/komaru_desktop` – сам клиент, сборка и запуск описаны в его [README](Telegram/rust/komaru_desktop/README.md).
- `Telegram/rust/komaru_style` – стили, темы и иконки, читает их из исходников Telegram Desktop при сборке.
- `Telegram/rust/komaru_calls` – звук и звонки.
- `Telegram/rust/komaru_lottie` – анимированные стикеры на rlottie.
- `Telegram/rust/komaru_core`, `komaru_tools` – прокси, шифрование и служебные программы.
- `Telegram/Resources`, `Telegram/SourceFiles`, `Telegram/lib_ui` – только те файлы оригинала, без которых клиент не соберётся: стили, иконки, темы, шрифты, эмодзи и программа обновления.

## Лицензия

GPLv3 с исключением для OpenSSL, см. [LICENSE](LICENSE) и [LEGAL](LEGAL). Основано на [Telegram Desktop](https://github.com/telegramdesktop/tdesktop), [AyuGram](https://github.com/AyuGram/AyuGramDesktop) и [materialgram](https://github.com/kukuruzka165/materialgram).
