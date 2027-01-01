//! Only status reads run concurrently. Submit writes in input order, once,
//! and keep the proposal cache and stdout owned by the main session.
use super::{
    FrameflowClient, call_tool, jsonrpc_result, required_string, tool_failure, tool_success,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::task::Poll;

pub(super) const MAX_WAITS: usize = 16;
pub(super) type Wait = BoxFuture<'static, Result<Value>>;

#[derive(Default)]
pub(super) struct Waits(Vec<(Value, Wait)>);

pub(super) async fn prepare(client: &FrameflowClient, name: &str, args: Value) -> Result<Wait> {
    let client = client.clone();
    if name == "wait_task" {
        let id = required_string(&args, "id")?.parse()?;
        let seconds = args["timeout_seconds"].as_u64().unwrap_or(15);
        let latest_render = args["latest_render"] == true;
        return Ok(Box::pin(async move {
            client.wait_task(id, seconds, latest_render).await
        }));
    }
    let seconds = args["wait_seconds"].as_u64();
    let render = name == "render_video";
    let task = call_tool(&client, name, args).await?;
    Ok(Box::pin(async move {
        client.maybe_wait(task, seconds, render).await
    }))
}

impl Waits {
    pub(super) fn is_full(&self) -> bool {
        self.0.len() >= MAX_WAITS
    }

    pub(super) fn push(&mut self, request_id: Value, wait: Wait) {
        self.0.push((request_id, wait));
    }

    pub(super) fn cancel(&mut self, request_id: &Value) {
        // Dropping this future only closes the polling request. The job and
        // any other clients waiting for the same task are independent.
        self.0.retain(|(id, _)| id != request_id);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) async fn next(&mut self) -> Value {
        // The futures stay in the session if stdin wins tokio::select!.
        let (index, result) = std::future::poll_fn(|cx| {
            for (index, (_, wait)) in self.0.iter_mut().enumerate() {
                if let Poll::Ready(result) = wait.as_mut().poll(cx) {
                    return Poll::Ready((index, result));
                }
            }
            Poll::Pending
        })
        .await;
        let (id, _) = self.0.swap_remove(index);
        let reply = match result {
            Ok(status) => tool_success("wait_task", status, true),
            Err(error) => tool_failure(&error),
        };
        jsonrpc_result(id, reply)
    }
}
