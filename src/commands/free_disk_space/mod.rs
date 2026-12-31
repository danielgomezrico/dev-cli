use crate::engine::free_disk_space_service::{
    run_free_disk_space, FreeDiskSpaceOptions, FreeDiskSpaceRuntime,
};

pub fn run(args: &FreeDiskSpaceOptions, rt: &FreeDiskSpaceRuntime<'_>) -> i32 {
    run_free_disk_space(args, rt)
}
