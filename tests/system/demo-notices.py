"""Check the notices exported from the built guard image with the standalone executable."""

import platform
import tarfile
from pathlib import Path, PurePosixPath

root = Path(__file__).resolve().parents[2]
with tarfile.open(root / "bin/netguard-licenses.tar.gz", "r:gz") as archive:
    files = {str(PurePosixPath(entry.name)): entry for entry in archive if entry.isfile()}

    def contents(name):
        return archive.extractfile(files[name]).read()

    for name in ("LICENSE", "NOTICE"):
        assert contents(name) == (root / name).read_bytes(), name
    musl = "musl-1.2.5.COPYRIGHT"
    assert contents(musl) == (root / "packaging/licenses" / musl).read_bytes()
    assert b"Rich Felker" in contents(musl)
    source_notices = "musl-1.2.5.SOURCE-NOTICES"
    assert contents(source_notices) == (root / "packaging/licenses" / source_notices).read_bytes()
    assert b"src/string/aarch64/memcpy.S" in contents(source_notices)
    assert contents("rust/COPYRIGHT-library.html")
    assert f"{platform.machine()}-unknown-linux-musl".encode() in contents("rust/provenance.txt")

print("PASS guard image exports project, Rust and musl notices for the native standalone binary")
