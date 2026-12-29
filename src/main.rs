use dev::wiring::container::{build_injector, dispatch_argv};
use dev::wrappers::{cli, env};

fn main() {
    let argv = cli::argv();
    let injector = build_injector();
    let code = dispatch_argv(&argv, &injector);
    env::exit_process(code);
}
