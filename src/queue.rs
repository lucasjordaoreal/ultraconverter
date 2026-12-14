use std::path::PathBuf;

use crate::media_probe::MediaInfo;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobState {
    Ready,
    Analyzing,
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
    pub fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for input in paths {
            if self.items.iter().any(|item| item.input == input) {
                continue;
            }
            self.next_id += 1;
            self.items.push(QueueItem {
                id: self.next_id,
                input,
                info: None,
                state: JobState::Ready,
            });
        }
    }
    pub fn analyze_pending(&mut self) {
        for item in self.items.iter_mut().filter(|item| item.info.is_none()) {
            item.state = JobState::Analyzing;
            match crate::media_probe::inspect(&item.input) {
                Ok(info) => {
                    item.info = Some(info);
                    item.state = JobState::Ready;
                }
                Err(error) => item.state = JobState::Failed(error.to_string()),
            }
        }
    }
    pub fn remove(&mut self, id: u64) {
        self.items.retain(|item| item.id != id);
    }
}
