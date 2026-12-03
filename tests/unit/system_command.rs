use super::{require_elf, trusted_executable};

#[test]
fn rejects_an_nft_override_from_an_untrusted_directory() {
    let directory = std::env::temp_dir().join(format!(
        "netguard-untrusted-nft-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let executable = directory.join("nft");
    std::fs::write(&executable, b"#!/bin/sh\nexit 0\n").unwrap();

    let result = trusted_executable("nft", &executable);
    std::fs::remove_file(&executable).unwrap();
    std::fs::remove_dir(&directory).unwrap();

    assert!(result.is_err());
}

#[test]
fn rejects_a_script_before_it_can_select_an_untrusted_interpreter() {
    let directory = std::env::temp_dir().join(format!(
        "netguard-nft-script-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let executable = directory.join("nft");
    std::fs::write(&executable, b"#!/tmp/untrusted/interpreter\n").unwrap();

    let result = require_elf("nft", &std::fs::File::open(&executable).unwrap());
    std::fs::remove_file(&executable).unwrap();
    std::fs::remove_dir(&directory).unwrap();

    assert!(result.unwrap_err().to_string().contains("ELF binary"));
}
