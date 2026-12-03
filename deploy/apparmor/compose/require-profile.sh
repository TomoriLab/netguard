#!/bin/sh
set -eu
expected="$1 (enforce)"
shift
label_path=/proc/self/attr/apparmor/current
if [ ! -e "$label_path" ]; then
    label_path=/proc/self/attr/current
fi
label=
IFS= read -r label < "$label_path" || :
if [ "$label" != "$expected" ]; then
    printf 'Required AppArmor label "%s", observed "%s"\n' "$expected" "$label" >&2
    exit 1
fi
exec "$@"
