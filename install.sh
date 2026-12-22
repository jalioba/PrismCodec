#!/usr/bin/env bash
# Установка PrismCodec на Arch Linux: скачивает PKGBUILD, собирает пакет и
# ставит его через pacman. Повторный запуск обновляет приложение.
#
#   curl -fsSL https://raw.githubusercontent.com/jalioba/PrismCodec/master/install.sh | bash
set -euo pipefail

PKGBUILD_URL=https://raw.githubusercontent.com/jalioba/PrismCodec/master/packaging/arch/PKGBUILD

# Сообщения по-русски для русской локали, иначе по-английски.
t() {
  if [[ ${LC_ALL:-${LC_MESSAGES:-${LANG:-}}} == ru* ]]; then
    printf '%s' "$1"
  else
    printf '%s' "$2"
  fi
}

die() {
  printf 'PrismCodec: %s\n' "$*" >&2
  exit 1
}

# Всё внутри функции: оборвавшаяся загрузка не выполнит половину скрипта.
main() {
  [[ $EUID -ne 0 ]] || die "$(t 'запустите от обычного пользователя, без sudo' 'run as a regular user, without sudo')"
  command -v pacman >/dev/null && command -v makepkg >/dev/null ||
    die "$(t 'нужен Arch Linux или дистрибутив на его основе (pacman и makepkg)' 'Arch Linux or an Arch-based distribution is required (pacman and makepkg)')"
  [[ $(uname -m) == x86_64 ]] || die "$(t 'поддерживается только x86_64' 'only x86_64 is supported')"
  # При curl | bash на stdin лежит сам скрипт: ответы берём из терминала.
  (exec </dev/tty) 2>/dev/null || die "$(t 'нужен терминал для вопросов pacman и sudo' 'a terminal is required for pacman and sudo prompts')"

  sudo pacman -S --needed base-devel git curl </dev/tty ||
    die "$(t 'не удалось поставить инструменты сборки; если пакеты не найдены, выполните sudo pacman -Syu' 'could not install build tools; if packages are not found, run sudo pacman -Syu')"
  if command -v cargo >/dev/null; then
    RUSTUP_TOOLCHAIN=stable cargo --version >/dev/null 2>&1 ||
      die "$(t 'rustup есть, а тулчейна нет: выполните rustup default stable' 'rustup has no toolchain: run rustup default stable')"
  fi

  # Не /tmp: он в оперативной памяти, а сборка занимает гигабайты.
  local cache=${XDG_CACHE_HOME:-$HOME/.cache}
  mkdir -p "$cache"
  work=$(mktemp -d "$cache/prismcodec-build.XXXXXX")
  trap 'rm -rf "$work"' EXIT
  cd "$work"

  curl -fsSL "$PKGBUILD_URL" -o PKGBUILD || die "$(t 'не удалось скачать PKGBUILD' 'could not download PKGBUILD')"
  # Свои BUILDDIR и PKGDEST из makepkg.conf не должны уводить сборку в сторону.
  BUILDDIR=$work PKGDEST=$work SRCDEST=$work makepkg -si </dev/tty ||
    die "$(t 'сборка или установка не удалась; если пакеты не скачиваются, выполните sudo pacman -Syu' 'build or installation failed; if packages do not download, run sudo pacman -Syu')"
  printf '\n%s\n' "$(t 'Готово. Запуск: prismcodec, удаление: sudo pacman -R prismcodec' \
    'Done. Run: prismcodec, remove: sudo pacman -R prismcodec')"
}

main "$@"
