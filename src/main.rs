mod apparmor;
mod cli;
mod enforcement;
mod linux_identity;
mod network_policy;
mod policy_store;
mod profile_name;
mod selinux;

use std::process::ExitCode;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    match cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("netguard: {error}");
            ExitCode::FAILURE
        }
    }
}
