use std::sync::Arc;

use dev::logger;
use dev::wiring::container::{build_injector, dispatch_argv};
use dev::wrappers::stdio::ConsoleLogSink;
use dev::wrappers::{cli, env};

fn main() {
    logger::set_sink(Arc::new(ConsoleLogSink));
    let argv = cli::argv();
    let injector = build_injector();
    let code = dispatch_argv(&argv, &injector);
    env::exit_process(code);
}
