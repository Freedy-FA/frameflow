use std::{collections::HashMap, path::PathBuf, sync::Arc};

use tokio::sync::RwLock;

use crate::models::VideoTask;

#[derive(Clone)]
pub struct TaskStore {
    tasks: Arc<RwLock<HashMap<String, VideoTask>>>,
    path: Arc<PathBuf>,
}

impl TaskStore {
    pub async fn load(path: PathBuf) -> anyhow::Result<Self> {
        let tasks = match tokio::fs::read(&path).await {
            Ok(bytes) => serde_json::from_slice::<Vec<VideoTask>>(&bytes)?
                .into_iter()
                .map(|task| (task.id.clone(), task))
                .collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            tasks: Arc::new(RwLock::new(tasks)),
            path: Arc::new(path),
        })
    }

    pub async fn list(&self) -> Vec<VideoTask> {
        let mut values: Vec<_> = self.tasks.read().await.values().cloned().collect();
        values.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
        values
    }

    pub async fn get(&self, id: &str) -> Option<VideoTask> {
        self.tasks.read().await.get(id).cloned()
    }

    pub async fn save(&self, mut task: VideoTask) -> anyhow::Result<VideoTask> {
        let mut tasks = self.tasks.write().await;
        if let Some(current) = tasks.get(&task.id)
            && current.updated_at != task.updated_at
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "任务已更新，请刷新后重试",
            )
            .into());
        }
        self.persist(&mut tasks, &mut task).await?;
        Ok(task)
    }

    /// Apply a short change to the latest task. A worker may have spent minutes
    /// rendering or uploading while other destinations were cancelled.
    pub async fn update(
        &self,
        id: &str,
        edit: impl FnOnce(&mut VideoTask) -> anyhow::Result<bool>,
    ) -> anyhow::Result<Option<VideoTask>> {
        let mut tasks = self.tasks.write().await;
        let mut task = tasks
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("找不到视频任务"))?
            .clone();
        if !edit(&mut task)? {
            return Ok(None);
        }
        self.persist(&mut tasks, &mut task).await?;
        Ok(Some(task))
    }

    async fn persist(
        &self,
        tasks: &mut HashMap<String, VideoTask>,
        task: &mut VideoTask,
    ) -> anyhow::Result<()> {
        // Keep project-relative records readable when switching between the
        // Windows executable and WSL, including generated montage inputs.
        #[cfg(windows)]
        for path in [
            &mut task.file_path,
            &mut task.rendered_path,
            &mut task.analysis_dir,
            &mut task.package_dir,
        ]
        .into_iter()
        .flatten()
        {
            if std::path::Path::new(path).is_relative() {
                *path = path.replace('\\', "/");
            }
        }
        // Use a strictly increasing revision even for consecutive fast writes.
        task.updated_at =
            chrono::Utc::now().max(task.updated_at + chrono::Duration::nanoseconds(1));
        let mut values: Vec<_> = tasks.values().filter(|t| t.id != task.id).collect();
        values.push(task);
        values.sort_by_key(|t| t.created_at);
        let bytes = serde_json::to_vec_pretty(&values)?;
        let tmp = self.path.with_extension("json.tmp");
        tokio::fs::write(&tmp, bytes).await?;
        tokio::fs::rename(tmp, self.path.as_path()).await?;
        tasks.insert(task.id.clone(), task.clone());
        Ok(())
    }
}
