pub mod logger;

pub mod wrappers {
    pub mod analytics;
    pub mod cli;
    mod cli_convert;
    pub mod cli_types;
    pub mod clock;
    pub mod di;
    pub mod env;
    pub mod fs;
    pub mod json;
    pub mod monitoring;
    pub mod parallel;
    pub mod proc_table;
    #[cfg(target_os = "linux")]
    mod proc_table_linux;
    #[cfg(target_os = "macos")]
    mod proc_table_macos;
    mod proc_types;
    pub mod process;
    pub mod progress;
    pub mod prompt;
    pub mod stdio;
    pub mod style;
    pub mod sys;
    pub mod test_support;
    pub mod toml;
    pub mod toon;
    pub mod tui;
    mod tui_types;
}

pub mod engine {
    pub mod activity;
    pub mod agent_clean;
    pub mod agent_service;
    pub mod app_classify;
    pub mod app_detector;
    pub mod candidate;
    pub mod classify;
    pub mod closed_sessions;
    pub mod config;
    pub mod deletion_log;
    pub mod disk;
    pub mod disk_clean;
    pub mod executor;
    pub mod executor_actions;
    pub mod free;
    pub mod free_disk_space_service;
    pub mod fs_size;
    pub mod guide;
    pub mod install_edit;
    pub mod install_service;
    pub mod models;
    #[cfg(test)]
    pub mod mothers;
    pub mod output;
    #[cfg(test)]
    pub mod perf_tests;
    pub mod plan_cache;
    pub mod preview;
    pub mod ram;
    pub mod report;
    pub mod router;
    pub mod run_log;
    pub mod safety;
    pub mod scan;
    pub mod scan_types;
    pub mod sessions;
    pub mod size_fmt;
    pub mod text_ui;
    pub mod trash;
    pub mod tree;
    pub mod tree_ui;
    pub mod tree_ui_confirm;
    pub mod ui;
    pub mod worktree_inspect;
    pub mod worktree_rules;
}

pub mod commands {
    pub mod agent;
    pub mod config;
    pub mod free;
    pub mod free_disk_space;
    pub mod free_ram_space;
    pub mod install;
    pub mod ui;
}

pub mod wiring {
    pub mod container;
    mod ram;
}
