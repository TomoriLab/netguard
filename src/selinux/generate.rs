use crate::Result;

pub(crate) const USAGE: &str = "generate selinux guard [--name NAME | -o FILE]";

pub(crate) fn render(args: &[String]) -> Result<String> {
    match args {
        [role] if role == "guard" => {
            Ok(include_str!("../../deploy/selinux/netguard_guard.cil").to_owned())
        }
        _ => Err(USAGE.into()),
    }
}
