// Linux defines open(2) flags in the target architecture's UAPI fcntl.h.
const DIRECTORY_FLAGS: (i32, i32) = if cfg!(any(
    target_arch = "aarch64",
    target_arch = "arm",
    target_arch = "m68k",
    target_arch = "powerpc",
    target_arch = "powerpc64"
)) {
    (0o40000, 0o100000)
} else {
    (0o200000, 0o400000)
};
pub(crate) const DIRECTORY: i32 = DIRECTORY_FLAGS.0;
pub(crate) const NOFOLLOW: i32 = DIRECTORY_FLAGS.1;

pub(crate) const NONBLOCK: i32 = if cfg!(any(
    target_arch = "mips",
    target_arch = "mips64",
    target_arch = "mips32r6",
    target_arch = "mips64r6"
)) {
    0x80
} else if cfg!(any(target_arch = "sparc", target_arch = "sparc64")) {
    0x4000
} else {
    0o4000
};
