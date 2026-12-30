# shellcheck shell=sh
# Debian adds no session directory to the XDG search path. In the A5OS
# session only, find the launchers that A5OS replaces before the stock ones.
# Sorts last, so other packages have added their own directories.
if [ "${XDG_SESSION_DESKTOP-}" = a5os ]; then
  case ":${XDG_DATA_DIRS-}:" in
    *:/usr/share/a5os:*) ;;
    *)
      export XDG_DATA_DIRS="/usr/share/a5os:${XDG_RUNTIME_DIR:+$XDG_RUNTIME_DIR/a5os-frames:}${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
      ;;
  esac
fi
