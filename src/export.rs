use crate::model::{Board, Card, Status, Workspace};
use std::{
    env,
    fmt::Write as _,
    fs::OpenOptions,
    io::{self, Write as _},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Json,
}

impl Format {
    pub fn title(self) -> &'static str {
        match self {
            Self::Markdown => "Export Markdown for Obsidian",
            Self::Json => "Export workspace JSON",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::Markdown => "terban.md",
            Self::Json => "terban.json",
        }
    }

    pub fn write(self, workspace: &Workspace, destination: &str) -> io::Result<()> {
        let path = if let Some(relative) = destination.strip_prefix("~/") {
            env::home_dir()
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, "Home directory unavailable")
                })?
                .join(relative)
        } else {
            Path::new(destination).to_owned()
        };
        let mut bytes = match self {
            Self::Markdown => markdown(workspace).into_bytes(),
            Self::Json => serde_json::to_vec_pretty(workspace)?,
        };
        if !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        Ok(())
    }
}

fn markdown(workspace: &Workspace) -> String {
    let mut output = String::from("# Terban workspace\n");
    for board in &workspace.boards {
        writeln!(output, "\n## {}", escape(&board.title)).unwrap();
        for list in &board.lists {
            writeln!(output, "\n### {}\n", escape(&list.title)).unwrap();
            if list.cards.is_empty() {
                writeln!(output, "_No cards_").unwrap();
            }
            for card in &list.cards {
                write_card(&mut output, card, None);
            }
        }
        if !board.archive.is_empty() {
            writeln!(output, "\n### Archive\n").unwrap();
            for archived in &board.archive {
                write_card(&mut output, &archived.card, Some((board, archived.list_id)));
            }
        }
    }
    output
}

fn write_card(output: &mut String, card: &Card, archive: Option<(&Board, u64)>) {
    let check = if card.status == Status::Done {
        'x'
    } else {
        ' '
    };
    writeln!(output, "- [{check}] {}", escape(&card.title)).unwrap();
    writeln!(output, "  - Status: {}", card.status.label()).unwrap();
    if let Some((board, id)) = archive {
        if let Some(index) = board.list(id) {
            writeln!(
                output,
                "  - Original list: {}",
                escape(&board.lists[index].title)
            )
            .unwrap();
        } else {
            writeln!(output, "  - Original list ID: {id} (deleted)").unwrap();
        }
    }
    for (name, value) in [("Due", &card.due), ("Priority", &card.priority)] {
        if !value.is_empty() {
            writeln!(output, "  - {name}: {}", escape(value)).unwrap();
        }
    }
    if !card.labels.is_empty() {
        let tags = card
            .labels
            .iter()
            .map(|label| obsidian_tag(label))
            .collect::<Vec<_>>();
        writeln!(output, "  - Tags: {}", tags.join(" · ")).unwrap();
    }
    if !card.notes.is_empty() {
        writeln!(output, "  - Notes:").unwrap();
        for line in card.notes.lines() {
            writeln!(output, "    > {}", escape(line)).unwrap();
        }
    }
}

fn escape(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        if ch.is_control() {
            escaped.push(' ');
        } else {
            if r#"\`*_{}[]<>()#+-.!|~^=,:%"#.contains(ch) {
                escaped.push('\\');
            }
            escaped.push(ch);
        }
    }
    escaped
}

fn obsidian_tag(label: &str) -> String {
    let tag: String = label
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let tag = tag.trim_matches(['-', '/']);
    if tag.is_empty() {
        return escape(label);
    }
    if tag == label && tag.chars().any(char::is_alphabetic) {
        return format!("#{tag}");
    }
    let prefix = if tag.chars().any(char::is_alphabetic) {
        ""
    } else {
        "tag-"
    };
    format!("{} (#{prefix}{tag})", escape(label))
}
