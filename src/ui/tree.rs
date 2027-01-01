use crate::ui::term::colour;
use ratatui::crossterm::style::Stylize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub enum Change {
    Created,
    Updated(String),
    Listed(Vec<Item>),
}

#[derive(Clone)]
pub struct Item {
    pub path: Vec<String>,
    pub description: String,
    pub removed: bool,
}

fn mark(change: &Change) -> String {
    match change {
        Change::Created => added(),
        Change::Updated(_) | Change::Listed(_) => match colour() {
            false => "~ ".to_string(),
            true => format!("{} ", "~".yellow()),
        },
    }
}

fn added() -> String {
    match colour() {
        false => "+ ".to_string(),
        true => format!("{} ", "+".green()),
    }
}

fn removed() -> String {
    match colour() {
        false => "- ".to_string(),
        true => format!("{} ", "-".red()),
    }
}

#[derive(Default)]
struct Node {
    children: BTreeMap<String, Self>,
    dir: bool,
    change: Option<Change>,
}

pub fn print(
    label: &str,
    wrote: &[(PathBuf, Change)],
    describe: fn(&Path, Option<&Change>) -> String,
) {
    let mut lines = Vec::new();
    walk(&of(wrote), Path::new(""), "", describe, &mut lines);
    println!("\n{label}/");
    for (shown, said) in &lines {
        match said.is_empty() {
            true => println!("{shown}"),
            false => println!("{shown}  {}", phrase(said)),
        }
    }
}

fn phrase(said: &str) -> String {
    match colour() {
        false => said.to_string(),
        true => said.dim().to_string(),
    }
}

fn of(wrote: &[(PathBuf, Change)]) -> Node {
    let mut tree = Node::default();
    for (path, change) in wrote {
        let parts: Vec<_> = path
            .components()
            .filter(|part| !matches!(part, std::path::Component::CurDir))
            .collect();
        let depth = parts.len();
        let mut node = &mut tree;
        for (at, part) in parts.into_iter().enumerate() {
            node = node
                .children
                .entry(part.as_os_str().to_string_lossy().into_owned())
                .or_default();
            node.dir |= at + 1 < depth;
            if at + 1 == depth {
                node.change = Some(change.clone());
            }
        }
    }
    tree
}

fn walk(
    node: &Node,
    at: &Path,
    prefix: &str,
    describe: fn(&Path, Option<&Change>) -> String,
    out: &mut Vec<(String, String)>,
) {
    let mut names: Vec<&String> = node.children.keys().collect();
    names.sort_by_key(|name| !node.children[*name].dir);
    for (index, name) in names.iter().enumerate() {
        let child = &node.children[*name];
        let (branch, carry) = match index + 1 == names.len() {
            true => ("└── ", "    "),
            false => ("├── ", "│   "),
        };
        let path = at.join(name);
        let prefix_shown = format!("{prefix}{branch}");
        let shown = match child.dir {
            true => format!("{prefix_shown}{name}/"),
            false => {
                let change = child.change.clone().unwrap_or(Change::Created);
                format!("{prefix_shown}{}{name}", mark(&change))
            }
        };
        out.push((shown, describe(&path, child.change.as_ref())));
        if let Some(Change::Listed(items)) = &child.change {
            list(items, &format!("{prefix}{carry}"), out);
        }
        walk(child, &path, &format!("{prefix}{carry}"), describe, out);
    }
}

#[derive(Default)]
struct Branch<'a> {
    children: Vec<(&'a str, Self)>,
    item: Option<&'a Item>,
}

fn list(items: &[Item], prefix: &str, out: &mut Vec<(String, String)>) {
    let mut top = Branch::default();
    for item in items {
        let mut branch = &mut top;
        for part in &item.path {
            let at = match branch.children.iter().position(|(name, _)| name == part) {
                Some(at) => at,
                None => {
                    branch.children.push((part, Branch::default()));
                    branch.children.len() - 1
                }
            };
            branch = &mut branch.children[at].1;
        }
        branch.item = Some(item);
    }
    let mut lines = Vec::new();
    grow(&top, prefix, &mut lines);
    let widest = lines.iter().map(|(_, width, _)| *width).max().unwrap_or(0);
    for (shown, width, said) in lines {
        let gap = match said.is_empty() {
            true => 0,
            false => widest - width + 2,
        };
        out.push((format!("{shown}{}", " ".repeat(gap)), said.to_string()));
    }
}

fn grow<'a>(branch: &Branch<'a>, prefix: &str, out: &mut Vec<(String, usize, &'a str)>) {
    for (index, (name, child)) in branch.children.iter().enumerate() {
        let (turn, carry) = match index + 1 == branch.children.len() {
            true => ("└── ", "    "),
            false => ("├── ", "│   "),
        };
        let sign = child.item.map_or(String::new(), |item| match item.removed {
            true => removed(),
            false => added(),
        });
        // The width counts the mark as two columns because a coloured mark holds escape codes that take no column.
        let width =
            format!("{prefix}{turn}{name}").chars().count() + 2 * usize::from(child.item.is_some());
        let said = child.item.map_or("", |item| item.description.as_str());
        out.push((format!("{prefix}{turn}{sign}{name}"), width, said));
        grow(child, &format!("{prefix}{carry}"), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(_path: &Path, change: Option<&Change>) -> String {
        match change {
            Some(Change::Updated(edit)) => edit.clone(),
            _ => String::new(),
        }
    }

    fn drawn(wrote: &[(&str, Change)]) -> Vec<(String, String)> {
        let wrote: Vec<(PathBuf, Change)> = wrote
            .iter()
            .map(|(path, change)| (PathBuf::from(path), change.clone()))
            .collect();
        let mut lines = Vec::new();
        walk(&of(&wrote), Path::new(""), "", said, &mut lines);
        lines
    }

    #[test]
    fn directories_come_first_and_carry_the_branch_their_children_hang_off() {
        let lines = drawn(&[
            ("buildc.kdl", Change::Updated(String::new())),
            (
                "modules/mine/module.kdl",
                Change::Updated("rewritten by hand".into()),
            ),
            ("README.md", Change::Created),
        ]);
        let branches: Vec<&str> = lines.iter().map(|(branch, _)| branch.as_str()).collect();
        assert_eq!(
            branches,
            [
                "├── modules/",
                "│   └── mine/",
                "│       └── ~ module.kdl",
                "├── + README.md",
                "└── ~ buildc.kdl",
            ]
        );
        assert_eq!(lines[0].1, "");
        assert_eq!(lines[2].1, "rewritten by hand");
        assert_eq!(lines[3].1, "");
        assert_eq!(lines[4].1, "");
    }

    #[test]
    fn the_items_of_a_file_hang_below_it_with_their_descriptions_in_one_column() {
        let item = |path: &[&str], description: &str| Item {
            path: path.iter().map(ToString::to_string).collect(),
            description: description.into(),
            removed: false,
        };
        let lines = drawn(&[(
            "one.image.kdl",
            Change::Listed(vec![
                Item {
                    removed: true,
                    ..item(&["media-codecs", "negativo17"], "")
                },
                item(&["media-codecs", "rpm-fusion"], "RPM Fusion"),
                item(&["hardware", "nvidia", "driver"], "NVIDIA drivers"),
                item(&["bare"], ""),
            ]),
        )]);
        let shown: Vec<String> = lines
            .iter()
            .map(|(shown, said)| match said.is_empty() {
                true => shown.clone(),
                false => format!("{shown}  {said}"),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "└── ~ one.image.kdl",
                "    ├── media-codecs",
                "    │   ├── - negativo17",
                "    │   └── + rpm-fusion    RPM Fusion",
                "    ├── hardware",
                "    │   └── nvidia",
                "    │       └── + driver    NVIDIA drivers",
                "    └── + bare",
            ]
        );
    }
}
