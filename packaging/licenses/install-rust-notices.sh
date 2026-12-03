#!/bin/sh
set -eu
export LC_ALL=C

die() { printf 'Rust notices: %s\n' "$*" >&2; exit 1; }
[ "$#" -eq 2 ] || die "usage: $0 debian|rpm|rustup DESTDIR"
format=$1
dest=$2
compiler=${RUSTC:-rustc}
version=$("$compiler" -vV)
sysroot=$("$compiler" --print sysroot)
libdir=$("$compiler" --print target-libdir)
release=$(printf '%s\n' "$version" | sed -n 's/^release: //p')
[ -n "$release" ] || die "rustc did not report a release"
set -- "$libdir"/libstd-*.rlib
[ "$#" -eq 1 ] && [ -f "$1" ] || die "expected one standard library in $libdir"
stdlib=$1
mkdir -p "$dest"
dest=$(cd "$dest" && pwd -P)

require_text() {
    grep -Fqi -- "$2" "$1" || die "missing '$2' in $1"
}

case $format in
    debian)
        doc=/usr/share/doc/libstd-rust-dev/copyright
        package=$(dpkg-query -S "$stdlib" | sed -n 's/: \/.*//p')
        case $package in libstd-rust-dev|libstd-rust-dev:*) ;; *) die "unknown Debian owner of $stdlib" ;; esac
        source=$(dpkg-query -W -f='${source:Package} ${source:Version}' "$package")
        compiler_source=$(dpkg-query -W -f='${source:Package} ${source:Version}' rustc)
        [ "$source" = "$compiler_source" ] || die "compiler and libstd Debian sources differ"
        package_version=${source#* }
        case ${package_version#*:} in "$release"|"$release"[-+~]*) ;; *) die "Rust $release does not match $source" ;; esac
        require_text "$doc" 'Rust Project'
        require_text "$doc" 'Permission is hereby granted'
        for crate in addr2line gimli miniz_oxide rustc-demangle; do
            require_text "$doc" "vendor/$crate-*/*"
        done
        # Debian supplies the common license texts through the essential base-files package.
        grep -oE '/usr/share/common-licenses/[a-zA-Z0-9.+-]+' "$doc" | sort -u |
        while IFS= read -r license; do
            [ -s "$license" ] || die "missing Debian common license $license"
        done
        cp "$doc" "$dest/rust-copyright"
        ;;
    rpm|rustup)
        doc="$sysroot/share/doc/rust"
        library="$doc/COPYRIGHT-library.html"
        all="$doc/COPYRIGHT.html"
        require_text "$library" 'The Rust Standard Library'
        require_text "$library" 'Out-of-tree dependencies'
        require_text "$doc/licenses/MIT.txt" 'Permission is hereby granted'
        require_text "$doc/licenses/Apache-2.0.txt" 'Apache License'
        if [ "$format" = rpm ]; then
            source=$(rpm -qf --qf '%{SOURCERPM}' "$stdlib")
            vendor=/usr/share/licenses/rust-std-static/cargo-vendor.txt
            root="$sysroot/lib/rustlib/src/rust/library"
            for file in "$library" "$all" "$vendor" "$root/backtrace/LICENSE-MIT" \
                    /usr/share/licenses/rust/LICENSE-MIT; do
                [ "$(rpm -qf --qf '%{SOURCERPM}' "$file")" = "$source" ] ||
                    die "Rust RPM source mismatch for $file"
            done
            [ "$(rpm -qf --qf '%{VERSION}' "$stdlib")" = "$release" ] ||
                die "libstd RPM differs from Rust $release"

            # AlmaLinux's generated HTML inventories omit vendored crate notices.
            # Preserve license files from rust-src with their original library paths.
            mkdir -p "$dest/library"
            (cd "$root" && find . -type f \( -iname 'licen[sc]e*' -o -iname 'copying*' \
                -o -iname 'copyright*' -o -iname 'notice*' -o -iname 'unlicense*' \
                -o -iname 'authors*' \) -exec cp --parents -t "$dest/library" -- {} +)
            for crate in addr2line gimli miniz_oxide rustc-demangle; do
                require_text "$vendor" "$crate v"
            done
            while read -r crate crate_version extra; do
                [ -n "$crate" ] || continue
                [ -z "$extra" ] || die "unexpected entry in $vendor"
                case "$crate:$crate_version" in *[!a-zA-Z0-9_+.:~-]*|*:|*:[!v]*) die "invalid entry in $vendor" ;; esac
                dir="$dest/library/vendor/$crate-${crate_version#v}"
                found=false
                for notice in "$dir"/LICENSE* "$dir"/LICENCE* "$dir"/COPYING* "$dir"/UNLICENSE*; do
                    if [ -s "$notice" ]; then found=true; break; fi
                done
                "$found" || die "missing permission notice for $crate $crate_version"
            done < "$vendor"
            cp "$vendor" "$dest/cargo-vendor.txt"
            cp /usr/share/licenses/rust/LICENSE-MIT "$dest/LICENSE-MIT"
        else
            # Supplement the library-only inventory with upstream's complete release
            # inventory since some releases omit backtrace crates from the former.
            for crate in addr2line gimli miniz_oxide rustc-demangle; do
                require_text "$all" "https://crates.io/crates/$crate/"
            done
            require_text "$library" 'Permission is hereby granted'
            require_text "$all" 'Permission is hereby granted'
            source="Rust upstream sysroot $release"
        fi
        cp "$library" "$dest/COPYRIGHT-library.html"
        gzip -n -c "$all" > "$dest/COPYRIGHT.html.gz"
        mkdir -p "$dest/licenses"
        cp "$doc"/licenses/*.txt "$dest/licenses/"
        ;;
    *) die "unsupported Rust distribution: $format" ;;
esac

{
    printf 'Rust standard library redistribution notices\n'
    printf 'Source: %s\n\n%s\n\n' "$source" "$version"
    printf 'The source toolchain inventories may include components outside this executable.\n'
    printf 'SHA-256 of the standard library archive supplied to the linker:\n'
    (cd "$libdir" && sha256sum "./${stdlib##*/}")
} > "$dest/provenance.txt"
