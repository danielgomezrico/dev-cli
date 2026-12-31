use crate::engine::free::{free, report};
pub use crate::engine::free::{AtTerminal, FreeArgs, Person};
use crate::engine::ram::facts::Probes;

pub fn run(args: &FreeArgs, probes: &Probes<'_>, person: &dyn Person) -> i32 {
    match free(args, probes, person) {
        Ok(halves) => {
            let (doc, code) = report(args, &halves);
            doc.print();
            code
        }
        Err(failure) => failure.print(),
    }
}
