pub mod clean;
pub mod hook;
pub mod plan;

use std::path::PathBuf;

use crate::engine::agent_service::{
    bin_display, disk_table, home_dir, load_config, read_file_text, watched_volumes, worst,
    write_stdout_raw,
};
use crate::engine::disk::Level;
use crate::engine::guide;
use crate::engine::output::{self, Doc, JsonVal};

#[derive(Debug, Default, Clone)]
pub struct StatusArgs {
    pub warn: Option<u64>,
    pub critical: Option<u64>,
}

#[derive(Debug, Default, Clone)]
pub struct SkillArgs {
    pub check: Option<PathBuf>,
}

pub fn status(a: &StatusArgs, identify: bool) -> i32 {
    let cfg = match load_config(a.warn, a.critical) {
        Ok(c) => c,
        Err(failure) => return failure.print(),
    };
    let home = home_dir();
    let vols = watched_volumes(&cfg, &[]);
    let mut doc = Doc::new();
    if identify {
        doc.put("bin", JsonVal::from(bin_display(&home)));
        doc.put("description", JsonVal::from(guide::DESCRIPTION));
    }
    doc.put("disk", disk_table(&vols, &home));
    let mut hints = guide::home_hints();
    if worst(&vols) == Level::Ok {
        hints.retain(|h| !h.contains("agent clean"));
    }
    doc.help(hints).print();
    output::EXIT_OK
}

pub fn skill(a: &SkillArgs) -> i32 {
    let md = guide::skill_md();
    match &a.check {
        None => {
            write_stdout_raw(&md);
            output::EXIT_OK
        }
        Some(path) => match read_file_text(path) {
            Ok(text) if text == md => {
                Doc::new()
                    .set("skill", format!("{} is up to date", path.display()))
                    .print();
                output::EXIT_OK
            }
            Ok(_) => output::error(
                &format!("{} is stale", path.display()),
                vec![format!("Run `dev agent skill > {}`", path.display())],
                output::EXIT_ERROR,
            ),
            Err(e) => output::error(
                &format!("cannot read {}: {e}", path.display()),
                vec![format!("Run `dev agent skill > {}`", path.display())],
                output::EXIT_ERROR,
            ),
        },
    }
}
