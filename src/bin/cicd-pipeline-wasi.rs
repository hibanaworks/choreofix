use choreofix::{imp, shell};

#[path = "../tasks/cicd_pipeline/mod.rs"]
mod pipeline;

#[hibana_runtime::main]
async fn main() -> shell::ShellResult<()> {
    let mut args = std::env::args().skip(1);
    let usage = || {
        shell::ShellError::message("usage: cicd-pipeline-wasi GUEST.wasm|--projection [16M|16H]")
    };
    let path = args.next().ok_or_else(usage)?;
    let task = args.next();
    if args.next().is_some() {
        return Err(usage());
    }
    match task.as_deref() {
        Some("16H") => return pipeline::hard::run(&path).await,
        None | Some("16M") => {}
        _ => return Err(usage()),
    }
    if path == "--projection" {
        println!("{}", pipeline::projection());
        return Ok(());
    }
    let program = std::fs::read(path)?;
    pipeline::run_stdio(&program).await
}
