//! The rules of the Windows firewall, as they are kept in the registry. Anybody
//! may read them, and the words there are the same in every language.

use std::collections::HashMap;

const UDP: &str = "17";

/// What the rules say about friends who write to one program first.
#[derive(Default, PartialEq, Debug)]
pub struct Rules {
    /// Those that forbid it.
    pub against: Vec<String>,
    /// There is one that lets them.
    pub lets_in: bool,
}

/// Every rule has a name of its own and a text like
/// `v2.10|Action=Block|Active=TRUE|Dir=In|Protocol=17|App=C:\aravan.exe|`.
pub fn about(program: &str, rules: impl IntoIterator<Item = (String, String)>) -> Rules {
    let program = program.to_lowercase();
    let mut found = Rules::default();
    for (name, text) in rules {
        let parts = text.split('|').filter_map(|part| part.split_once('='));
        let parts: HashMap<_, _> = parts.collect();
        let is = |part, value: &str| parts.get(part) == Some(&value);
        let app = parts.get("App").map(|app| expand(app).to_lowercase());
        if app.as_ref() != Some(&program) || !is("Active", "TRUE") || !is("Dir", "In") {
            continue;
        }
        if is("Action", "Block") {
            found.against.push(name);
        } else if is("Protocol", UDP) || !parts.contains_key("Protocol") {
            found.lets_in = true;
        }
    }
    found
}

/// Windows writes `%ProgramFiles%` instead of the folder.
fn expand(path: &str) -> String {
    let mut whole = String::new();
    let mut rest = path;
    while let Some((before, after)) = rest.split_once('%') {
        whole += before;
        rest = after;
        let folder = after.split_once('%').and_then(|(name, after)| {
            let folder = std::env::var(name).ok()?;
            Some((folder, after))
        });
        match folder {
            Some((folder, after)) => {
                whole += &folder;
                rest = after;
            }
            None => whole.push('%'),
        }
    }
    whole + rest
}

/// What PowerShell has to do with the rights of an administrator. `None` if the
/// names are too strange to be put there safely.
pub fn script(program: &str, rules: &Rules) -> Option<String> {
    let names: Option<Vec<_>> = rules.against.iter().map(|name| quote(name)).collect();
    let (names, program) = (names?.join(","), quote(program)?);
    let allow = match rules.lets_in {
        true => String::new(),
        false => format!(
            "New-NetFirewallRule -DisplayName ARAvan -Direction Inbound -Action Allow \
             -Protocol UDP -Program {program} | Out-Null; "
        ),
    };
    Some(format!(
        "$ErrorActionPreference = 'Stop'; {allow}$against = @({names}); \
         Get-NetFirewallRule -PolicyStore PersistentStore | \
         Where-Object {{ $against -contains $_.Name }} | Remove-NetFirewallRule"
    ))
}

fn quote(text: &str) -> Option<String> {
    let mut quoted = String::from("'");
    for letter in text.chars() {
        match letter {
            // It would end the whole command.
            '"' => return None,
            _ if letter.is_control() => return None,
            '\'' | '‘' | '’' | '‚' | '‛' => quoted.extend([letter, letter]),
            _ => quoted.push(letter),
        }
    }
    Some(quoted + "'")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &str = r"C:\Users\Аня\AppData\Local\Programs\ARAvan\aravan.exe";

    fn rule(name: &str, text: &str) -> (String, String) {
        (name.into(), text.into())
    }

    fn block(protocol: u8, app: &str) -> String {
        format!(
            "v2.10|Action=Block|Active=TRUE|Dir=In|Protocol={protocol}|Profile=Public|App={app}|\
             Name=aravan.exe|Desc=aravan.exe|"
        )
    }

    #[test]
    fn rules_against_us_are_found() {
        // Windows does not care about the size of letters.
        let app = r"C:\users\аня\appdata\local\programs\aravan\aravan.exe";
        let rules = [
            rule("tcp", &block(6, app)),
            rule("udp", &block(17, app)),
            rule("another", &block(17, r"C:\Games\aravan.exe")),
            rule("off", &block(17, app).replace("TRUE", "FALSE")),
            rule("out", &block(17, app).replace("Dir=In", "Dir=Out")),
            rule(
                "port",
                "v2.10|Action=Block|Active=TRUE|Dir=In|Protocol=17|LPort=5353|",
            ),
            rule("broken", "||App|=|"),
        ];
        let against = vec!["tcp".to_string(), "udp".into()];
        let lets_in = false;
        assert_eq!(about(PROGRAM, rules), Rules { against, lets_in });
    }

    #[test]
    fn permission_is_noticed() {
        let allow = |protocol| block(protocol, PROGRAM).replace("Block", "Allow");
        let lets_in = |text: String| about(PROGRAM, [rule("allow", &text)]).lets_in;
        assert!(lets_in(allow(17)));
        assert!(!lets_in(allow(6)), "we talk over UDP");
        assert!(lets_in(allow(17).replace("Protocol=17|", "")), "everything");
        assert!(!lets_in(block(17, PROGRAM)));
    }

    #[test]
    fn folders_of_the_system_have_short_names() {
        let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let program = format!(r"{root}\aravan.exe");
        let rules = [rule("udp", &block(17, r"%CARGO_MANIFEST_DIR%\aravan.exe"))];
        assert_eq!(about(&program, rules).against, ["udp"]);
        let strange = r"%no such folder%\100%\aravan.exe";
        let rules = [rule("udp", &block(17, strange))];
        assert_eq!(about(strange, rules).against, ["udp"]);
    }

    #[test]
    fn only_rules_against_us_are_taken_away() {
        let rules = |against: &[&str], lets_in| Rules {
            against: against.iter().map(|name| (*name).into()).collect(),
            lets_in,
        };
        let text = script(PROGRAM, &rules(&["TCP {1}", "UDP {2}"], false)).unwrap();
        assert!(text.contains("-contains $_.Name"), "{text}");
        assert!(text.contains("@('TCP {1}','UDP {2}')"), "{text}");
        assert!(text.contains(&format!("-Program '{PROGRAM}'")), "{text}");
        assert!(text.contains("-Protocol UDP"), "{text}");
        let text = script(PROGRAM, &rules(&["UDP {2}"], true)).unwrap();
        assert!(
            !text.contains("New-NetFirewallRule"),
            "one is enough: {text}"
        );
    }

    #[test]
    fn name_cannot_become_a_command() {
        let rules = |name: &str| Rules {
            against: vec![name.into()],
            lets_in: false,
        };
        // PowerShell takes the pretty ones for quotes too.
        let text = script(r"C:\d'Arc’s\a.exe", &rules("x'); calc; ('")).unwrap();
        assert!(text.contains(r"'C:\d''Arc’’s\a.exe'"), "{text}");
        assert!(text.contains("@('x''); calc; (''')"), "{text}");
        for name in ["a\" -File b", "a\nb"] {
            assert_eq!(script(PROGRAM, &rules(name)), None);
        }
    }
}
