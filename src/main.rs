//! Command-line interface for Saccade.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use saccade_browser::browser::{browser_version, complete_url, find_browser};
use saccade_browser::config::Settings;
use saccade_browser::ipc::{self, Start};
use saccade_browser::mcp::Server;
use saccade_browser::net::DataMode;
use saccade_browser::receipt::{Ceiling, Receipt};
use saccade_browser::session;
use saccade_browser::trace::{self, Recording, Trace, names_of_secrets};
use saccade_browser::{
    ApproxTokenCounter, Browser, BrowserOptions, BudgetOptions, Error, IdTracker,
    O200kTokenCounter, Observation, RawPage, TokenCounter, View, budget, diff, diff_with_history,
    render_view,
};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, Parser)]
#[command(
    name = "saccade",
    version,
    about = "Budgeted observation, checked actions and receipts for browser agents."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Open a page in a session that stays open for the next commands.
    Open {
        /// Address of the page. https:// is added when it is missing.
        url: String,
        #[command(flatten)]
        show: SessionShow,
        #[command(flatten)]
        session: SessionName,
        #[command(flatten)]
        start: StartArgs,
    },
    /// Press the mouse button on an item, such as e11 or 'button:Save'.
    Click {
        /// Identifier, or role and name.
        target: String,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Replace the content of a field.
    Fill {
        /// Identifier, or role and name.
        target: String,
        /// New content. Other programs on this computer can see it while the command runs.
        #[arg(required_unless_present = "value_env", conflicts_with = "value_env")]
        value: Option<String>,
        /// Take a secret from this environment variable. It is never shown.
        #[arg(long, value_name = "NAME")]
        value_env: Option<String>,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Choose an entry of a list.
    Select {
        /// Identifier, or role and name.
        target: String,
        /// Visible text of the entry.
        option: String,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Press a key, such as Enter, Escape or Control+A.
    Press {
        /// Key name.
        key: String,
        /// Item that receives the key.
        #[arg(long, value_name = "TARGET")]
        on: Option<String>,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Scroll up, down or to an item.
    Scroll {
        /// 'up', 'down', an identifier, or role and name.
        to: String,
        #[command(flatten)]
        step: StepArgs,
    },
    /// Run the checked steps of a file and stop at the first wrong result.
    Run {
        /// JSON file with a list of steps, or '-' to read standard input.
        file: String,
        /// Continue a stopped run at this step number.
        #[arg(long, value_name = "STEP")]
        from: Option<usize>,
        /// Only check the steps.
        #[arg(long)]
        dry_run: bool,
        #[command(flatten)]
        reply: ReplyArgs,
    },
    /// Show the tokens, data and time that a session used.
    Receipt {
        #[command(flatten)]
        session: SessionName,
        /// Output format.
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,
    },
    /// Save a table or list of the open page as CSV or JSON.
    ///
    /// Cells can hold text from a website that a spreadsheet program would run as a formula.
    Export {
        /// Number of the table. Without it, a page with several lists them.
        #[arg(long, value_name = "NUMBER")]
        table: Option<usize>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = TableFormat::Csv)]
        format: TableFormat,
        /// Write to this new file instead of printing.
        #[arg(long, short, value_name = "FILE")]
        output: Option<PathBuf>,
        #[command(flatten)]
        session: SessionName,
    },
    /// Check a saved receipt in an automated test. Fails when the run failed or cost too much.
    ///
    /// Save one with 'saccade receipt --format json'. Exit codes: 0 good, 1 too much or failed.
    Check {
        /// Receipt file, or '-' to read standard input.
        receipt: String,
        /// Most tokens in Saccade's output.
        #[arg(long)]
        max_tokens: Option<u64>,
        /// Most bytes received.
        #[arg(long)]
        max_bytes: Option<u64>,
        /// Most seconds.
        #[arg(long)]
        max_seconds: Option<f64>,
        /// Highest estimated price.
        #[arg(long)]
        max_price: Option<f64>,
    },
    /// Print the completion script of a shell.
    Completions {
        /// Name of the shell.
        shell: clap_complete::Shell,
    },
    /// Write manual pages to a folder.
    Manual {
        /// Existing folder.
        folder: PathBuf,
    },
    /// Close a session and delete its browser profile.
    Close {
        #[command(flatten)]
        session: SessionName,
    },
    /// List open sessions.
    Sessions,
    /// Record a run in one file, and repeat it without a network.
    #[command(subcommand)]
    Trace(TraceCommand),
    /// Serve AI agents through MCP on standard input and output.
    Mcp {
        /// Environment variable that the agent may type with value_env. Repeat for more.
        #[arg(long, value_name = "NAME")]
        secret: Vec<String>,
        #[command(flatten)]
        start: StartArgs,
    },
    /// Background process of a session. Started by 'open'.
    #[command(hide = true)]
    Serve {
        #[command(flatten)]
        session: SessionName,
    },
    /// Print a short view of a page: of the open session, or of an address in a new browser.
    Look {
        /// Address of a page to read once. Without it, the open session is used.
        url: Option<String>,
        #[command(flatten)]
        show: Show,
        #[command(flatten)]
        session: SessionName,
        #[command(flatten)]
        browser: BrowserArgs,
        /// Longest time to wait for the page, in seconds.
        #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u64).range(1..=600))]
        timeout: u64,
        /// Also save the captured page for 'saccade view'. Passwords are removed, but the file
        /// contains everything else on the page.
        #[arg(long, value_name = "FILE", requires = "url")]
        save_sample: Option<PathBuf>,
    },
    /// Print the view of a page saved with 'look --save-sample', without a browser.
    View {
        /// Saved page, or '-' to read standard input.
        #[arg(long, value_name = "FILE", default_value = "-")]
        input: String,
        #[command(flatten)]
        show: Show,
    },
    /// Count the tokens of each text in a JSON list on standard input. Used by the benchmark.
    #[command(hide = true)]
    Count,
    /// Apply a hard estimated-token budget to an observation JSON document.
    Budget {
        /// Input observation JSON file, or '-' to read standard input.
        #[arg(long, value_name = "FILE", default_value = "-")]
        input: String,
        /// Maximum estimated tokens for the rendered content.
        #[arg(long)]
        max_tokens: usize,
        /// Optional goal used to rank matching elements first.
        #[arg(long)]
        goal: Option<String>,
        /// 'next_cursor' of a partial result, to continue it with the same goal.
        #[arg(long)]
        cursor: Option<String>,
        /// How tokens are counted.
        #[arg(long, value_enum, default_value_t = Tokenizer::O200kBase)]
        tokenizer: Tokenizer,
        /// Output format.
        #[arg(long, value_enum, default_value_t = OutputFormat::Json)]
        format: OutputFormat,
    },
    /// Run the budget engine repeatedly for local performance comparison.
    Bench {
        /// Input observation JSON file.
        #[arg(long, value_name = "FILE")]
        input: String,
        /// Number of budget iterations.
        #[arg(long, default_value_t = 1000)]
        iterations: u64,
        /// Maximum estimated tokens for the rendered content.
        #[arg(long)]
        max_tokens: usize,
        /// Optional goal used to rank matching elements first.
        #[arg(long)]
        goal: Option<String>,
        /// How tokens are counted.
        #[arg(long, value_enum, default_value_t = Tokenizer::O200kBase)]
        tokenizer: Tokenizer,
    },
    /// Compare two observation JSON documents.
    Diff {
        /// Earlier observation JSON document.
        #[arg(long, value_name = "FILE")]
        before: String,
        /// Later observation JSON document.
        #[arg(long, value_name = "FILE")]
        after: String,
        /// Optional older observation used to detect restored nodes.
        #[arg(long, value_name = "FILE")]
        earlier: Option<String>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,
    },
    /// Validate an observation JSON document.
    Validate {
        /// Input observation JSON file, or '-' to read standard input.
        #[arg(long, value_name = "FILE", default_value = "-")]
        input: String,
    },
    /// Check the local installation and print build information.
    Doctor {
        #[command(flatten)]
        browser: BrowserArgs,
    },
}

#[derive(Debug, Subcommand)]
enum TraceCommand {
    /// Open a page, run steps and save everything that is needed to repeat them.
    Record {
        /// New trace file.
        file: PathBuf,
        /// Address of the first page.
        url: String,
        /// JSON file with a list of steps, or '-' to read standard input.
        steps: String,
        /// Allow steps that normally need approval, such as paying. They really happen.
        #[arg(long)]
        allow_risky: bool,
        /// When a step fails, also save a picture of the page. Nothing is removed from it, so none
        /// is taken after a secret was typed.
        #[arg(long)]
        screenshot: bool,
        #[command(flatten)]
        start: StartArgs,
    },
    /// Repeat a recorded run without a network.
    ///
    /// Exit codes: 0 same result, 1 different result, 2 invalid file, 3 data is missing.
    Replay {
        /// Trace file. Scripts of its pages run in the browser, without a network.
        file: PathBuf,
        /// Accept only an exact result.
        #[arg(long)]
        strict: bool,
        /// Try the steps of this file on the recorded pages instead of the recorded steps.
        #[arg(long, value_name = "FILE", conflicts_with = "strict")]
        steps: Option<String>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
        format: OutputFormat,
        #[command(flatten)]
        browser: BrowserArgs,
    },
    /// Show what is in a trace, and check the file.
    Inspect {
        /// Trace file.
        file: PathBuf,
    },
}

#[derive(Debug, Args)]
struct SessionName {
    /// Name of the session. Each has its own browser and logins.
    #[arg(long, default_value = "default")]
    session: String,
}

/// Settings of a new session.
#[derive(Debug, Args)]
struct StartArgs {
    /// Settings file. Without it, saccade.toml in the current folder is used when it exists.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// What to download.
    #[arg(long, value_enum)]
    data: Option<Data>,
    #[command(flatten)]
    browser: BrowserArgs,
    /// Longest time to wait for a page, in seconds.
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u64).range(1..=600))]
    timeout: u64,
}

impl StartArgs {
    fn start(self) -> Result<Start, Error> {
        let mut settings = Settings::load(self.config.as_deref())?;
        if let Some(data) = self.data {
            settings.data = match data {
                Data::Full => DataMode::Full,
                Data::Lite => DataMode::Lite,
                Data::Text => DataMode::Text,
            };
        }
        Ok(Start {
            settings,
            browser: self.browser.browser,
            headed: self.browser.headed,
            timeout: self.timeout,
            tool_tokens: None,
        })
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Data {
    /// Everything.
    Full,
    /// No images, video or fonts.
    Lite,
    /// Like lite, and no well-known advertising and tracking sites.
    Text,
}

/// How much of a page to print after opening it.
#[derive(Debug, Args)]
struct SessionShow {
    /// Maximum tokens for everything printed.
    #[arg(long)]
    max_tokens: Option<usize>,
    /// Show items that match this goal first.
    #[arg(long)]
    goal: Option<String>,
    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,
}

/// Options of a single action.
#[derive(Debug, Args)]
struct StepArgs {
    /// Text near the item, to choose between equal ones.
    #[arg(long = "in", value_name = "TEXT")]
    within: Option<String>,
    /// Expected result as role and name, such as 'status:Saved'.
    #[arg(long, value_name = "ROLE:NAME")]
    expect: Option<String>,
    /// Longest wait for the result, in milliseconds.
    #[arg(long)]
    timeout_ms: Option<u64>,
    /// Answer OK when the page asks a question in a browser dialog.
    #[arg(long)]
    accept_dialog: bool,
    #[command(flatten)]
    reply: ReplyArgs,
}

/// Options of every command that changes a page.
#[derive(Debug, Args)]
struct ReplyArgs {
    /// Approve one risky step with the code that was printed when it stopped.
    #[arg(long, value_name = "CODE")]
    approve: Option<String>,
    /// Maximum tokens of the change report.
    #[arg(long)]
    max_tokens: Option<usize>,
    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,
    #[command(flatten)]
    session: SessionName,
}

/// How much of a page to print, and in which form.
#[derive(Debug, Args)]
struct Show {
    /// Maximum tokens for everything printed. With --format json it limits only `content`.
    /// [default: 800, or max_tokens of the session's settings]
    #[arg(long)]
    max_tokens: Option<usize>,
    /// Show items that match this goal first.
    #[arg(long)]
    goal: Option<String>,
    /// Show everything, without a limit.
    #[arg(long, conflicts_with_all = ["max_tokens", "goal", "cursor"])]
    full: bool,
    /// Show only this item and what is inside it.
    #[arg(long, value_name = "ID")]
    at: Option<String>,
    /// Continue an earlier partial view. Repeat its goal, if it had one.
    #[arg(long)]
    cursor: Option<String>,
    /// How tokens are counted.
    #[arg(long, value_enum, default_value_t = Tokenizer::O200kBase)]
    tokenizer: Tokenizer,
    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,
}

#[derive(Debug, Args)]
struct BrowserArgs {
    /// Browser program to use instead of the one found automatically.
    #[arg(long, value_name = "PATH")]
    browser: Option<PathBuf>,
    /// Show the browser window.
    #[arg(long)]
    headed: bool,
}

impl BrowserArgs {
    fn options(self) -> BrowserOptions {
        BrowserOptions {
            executable: self.browser,
            headed: self.headed,
            ..BrowserOptions::default()
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Json,
    Text,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum TableFormat {
    Csv,
    Json,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Tokenizer {
    /// Real token counts for models using o200k_base; an estimate for other models.
    #[value(name = "o200k_base")]
    O200kBase,
    /// One token per four characters. Fast, but far too low for Amharic and similar scripts.
    Approx,
}

impl Tokenizer {
    fn counter(self) -> Box<dyn TokenCounter> {
        match self {
            Self::O200kBase => Box::new(O200kTokenCounter),
            Self::Approx => Box::new(ApproxTokenCounter::default()),
        }
    }
}

/// An error with a stable name.
fn named(name: &str, message: impl Into<String>) -> Box<dyn std::error::Error> {
    Error::Remote {
        name: name.to_owned(),
        message: message.into(),
    }
    .into()
}

type CommandResult = Result<ExitCode, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            match error.downcast_ref::<Error>() {
                Some(known) => eprintln!("error: {}: {known}", known.code()),
                None => eprintln!("error: {error}"),
            }
            match error.downcast_ref::<Error>() {
                Some(known) if known.code() == "interrupted" => ExitCode::from(130),
                Some(known) if known.code() == "invalid_trace" => ExitCode::from(2),
                _ => ExitCode::FAILURE,
            }
        }
    }
}

/// Send one action to the session.
fn act(mut action: Value, step: StepArgs, secret: Option<&str>) -> CommandResult {
    if let Some(within) = step.within {
        action["in"] = within.into();
    }
    if let Some(expect) = step.expect {
        let Some((role, name)) = expect.split_once(':') else {
            return Err(named(
                "invalid_arguments",
                "--expect needs a role and a name, such as 'status:Saved'",
            ));
        };
        action["expect"] = json!({"role": role.trim(), "name": name.trim()});
    }
    if let Some(time) = step.timeout_ms {
        action["timeout_ms"] = time.into();
    }
    if step.accept_dialog {
        action["accept_dialog"] = true.into();
    }
    let secrets = secret
        .and_then(|name| Some((name.to_owned(), std::env::var(name).ok()?)))
        .into_iter()
        .collect();
    let run = session::Run {
        steps: json!([action]),
        secrets,
        ..session::Run::default()
    };
    send_run(run, step.reply)
}

fn send_run(mut run: session::Run, reply: ReplyArgs) -> CommandResult {
    run.approve = reply.approve;
    run.max_tokens = reply.max_tokens;
    run.json = matches!(reply.format, OutputFormat::Json);
    ask(&reply.session.session, session::Command::Run(run), None)
}

/// Values of the environment variables that the steps name.
fn secrets_for(steps: &Value) -> HashMap<String, String> {
    names_of_secrets(steps)
        .into_iter()
        .filter_map(|name| Some((name.clone(), std::env::var(name).ok()?)))
        .collect()
}

/// Send a command to a session and print the answer.
fn ask(name: &str, command: session::Command, start: Option<&Start>) -> CommandResult {
    let reply = ipc::request(name, command, start)?;
    for note in &reply.notes {
        eprintln!("note: {note}");
    }
    if let Some(approval) = &reply.approval {
        eprintln!(
            "to approve exactly step {} once, add: --approve {}",
            approval.step, approval.code
        );
    }
    if !reply.output.is_empty() {
        println!("{}", reply.output);
    } else if let Some(name) = reply.error {
        return Err(Error::Remote {
            name,
            message: reply.message,
        }
        .into());
    }
    Ok(if reply.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn run(cli: Cli) -> CommandResult {
    match cli.command {
        Command::Open {
            url,
            show,
            session,
            start,
        } => {
            let show = session::Show {
                max_tokens: show.max_tokens,
                goal: show.goal,
                json: matches!(show.format, OutputFormat::Json),
                ..session::Show::default()
            };
            let open = session::Command::Open { url, show };
            return ask(&session.session, open, Some(&start.start()?));
        }
        Command::Click { target, step } => return act(json!({"click": target}), step, None),
        Command::Fill {
            target,
            value,
            value_env,
            step,
        } => {
            let mut action = json!({"fill": target});
            if let Some(value) = value {
                action["value"] = value.into();
            }
            if let Some(name) = &value_env {
                action["value_env"] = name.as_str().into();
            }
            return act(action, step, value_env.as_deref());
        }
        Command::Select {
            target,
            option,
            step,
        } => return act(json!({"select": target, "option": option}), step, None),
        Command::Press { key, on, step } => {
            let mut action = json!({"press": key});
            if let Some(on) = on {
                action["on"] = on.into();
            }
            return act(action, step, None);
        }
        Command::Scroll { to, step } => return act(json!({"scroll": to}), step, None),
        Command::Run {
            file,
            from,
            dry_run,
            reply,
        } => {
            let steps: Value = serde_json::from_str(&read_input(&file)?).map_err(Error::from)?;
            let run = session::Run {
                secrets: secrets_for(&steps),
                steps,
                from,
                dry_run,
                ..session::Run::default()
            };
            return send_run(run, reply);
        }
        Command::Receipt { session, format } => {
            let json = matches!(format, OutputFormat::Json);
            let receipt = session::Command::Receipt { json };
            return ask(&session.session, receipt, None);
        }
        Command::Export {
            table,
            format,
            output,
            session,
        } => {
            let export = session::Command::Export {
                number: table,
                json: matches!(format, TableFormat::Json),
                to_file: output.is_some(),
            };
            let Some(path) = output else {
                return ask(&session.session, export, None);
            };
            let reply = ipc::request(&session.session, export, None)?;
            for note in &reply.notes {
                eprintln!("note: {note}");
            }
            if let Some(name) = reply.error {
                return Err(named(&name, reply.message));
            }
            let mut file =
                fs::File::create_new(&path).map_err(|error| not_written(&path, &error))?;
            writeln!(file, "{}", reply.output).map_err(|error| not_written(&path, &error))?;
            println!("saved {}", path.display());
        }
        Command::Check {
            receipt,
            max_tokens,
            max_bytes,
            max_seconds,
            max_price,
        } => {
            let receipt: Receipt =
                serde_json::from_str(&read_input(&receipt)?).map_err(Error::from)?;
            let wrong = receipt.exceeds(&Ceiling {
                tokens: max_tokens,
                bytes: max_bytes,
                seconds: max_seconds,
                price: max_price,
            });
            if !wrong.is_empty() {
                println!("{}", wrong.join("\n"));
                return Ok(ExitCode::FAILURE);
            }
            println!("ok");
        }
        Command::Completions { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "saccade", &mut io::stdout());
        }
        Command::Manual { folder } => {
            clap_mangen::generate_to(Cli::command(), &folder)
                .map_err(|error| not_written(&folder, &error))?;
            println!("saved manual pages in {}", folder.display());
        }
        Command::Close { session } => {
            return ask(&session.session, session::Command::Close, None);
        }
        Command::Sessions => {
            for name in ipc::open_sessions()? {
                println!("{name}");
            }
        }
        Command::Trace(command) => return trace_command(command),
        Command::Mcp { secret, start } => {
            let mut secrets = HashMap::new();
            for name in secret {
                let value = std::env::var(&name).map_err(|_| {
                    let problem = format!("the environment variable {name} is not set");
                    named("secret_missing", problem)
                })?;
                secrets.insert(name, value);
            }
            let session = format!("mcp-{}", std::process::id());
            let closing = session.clone();
            ctrlc::set_handler(move || {
                let _ = ipc::request(&closing, session::Command::Close, None);
                std::process::exit(130);
            })?;
            let (input, output) = (io::stdin().lock(), io::stdout().lock());
            Server::new(input, output, session, start.start()?, secrets).run()?;
        }
        Command::Serve { session } => ipc::serve(&session.session, stop_on_signal()?)?,
        Command::Look {
            url: None,
            show,
            session,
            ..
        } => {
            let json = matches!(show.format, OutputFormat::Json);
            let show = session::Show {
                max_tokens: show.max_tokens,
                goal: show.goal,
                full: show.full,
                at: show.at,
                cursor: show.cursor,
                json,
            };
            return ask(&session.session, session::Command::Look { show }, None);
        }
        Command::Look {
            url: Some(url),
            show,
            browser,
            timeout,
            save_sample,
            ..
        } => {
            let options = BrowserOptions {
                load_limit: Duration::from_secs(timeout),
                interrupted: stop_on_signal()?,
                ..browser.options()
            };
            let capture = {
                // Leaving this block closes the browser before anything is printed.
                let mut browser = Browser::start(&options)?;
                let (page, notes) = browser.open(&complete_url(&url))?;
                let mut capture = browser.capture(&page)?;
                capture.notes.splice(0..0, notes);
                capture
            };
            for note in &capture.notes {
                eprintln!("note: {note}");
            }
            if let Some(path) = save_sample {
                save_private(&path, &serde_json::to_vec_pretty(&capture.page)?)?;
            }
            print_view(&capture.page, show, &capture.notes)?;
        }
        Command::View { input, show } => {
            let page: RawPage = serde_json::from_str(&read_input(&input)?).map_err(Error::from)?;
            print_view(&page, show, &[])?;
        }
        Command::Budget {
            input,
            max_tokens,
            goal,
            cursor,
            tokenizer,
            format,
        } => {
            let observation = read_observation(&input)?;
            let mut options = BudgetOptions::new(max_tokens);
            options.cursor = cursor;
            if let Some(goal) = goal {
                options = options.with_goal(goal);
            }
            let result = budget(&observation, &options, tokenizer.counter().as_ref())?;
            match format {
                OutputFormat::Json => print_json(&result)?,
                OutputFormat::Text => println!("{}", result.content),
            }
        }
        Command::Bench {
            input,
            iterations,
            max_tokens,
            goal,
            tokenizer,
        } => {
            let observation = read_observation(&input)?;
            let mut options = BudgetOptions::new(max_tokens);
            if let Some(goal) = goal {
                options = options.with_goal(goal);
            }
            let counter = tokenizer.counter();
            let mut checksum: u64 = 0;
            for _ in 0..iterations {
                let result = budget(&observation, &options, counter.as_ref())?;
                checksum = checksum.wrapping_add(
                    result.budget.estimated_tokens as u64 + result.stats.nodes_included as u64,
                );
            }
            println!("ok tokens={checksum}");
        }
        Command::Diff {
            before,
            after,
            earlier,
            format,
        } => {
            let baseline = read_observation(&before)?;
            let current = read_observation(&after)?;
            let delta = if let Some(earlier_path) = earlier {
                let history = read_observation(&earlier_path)?;
                diff_with_history(&history, &baseline, &current)?
            } else {
                diff(&baseline, &current)?
            };
            match format {
                OutputFormat::Json => print_json(&delta)?,
                OutputFormat::Text => println!("{}", delta.render_text()),
            }
        }
        Command::Validate { input } => {
            let observation = read_observation(&input)?;
            println!(
                "valid observation: document={} nodes={}",
                observation.document,
                observation.nodes.len()
            );
        }
        Command::Count => {
            let texts: Vec<String> = serde_json::from_str(&read_input("-")?)?;
            let counts: Vec<usize> = texts
                .iter()
                .map(|text| O200kTokenCounter.count(text))
                .collect();
            println!("{}", serde_json::to_string(&counts)?);
        }
        Command::Doctor { browser } => {
            println!("saccade {}", env!("CARGO_PKG_VERSION"));
            println!("protocol {}", saccade_browser::PROTOCOL_VERSION);
            println!(
                "token counter: {} (an estimate for models that use another tokenizer)",
                O200kTokenCounter.name()
            );
            let options = browser.options();
            let program = find_browser(options.executable.as_deref())?;
            println!(
                "browser: {} ({})",
                program.display(),
                browser_version(&program).unwrap_or_else(|| "unknown version".to_owned())
            );
            Browser::start(&options)?;
            println!("browser starts: yes");
            println!("status: ok");
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn print_view(
    page: &RawPage,
    show: Show,
    notes: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let view = View::new(page, &mut IdTracker::new());
    let observation = match &show.at {
        Some(id) => view.part(id)?,
        None => view.observation,
    };
    let options = BudgetOptions {
        max_tokens: if show.full {
            u32::MAX as usize
        } else {
            show.max_tokens.unwrap_or(800)
        },
        goal: show.goal,
        cursor: show.cursor,
    };
    let counter = show.tokenizer.counter();
    match show.format {
        OutputFormat::Json => print_json(&budget(&observation, &options, counter.as_ref())?),
        OutputFormat::Text => {
            println!(
                "{}",
                render_view(&observation, &options, notes, counter.as_ref())?
            );
            Ok(())
        }
    }
}

/// A flag that Ctrl+C or a request to end sets, so that the browser can be closed first.
fn stop_on_signal() -> Result<Arc<AtomicBool>, Box<dyn std::error::Error>> {
    let stopped = Arc::new(AtomicBool::new(false));
    let flag = stopped.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    Ok(stopped)
}

/// Write a file that only the current user can read.
fn save_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // The mode above has no effect on a file that already exists.
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    file.write_all(data)
}

fn trace_command(command: TraceCommand) -> CommandResult {
    match command {
        TraceCommand::Record {
            file,
            url,
            steps,
            allow_risky,
            screenshot,
            start,
        } => {
            if file.exists() {
                let problem = format!("{} exists already", file.display());
                return Err(named("trace_not_saved", problem));
            }
            let start = start.start()?;
            let steps: Value = serde_json::from_str(&read_input(&steps)?).map_err(Error::from)?;
            let trace = trace::record(Recording {
                url,
                secrets: secrets_for(&steps),
                steps,
                settings: start.settings,
                browser: BrowserOptions {
                    executable: start.browser,
                    headed: start.headed,
                    load_limit: Duration::from_secs(start.timeout),
                    interrupted: stop_on_signal()?,
                    ..BrowserOptions::default()
                },
                allow_risky,
                picture: screenshot,
            })?;
            trace.save(&file)?;
            println!("{}", trace.inspect());
            println!("saved {}", file.display());
            let passed = trace.steps.iter().all(|step| step.error.is_none());
            Ok(if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        TraceCommand::Replay {
            file,
            strict,
            steps,
            format,
            browser,
        } => {
            let trace = Trace::load(&file)?;
            let options = BrowserOptions {
                interrupted: stop_on_signal()?,
                ..browser.options()
            };
            if let Some(steps) = steps {
                let steps = serde_json::from_str(&read_input(&steps)?).map_err(Error::from)?;
                let result = trace.try_steps(&steps, &options)?;
                match format {
                    OutputFormat::Text => println!("{}", result.render_text()),
                    OutputFormat::Json => print_json(&result)?,
                }
                return Ok(ExitCode::from(result.exit_code()));
            }
            let result = trace.replay(&options)?;
            match format {
                OutputFormat::Text => println!("{}", result.render_text()),
                OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&result)?),
            }
            Ok(ExitCode::from(result.exit_code(strict)))
        }
        TraceCommand::Inspect { file } => {
            println!("{}", Trace::load(&file)?.inspect());
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn not_written(path: &Path, error: &io::Error) -> Box<dyn std::error::Error> {
    let problem = format!("could not write {}: {error}", path.display());
    named("file_not_written", problem)
}

fn read_input(path: &str) -> Result<String, Box<dyn std::error::Error>> {
    let text = if path == "-" {
        io::read_to_string(io::stdin())
    } else {
        fs::read_to_string(path)
    };
    text.map_err(|error| named("file_not_read", format!("could not read {path}: {error}")))
}

fn read_observation(path: &str) -> Result<Observation, Box<dyn std::error::Error>> {
    let data = read_input(path)?;
    let observation: Observation = serde_json::from_str(&data).map_err(Error::from)?;
    observation.validate()?;
    Ok(observation)
}

fn print_json<T: Serialize>(value: &T) -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
