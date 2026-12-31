pub use crate::engine::free::FreeArgs;
use crate::engine::free::{free, report};
use crate::engine::ram::facts::Probes;

pub fn run(args: &FreeArgs, probes: &Probes<'_>) -> i32 {
    match free(args, probes) {
        Ok(halves) => {
            let (doc, code) = report(args, &halves);
            doc.print();
            code
        }
        Err(failure) => failure.print(),
    }
}
