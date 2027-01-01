//! Keep reviewed operations in this stdio session so a caller doesn't have to
//! regenerate long operation lists or copy transcript text back into a request.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::VecDeque;
use uuid::Uuid;

const MAX_ENTRIES: usize = 8;
const MAX_BYTES: usize = 2 * 1024 * 1024;

// A prior may include an entire SRT. Return only the operation names and
// outcome once the full, reusable proposal has been stored in this session.
pub(super) fn summary(value: &Value) -> Result<Value> {
    let ops = value["ops"]
        .as_array()
        .context("missing proposal operations")?;
    let id = value["proposal_id"].as_str().context(
        "proposal exceeds the session cache limit. Omit summary to request the full proposal",
    )?;
    let mut result = json!({
        "project_id":value["project_id"], "revision":value["revision"], "proposal_id":id,
        "before":value["before"], "after":value["after"], "count":value["count"],
        "operation_types":ops.iter().map(|op| &op["op"]).collect::<Vec<_>>(),
        "round_count":value["rounds"].as_array().map_or(0, Vec::len),
    });
    if let Some(lines) = value["transcript"].as_array() {
        result["line_count"] = json!(lines.len());
    }
    if let Some(message) = value["summary"].as_str() {
        result["summary"] = json!(message);
    }
    Ok(result)
}

#[derive(Default)]
pub(super) struct Proposals(VecDeque<(Uuid, Vec<u8>)>);

impl Proposals {
    pub(super) fn remember(&mut self, value: &Value) -> Result<Option<Uuid>> {
        if value["ops"].as_array().is_none_or(Vec::is_empty) {
            return Ok(None);
        }
        let data = serde_json::to_vec(&json!({
            "project_id":value["project_id"], "revision":value["revision"],
            "ops":value["ops"], "rounds":value["rounds"]
        }))?;
        if data.len() > MAX_BYTES {
            return Ok(None); // The full result is still available to the caller.
        }
        let id = Uuid::new_v4();
        if self.0.len() == MAX_ENTRIES {
            self.0.pop_front();
        }
        self.0.push_back((id, data));
        Ok(Some(id))
    }

    // Return prompt history separately. A dry run can cache it for a future
    // save, but the editor endpoint must only receive the operations.
    pub(super) fn resolve(&self, name: &str, args: &mut Value) -> Result<Option<Value>> {
        let key = if name == "suggest_edit" {
            "prior"
        } else {
            "proposal_id"
        };
        let mut proposal = if let Some(key_value) = args[key].as_str() {
            ensure!(
                args.get("proposal").is_none(),
                "choose proposal or proposal_id, not both"
            );
            let id = Uuid::parse_str(key_value).context("expected a proposal UUID")?;
            let (_, data) = self.0.iter().find(|(k, _)| *k == id)
                .context("unknown or expired proposal_id. Read or generate the proposal again in this MCP session")?;
            serde_json::from_slice(data)?
        } else if let Some(proposal) = args.as_object_mut().unwrap().remove("proposal") {
            ensure!(
                proposal["ops"]
                    .as_array()
                    .is_some_and(|ops| !ops.is_empty()),
                "expected a compatible proposal with non-empty ops"
            );
            proposal
        } else {
            return Ok(None);
        };
        ensure!(args["revision"].is_u64(), "a proposal requires revision");
        ensure!(
            proposal["project_id"] == args["id"] && proposal["revision"] == args["revision"],
            "proposal belongs to a different project or revision. Review the current timeline first"
        );
        if name == "suggest_edit" {
            // A transcription or cleanup has no prompt history to attribute.
            args["prior"] = if proposal["rounds"].is_array() {
                proposal
            } else {
                proposal["ops"].take()
            };
            return Ok(None);
        }
        for key in ["ops", "history", "version", "rounds", "srt_file"] {
            ensure!(
                args.get(key).is_none(),
                "cannot combine a proposal with {key}"
            );
        }
        if name == "save_edit_trial" {
            ensure!(
                proposal["rounds"].is_array(),
                "saving a trial requires a proposal with prompt history"
            );
            args["rounds"] = proposal["rounds"].take();
        }
        args.as_object_mut().unwrap().remove("proposal_id");
        args["ops"] = proposal["ops"].take();
        Ok(proposal.get_mut("rounds").map(Value::take))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_transcription_keeps_text_in_the_session() -> Result<()> {
        let mut cache = Proposals::default();
        let mut proposal = json!({
            "project_id": Uuid::new_v4(), "revision": 1, "before": 90, "after": 90, "count": 1,
            "ops": [{"op":"import_srt","srt":"private text"}],
            "transcript": [{"text":"private text"}]
        });
        // An uncacheable proposal must never silently fall back to the full text.
        assert!(summary(&proposal).is_err());
        proposal["proposal_id"] = json!(cache.remember(&proposal)?);
        let small = summary(&proposal)?;
        assert_eq!(small["line_count"], 1);
        assert_eq!(small["operation_types"], json!(["import_srt"]));
        assert!(!small.to_string().contains("private text"));
        let mut args =
            json!({"id":small["project_id"], "revision":1, "proposal_id":small["proposal_id"]});
        cache.resolve("get_timeline", &mut args)?;
        assert_eq!(args["ops"], proposal["ops"]);
        Ok(())
    }
}
