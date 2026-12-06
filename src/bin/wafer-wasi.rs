use choreofix::shell::{ShellError, ShellResult};

#[path = "../tasks/wafer_fabrication/mod.rs"]
pub mod wafer;

#[hibana_runtime::main]
async fn main() -> ShellResult<()> {
    let mut args = std::env::args().skip(1);
    let usage = || ShellError::message("usage: wafer-wasi GUEST.wasm|--projection [15E|15M]");
    let path = args.next().ok_or_else(usage)?;
    match (args.next().as_deref(), args.next()) {
        (Some("15M"), None) => wafer::medium::run(&path).await,
        (None | Some("15E"), None) => wafer::run(&path).await,
        _ => Err(usage()),
    }
}
