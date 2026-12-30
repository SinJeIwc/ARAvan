//! The firewall of Windows.

use std::thread::sleep;
use std::time::{Duration, Instant};

use winsafe::{HKEY, RegistryValue, SHELLEXECUTEINFO, SysResult, co};

use super::rules::{Rules, about, script};
use super::{Firewall, Passed};

const RULES: &str =
    r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";

/// PowerShell needs a few seconds, and more on a busy computer.
const PATIENCE: Duration = Duration::from_secs(30);

pub struct Defender;

impl Firewall for Defender {
    fn is_shut(&self) -> bool {
        rules().is_some_and(|(_, rules)| !rules.against.is_empty())
    }

    fn pass(&self) -> Passed {
        let Some((program, rules)) = rules() else {
            return Passed::Failed;
        };
        let Some(script) = script(&program, &rules) else {
            return Passed::Failed;
        };
        match run_as_administrator(&script) {
            Ok(()) => {}
            Err(co::ERROR::CANCELLED) => return Passed::Refused,
            Err(e) => {
                tracing::warn!("cannot ask for the rights of an administrator: {e}");
                return Passed::Failed;
            }
        }
        // Nobody tells when it is done, but the rules can be read again.
        let until = Instant::now() + PATIENCE;
        while Instant::now() < until {
            if !self.is_shut() {
                return Passed::Yes;
            }
            sleep(Duration::from_millis(300));
        }
        Passed::Failed
    }
}

/// Our program and what is said about it.
fn rules() -> Option<(String, Rules)> {
    let program = std::env::current_exe().ok()?;
    let program = program.to_str()?.to_owned();
    match read() {
        Ok(rules) => Some((program.clone(), about(&program, rules))),
        Err(e) => {
            tracing::warn!("cannot read the rules of the firewall: {e}");
            None
        }
    }
}

fn read() -> SysResult<Vec<(String, String)>> {
    let options = co::REG_OPTION::default();
    let key = HKEY::LOCAL_MACHINE.RegOpenKeyEx(Some(RULES), options, co::KEY::READ)?;
    let names = key.RegEnumValue()?.collect::<SysResult<Vec<_>>>()?;
    let rules = names.into_iter().filter_map(|(name, _)| {
        // Another program may have just taken it away.
        match key.RegQueryValueEx(Some(&name)) {
            Ok(RegistryValue::Sz(text)) => Some((name, text)),
            _ => None,
        }
    });
    Ok(rules.collect())
}

/// Windows shows its own window and waits for the answer of the person.
fn run_as_administrator(script: &str) -> SysResult<()> {
    let system = winsafe::GetSystemDirectory()?;
    let shell = format!(r"{system}\WindowsPowerShell\v1.0\powershell.exe");
    let script = format!("-NoProfile -NonInteractive -Command \"{script}\"");
    winsafe::ShellExecuteEx(&SHELLEXECUTEINFO {
        verb: Some("runas"),
        file: &shell,
        parameters: Some(&script),
        show: co::SW::HIDE,
        // The thread may end right after it.
        mask: co::SEE_MASK::NOASYNC,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Windows has hundreds of them.
    #[test]
    fn rules_can_be_read_without_any_rights() {
        let rules = read().unwrap();
        assert!(rules.iter().any(|(_, text)| text.contains("|Dir=In|")));
    }
}
