# shellcheck shell=bash
# Stage the real broker. check.sh sources this with $tmp set.
cp "${CARGO_TARGET_DIR:-desktop/target}/${PROFILE:-debug}/a5os-broker" "${tmp:?}/bin/actions"
