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

    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Start the local video editor (also the default with no arguments).
    Serve,
    #[command(flatten)]
    Client(Box<Command>),
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check that the local workbench is reachable.
    Health,
    /// List all saved video tasks.
    List,
    /// Work with the same versioned, local timelines as the web editor.
    #[command(subcommand)]
    Timeline(Timeline),
    /// List reusable video skills, including built-in styles.
    Skills,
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
    Get { id: String },
    /// Import a local video file.
    Import(ImportArgs),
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
    Render { id: String, aspect: Aspect },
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

#[derive(Debug, Subcommand)]
enum Timeline {
    /// List projects or inspect one project by UUID.
    Show {
        id: Option<uuid::Uuid>,
    },
    /// List saved trials or inspect one trial, including its local dialogue.
    Trials {
        id: uuid::Uuid,
        trial: Option<uuid::Uuid>,
    },
    /// Compare two saved cuts without editing the project or sending their prompts.
    CompareTrials {
        id: uuid::Uuid,
        a: uuid::Uuid,
        b: uuid::Uuid,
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
        /// Continue a proposal JSON from suggest or a compatible saved trial.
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
        file: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Name this cut without consuming an undo step.
    SaveVersion {
        id: uuid::Uuid,
        revision: u64,
        name: String,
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
    /// Start an independent MP4 task, without publishing.
    Export {
        id: uuid::Uuid,
        revision: u64,
        #[arg(long)]
        rights_confirmed: bool,
    },
}

async fn read_trial(file: PathBuf, id: uuid::Uuid, revision: u64) -> Result<serde_json::Value> {
    let text = tokio::fs::read_to_string(file).await?;
    let p: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    if p["project_id"] != json!(id) || p["revision"] != revision {
        bail!("trial project or revision mismatch");
    }
    if !p["ops"].is_array() || !p["rounds"].is_array() {
        bail!("expected a compatible proposal with operations and rounds");
    }
    Ok(p)
}

impl Timeline {
    async fn run(self, client: &FrameflowClient) -> Result<serde_json::Value> {
        match self {
            Self::Show { id } => client.timelines(id).await,
            Self::Trials { id, trial } => client.trials(id,trial).await,
            Self::CompareTrials { id, a, b } => client.compare_trials(id,a,b).await,
            Self::SaveTrial {id,revision,name,file} => {
                let p = read_trial(file,id,revision).await?;
                client.save_trial(id,json!({"revision":revision,"name":name,"ops":p["ops"],"rounds":p["rounds"]})).await
            }
            Self::SaveVersion { id, revision, name } => client.edit_timeline(id, json!({"revision":revision,"version":{"action":"save","name":name}})).await,
            Self::RestoreVersion { id, revision, saved_revision, dry_run } => client.edit_timeline(id, json!({"revision":revision,"version":{"action":"restore","revision":saved_revision},"dry_run":dry_run})).await,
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
                let p=if let Some(file)=prior {read_trial(file,id,revision).await?}else{json!({"ops":[],"rounds":[]})};
                let mut result=client
                .suggest_edit(
                    id,
                    json!({"revision":revision,"prompt":prompt,"prior":p["ops"],"clip":clip,"playhead":playhead,"ripple":ripple,
                        "compact":{"unit":unit,"script_srt":script_srt,"atomic_groups":atomic_groups,"must_keep":must_keep},
                        "accents":{"index":backing,"gap":gap},
                        "broll":(!material.is_empty()).then(||json!({"sources":material.iter().map(|id|json!({"material":id})).collect::<Vec<_>>(),
                            "lines":line,"inset":inset,"fade":fade})),
                        "silence":{"min_ms":min_ms,"edge_ms":edge_ms,"threshold_db":threshold_db}}),
                )
                .await?;
                let mut rounds:Vec<serde_json::Value>=serde_json::from_value(p["rounds"].clone())?;
                let end=result["ops"].as_array().map_or(0,Vec::len);
                rounds.push(json!({"prompt":prompt,"end":end}));
                result["rounds"]=json!(rounds);
                Ok(result)
            },
            Self::Apply {
                id,
                revision,
                file,
                dry_run,
            } => {
                let text = tokio::fs::read_to_string(&file).await?;
                if file
                    .extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case("srt"))
                {
                    return client.edit_timeline(id, json!({"revision":revision,"ops":[{"op":"import_srt","srt":text}],"dry_run":dry_run})).await;
                }
                let body: serde_json::Value =
                    serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
                if let Some(v) = body.get("project_id")
                    && v != &json!(id)
                {
                    bail!("proposal belongs to another project");
                }
                if let Some(v) = body.get("revision")
                    && v != revision
                {
                    bail!("proposal revision mismatch");
                }
                let ops = body.get("ops").unwrap_or(&body);
                if !ops.is_array() {
                    bail!("expected an array of edit operations");
                }
                client
                    .edit_timeline(id, json!({"revision":revision,"ops":ops,"dry_run":dry_run}))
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
            Self::Export {
                id,
                revision,
                rights_confirmed,
            } => {
                require_rights(rights_confirmed)?;
                client.export_timeline(id, revision).await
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
        .spawn(Cli::parse)?
        .join()
        .expect("frameflow argument parser panicked");
    #[cfg(not(all(windows, debug_assertions)))]
    let cli = Cli::parse();
    run(cli)
}

#[tokio::main]
async fn run(cli: Cli) -> Result<()> {
    let command = match cli.command {
        None | Some(Action::Serve) => return frameflow::serve().await,
        Some(Action::Client(command)) => *command,
    };
    let client = FrameflowClient::new(cli.server)?;
    let result = match command {
        Command::Health => client.get("/api/health").await?,
        Command::List => client.get("/api/tasks").await?,
        Command::Timeline(timeline) => timeline.run(&client).await?,
        Command::Skills => client.video_skills().await?,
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
                client
                    .measure_videos(&references, source.as_deref().unwrap_or("auto"))
                    .await?
            } else {
                client
                    .study_videos(&references, model_consent, transcribe, listen)
                    .await?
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
            let level = level
                .as_deref()
                .or_else(|| data["level"].as_str())
                .unwrap_or("story");
            let aspect = aspect
                .map(Aspect::as_str)
                .or_else(|| data["aspect"].as_str())
                .unwrap_or("vertical");
            client
                .save_video_skill(&references, &data, level, aspect)
                .await?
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
        Command::Get { id } => client.get(&format!("/api/tasks/{id}")).await?,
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
        } => {
            client
                .post(
                    &format!("/api/tasks/{id}/analyze"),
                    json!({ "expected_updated_at": expected_updated_at,
                    "scene_threshold": scene_threshold, "min_shot_seconds": min_shot_seconds }),
                )
                .await?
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
        Command::Render { id, aspect } => {
            client
                .post(
                    &format!("/api/tasks/{id}/render"),
                    json!({ "aspect": aspect.as_str() }),
                )
                .await?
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
