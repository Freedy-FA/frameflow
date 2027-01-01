#[path = "../client.rs"]
mod client;

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use client::FrameflowClient;
use serde_json::json;

#[derive(Debug, Parser)]
#[command(
    name = "frameflow",
    version,
    about = "Run frameflow with no arguments to start the local video editor, or use a command to control it."
)]
struct Cli {
    /// URL of the running frameflow service for client commands.
    #[arg(
        long,
        env = "FRAMEFLOW_URL",
        default_value = "http://127.0.0.1:8787",
        global = true
    )]
    server: String,

    /// Emit machine-readable errors on stderr without changing successful output.
    #[arg(long, global = true)]
    json_errors: bool,

    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Start the local video editor (also the default with no arguments).
    Serve,
    /// Print the bundled SKILL.md for agents as Markdown. No server required.
    AgentSkill,
    /// Print the bundled stickman director Skill as Markdown. No server required.
    StickmanSkill,
    #[command(flatten)]
    Client(Box<Command>),
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check that the local workbench is reachable.
    Health,
    /// List tasks. Any filter or pagination option selects compact summaries.
    List {
        /// Return items, total and next_offset without timelines or manifests.
        #[arg(long)]
        summary: bool,
        #[arg(long)]
        stage: Option<String>,
        /// Find an export after a lost response without resubmitting it.
        #[arg(long)]
        request_id: Option<uuid::Uuid>,
        /// Page size (default 20 for summaries).
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..=100))]
        limit: Option<u64>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// List supported sources and domains without contacting any platforms.
    TrendSources,
    /// Search Douyin works via the public Exa index, or verify links without a web search.
    SearchDouyin {
        /// Sent to Exa for public search, to Douyin for official search. Local filter with --url.
        #[arg(default_value = "")]
        keyword: String,
        /// Default public, or links when --url is supplied. Official uses application quota.
        #[arg(long, value_parser = ["public","official","links"])]
        source: Option<String>,
        /// Repeat for up to twelve Douyin video URLs. Metadata only.
        #[arg(long = "url")]
        urls: Vec<String>,
        /// Publication window in days: 1, 7, 30, or 0 for all. Official supports 1 or 7.
        #[arg(long, default_value_t = 7)]
        days: u8,
        #[arg(long, default_value = "likes", value_parser = ["likes","latest"])]
        sort: String,
        #[arg(long, default_value_t = 12)]
        limit: usize,
    },
    /// Filter boards locally. Douyin videos come from recent search-douyin results.
    Trends {
        /// Repeat this option to include more platforms. Default: all.
        #[arg(long = "platform")]
        platforms: Vec<String>,
        #[arg(long, default_value = "")]
        topic: String,
        #[arg(long, value_parser = ["topic", "video"])]
        kind: Option<String>,
        #[arg(long, default_value = "")]
        keyword: String,
        #[arg(long, default_value = "")]
        exclude: String,
        /// Only rows with a known publication time in the last N hours.
        #[arg(long, default_value_t = 0)]
        hours: u32,
        /// Only new entries observed by this workbench in the last N hours (1–24).
        #[arg(long, default_value_t = 0)]
        entered_hours: u32,
        /// Maximum rows per source.
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long, conflicts_with = "offline")]
        refresh: bool,
        #[arg(long)]
        offline: bool,
    },
    /// Work with the same versioned, local timelines as the web editor.
    #[command(subcommand)]
    Timeline(Timeline),
    /// List reusable video skills, including built-in styles.
    Skills,
    /// Add built-in footage to this library and return its editable storyboard.
    SkillMaterials {
        #[arg(value_parser = ["stickman", "coast"])]
        pack: String,
    },
    /// Stickman director. Omit FILE for the catalog. Read a UTF-8 JSON request from FILE or -.
    Director { file: Option<PathBuf> },
    /// Describe previously analyzed videos and suggest a reusable video skill.
    Study {
        #[arg(required = true, num_args = 1..=24)]
        references: Vec<String>,
        /// Only measure timing locally. Never send reference samples.
        #[arg(long, conflicts_with_all = ["model_consent","transcribe","listen"])]
        local: bool,
        /// Choose a measured timing source. Markers retain shot-relative offsets.
        #[arg(long, requires = "local", value_parser = ["auto","timeline","visual","markers"])]
        source: Option<String>,
        /// Authorize sending reference samples to the configured models.
        #[arg(long)]
        model_consent: bool,
        #[arg(long)]
        transcribe: bool,
        #[arg(long)]
        listen: bool,
    },
    /// Save the reviewed rules from a study JSON file in the local skill library.
    SaveSkill {
        file: PathBuf,
        #[arg(required = true, num_args = 1..=24)]
        references: Vec<String>,
        #[arg(long, value_parser = ["story", "mood", "timing"])]
        level: Option<String>,
        #[arg(long)]
        aspect: Option<Aspect>,
    },
    /// Create a storyboard from a local video skill and a fresh topic.
    PlanWithSkill {
        id: String,
        topic: String,
        #[arg(long, default_value = "")]
        notes: String,
        #[arg(long)]
        model_consent: bool,
    },
    /// Read one task by ID.
    Get {
        id: String,
        /// Return only status, revision, shot count and output location.
        #[arg(long)]
        summary: bool,
    },
    /// Wait for an existing task to become idle. Never starts or cancels a job.
    Wait {
        id: uuid::Uuid,
        /// Resume an ordinary transcode instead of the original keyed timeline export.
        #[arg(long)]
        latest_render: bool,
        #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..=86400))]
        timeout_seconds: u64,
    },
    /// Import a local video file.
    Import(ImportArgs),
    /// Find local cutaway material IDs for timeline suggest --material.
    Materials {
        /// Case-insensitive substring of the file name or credit.
        #[arg(long)]
        query: Option<String>,
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u64).range(1..=100))]
        limit: u64,
        #[arg(long, default_value_t = 0)]
        offset: u64,
    },
    /// Add a local image or clip to the material library for cutaways.
    ImportMaterial {
        file: PathBuf,
        /// Source or attribution text to retain with the material.
        #[arg(long)]
        credit: Option<String>,
        /// Confirm that you own this material or have permission to use it.
        #[arg(long)]
        rights_confirmed: bool,
    },
    /// Import local audio and return duration and ops for timeline apply --dry-run. No project edits.
    ImportAudio {
        file: PathBuf,
        #[command(flatten)]
        options: client::AudioOptions,
        /// Confirm permission to import and edit this audio.
        #[arg(long)]
        rights_confirmed: bool,
    },
    /// Resolve and import a public Douyin video link.
    Resolve {
        link: String,
        /// Confirm that you own this content or have permission to process it.
        #[arg(long)]
        rights_confirmed: bool,
    },
    /// Analyze the imported video and detect shots.
    Analyze {
        id: String,
        /// Exact updated_at from get. Required with a saved shot plan, which new cuts may clear.
        #[arg(long)]
        expected_updated_at: Option<String>,
        #[arg(long)]
        scene_threshold: Option<f64>,
        #[arg(long)]
        min_shot_seconds: Option<f64>,
        #[command(flatten)]
        wait: WaitArgs,
    },
    /// Attach one or both exact-ratio JPG/PNG covers to a task.
    Covers {
        id: String,
        #[arg(long)]
        portrait: Option<PathBuf>,
        #[arg(long)]
        landscape: Option<PathBuf>,
    },
    /// Render a video in a target aspect ratio.
    Render {
        id: String,
        aspect: Aspect,
        #[command(flatten)]
        wait: WaitArgs,
    },
    /// Build a local publishing package with a manifest.
    Publish(PublishArgs),
    /// List local publication profiles and creator platforms.
    Accounts,
    /// List local distribution receipts, optionally for one account.
    Deliveries {
        #[arg(long)]
        account: Option<uuid::Uuid>,
    },
    /// Cancel one waiting job. Does not stop uploads already in progress.
    CancelDelivery { id: uuid::Uuid, job: uuid::Uuid },
    /// Upload the saved task revision to selected accounts. Requires both approvals.
    Dispatch {
        id: uuid::Uuid,
        #[arg(long = "account", required = true)]
        accounts: Vec<uuid::Uuid>,
        /// JSON object keyed by account UUID with optional title, description and tags.
        #[arg(long)]
        copies: Option<String>,
        /// Exact updated_at from get, after reviewing the output and copy.
        #[arg(long)]
        expected_updated_at: String,
        #[arg(long,value_parser=["assist","draft","publish"])]
        mode: String,
        #[arg(long,value_parser=["ai_generated","none"],default_value="ai_generated")]
        creative_statement: String,
        #[arg(long)]
        rights_confirmed: bool,
        /// Authorize this transfer and the selected final action.
        #[arg(long)]
        confirm_publish: bool,
    },
    /// Read back pending results from open creator pages without resubmitting.
    Receipts { id: uuid::Uuid },
}

#[derive(Debug, Args)]
struct WaitArgs {
    /// Wait for completion and return a compact status, including any output path.
    #[arg(long)]
    wait: bool,
    /// Limit the wait (default 300). The job continues on timeout.
    #[arg(long, requires = "wait", value_parser = clap::value_parser!(u64).range(1..=86400))]
    timeout_seconds: Option<u64>,
}

impl WaitArgs {
    fn seconds(&self) -> Option<u64> {
        self.wait.then_some(self.timeout_seconds.unwrap_or(300))
    }
}

#[derive(Debug, Subcommand)]
enum Timeline {
    /// List projects or inspect one project by UUID.
    Show {
        id: Option<uuid::Uuid>,
        #[command(flatten)]
        options: client::TimelineQuery,
        /// Inspect the result of a proposal, operations or .srt without saving. Use - for JSON from stdin.
        #[arg(long, requires_all = ["id", "revision"])]
        proposal: Option<PathBuf>,
    },
    /// List saved trials or inspect one trial, including its local dialogue.
    Trials {
        id: uuid::Uuid,
        trial: Option<uuid::Uuid>,
        /// Omit the preview, prompts, raw operations and transcript.
        #[arg(long)]
        summary: bool,
    },
    /// Compare two saved cuts without editing the project or sending their prompts.
    CompareTrials {
        id: uuid::Uuid,
        a: uuid::Uuid,
        b: uuid::Uuid,
        #[command(flatten)]
        query: client::ComparisonQuery,
    },
    /// Store the proposal and prompts locally, without applying them.
    SaveTrial {
        id: uuid::Uuid,
        revision: u64,
        name: String,
        file: PathBuf,
    },
    /// Start a new project from a local video task.
    New {
        task: uuid::Uuid,
        #[arg(long)]
        original: bool,
    },
    /// Preview an offline edit proposal. Playhead is a zero-based 30 fps frame.
    Suggest {
        id: uuid::Uuid,
        revision: u64,
        prompt: String,
        /// Time-limited edits keep speech groups together by default.
        #[arg(long, default_value = "speech", value_parser = ["speech","lines"])]
        unit: String,
        /// Map a second, sentence-level UTF-8 SRT onto the display captions.
        #[arg(long)]
        script_srt: Option<PathBuf>,
        /// Bind consecutive display lines, e.g. --group 1,2 --group 6,7.
        #[arg(long = "group")]
        groups: Vec<String>,
        /// Require these one-based transcript lines and their groups.
        #[arg(long, value_delimiter = ',')]
        must_keep: Vec<usize>,
        /// Continue a proposal JSON from suggest or a compatible saved trial. Use - for stdin.
        #[arg(long)]
        prior: Option<PathBuf>,
        #[arg(long, default_value_t = 1)]
        clip: usize,
        #[arg(long, default_value_t = 0)]
        playhead: u32,
        /// Move unlocked layers with transcript and silence cuts.
        #[arg(long)]
        ripple: bool,
        #[arg(long, default_value_t = 500)]
        min_ms: u32,
        #[arg(long, default_value_t = 100)]
        edge_ms: u32,
        #[arg(long, default_value_t = -45, allow_hyphen_values = true)]
        threshold_db: i32,
        /// Local material UUIDs for 按顺序配画面, 按台词配画面 or 按标记配画面.
        #[arg(long, value_delimiter = ',')]
        material: Vec<uuid::Uuid>,
        /// One-based transcript lines. Omit to consider the whole transcript.
        #[arg(long, value_delimiter = ',', requires = "material")]
        line: Vec<usize>,
        #[arg(long, requires = "material")]
        inset: bool,
        #[arg(long, requires = "material")]
        fade: bool,
        /// Choose a 1-based backing layer for 标记重音.
        #[arg(long)]
        backing: Option<usize>,
        /// Minimum gap in frames between detected musical attacks.
        #[arg(long, default_value_t = 18)]
        gap: u32,
    },
    /// Find hesitation sounds, repeated words or specified terms. No edits.
    Cleanup {
        id: uuid::Uuid,
        revision: u64,
        #[arg(long, value_delimiter = ',')]
        term: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        line: Vec<usize>,
        /// Locate word boundaries locally (up to 12 matching lines).
        #[arg(long)]
        align: bool,
        /// Use saved subtitle accent intervals instead of running recognition.
        #[arg(long, conflicts_with = "align")]
        use_highlights: bool,
        #[arg(long, value_parser=["zh","en","auto"])]
        language: Option<String>,
        #[arg(long)]
        ripple: bool,
    },
    /// Inspect a subtitle's main-track levels and optional offline word timing.
    Phrase {
        id: uuid::Uuid,
        revision: u64,
        line: u64,
        #[arg(long, default_value="zh",value_parser=["zh","en","auto"])]
        language: String,
    },
    /// Draft timed captions locally, without changing the project.
    Transcribe {
        id: uuid::Uuid,
        revision: u64,
        #[arg(long, default_value="zh",value_parser=["zh","en","auto"])]
        language: String,
    },
    /// Import UTF-8 SRT, a JSON operation array or a proposal with an ops field.
    Apply {
        id: uuid::Uuid,
        revision: u64,
        /// Path to .srt or JSON. Use - to read JSON from stdin.
        file: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Return counts, duration and revision only, including for dry runs.
        #[arg(long)]
        summary: bool,
    },
    /// Add, revise, report progress, resolve, reopen or delete one local review note.
    Review {
        id: uuid::Uuid,
        revision: u64,
        /// Review action JSON file, or - for stdin. Read with show --view reviews.
        file: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Render an MP4 with sound or a JPEG contact sheet. Does not save edits or create a task.
    Preview {
        id: uuid::Uuid,
        revision: u64,
        /// Render a named cut from show --view versions without restoring it.
        #[arg(long, conflicts_with_all = ["proposal", "review_id"], value_parser = clap::value_parser!(u64).range(1..))]
        saved_revision: Option<u64>,
        /// New .mp4, or .jpg/.jpeg with --review-id or --sample-frames. Never overwrites.
        #[arg(long)]
        output: PathBuf,
        /// Up to 6 increasing output frames, starting at 0. Example: --sample-frames 59,60
        #[arg(long, value_delimiter = ',', conflicts_with_all = ["review_id", "request_version"])]
        sample_frames: Vec<u32>,
        /// Render the review's first, middle and last frames, with the region on the first.
        #[arg(long, requires = "request_version")]
        review_id: Option<uuid::Uuid>,
        /// Note version returned by timeline show --view reviews.
        #[arg(long, requires = "review_id", value_parser = clap::value_parser!(u64).range(1..))]
        request_version: Option<u64>,
        /// Audition a proposal, JSON operations or .srt. Use - for JSON from stdin.
        #[arg(long)]
        proposal: Option<PathBuf>,
    },
    /// Name this cut without consuming an undo step.
    SaveVersion {
        id: uuid::Uuid,
        revision: u64,
        name: String,
    },
    /// Create a separate project from a named cut. Shares media, omits reviews and history.
    BranchVersion {
        id: uuid::Uuid,
        revision: u64,
        saved_revision: u64,
        /// Defaults to the version name followed by the saved title.
        #[arg(long)]
        title: Option<String>,
    },
    /// Restore a named cut by its original revision. Can be undone.
    RestoreVersion {
        id: uuid::Uuid,
        revision: u64,
        saved_revision: u64,
        #[arg(long)]
        dry_run: bool,
    },
    Undo {
        id: uuid::Uuid,
        revision: u64,
    },
    Redo {
        id: uuid::Uuid,
        revision: u64,
    },
    /// Package one editable cut with full original media. No render or publication.
    Pack {
        id: uuid::Uuid,
        revision: u64,
        /// Use this named version instead of the current cut.
        #[arg(long)]
        saved_revision: Option<u64>,
        /// Inspect included files and sizes without saving media.
        #[arg(long, conflicts_with = "output")]
        dry_run: bool,
        /// New .zip path. Never overwrites.
        #[arg(long, required_unless_present = "dry_run")]
        output: Option<PathBuf>,
        /// Permission to include complete originals, even unused footage and hidden tracks.
        #[arg(long)]
        rights_confirmed: bool,
    },
    /// Import a project or single-aspect source ZIP into the configured library as a new timeline.
    Relink {
        file: PathBuf,
        /// Check the ZIP locally. No running service, upload or new project.
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        rights_confirmed: bool,
    },
    /// Save an export's frozen subtitles or a ZIP of up to three original exports. No upload.
    Handoff {
        /// Export task IDs from the same project and revision, one per aspect.
        #[arg(required = true, num_args = 1..=3)]
        tasks: Vec<uuid::Uuid>,
        /// New .zip (no source files) or .srt (one task, including hidden dialogue).
        #[arg(long)]
        output: PathBuf,
    },
    /// Start an independent MP4 task, without publishing.
    Export {
        id: uuid::Uuid,
        revision: u64,
        /// Override the export canvas without editing this revision.
        #[arg(long)]
        aspect: Option<Aspect>,
        /// Save a fresh UUID before submission. Reuse it for the same export if its response is lost.
        #[arg(long)]
        request_id: Option<uuid::Uuid>,
        #[command(flatten)]
        wait: WaitArgs,
        #[arg(long)]
        rights_confirmed: bool,
    },
}

async fn read_input(file: &std::path::Path) -> Result<String> {
    use tokio::io::AsyncReadExt;
    if file == std::path::Path::new("-") {
        let mut text = String::new();
        tokio::io::stdin()
            .read_to_string(&mut text)
            .await
            .context("read UTF-8 JSON from stdin")?;
        Ok(text)
    } else {
        tokio::fs::read_to_string(file)
            .await
            .with_context(|| format!("read {}", file.display()))
    }
}

async fn read_ops(file: PathBuf, id: uuid::Uuid, revision: u64) -> Result<serde_json::Value> {
    let text = read_input(&file).await?;
    if file
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("srt"))
    {
        return Ok(json!([{"op":"import_srt","srt":text}]));
    }
    let mut body: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    if body.get("project_id").is_some_and(|v| v != &json!(id)) {
        bail!("proposal belongs to another project");
    }
    if body.get("revision").is_some_and(|v| v != revision) {
        bail!("proposal revision mismatch");
    }
    if body.is_object() {
        body = body["ops"].take();
    }
    if !body.is_array() {
        bail!("expected an array of edit operations or a compatible proposal");
    }
    Ok(body)
}

async fn read_trial(file: PathBuf) -> Result<serde_json::Value> {
    let text = read_input(&file).await?;
    let p: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    if !p.is_object() {
        bail!("expected a proposal object from suggest or trials");
    }
    Ok(p)
}

impl Timeline {
    async fn run(self, client: &FrameflowClient) -> Result<serde_json::Value> {
        match self {
            Self::Show { id: None, .. } => client.list_timelines().await,
            Self::Show { id: Some(id), options, proposal } => {
                let ops = if let Some(file) = proposal {
                    Some(read_ops(file, id, options.revision.context("--proposal requires --revision")?).await?)
                } else { None };
                client.timeline(id, options, ops).await
            }
            Self::Trials { id, trial, summary } => {
                let data = client.trials(id, trial).await?;
                if summary && trial.is_some() { client::trial_summary(&data) } else { Ok(data) }
            }
            Self::CompareTrials { id, a, b, query } => client.compare_trials(id,a,b,query).await,
            Self::SaveTrial {id,revision,name,file} => {
                let p = read_trial(file).await?;
                client::check_trial(&p, id, revision)?;
                client.save_trial(id,json!({"revision":revision,"name":name,"ops":p["ops"],"rounds":p["rounds"]})).await
            }
            Self::SaveVersion { id, revision, name } => client.edit_timeline(id, json!({"revision":revision,"version":{"action":"save","name":name}})).await,
            Self::RestoreVersion { id, revision, saved_revision, dry_run } => client.edit_timeline(id, json!({"revision":revision,"version":{"action":"restore","revision":saved_revision},"dry_run":dry_run})).await,
            Self::BranchVersion { id, revision, saved_revision, title } => client.branch_timeline(id, revision, saved_revision, title.as_deref()).await,
            Self::New { task, original } => client.new_timeline(task, original).await,
            Self::Cleanup { id, revision, term, line, align, use_highlights, language, ripple } => client.inspect_cleanup(id, json!({
                "revision":revision,"terms":term,"lines":line,"align":align,"use_highlights":use_highlights,"language":language,"ripple":ripple
            })).await,
            Self::Phrase { id, revision, line, language } => client.phrase_timing(id, revision, line, &language).await,
            Self::Transcribe {
                id,
                revision,
                language,
            } => client.transcribe_timeline(id, revision, &language).await,
            Self::Suggest {
                id,
                revision,
                prompt,
                unit,
                script_srt,
                groups,
                must_keep,
                prior,
                clip,
                playhead,
                ripple,
                min_ms,
                edge_ms,
                threshold_db,
                material,
                line,
                inset,
                fade,
                backing,
                gap,
            } => {
                let script_srt = if let Some(path) = script_srt {
                    Some(tokio::fs::read_to_string(path).await?)
                } else { None };
                let atomic_groups = groups.iter().map(|g| g.split(',').map(|v| v.trim().parse::<usize>())
                    .collect::<Result<Vec<_>,_>>()).collect::<Result<Vec<_>,_>>()
                    .context("use consecutive line numbers, e.g. --group 1,2")?;
                let prior = if let Some(file) = prior { read_trial(file).await? } else { json!([]) };
                client
                .suggest_edit(
                    id,
                    json!({"revision":revision,"prompt":prompt,"prior":prior,"clip":clip,"playhead":playhead,"ripple":ripple,
                        "compact":{"unit":unit,"script_srt":script_srt,"atomic_groups":atomic_groups,"must_keep":must_keep},
                        "accents":{"index":backing,"gap":gap},
                        "broll":(!material.is_empty()).then(||json!({"sources":material.iter().map(|id|json!({"material":id})).collect::<Vec<_>>(),
                            "lines":line,"inset":inset,"fade":fade})),
                        "silence":{"min_ms":min_ms,"edge_ms":edge_ms,"threshold_db":threshold_db}}),
                )
                .await
            },
            Self::Apply {
                id,
                revision,
                file,
                dry_run,
                summary,
            } => {
                let ops = read_ops(file, id, revision).await?;
                let mut changes = json!({"revision":revision,"ops":ops,"dry_run":dry_run});
                if summary {
                    changes["summary"] = json!(true);
                }
                client.edit_timeline(id, changes).await
            }
            Self::Review { id, revision, file, dry_run } => {
                let text = read_input(&file).await?;
                let review = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("expected a review action as JSON")?;
                client.review_timeline(id, revision, review, dry_run).await
            }
            Self::Preview {id, revision, output, proposal, review_id, request_version, saved_revision, sample_frames} => {
                let mut body = json!({"revision":revision});
                if let Some(saved) = saved_revision {
                    body["saved_revision"] = json!(saved);
                }
                if let Some(review_id) = review_id {
                    body["review"] = json!({"id":review_id,"request_version":request_version});
                }
                if !sample_frames.is_empty() {
                    body["sample_frames"] = json!(sample_frames);
                }
                if let Some(file) = proposal {
                    body["ops"] = read_ops(file, id, revision).await?;
                }
                client
                    .preview_timeline(id, body, Some(&output))
                    .await
            }
            Self::Undo { id, revision } => {
                client
                    .edit_timeline(id, json!({"revision":revision,"history":"undo"}))
                    .await
            }
            Self::Redo { id, revision } => {
                client
                    .edit_timeline(id, json!({"revision":revision,"history":"redo"}))
                    .await
            }
            Self::Pack { id, revision, saved_revision, dry_run, output, rights_confirmed } =>
                client.pack_timeline(id, revision, saved_revision, dry_run, output.as_deref(), rights_confirmed).await,
            Self::Relink { file, dry_run, rights_confirmed } => client.relink_timeline(&file, dry_run, rights_confirmed).await,
            Self::Handoff { tasks, output } => client.save_handoff(&tasks, &output).await,
            Self::Export {
                id,
                revision,
                aspect,
                request_id,
                wait,
                rights_confirmed,
            } => {
                require_rights(rights_confirmed)?;
                let task = client.export_timeline(id, revision, aspect.map(Aspect::as_str), request_id).await?;
                client.maybe_wait(task, wait.seconds(), false).await
            }
        }
    }
}

#[derive(Debug, Args)]
struct ImportArgs {
    file: PathBuf,
    #[arg(long)]
    title: Option<String>,
    #[arg(long, default_value = "")]
    description: String,
    #[arg(long = "tag")]
    tags: Vec<String>,
    /// Confirm that you own this content or have permission to process it.
    #[arg(long)]
    rights_confirmed: bool,
}

#[derive(Debug, Args)]
struct PublishArgs {
    id: String,
    /// One or more platform codes, such as douyin or bilibili.
    #[arg(long = "platform", required = true)]
    platforms: Vec<String>,
    #[arg(long, default_value = "none")]
    creative_statement: String,
    /// Confirm that you have rights to publish this video on the selected platforms.
    #[arg(long)]
    rights_confirmed: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Aspect {
    Vertical,
    Square,
    Landscape,
}

impl Aspect {
    fn as_str(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Square => "square",
            Self::Landscape => "landscape",
        }
    }
}

fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    // In unoptimized builds clap builds all nested commands before parsing even
    // --version. The generated builders exceed the Windows 1 MiB main stack.
    #[cfg(all(windows, debug_assertions))]
    let cli = std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(Cli::try_parse)?
        .join()
        .expect("frameflow argument parser panicked");
    #[cfg(not(all(windows, debug_assertions)))]
    let cli = Cli::try_parse();
    let cli = match cli {
        Ok(cli) => cli,
        Err(error) if error.use_stderr() && std::env::args_os().any(|s| s == "--json-errors") => {
            eprintln!(
                "{}",
                json!({"code":"invalid_arguments","message":error.to_string(),"hint":"Check the command --help."})
            );
            std::process::exit(error.exit_code());
        }
        Err(error) => error.exit(),
    };
    let json_errors = cli.json_errors;
    match run(cli) {
        Err(error) if json_errors => {
            eprintln!("{}", client::error_details(&error));
            std::process::exit(1);
        }
        result => result,
    }
}

#[tokio::main]
async fn run(cli: Cli) -> Result<()> {
    let command = match cli.command {
        None | Some(Action::Serve) => return frameflow::serve().await,
        Some(Action::AgentSkill) => {
            print!("{}", client::AGENT_SKILL);
            return Ok(());
        }
        Some(Action::StickmanSkill) => {
            print!("{}", client::STICKMAN_SKILL);
            return Ok(());
        }
        Some(Action::Client(command)) => *command,
    };
    let client = FrameflowClient::new(cli.server)?;
    let result = match command {
        Command::Health => client.health().await?,
        Command::List { summary, stage, request_id, limit, offset } => {
            if summary || stage.is_some() || request_id.is_some() || limit.is_some() || offset.is_some() {
                client.task_page(stage.as_deref(), request_id, limit.unwrap_or(20), offset.unwrap_or(0)).await?
            } else {
                client.get("/api/tasks").await?
            }
        }
        Command::TrendSources => client.trend_sources().await?,
        Command::SearchDouyin {keyword, source, urls, days, sort, limit} => client.search_douyin_videos(json!({
            "keyword":keyword,"source":source,"urls":urls,"days":days,"sort":sort,"limit":limit
        })).await?,
        Command::Trends {platforms,topic,kind,keyword,exclude,hours,entered_hours,limit,refresh,offline} => client.trends(json!({
            "platforms": platforms, "topic":topic, "kind":kind.unwrap_or_default(), "keyword":keyword,
            "exclude":exclude,"hours":hours,"entered_hours":entered_hours,"limit":limit,"refresh":refresh,"offline":offline
        })).await?,
        Command::Timeline(timeline) => timeline.run(&client).await?,
        Command::Skills => client.video_skills().await?,
        Command::Director { file } => {
            let request = match file {
                Some(path) => serde_json::from_str(read_input(&path).await?.trim_start_matches('\u{feff}'))?,
                None => serde_json::json!({"action":"catalog"}),
            };
            client.stickman_director(request).await?
        }
        Command::SkillMaterials { pack } => client.install_skill_materials(&pack).await?,
        Command::Accounts => client.accounts().await?,
        Command::Deliveries { account } => client.deliveries(account).await?,
        Command::CancelDelivery { id, job } => client.cancel_delivery(id, job).await?,
        Command::Receipts { id } => client.receipts(id).await?,
        Command::Dispatch {
            id,
            accounts,
            copies,
            expected_updated_at,
            mode,
            creative_statement,
            rights_confirmed,
            confirm_publish,
        } => {
            let copies = copies
                .as_deref()
                .map(serde_json::from_str::<serde_json::Value>)
                .transpose()?;
            client
                .dispatch(
                    id,
                    json!({
                        "accounts":accounts,"copies":copies,"expected_updated_at":expected_updated_at,"mode":mode,
                        "creative_statement":creative_statement,"rights_confirmed":rights_confirmed,
                        "confirm_publish":confirm_publish
                    }),
                )
                .await?
        }
        Command::Study {
            references,
            local,
            source,
            model_consent,
            transcribe,
            listen,
        } => {
            if local {
                client.measure_videos(&references,source.as_deref().unwrap_or("auto")).await?
            } else {
                client.study_videos(&references, model_consent, transcribe, listen).await?
            }
        }
        Command::SaveSkill {
            file,
            references,
            level,
            aspect,
        } => {
            let source = tokio::fs::read_to_string(file).await?;
            let data: serde_json::Value =
                serde_json::from_str(source.trim_start_matches('\u{feff}'))?;
            let level = level.as_deref().or_else(||data["level"].as_str()).unwrap_or("story");
            let aspect = aspect.map(Aspect::as_str).or_else(||data["aspect"].as_str()).unwrap_or("vertical");
            client.save_video_skill(&references,&data,level,aspect).await?
        }
        Command::PlanWithSkill {
            id,
            topic,
            notes,
            model_consent,
        } => {
            client
                .plan_with_skill(&id, &topic, &notes, model_consent)
                .await?
        }
        Command::Get { id, summary: false } => client.get(&format!("/api/tasks/{id}")).await?,
        Command::Get { id, summary: true } => client.task_status(id.parse()?, 0, false).await?,
        Command::Wait { id, timeout_seconds, latest_render } => client.wait_task(id, timeout_seconds, latest_render).await?,
        Command::Materials { query, limit, offset } => client.materials(query.as_deref(), limit, offset).await?,
        Command::ImportMaterial { file, credit, rights_confirmed } => {
            require_rights(rights_confirmed)?;
            client.import_material(&file, credit.as_deref()).await?
        }
        Command::ImportAudio { file, options, rights_confirmed } => {
            require_rights(rights_confirmed)?;
            client.import_audio(&file, options).await?
        }
        Command::Import(args) => {
            require_rights(args.rights_confirmed)?;
            client
                .import_video(
                    &args.file,
                    args.title.as_deref(),
                    &args.description,
                    &args.tags,
                )
                .await?
        }
        Command::Resolve {
            link,
            rights_confirmed,
        } => {
            require_rights(rights_confirmed)?;
            client
                .post(
                    "/api/resolve",
                    json!({ "link": link, "rights_confirmed": true }),
                )
                .await?
        }
        Command::Analyze {
            id,
            expected_updated_at,
            scene_threshold,
            min_shot_seconds,
            wait,
        } => {
            let task = client
                .post(
                    &format!("/api/tasks/{id}/analyze"),
                    json!({ "expected_updated_at": expected_updated_at,
                    "scene_threshold": scene_threshold, "min_shot_seconds": min_shot_seconds }),
                )
                .await?;
            client.maybe_wait(task, wait.seconds(), false).await?
        }
        Command::Covers {
            id,
            portrait,
            landscape,
        } => {
            client
                .set_covers(&id, portrait.as_deref(), landscape.as_deref())
                .await?
        }
        Command::Render { id, aspect, wait } => {
            let task = client
                .post(
                    &format!("/api/tasks/{id}/render"),
                    json!({ "aspect": aspect.as_str() }),
                )
                .await?;
            client.maybe_wait(task, wait.seconds(), true).await?
        }
        Command::Publish(args) => {
            require_rights(args.rights_confirmed)?;
            client
                .post(
                    &format!("/api/tasks/{}/publish", args.id),
                    json!({
                        "platforms": args.platforms,
                        "rights_confirmed": true,
                        "creative_statement": args.creative_statement,
                    }),
                )
                .await?
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn require_rights(confirmed: bool) -> Result<()> {
    if !confirmed {
        bail!("pass --rights-confirmed to confirm the content rights");
    }
    Ok(())
}
