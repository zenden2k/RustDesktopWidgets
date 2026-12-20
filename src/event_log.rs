use crate::localization::Language;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::PathBuf,
};

const MAX_ENTRIES: usize = 2000;
const TIMESTAMP_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub time: String,
    pub error: bool,
    pub english: String,
    pub russian: String,
    names: (String, String),
}

impl Entry {
    pub fn localized_time(&self, language: Language) -> String {
        chrono::NaiveDateTime::parse_from_str(&self.time, TIMESTAMP_FORMAT)
            .map(|time| language.format_datetime(time))
            .unwrap_or_else(|_| self.time.clone())
    }
}

/// The UI uses a bounded cache of the most recent events. The same events are
/// written as JSON Lines so that diagnostics survive closing the application.
pub struct EventLog {
    path: PathBuf,
    pub entries: VecDeque<Entry>,
    pub names: HashMap<u64, (String, String)>,
    pub revision: u64,
    since_compact: usize,
}
impl EventLog {
    pub fn open(path: PathBuf) -> Self {
        let mut log = Self {
            path,
            entries: VecDeque::new(),
            names: HashMap::new(),
            revision: 0,
            since_compact: 0,
        };
        if let Ok(file) = fs::File::open(&log.path) {
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if let Ok(entry) = serde_json::from_str::<Entry>(&line) {
                    if entry.id != 0 {
                        log.names.insert(entry.id, entry.names.clone());
                    }
                    log.entries.push_back(entry);
                    if log.entries.len() > MAX_ENTRIES {
                        log.entries.pop_front();
                    }
                }
            }
        }
        log
    }
    pub fn push(&mut self, id: u64, error: bool, message: &'static str) {
        self.push_translated(
            id,
            error,
            Language::English.text(message).into(),
            Language::Russian.text(message).into(),
        );
    }
    pub fn push_with_detail(&mut self, id: u64, error: bool, message: &'static str, detail: &str) {
        self.push_translated(
            id,
            error,
            format!("{}: {detail}", Language::English.text(message)),
            format!("{}: {detail}", Language::Russian.text(message)),
        );
    }
    fn push_translated(&mut self, id: u64, error: bool, english: String, russian: String) {
        let time = chrono::Local::now().format(TIMESTAMP_FORMAT).to_string();
        let entry = Entry {
            id,
            time,
            error,
            english,
            russian,
            names: (
                self.name(id, Language::English),
                self.name(id, Language::Russian),
            ),
        };
        if let Ok(line) = serde_json::to_string(&entry) {
            if let Some(parent) = self.path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(mut file) = OpenOptions::new()
                .append(true)
                .create(true)
                .open(&self.path)
            {
                let _ = writeln!(file, "{line}");
            }
        }
        self.entries.push_back(entry);
        if self.entries.len() > MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.revision = self.revision.wrapping_add(1);
        self.since_compact += 1;
        if self.since_compact >= 500 {
            self.compact();
        }
    }
    pub fn name(&self, id: u64, lang: Language) -> String {
        if id == 0 {
            return lang.text("Application").into();
        }
        self.names.get(&id).map_or_else(
            || format!("#{id}"),
            |(en, ru)| {
                if lang.russian() {
                    ru.clone()
                } else {
                    en.clone()
                }
            },
        )
    }
    pub fn clear(&mut self, filter: Option<u64>) {
        if let Some(id) = filter {
            self.entries.retain(|e| e.id != id);
        } else {
            self.entries.clear();
        }
        self.revision = self.revision.wrapping_add(1);
        self.compact();
    }
    fn compact(&mut self) {
        let temp = self.path.with_extension("tmp");
        let result = (|| -> anyhow::Result<()> {
            let mut file = fs::File::create(&temp)?;
            for entry in &self.entries {
                serde_json::to_writer(&mut file, entry)?;
                file.write_all(b"\n")?;
            }
            file.flush()?;
            drop(file);
            fs::rename(&temp, &self.path)?;
            Ok(())
        })();
        if result.is_ok() {
            self.since_compact = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_timestamp_is_formatted_in_the_selected_language() {
        let entry: Entry = serde_json::from_str(
            r#"{"id":0,"time":"2026-12-20 15:04:05","error":false,"english":"Event","russian":"Событие","names":["Application","Приложение"]}"#,
        )
        .unwrap();

        assert_eq!(
            entry.localized_time(Language::Russian),
            "20.12.2026 15:04:05"
        );
        assert_eq!(
            entry.localized_time(Language::English),
            "12/20/2026 03:04:05 PM"
        );
        assert_eq!(entry.time, "2026-12-20 15:04:05");
    }
}
