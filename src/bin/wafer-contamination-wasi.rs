use choreofix::shell::{ShellError, ShellResult};

#[path = "../tasks/wafer_fabrication/mod.rs"]
pub mod wafer;

#[hibana_runtime::main]
async fn main() -> ShellResult<()> {
    let mut args = std::env::args().skip(1);
    let usage =
        || ShellError::message("usage: wafer-contamination-wasi GUEST.wasm|--projection [15H]");
    let path = args.next().ok_or_else(usage)?;
    if !matches!(
        (args.next().as_deref(), args.next()),
        (None | Some("15H"), None)
    ) {
        return Err(usage());
    }
    wafer::contamination::run(&path).await
}
