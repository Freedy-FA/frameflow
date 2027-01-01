//! Keep dialogue, prompts and media out of compact CLI and MCP responses.
//! MCP caches the exact local operations before projecting a saved trial.
use super::ClientError;
use anyhow::Result;
use serde_json::{Value, json};

pub fn trial_summary(data: &Value) -> Result<Value> {
    let preview = &data["preview"];
    let mut summary = json!({
        "project_id":data["project_id"], "revision":data["revision"],
        "trial":data["trial"], "before":data["before"], "after":data["after"],
        "count":data["count"], "line_count":line_count(preview)?,
    });
    if let Some(ops) = data["ops"].as_array() {
        summary["operation_types"] = json!(ops.iter().map(|op| &op["op"]).collect::<Vec<_>>());
    }
    if let Some(id) = data.get("proposal_id") {
        summary["proposal_id"] = id.clone();
    }
    Ok(summary)
}

fn line_count(side: &Value) -> Result<usize> {
    Ok(side["transcript"]
        .as_array()
        .ok_or(ClientError::InvalidResponse("a saved trial transcript"))?
        .len())
}

#[derive(Debug, Default, clap::Args, serde::Deserialize)]
#[serde(default)]
pub struct ComparisonQuery {
    /// Return durations, compatibility and occurrence counts without previews.
    #[arg(long)]
    summary: bool,
    /// Page only occurrences present on one side. Requires source alignment.
    #[arg(long)]
    unmatched: bool,
    /// Zero-based offset among matching occurrences.
    #[arg(long)]
    offset: Option<u64>,
    /// Return a page of source line numbers and positions, 1–100 (default 20).
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=100))]
    limit: Option<u64>,
}

impl ComparisonQuery {
    pub(super) fn select(self, data: Value) -> Result<Value> {
        let paging = self.unmatched || self.offset.is_some() || self.limit.is_some();
        if !self.summary && !paging {
            return Ok(data);
        }
        let mut result = json!({
            "project_id":data["project_id"], "revision":data["revision"],
            "alignment":data["alignment"], "occurrences":null,
        });
        for key in ["a", "b"] {
            let side = &data[key];
            result[key] = json!({"trial":side["trial"], "frames":side["frames"],
                "line_count":line_count(side)?});
        }
        // A failed alignment must never be reported as matching dialogue.
        if data["alignment"] != "source" {
            return Ok(result);
        }
        let rows = data["rows"]
            .as_array()
            .ok_or(ClientError::InvalidResponse("source alignment rows"))?;
        let (mut both, mut only_a, mut only_b) = (0usize, 0usize, 0usize);
        let (offset, limit) = (self.offset.unwrap_or_default(), self.limit.unwrap_or(20));
        let mut items = Vec::new();
        let mut total = 0u64;
        for row in rows {
            match (row["a"].is_u64(), row["b"].is_u64()) {
                (true, true) => {
                    both += 1;
                    if self.unmatched {
                        continue;
                    }
                }
                (true, false) => only_a += 1,
                (false, true) => only_b += 1,
                _ => return Err(ClientError::InvalidResponse("an aligned occurrence").into()),
            }
            if paging && total >= offset && total - offset < limit {
                items.push(row);
            }
            total += 1;
        }
        result["occurrences"] = json!({"both":both,"only_a":only_a,"only_b":only_b});
        if paging {
            let next = offset + items.len() as u64;
            result["total"] = json!(total);
            result["offset"] = json!(offset);
            result["next_offset"] = json!((next < total).then_some(next));
            result["items"] = json!(items);
        }
        Ok(result)
    }
}
