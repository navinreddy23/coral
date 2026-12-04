// The desktop build must not open a console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use coral_app_lib::{
    actions, activity, assist, avatar, bisect, blob, commands, conflicts, experimental, gitignore,
    graph, grep, hosting, lfs, notes, profile, recent, reflog, remotes, repoconfig, scope, search,
    signing, spelling, ssh, tabs, template, terminal, tool, transfer, update, version, watcher,
};

fn main() {
    // git runs this binary as `ssh`, through the link an action's trail puts first on its
    // PATH, to log which key the real one offers. Before the askpass check: the relay's
    // environment carries the askpass variables ssh is to be given.
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if let Some((first, args)) = argv.split_first()
        && coral_core::relay::invoked_as_ssh(first)
    {
        std::process::exit(coral_core::relay::run(args));
    }
    // ssh runs this binary with the prompt as its one argument when it meets a host it has no
    // record of, and reads the reply on stdout.
    if let Some(prompt) = coral_core::hostkey::prompt_in(&std::env::args_os().collect::<Vec<_>>()) {
        std::process::exit(askpass(&prompt));
    }
    // git invokes the running binary as its sequence editor during an interactive rebase, so
    // this has to be answered before anything else starts: no window, no logging, no Tauri.
    // Handled here rather than by shelling out to the CLI, which a packaged application has no
    // reason to assume is installed.
    if let Some(code) = rebase_editor() {
        std::process::exit(code);
    }
    if let Some(code) = credential_helper() {
        std::process::exit(code);
    }

    // Two destinations for one set of events: the terminal, for whoever started the binary
    // from one, and the in-memory activity log the window shows.
    //
    // Both layers carry their own filter, and the log's is not optional. A layer with no
    // filter tells the registry it is interested in everything, which turns on every `trace!`
    // in every dependency for the whole process — gix walking a million objects, rustls on
    // every byte — and the window comes up and never paints.
    {
        use tracing_subscriber::Layer as _;
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::util::SubscriberInitExt as _;

        let terminal = tracing_subscriber::EnvFilter::try_from_env("CORAL_LOG")
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
        // Coral's own crates at info, everyone else's warnings only: the log answers "what has
        // this application been doing", and a dependency's debug output is not that.
        let mine = tracing_subscriber::filter::Targets::new()
            .with_target("coral_app_lib", tracing::Level::INFO)
            .with_target("coral_core", tracing::Level::INFO)
            .with_target("coral_hosting", tracing::Level::INFO)
            .with_default(tracing::Level::WARN);

        tracing_subscriber::registry()
            .with(tracing_subscriber::fmt::layer().with_filter(terminal))
            .with(activity::Capture.with_filter(mine))
            .init();
    }

    tracing::info!("coral-app starting");

    // Makes git ask this binary for credentials rather than a terminal the user cannot see.
    // Without a nonce the helper stays off: a guessable one would let any local process ask
    // for the user's tokens, which is worse than not having a helper at all.
    if let (Ok(binary), Some(session)) = (
        std::env::current_exe(),
        coral_core::credential::new_session(),
    ) {
        coral_core::credential::configure(binary, session);
    } else {
        tracing::warn!("no credential helper; git will use whatever the user configured");
    }
    if let (Ok(binary), Some(session)) = (
        std::env::current_exe(),
        coral_core::credential::new_session(),
    ) {
        coral_core::hostkey::configure(binary, session);
    } else {
        tracing::warn!("no askpass; ssh will refuse a host it has not connected to before");
    }
    match std::env::current_exe() {
        Ok(binary) => coral_core::relay::configure(binary),
        Err(e) => tracing::warn!(error = %e, "no ssh relay; the log will name the configured key"),
    }

    window();
}

/// Reads what is kept between launches: the tabs, the recents, the settings.
///
/// Separate from the builder because the command list below it is long and growing, and
/// clippy's line count is a fair warning that the two are different jobs.
fn load_state(app: &tauri::App) {
    use tauri::Manager as _;

    // Beside the app's own config, so it travels with the installation rather than with any
    // one repository.
    let dir = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    // Before the two it decides the location of. The workspace belongs to a profile; the graph
    // scopes below do not, because a hidden branch is a fact about the repository rather than
    // about whoever is looking at it.
    let profiles = profile::Profiles::load(dir.clone());
    let current = profiles.read().current;
    app.manage(tabs::Tabs::load(profiles.session_path(&current)));
    app.manage(recent::Recents::load(profiles.recent_path(&current)));
    app.manage(profiles);
    app.manage(scope::Scopes::load(dir.join("scope.json")));
    // A cache, so with the other caches rather than beside the settings.
    let cache = app
        .path()
        .app_cache_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    app.manage(avatar::Avatars::new(cache.join("avatars")));

    // Before anything can run git, since this is what decides which git that is.
    let settings = experimental::Experimental::load(dir.join("settings.json"));
    settings.apply();
    app.manage(settings);
    app.manage(tool::Tools::load(dir.join("tools.json")));
}

/// Builds and runs the window.
///
/// Split from `main` because the command list is long and growing: the startup work above it —
/// the sequence editor, the credential helper, logging — has nothing to do with the window and
/// reads better on its own.
/// Every command the window may call.
///
/// Its own function because the list is the long part of the builder and grows with every
/// feature; leaving it inline put `window` over the line count for a reason that says
/// nothing about the window.
// A list of names, one per line. Splitting it in two to satisfy a line count would make a
// command harder to find, which is the only thing this function is read for.
#[allow(clippy::too_many_lines)]
fn handlers() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::initial_repo,
        commands::open_repo,
        commands::repo_status,
        commands::stage_paths,
        commands::commit_staged,
        commands::discard_paths,
        commands::take_paths,
        commands::delete_paths,
        commands::repo_init,
        commands::repo_clone,
        commands::lfs_available,
        recent::recent_repos,
        recent::forget_recent,
        recent::forget_all_recents,
        graph::graph_frame,
        graph::row_metadata,
        graph::repo_refs,
        graph::rev_ancestry,
        graph::unpushed_merges,
        graph::repo_stashes,
        graph::graph_row_of,
        graph::graph_rewalk,
        graph::set_graph_order,
        scope::graph_scope,
        scope::set_graph_scope,
        profile::profile_list,
        profile::profile_create,
        profile::profile_rename,
        profile::profile_recolour,
        profile::profile_set_settings,
        profile::profile_switch,
        profile::profile_delete,
        profile::profile_apply_here,
        profile::repo_identity,
        activity::activity_log,
        activity::activity_clear,
        experimental::experimental_git,
        experimental::experimental_set_git,
        assist::assist_read,
        assist::assist_set,
        assist::assist_set_key,
        assist::assist_draft,
        graph::repo_submodules,
        graph::repo_worktrees,
        graph::submodule_revision,
        graph::submodule_ssh,
        graph::commit_detail,
        graph::commit_verification,
        notes::commit_note,
        lfs::lfs_track,
        lfs::lfs_kept,
        lfs::lfs_locks,
        lfs::lfs_lock,
        lfs::lfs_unlock,
        notes::set_note,
        graph::patch_range_size,
        graph::file_diff,
        graph::worktree_diff,
        graph::file_blame,
        graph::file_history,
        graph::line_history,
        graph::stage_edited,
        repoconfig::repo_config,
        repoconfig::repo_set_rerere,
        repoconfig::repo_set_untracked_cache,
        repoconfig::repo_set_fsmonitor,
        repoconfig::repo_set_sparse,
        repoconfig::repo_disable_sparse,
        repoconfig::repo_folders,
        repoconfig::repo_set_tracker,
        repoconfig::repo_set_auto_fetch,
        repoconfig::repo_set_signs_off,
        commands::recent_authors,
        commands::window_zoom,
        tool::tools_read,
        tool::tools_set_editor,
        tool::tools_set_actions,
        tool::action_run,
        tool::open_in_editor,
        tool::open_difftool,
        tool::open_mergetool,
        graph::file_text,
        search::search_commits,
        search::stop_search,
        grep::grep_code,
        grep::stop_grep,
        spelling::spelling_check,
        spelling::spelling_suggest,
        spelling::spelling_learn,
        bisect::repo_bisection,
        reflog::repo_reflog,
        blob::file_blob,
        blob::save_blob,
        avatar::author_avatar,
        graph::compare_commits,
        graph::compare_file_diff,
        graph::changed_since,
        graph::since_file_diff,
        graph::merge_base,
        graph::commit_tree,
        graph::apply_part,
        actions::repo_action,
        actions::repo_journal,
        remotes::remote_list,
        remotes::remote_has_tag,
        remotes::force_plan,
        remotes::branch_set_upstream,
        remotes::branch_unset_upstream,
        remotes::branches_merged,
        gitignore::ignore,
        gitignore::stop_tracking,
        template::commit_template,
        remotes::remote_edit,
        remotes::commit_url,
        watcher::watch_repo,
        watcher::unwatch_repo,
        transfer::cancel_transfer,
        actions::rebase_todo,
        actions::rebase_start,
        conflicts::repo_operation,
        conflicts::repo_conflicts,
        conflicts::conflict_blocks,
        conflicts::resolve_conflict,
        conflicts::operation_step,
        hosting::hosting_status,
        hosting::hosting_declare,
        hosting::hosting_issue,
        hosting::hosting_everywhere,
        hosting::hosting_login,
        hosting::hosting_logout,
        hosting::hosting_pull_requests,
        hosting::hosting_checks,
        hosting::hosting_review,
        hosting::hosting_reply,
        hosting::hosting_create,
        signing::signing_read,
        signing::signing_set_app,
        signing::signing_set_repo,
        signing::signing_keys,
        signing::signing_generate,
        ssh::ssh_read,
        ssh::ssh_read_app,
        ssh::ssh_set_app,
        ssh::ssh_set_repo,
        ssh::ssh_keys,
        ssh::ssh_key_at,
        ssh::ssh_directory,
        ssh::ssh_generate,
        ssh::ssh_public_key,
        ssh::ssh_trust_host_key,
        ssh::ssh_test,
        terminal::terminal_open,
        terminal::terminal_listening,
        terminal::terminal_defaults,
        terminal::terminal_write,
        terminal::terminal_resize,
        terminal::terminal_close,
        tabs::session_get,
        tabs::tab_open,
        tabs::tab_close,
        tabs::tab_activate,
        tabs::tab_group,
        tabs::tab_move,
        tabs::tab_ungroup,
        tabs::group_collapse,
        tabs::tab_enter_submodule,
        tabs::tab_leave_submodule,
        tabs::tab_icon,
        tabs::group_rename,
        tabs::group_recolour,
        tabs::group_dissolve,
        tabs::group_close,
        version::app_version,
        update::check_for_update,
        update::install_update,
        graph::binary_self_test
    ]
}

fn window() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(graph::GraphCache::default())
        .manage(search::Searches::default())
        .manage(grep::Greps::default())
        .manage(terminal::Terminals::default())
        .manage(watcher::Watchers::default())
        .manage(transfer::Transfers::default())
        .setup(|app| {
            load_state(app);
            Ok(())
        })
        .invoke_handler(handlers())
        .build(tauri::generate_context!())
        .expect("tauri failed to start")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                stop_transfers(app);
            }
        });
}

/// Stops whatever is still talking to a server before the process goes, or its git is left
/// behind: a fetch to a host that never answered outlived the window.
fn stop_transfers(app: &tauri::AppHandle) {
    use tauri::Manager as _;
    let transfers = app.state::<transfer::Transfers>();
    transfers.stop_all();
    // Stopping is a kill, so this is quick; the bound keeps a quit from hanging on it.
    transfers.settle(std::time::Duration::from_secs(2));
}

/// Answers git's credential protocol, when invoked as its helper.
///
/// Like the sequence editor, git runs the binary that spawned it, so this is handled here
/// rather than by shelling out to the CLI a packaged application cannot assume is installed.
/// Its stdout is the protocol itself and must carry nothing else.
fn credential_helper() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("credential-helper") {
        return None;
    }
    // git appends the action after whatever `credential.helper` was configured with, so the
    // invocation reads `credential-helper --session <nonce> get`.
    let session = args
        .iter()
        .position(|a| a == "--session")
        .and_then(|at| args.get(at + 1))
        .map(String::as_str);
    let action = args
        .iter()
        .skip(2)
        .find(|a| !a.starts_with("--") && Some(a.as_str()) != session)
        .map_or("get", String::as_str);

    match coral_app_lib::credentials::serve(action, session) {
        Ok(response) => {
            print!("{response}");
            Some(0)
        }
        Err(e) => {
            eprintln!("coral credential-helper: {e}");
            Some(1)
        }
    }
}

fn askpass(prompt: &str) -> i32 {
    use coral_core::hostkey::Answer;
    match coral_core::hostkey::answer(prompt) {
        Answer::Accept(fingerprint) => println!("{fingerprint}"),
        Answer::Decline { report } => {
            eprintln!("{report}");
            println!("no");
        }
        Answer::NotOurs => return 1,
    }
    0
}

/// Installs a prepared rebase todo list, when invoked as git's sequence editor.
///
/// Returns the exit code to use, or `None` when this is an ordinary launch. Writes nothing to
/// stdout: git reads the todo file back, so anything printed would be read as an instruction.
fn rebase_editor() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("rebase-editor") {
        return None;
    }
    let todo = args
        .iter()
        .position(|a| a == "--todo")
        .and_then(|at| args.get(at + 1));
    let target = args.last().filter(|a| *a != "rebase-editor");

    let (Some(todo), Some(target)) = (todo, target) else {
        eprintln!("coral rebase-editor: expected --todo <prepared> <file>");
        return Some(2);
    };
    match std::fs::copy(todo, target) {
        Ok(_) => Some(0),
        Err(e) => {
            eprintln!("coral rebase-editor: {e}");
            Some(1)
        }
    }
}
