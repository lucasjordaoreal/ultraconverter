use std::path::PathBuf;

use crate::media_probe::MediaInfo;

#[derive(Clone, Debug, PartialEq)]
pub enum JobState {
    Ready,
    Analyzing,
    Queued,
    Converting {
        percent: Option<f32>,
        elapsed_seconds: f64,
        media_seconds: f64,
        total_seconds: Option<f64>,
        speed_factor: f64,
        message: String,
    },
    Complete {
        output: PathBuf,
        encoder: String,
        used_cpu_fallback: bool,
    },
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct QueueItem {
    pub id: u64,
    pub input: PathBuf,
    pub info: Option<MediaInfo>,
    pub state: JobState,
}

#[derive(Default)]
pub struct ConversionQueue {
    pub items: Vec<QueueItem>,
    next_id: u64,
}

impl ConversionQueue {
    pub fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> Vec<(u64, PathBuf)> {
        let mut added = Vec::new();
        for input in paths {
            if self.items.iter().any(|item| item.input == input) {
                continue;
            }
            self.next_id += 1;
            let id = self.next_id;
            self.items.push(QueueItem {
                id,
                input,
                info: None,
                state: JobState::Analyzing,
            });
            if let Some(item) = self.items.last() {
                added.push((id, item.input.clone()));
            }
        }
        added
    }
    pub fn remove(&mut self, id: u64) {
        self.items.retain(|item| item.id != id);
    }
}
