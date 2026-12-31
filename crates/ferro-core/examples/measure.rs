//! Measures copying of many small files or one large file.
//!
//! `cargo run --release -p ferro-core --example measure -- FOLDER [FILES] [BYTES]`

use std::time::Instant;

use ferro_core::{Config, Engine, Options, Probe, Request};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let base = args.next().ok_or("a folder is needed")?;
    let files: usize = args.next().map_or(Ok(10_000), |n| n.parse())?;
    let bytes: usize = args.next().map_or(Ok(4096), |n| n.parse())?;
    let dir = std::path::PathBuf::from(base).canonicalize()?.join("ferro-measure");
    std::fs::create_dir_all(dir.join("from/many"))?;
    std::fs::create_dir_all(dir.join("to"))?;
    let block = vec![0x5Au8; bytes.min(1 << 20)];
    for index in 0..files {
        let mut file = std::fs::File::create(dir.join(format!("from/many/{index}")))?;
        let mut left = bytes;
        while left > 0 {
            let part = left.min(block.len());
            std::io::Write::write_all(&mut file, &block[..part])?;
            left -= part;
        }
    }
    let config = Config {
        state_dir: dir.join("state"),
        home_trash: dir.join("Trash"),
        probe: Probe::default(),
    };
    let engine = Engine::open(config)?;
    let start = Instant::now();
    let request = Request::Copy { sources: vec![dir.join("from/many")], target: dir.join("to") };
    let plan = engine.plan(request)?;
    let planned = start.elapsed();
    let report = engine.start(plan, Options::default())?.wait();
    let copied = start.elapsed() - planned;
    println!("{files} files of {bytes} bytes: plan {planned:.2?}, copy {copied:.2?}");
    println!("{} done, {} failed", report.done(), report.failed());
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}
