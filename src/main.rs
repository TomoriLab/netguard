mod apparmor;
mod cli;
mod enforcement;
mod linux_identity;
mod network_policy;
mod output;
mod policy_store;
mod profile_name;
mod selinux;
mod service;
mod system_command;
mod trusted_path;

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
