//! Plan ve geri-alma kaydi. Her calisma icin ne yapildigini (plan.json) ve
//! mumkunse orijinal degerleri (restore.json) kaydeder.

use crate::tr;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Status {
    Planned,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepLog {
    pub item_id: String,
    pub description: String,
    pub status: Status,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub created: String,
    pub image_summary: String,
    pub dry_run: bool,
    pub steps: Vec<StepLog>,
}

impl Report {
    pub fn new(image_summary: String, dry_run: bool) -> Self {
        Report {
            created: crate::now_string(),
            image_summary,
            dry_run,
            steps: Vec::new(),
        }
    }

    pub fn add(&mut self, item_id: &str, description: &str, status: Status, detail: &str) {
        self.steps.push(StepLog {
            item_id: item_id.to_string(),
            description: description.to_string(),
            status,
            detail: detail.to_string(),
        });
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json).with_context(|| {
            tr!(
                "Plan kaydedilemedi: {}",
                "Could not save the plan: {}",
                path.display()
            )
        })?;
        Ok(())
    }

    pub fn counts(&self) -> (usize, usize, usize, usize) {
        let mut done = 0;
        let mut failed = 0;
        let mut skipped = 0;
        let mut planned = 0;
        for s in &self.steps {
            match s.status {
                Status::Done => done += 1,
                Status::Failed => failed += 1,
                Status::Skipped => skipped += 1,
                Status::Planned => planned += 1,
            }
        }
        (done, failed, skipped, planned)
    }
}
