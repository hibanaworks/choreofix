use choreofix::{imp, shell};

#[path = "../tasks/cicd_pipeline/mod.rs"]
pub mod pipeline;

#[hibana_runtime::main]
async fn main() -> shell::ShellResult<()> {
    let mut args = std::env::args().skip(1);
    let usage =
        || shell::ShellError::message("usage: cicd-pipeline-hard-wasi GUEST.wasm|--projection 16H");
    let path = args.next().ok_or_else(usage)?;
    if args.next().as_deref() != Some("16H") || args.next().is_some() {
        return Err(usage());
    }
    pipeline::hard::run(&path).await
}
