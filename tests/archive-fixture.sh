#!/usr/bin/env bash
# Shared by the archive tests. Source it from a private directory that holds a copy
# of the release tools. Every package is an empty stand-in.
arch=$(dpkg --print-architecture)
: "${tmp:?Set tmp to a private directory first}"
reject() { # MESSAGE COMMAND...
  local expected=$1
  shift
  if "$@" >rejected 2>&1; then echo "Unexpected success: $*" >&2; exit 1; fi
  grep -Fq -- "$expected" rejected || { cat rejected >&2; exit 1; }
}
make_deb() { # DIRECTORY FILENAME PACKAGE VERSION ARCHITECTURE [FIELD]
  local tree
  tree=$(mktemp -d -p "$tmp")
  mkdir "$tree/DEBIAN"
  printf '%s\n' "Package: $3" "Version: $4" "Architecture: $5" \
    'Maintainer: Test <test@a5os.invalid>' "${6:-Section: misc}" 'Description: Empty fixture' >"$tree/DEBIAN/control"
  mkdir -p "$1"
  SOURCE_DATE_EPOCH=0 dpkg-deb --root-owner-group -Znone --build "$tree" "$1/$2" >/dev/null
  rm -r "$tree"
}
sums() { (cd dist && LC_ALL=C && sha256sum ./*.deb >SHA256SUMS); }
build_fixture() { # VERSION [PACKAGE REVISION]. Fill dist/ for the current VERSION.
  rm -rf dist
  local file name rest revision arch
  while read -r file; do
    name=${file%%_*} rest=${file#*_} arch=${file##*_}
    revision=${rest%_*}
    if [[ -n ${2:-} && $name == "$2" ]]; then revision=$3
    elif [[ $name == a5os-* && ! $name =~ ^a5os-(sculta|nvidia)$ ]]; then revision=$1; fi
    make_deb dist "$file" "$name" "$revision" "${arch%.deb}"
  done < <(./a5os filename)
  sums
}
client() { # DIRECTORY SOURCE. Prepare a private APT that knows one source.
  mkdir -p "$1"/{lists/partial,cache/archives/partial,empty}
  cp "$2" "$1/a5os.sources"
  : >"$1/status"
  cat >"$1/apt.conf" <<CONF
Dir::Etc::parts "$1/empty";
Dir::Etc::main "/dev/null";
Dir::Etc::sourceparts "$1/empty";
Dir::Etc::preferencesparts "$1/empty";
Dir::Etc::sourcelist "$1/a5os.sources";
Dir::State::lists "$1/lists";
Dir::State::status "$1/status";
Dir::Cache "$1/cache";
Acquire::Languages "none";
APT::Sandbox::User "";
CONF
  APT_CONFIG="$1/apt.conf" apt-get -qq --error-on=any update >&2
}
