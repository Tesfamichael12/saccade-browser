//! Counts the tokens of each text in a JSON list on standard input, with two tokenizers. Used by
//! `bench/experiments.py languages`.

use std::io::{self, Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let texts: Vec<String> = serde_json::from_str(&input)?;
    let (older, newer) = (tiktoken_rs::cl100k_base()?, tiktoken_rs::o200k_base()?);
    let counts: Vec<[usize; 2]> = texts
        .iter()
        .map(|text| [&older, &newer].map(|counter| counter.encode_ordinary(text).len()))
        .collect();
    println!("{}", serde_json::to_string(&counts)?);
    Ok(())
}
