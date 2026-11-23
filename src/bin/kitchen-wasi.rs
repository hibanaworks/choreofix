use choreofix::{imp, shell};
#[path = "../tasks/kitchen/mod.rs"]
mod kitchen;

#[hibana_runtime::main]
async fn main() -> shell::ShellResult<()> {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    match arguments.as_slice() {
        [flag, task] if flag == "--projection" && task == "12E" => {
            println!("{}", kitchen::projection());
            Ok(())
        }
        [path, task] if task == "12E" => kitchen::run_stdio(&std::fs::read(path)?).await,
        [path, task] if task == "12M" => kitchen::medium::run(path).await,
        [path, task] if task == "12H" => kitchen::multistep::run(path).await,
        _ => Err(shell::ShellError::message(
            "usage: kitchen-wasi GUEST.wasm|--projection 12E|12M|12H",
        )),
    }
}
