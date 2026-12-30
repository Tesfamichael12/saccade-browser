//! Command-line interface for Saccade.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use saccade_browser::{
    ApproxTokenCounter, BudgetOptions, Observation, TokenCounter, budget, diff, diff_with_history,
};
use serde::Serialize;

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
        /// Ranked-node offset for continuing a partial observation.
        #[arg(long, default_value_t = 0)]
        cursor: usize,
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
    Doctor,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Json,
    Text,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Command::Budget {
            input,
            max_tokens,
            goal,
            cursor,
            format,
        } => {
            let observation = read_observation(&input)?;
            let mut options = BudgetOptions::new(max_tokens).with_cursor(cursor);
            if let Some(goal) = goal {
                options = options.with_goal(goal);
            }
            let result = budget(&observation, &options, &ApproxTokenCounter::default())?;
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
        } => {
            let observation = read_observation(&input)?;
            let mut options = BudgetOptions::new(max_tokens);
            if let Some(goal) = goal {
                options = options.with_goal(goal);
            }
            let counter = ApproxTokenCounter::default();
            let mut checksum: u64 = 0;
            for _ in 0..iterations {
                let result = budget(
                    std::hint::black_box(&observation),
                    std::hint::black_box(&options),
                    &counter,
                )?;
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
        Command::Doctor => {
            let counter = ApproxTokenCounter::default();
            println!("saccade {}", env!("CARGO_PKG_VERSION"));
            println!("protocol {}", saccade_browser::PROTOCOL_VERSION);
            println!(
                "token estimator: {} ({} chars per token; estimate only)",
                counter.name(),
                ApproxTokenCounter::DEFAULT_CHARS_PER_TOKEN
            );
            println!("browser backend: unavailable in this release (CDP backend is next)");
            println!("status: ok");
        }
    }

    Ok(())
}

fn read_input(path: &str) -> Result<String, Box<dyn std::error::Error>> {
    if path == "-" {
        let mut buffer = String::new();
        io::stdin().read_to_string(&mut buffer)?;
        Ok(buffer)
    } else {
        Ok(fs::read_to_string(Path::new(path))?)
    }
}

fn read_observation(path: &str) -> Result<Observation, Box<dyn std::error::Error>> {
    let data = read_input(path)?;
    let observation: Observation = serde_json::from_str(&data)?;
    observation.validate()?;
    Ok(observation)
}

fn print_json<T: Serialize>(value: &T) -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
