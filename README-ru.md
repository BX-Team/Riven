<div align="center">

<img src="assets/brand/riven-128.png" width="128" height="128" alt="Логотип Riven" />

# Riven

Нативный лаунчер Minecraft и инструменты для модпаков на чистом Rust: ставьте, обновляйте и собирайте паки в одном приложении или в терминале.

[English](README.md) · **Русский**

[![discord](https://cdn.jsdelivr.net/npm/@intergrav/devins-badges@3/assets/cozy/social/discord-plural_vector.svg)](https://discord.gg/qNyybSSPm5)
[![github](https://cdn.jsdelivr.net/npm/@intergrav/devins-badges@3/assets/cozy/available/github_vector.svg)](https://github.com/BX-Team/Riven)
[![documentation](https://cdn.jsdelivr.net/npm/@intergrav/devins-badges@3/assets/cozy/documentation/generic_vector.svg)](https://bxteam.org/docs/riven)

</div>

## 🖼️ Как выглядит

**[Попробуйте в браузере](https://bxteam.org/ru/riven)** — на странице проекта есть рабочее демо лаунчера, которое целиком запускается в браузере. Можно посмотреть инстансы, добавить моды, сменить тему и нажать «Играть».

<table>
  <tr>
    <td width="50%"><img src=".github/showcase/showcase-instance.png" alt="Инстансы и моды" /></td>
    <td width="50%"><img src=".github/showcase/showcase-modrinth.png" alt="Модпаки с Modrinth" /></td>
  </tr>
</table>

## ✨ Возможности

- **Лаунчер** — инстансы, аккаунты Microsoft и офлайн-аккаунты, автоматическая установка Java, Vanilla / Fabric / Quilt / NeoForge / Forge, логи и отчёты о вылетах.
- **Модпаки по ссылке** — модпаки с Modrinth, `.mrpack`, экспорт из Prism и паки Riven; пак сам обновляется перед каждым запуском.
- **Свой формат паков** — один `riven.json` с закреплёнными версиями и хешами, который редактируется через CLI.
- **Источники** — Modrinth, GitHub Releases, прямые ссылки и локальные файлы; Riven подбирает зависимости и проверяет конфликты.
- **Быстрые и безопасные обновления** — каналы релизов, крошечный файл-указатель с проверкой по ETag, загрузка файлов по хешу, подписи ed25519.
- **Создание паков в CLI** — контент, группы, релизы и подписи, а ещё `riven test`, чтобы сыграть в пак в текущем виде прямо в инстансе лаунчера.
- **Серверы и Nix** — `riven install --side server` без графического интерфейса и библиотека Nix, которая собирает пак без fixed-output-хеша.

## 📦 Установка

[![Скачать для Windows](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/download-for-windows.svg)](https://github.com/BX-Team/Riven/releases/latest/download/Riven-Setup-x86_64.exe)
[![Портативная версия для Windows](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/portable-for-windows.svg)](https://github.com/BX-Team/Riven/releases/latest/download/riven-x86_64-windows.zip)
[![Скачать для macOS](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/download-for-macos.svg)](https://github.com/BX-Team/Riven/releases/latest/download/Riven-macos.dmg)
[![AppImage для Linux](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/appimage-for-linux.svg)](https://github.com/BX-Team/Riven/releases/latest/download/Riven-x86_64.AppImage)
[![Пакет для Debian и Ubuntu](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/package-for-debian.svg)](https://github.com/BX-Team/Riven/releases/latest/download/riven-amd64.deb)
[![Пакет для Fedora](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/package-for-fedora.svg)](https://github.com/BX-Team/Riven/releases/latest/download/riven-x86_64.rpm)
[![Пакет для Arch Linux](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/package-for-arch.svg)](https://github.com/BX-Team/Riven/releases/latest/download/riven-x86_64.pkg.tar.zst)
[![Запустить через Nix](https://raw.githubusercontent.com/NONPLAYT/badges/refs/heads/master/run-with-nix.svg)](#nix)

**Linux на ARM64:** [AppImage](https://github.com/BX-Team/Riven/releases/latest/download/Riven-aarch64.AppImage) · [.deb](https://github.com/BX-Team/Riven/releases/latest/download/riven-arm64.deb) · [.rpm](https://github.com/BX-Team/Riven/releases/latest/download/riven-aarch64.rpm). Все файлы всех версий лежат на [странице релизов](https://github.com/BX-Team/Riven/releases).

Приложение для macOS не нотаризовано: в первый раз откройте его через правый клик → «Открыть».

Для серверов есть архивы `riven-cli-<arch>-<os>`: в них только CLI, без графического интерфейса и его библиотек:

```bash
riven install --side server --dir /srv/mc --headless gh:owner/pack
```

Лаунчер обновляется сам из GitHub Releases («Настройки» → «О программе»), CLI — командой `riven self-update`. Если Riven установлен из пакетного менеджера или через Nix, обновляйте его там же.

## ⌨️ CLI

`riven` без аргументов открывает лаунчер, а с подкомандой работает в терминале.

```bash
riven init --mc 1.21.1 --loader neoforge   # новый riven.json
riven add sodium                           # вместе с зависимостями
riven update --dry-run                     # посмотреть, что обновится
riven migrate                              # последние Minecraft, загрузчик и контент
riven build --channel stable               # подписанный релиз в dist/
riven deploy                               # dist/ → GitHub Pages
```

Все команды описаны в [документации](https://bxteam.org/docs/riven) (на английском).

<a id="nix"></a>

## ❄️ Nix

Запустить лаунчер без установки:

```bash
nix run --accept-flake-config github:BX-Team/Riven/v1.3.2
```

Релизы собираются для `x86_64-linux` и `aarch64-linux` и загружаются в Cachix, поэтому версия с тегом скачивается, а не компилируется. `--accept-flake-config` разрешает Nix брать кэш, указанный во flake, но только если вы доверенный пользователь Nix (`trusted-users`); иначе Nix пропустит кэш и начнёт компилировать. Без тега Nix возьмёт `master`: его может ещё не быть в Cachix, и тогда он соберётся из исходников.

Чтобы кэш работал в любом случае, добавьте его в систему:

```nix
nix = {
  settings = {
    substituters = [
      "https://bx-team.cachix.org"
    ];
    trusted-public-keys = [
      "bx-team.cachix.org-1:tnGNc1rsS8QOav+VGxXCZzf/Y0/SGchOwVCCBA/eG6E="
    ];
  };
};
```

Во flake есть `packages.<system>.riven` и `riven-cli`, а также `lib.mkModpack`: она превращает репозиторий пака в моды и конфиги для сервера. Каждый файл — отдельный `fetchurl`, `packHash` не нужен:

```nix
modpack = riven.lib.mkModpack {
  inherit pkgs;
  src = ./.;
  side = "server";
  groups.velocity = true;
};
```

## 🔨 Сборка из исходников

Riven — одно приложение на чистом Rust и [gpui](https://github.com/zed-industries/zed). Нужен тулчейн, закреплённый в `rust-toolchain.toml`.

```bash
git clone https://github.com/BX-Team/Riven.git
cd Riven
cargo run                                        # лаунчер и CLI
cargo run --no-default-features --features cli   # только CLI
cargo build --release                            # target/release/riven
```

На **Linux** лаунчеру нужны ещё системные библиотеки gpui (Wayland, X11, xkbcommon, Vulkan, fontconfig). Проще всего запустить `nix develop`.

## 🤝 Участие

Идеи, сообщения об ошибках и пулл-реквесты ждём в [Issues](https://github.com/BX-Team/Riven/issues) и в [Discord](https://discord.gg/qNyybSSPm5).

## ⚖️ Лицензия

Проект распространяется по лицензии GPL-3.0-or-later, подробности — в файле [LICENSE](LICENSE).

## 💛 Благодарности

- [zed-industries/zed](https://github.com/zed-industries/zed): здесь живёт [gpui](https://www.gpui.rs), UI-фреймворк с отрисовкой на GPU, на котором построен Riven.
- [BX-Team/moonglass](https://github.com/BX-Team/moonglass): наша дизайн-система для gpui, от неё у Riven внешний вид.
- [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit): GPUI Base, на которой держится поведение moonglass: ввод текста, всплывающие панели, фокус, полосы прокрутки.
- [Modrinth](https://modrinth.com): платформа с контентом, где Riven ищет моды и паки и откуда их ставит.
