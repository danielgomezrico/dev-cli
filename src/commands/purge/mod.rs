use crate::engine::purge_service::{run_purge, PurgeOptions, PurgeRuntime};

pub fn run(args: &PurgeOptions, rt: &PurgeRuntime<'_>) -> i32 {
    run_purge(args, rt)
}
