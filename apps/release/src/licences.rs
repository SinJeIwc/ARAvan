//! Other people's code asks to be named wherever it goes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde_json::Value;

use crate::project::{self, PROGRAM};

const OURS: &str = include_str!("../../../LICENSE");
const CODE: &str = "https://github.com/SinJeIwc/ARAvan";

const NAMES: [&str; 6] = [
    "license",
    "licence",
    "copying",
    "notice",
    "unlicense",
    "copyright",
];

pub fn gather(platform: &str) -> Result<String, String> {
    let metadata = project::metadata(&["--filter-platform", platform])?;
    let packages: HashMap<&str, &Value> = project::packages(&metadata)
        .filter_map(|package| Some((package["id"].as_str()?, package)))
        .collect();
    let line = "-".repeat(72);
    let mut list = String::new();
    // Many of them have the very same text.
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut used = used(&metadata, &packages);
    used.sort_by_key(|package| package["name"].to_string());
    for package in used {
        let word = |key: &str| package[key].as_str().unwrap_or_default();
        let name = format!("{} {}", word("name"), word("version"));
        let licence = match word("license") {
            "" => "см. ниже",
            licence => licence,
        };
        list += &format!("{name} — {licence}\n");
        let folder = Path::new(word("manifest_path")).parent();
        for text in folder.map(texts_in).unwrap_or_default() {
            texts.entry(text).or_default().push(name.clone());
        }
    }
    let ours = packages
        .values()
        .find(|package| package["name"] == PROGRAM)
        .and_then(|package| package["license"].as_str())
        .ok_or("В apps/desktop/Cargo.toml не сказано, на каких условиях отдаётся ARAvan.")?;
    // The GPL wants its text and the way to the code to go with the program.
    let mut all = format!(
        "ARAvan можно брать на условиях {ours}. Код лежит на {CODE}, а сами условия \
         здесь.\n\n{}\n\n{line}\n\nARAvan сделан из множества чужих программ. Вот они и \
         условия, на которых их отдали всем.\n\n{list}",
        OURS.trim_end()
    );
    for (text, names) in texts {
        all += &format!(
            "\n{line}\n{}\n{line}\n\n{}\n",
            names.join(", "),
            text.trim()
        );
    }
    Ok(all)
}

/// Everything of others that ends up inside the program.
fn used<'a>(metadata: &'a Value, packages: &HashMap<&'a str, &'a Value>) -> Vec<&'a Value> {
    let nodes = metadata["resolve"]["nodes"].as_array();
    let needs: HashMap<&str, &Value> = nodes
        .into_iter()
        .flatten()
        .filter_map(|node| Some((node["id"].as_str()?, node)))
        .collect();
    let program = packages
        .iter()
        .find(|(_, package)| package["name"] == PROGRAM);
    let mut ahead: Vec<&str> = program.map(|(id, _)| *id).into_iter().collect();
    let mut seen = HashSet::new();
    let mut used = vec![];
    while let Some(id) = ahead.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(package) = packages.get(id) else {
            continue;
        };
        let name = package["name"].as_str().unwrap_or_default();
        if !name.starts_with("aravan-") {
            used.push(*package);
        }
        let dependencies = needs.get(id).and_then(|node| node["deps"].as_array());
        for dependency in dependencies.into_iter().flatten() {
            let mut kinds = dependency["dep_kinds"].as_array().into_iter().flatten();
            // The others only help to build or to test.
            if kinds.any(|kind| kind["kind"].is_null()) {
                ahead.extend(dependency["pkg"].as_str());
            }
        }
    }
    used
}

fn texts_in(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let licences = files.filter(|file| {
        let name = file.file_name().to_string_lossy().to_lowercase();
        NAMES.iter().any(|start| name.starts_with(start))
    });
    let texts = licences.filter_map(|file| std::fs::read_to_string(file.path()).ok());
    texts.map(|text| text.replace("\r\n", "\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_is_named() {
        let text = gather("x86_64-pc-windows-msvc").unwrap();
        assert!(text.starts_with("ARAvan можно брать на условиях GPL-3.0-or-later"));
        let (ours, _) = text.split_once("чужих программ").unwrap();
        assert!(ours.contains("GNU GENERAL PUBLIC LICENSE"));
        assert!(ours.contains("https://github.com/SinJeIwc/ARAvan"));
        for name in ["gpui ", "iroh ", "ropus ", "rusqlite ", "kessel-video "] {
            let there = text.lines().any(|line| line.starts_with(name));
            assert!(there, "{name}");
        }
        assert!(text.contains("Apache License"));
        assert!(!text.lines().any(|line| line.starts_with("aravan-")));
        // It only puts the icon into the program.
        let builder = "embed-resource ";
        assert!(!text.lines().any(|line| line.starts_with(builder)));
    }
}
