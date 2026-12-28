[English](README.md) · **Русский**

<p align="center">
  <img src="rust-ui/icon.png" width="88" height="88" alt="">
</p>

<h1 align="center">TMTX</h1>

<p align="center"><strong>Клиент Matrix для Linux</strong><br>
Зашифрованные чаты, локальный поиск и отправка сообщений при обрыве связи.</p>

<p align="center">
  <a href="#скачать"><strong>Скачать 0.1.0-28</strong></a> ·
  <a href="INSTALL.ru.md">Установка</a> ·
  <a href="rust-ui/README.ru.md">Руководство</a> ·
  <a href="ROADMAP.ru.md">Дорожная карта</a> ·
  <a href="https://github.com/evg-no-sudo/tmtx/issues">Обратная связь</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/chat-dark.png">
  <img src="docs/chat-light.png" alt="TMTX в Linux. Слева список чатов, справа зашифрованная переписка о походе к озеру.">
</picture>

[Светлая тема](docs/chat-light.png) · [Тёмная тема](docs/chat-dark.png) · Снимки версии 0.1.0-27 с тестовыми аккаунтами

## Скачать

**Основная версия TMTX на Rust находится в публичном бета-тестировании.** При обновлении с предыдущей версии сохраняются профиль и настройки. Имя пакета остаётся `tmtx-rust-preview`. Пакеты рассчитаны на Linux x86_64.

| Система | Пакет 0.1.0-28 |
| --- | --- |
| Linux Mint 22.x, включая 22.3 | [DEB · Ubuntu 24.04][mint22] |
| Linux Mint 27 | [DEB · Ubuntu 26.04][mint27] |
| Debian 12 и 13 | [Debian 12][deb12] · [Debian 13][deb13] |
| Arch Linux и CachyOS | [pkg.tar.zst][arch] |
| Debian 10 и 11 · для проверки совместимости | [Debian 10][deb10] · [Debian 11][deb11] |

[Проверить подпись и установить](INSTALL.ru.md) · [Выпуск и подписи](https://github.com/evg-no-sudo/tmtx/releases/tag/rust-v0.1.0-28) · [Отчёт о проверке](docs/qa/QA-0.1.0-28.ru.md)

## Первые шаги

1. Укажите HTTPS-адрес своего сервера Matrix, имя пользователя и пароль. Чтобы познакомиться с интерфейсом без входа, запустите `tmtx-rust-preview --demo`.
2. Подтвердите устройство в другом доверенном клиенте или введите ключ восстановления. История загружается в фоне. Для чтения старых сообщений нужны соответствующие ключи.
3. Выберите чат или нажмите **Ctrl+N**, чтобы найти человека по имени или Matrix ID. Там же можно создать комнату, выбрать участников и настроить доступ к истории.

## В переписке

- **Чаты и пространства.** Список показывает зашифрованные комнаты, в которые вы вступили. Можно закрепить избранные чаты и отфильтровать непрочитанные.
- **Отправка без сети.** После первой синхронизации можно продолжать писать при обрыве связи. Часы означают ожидание сервера, ✓ — сервер принял сообщение, ✓✓ — хотя бы один собеседник публично отметил его прочитанным. В сохранённом профиле очередь переживает перезапуск.
- **Поиск и история.** `Ctrl+F` ищет в чате, `Ctrl+Shift+F` — в выбранных чатах. Поиск работает локально по загруженной переписке. Кнопка «Вся история» загружает доступные страницы открытого чата.
- **Текст и медиа.** Ответы, пересылка, правки, реакции, Markdown и спойлеры. Файлы и снимки экрана можно вставлять через `Ctrl+V`. Аудио и видео воспроизводятся прямо в чате.
- **Рабочий стол.** Шесть цветовых схем в светлом и тёмном вариантах, уведомления без текста переписки и счётчик в системном трее.

## Что важно знать

**Приватность.** По умолчанию участники видят ваши отметки прочтения. Изменить это можно в разделе «Настройки → Уведомления → Делиться отметками прочтения». Реакции передаются открыто. Сервер видит автора, эмодзи и идентификатор сообщения.

**Ограничения беты.** Сохраняется один профиль. Во временном сеансе при закрытии приложения теряются неотправленные сообщения. Звонки через MatrixRTC и Element Classic открываются в браузере и пока экспериментальны. Для первого знакомства рекомендуем тестовый аккаунт. Сохраните ключ восстановления и доступ к доверенному устройству.

## Проект

- [Руководство пользователя](rust-ui/README.ru.md) · [План развития и известные проблемы](ROADMAP.ru.md) · [Сборка и участие](CONTRIBUTING.ru.md)
- [Предыдущая версия на Qt](docs/qt/QT.ru.md) основана на [TeleMatrix](https://github.com/gecka/TeleMatrix). Клиенты можно установить рядом. Профили раздельные. Для переноса истории см. [импорт ключей из Qt и Element Desktop](rust-ui/README.ru.md#перенос-истории-из-tmtx-qt-и-element-desktop).
- Клиент на Rust использует eframe и Matrix Rust SDK. Лицензия [GPL-3.0-or-later](rust-ui/LICENSE). [Сторонние компоненты](rust-ui/README.ru.md#сторонние-компоненты) · [Уведомления для Qt](src/THIRD_PARTY_NOTICES.md).

[mint22]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-ubuntu24.04_amd64.deb
[mint27]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-ubuntu26.04_amd64.deb
[deb12]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian12_amd64.deb
[deb13]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian13_amd64.deb
[deb10]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian10_amd64.deb
[deb11]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview_0.1.0-28-debian11_amd64.deb
[arch]: https://github.com/evg-no-sudo/tmtx/releases/download/rust-v0.1.0-28/tmtx-rust-preview-0.1.0-28-x86_64.pkg.tar.zst
