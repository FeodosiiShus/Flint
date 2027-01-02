use super::*;

#[derive(Clone)]
pub struct CopyTemplate {
    pub shell: Shell,
    pub env: HashMap<String, String>,
    pub cursor_shape: SettingsCursorShape,
    pub alternate_scroll: AlternateScroll,
    pub max_scroll_history_lines: Option<usize>,
    pub path_hyperlink_regexes: Vec<String>,
    pub path_hyperlink_timeout: Duration,
    pub window_id: u64,
}

pub struct TerminalBuilderParams {
    pub working_directory: Option<PathBuf>,
    pub mode: TerminalMode,
    pub template: CopyTemplate,
    pub is_remote_terminal: bool,
    pub activation_script: Vec<String>,
    pub path_style: PathStyle,
}

pub(super) struct TerminalBuild {
    pub(super) params: TerminalBuilderParams,
    pub(super) version: String,
    pub(super) background_executor: BackgroundExecutor,
    pub(super) no_pty: bool,
    #[cfg(not(windows))]
    pub(super) child_signal_mask: Option<alacritty_terminal::tty::SignalMask>,
}

pub(super) fn build_terminal(inputs: TerminalBuild) -> Result<TerminalBuilder> {
    let TerminalBuild {
        params,
        version,
        background_executor,
        no_pty,
        #[cfg(not(windows))]
        child_signal_mask,
    } = inputs;
    let TerminalBuilderParams {
        working_directory,
        mode,
        mut template,
        is_remote_terminal,
        activation_script,
        path_style,
    } = params;
    let completion_tx = match mode.0 {
        TerminalModeKind::Interactive => None,
        TerminalModeKind::InteractiveWithCompletion(completion_tx) => Some(completion_tx),
    };
    prepare_environment(&mut template.env, &version);
    let shell_params = prepare_shell_params(template.shell.clone());
    let terminal_title_override = shell_params
        .as_ref()
        .and_then(|params| params.title_override.clone());
    #[cfg(windows)]
    let shell_program = resolve_shell_program(&shell_params);
    // Note: when remoting, this shell_kind will scrutinize `ssh` or
    // `wsl.exe` as a shell and fall back to posix or powershell based on
    // the compilation target. This is fine right now due to the restricted
    // way we use the return value, but would become incorrect if we
    // supported remoting into windows.
    let shell_kind = template.shell.shell_kind(cfg!(windows));
    let scrolling_history = template
        .max_scroll_history_lines
        .unwrap_or(DEFAULT_SCROLL_HISTORY_LINES)
        .min(MAX_SCROLL_HISTORY_LINES);
    let config = pty_term_config(scrolling_history, template.cursor_shape);

    //Spawn a task so the Alacritty EventLoop (or the subprocess reader) can communicate with us
    //TODO: Remove with a bounded sender which can be dispatched on &self
    let (events_tx, events_rx) = unbounded();
    //Set up the terminal...
    let term = new_term(
        &config,
        TerminalBounds::default(),
        events_tx.clone(),
        template.alternate_scroll,
        0,
    );

    // When `no_pty` is set (headless hosts), run the command as a plain
    // subprocess and pump its piped output into the same emulator the
    // PTY path would feed.
    let (terminal_type, subprocess) = if no_pty {
        let (program, args) = match &shell_params {
            Some(params) => (
                params.program.clone(),
                params.args.clone().unwrap_or_default(),
            ),
            None => (util::shell::get_system_shell(), Vec::new()),
        };
        let subprocess = match spawn_subprocess(
            SubprocessCommand {
                program,
                args,
                env: template.env.clone(),
                working_directory: working_directory.clone(),
            },
            SubprocessIo {
                term: term.clone(),
                events_tx,
                executor: &background_executor,
            },
        ) {
            Ok(subprocess) => subprocess,
            Err(error) => {
                bail!(TerminalError {
                    directory: working_directory,
                    program: shell_params.as_ref().map(|params| params.program.clone()),
                    args: shell_params.as_ref().and_then(|params| params.args.clone()),
                    title_override: terminal_title_override,
                    source: std::io::Error::other(format!("{error:#}")),
                });
            }
        };
        (TerminalType::DisplayOnly, Some(subprocess))
    } else {
        let backend = PtyBackend {
            shell_params: &shell_params,
            working_directory: &working_directory,
            env: &template.env,
            window_id: template.window_id,
            term: term.clone(),
            events_tx,
            #[cfg(windows)]
            shell_kind,
            #[cfg(not(windows))]
            child_signal_mask,
        };
        (spawn_pty_backend(backend)?, None)
    };

    let mut terminal = Terminal {
        terminal_type,
        subprocess,
        completion_tx,
        term,
        term_config: config,
        output_processor: None,
        output_events_tx: None,
        output_generation: 0,
        title_override: terminal_title_override,
        events: VecDeque::with_capacity(10), //Should never get this high.
        last_content: Default::default(),
        last_mouse: None,
        mouse_down_position: None,
        matches: Vec::new(),

        selection_head: None,
        breadcrumb_text: String::new(),
        scroll_px: px(0.),
        next_link_id: 0,
        selection_phase: SelectionPhase::Ended,
        pressed_buttons: HashMap::default(),
        drag_selection: None,
        hyperlink_regex_searches: RegexSearches::new(
            &template.path_hyperlink_regexes,
            template.path_hyperlink_timeout,
        ),
        vi_mode_enabled: false,
        is_remote_terminal,
        last_mouse_move_time: Instant::now(),
        last_hyperlink_search_position: None,
        mouse_down_hyperlink: None,
        #[cfg(windows)]
        shell_program,
        activation_script: activation_script.clone(),
        template,
        child_exited: None,
        keyboard_input_sent: false,
        init_command_startup_marker: None,
        init_command_startup_tx: None,
        event_loop_task: Task::ready(Ok(())),
        background_executor,
        path_style,
        cwd_history: initial_cwd_history(is_remote_terminal, working_directory.as_deref()),
        pending_cwd_boundary: None,
        cwd_history_total_lines: None,
        #[cfg(any(test, feature = "test-support"))]
        input_log: Vec::new(),
        #[cfg(test)]
        suppress_hyperlink_throttle_once: false,
        #[cfg(any(test, feature = "test-support"))]
        pty_write_log: Default::default(),
    };

    write_activation_script(&mut terminal, activation_script, shell_kind);

    Ok(TerminalBuilder {
        terminal,
        events_rx,
    })
}

fn initial_cwd_history(
    is_remote_terminal: bool,
    working_directory: Option<&Path>,
) -> Vec<CwdHistoryEntry> {
    if is_remote_terminal {
        return Vec::new();
    }
    working_directory
        .map(|working_directory| {
            vec![CwdHistoryEntry {
                scrollback_position: i32::MIN,
                working_directory: working_directory.to_path_buf(),
            }]
        })
        .unwrap_or_default()
}

fn prepare_environment(env: &mut HashMap<String, String>, version: &impl std::fmt::Display) {
    // Remove SHLVL so the spawned shell initializes it to 1, matching
    // the behavior of standalone terminal emulators like iTerm2/Kitty/Alacritty.
    for variable in util::shell_env::VARIABLES_SET_BY_EACH_SHELL {
        env.remove(variable);
    }

    // If the parent environment doesn't have a locale set
    // (As is the case when launched from a .app on MacOS),
    // and the Project doesn't have a locale set, then
    // set a fallback for our child environment to use.
    if std::env::var("LANG").is_err() {
        env.entry("LANG".to_string())
            .or_insert_with(|| "en_US.UTF-8".to_string());
    }

    insert_zed_terminal_env(env, version);
}

struct ShellParams {
    program: String,
    args: Option<Vec<String>>,
    title_override: Option<String>,
}

impl ShellParams {
    fn new(program: String, args: Option<Vec<String>>, title_override: Option<String>) -> Self {
        log::debug!("Using {program} as shell");
        Self {
            program,
            args,
            title_override,
        }
    }
}

fn prepare_shell_params(shell: Shell) -> Option<ShellParams> {
    match shell {
        Shell::System => {
            if cfg!(windows) {
                Some(ShellParams::new(
                    util::shell::get_windows_system_shell(),
                    None,
                    None,
                ))
            } else {
                None
            }
        }
        Shell::Program(program) => Some(ShellParams::new(program, None, None)),
        Shell::WithArguments {
            program,
            args,
            title_override,
        } => Some(ShellParams::new(program, Some(args), title_override)),
    }
}

#[cfg(windows)]
fn resolve_shell_program(shell_params: &Option<ShellParams>) -> Option<String> {
    use util::ResultExt;

    shell_params.as_ref().map(|params| {
        TerminalBuilder::resolve_path(&params.program)
            .log_err()
            .unwrap_or(params.program.clone())
    })
}

struct PtyBackend<'a> {
    shell_params: &'a Option<ShellParams>,
    working_directory: &'a Option<PathBuf>,
    env: &'a HashMap<String, String>,
    window_id: u64,
    term: Arc<AlacrittyTermLock>,
    events_tx: futures::channel::mpsc::UnboundedSender<PtyEvent>,
    #[cfg(windows)]
    shell_kind: ShellKind,
    #[cfg(not(windows))]
    child_signal_mask: Option<alacritty_terminal::tty::SignalMask>,
}

fn spawn_pty_backend(backend: PtyBackend<'_>) -> Result<TerminalType> {
    let alacritty_shell = backend.shell_params.as_ref().map(|params| {
        (
            params.program.clone(),
            params.args.clone().unwrap_or_default(),
        )
    });
    let pty_options = pty_options(
        alacritty_shell,
        backend.working_directory.clone(),
        backend.env.clone(),
        // We pass in the foreground thread's signal mask to the child process via pty_options,
        // so terminal construction can run on a background thread without breaking Ctrl-C and other signals
        // otherwise the terminal would inherit the background executor's signal mask which blocks
        // some terminal signals
        #[cfg(not(windows))]
        backend.child_signal_mask,
        #[cfg(windows)]
        backend.shell_kind.tty_escape_args(),
    );

    //Setup the pty...
    let pty = match open_pty(&pty_options, TerminalBounds::default(), backend.window_id) {
        Ok(pty) => pty,
        Err(error) => {
            bail!(TerminalError {
                directory: backend.working_directory.clone(),
                program: backend
                    .shell_params
                    .as_ref()
                    .map(|params| params.program.clone()),
                args: backend
                    .shell_params
                    .as_ref()
                    .and_then(|params| params.args.clone()),
                title_override: backend
                    .shell_params
                    .as_ref()
                    .and_then(|params| params.title_override.clone()),
                source: error,
            });
        }
    };

    let pid_getter = ProcessIdGetter::from(&pty);

    //And connect them together
    let pty_tx = spawn_event_loop(
        backend.term.clone(),
        backend.events_tx,
        pty,
        pty_options.drain_on_exit,
    )?;

    Ok(TerminalType::Pty {
        resources: PtyResources::Active(pty_tx),
        info: Arc::new(PtyProcessInfo::new(pid_getter)),
    })
}

fn write_activation_script(
    terminal: &mut Terminal,
    activation_script: Vec<String>,
    shell_kind: ShellKind,
) {
    if activation_script.is_empty() {
        return;
    }
    for activation_script in activation_script {
        terminal.write_to_pty(activation_script.into_bytes());
        // Simulate enter key press
        // NOTE(PowerShell): using `\r\n` will put PowerShell in a continuation mode (infamous >> character)
        // and generally mess up the rendering.
        terminal.write_to_pty(b"\x0d");
    }
    // In order to clear the screen at this point, we have two options:
    // 1. We can send a shell-specific command such as "clear" or "cls"
    // 2. We can "echo" a marker message that we will then catch when handling a Wakeup event
    //    and clear the screen using `terminal.clear()` method
    // We cannot issue a `terminal.clear()` command at this point as alacritty is evented
    // and while we have sent the activation script to the pty, it will be executed asynchronously.
    // Therefore, we somehow need to wait for the activation script to finish executing before we
    // can proceed with clearing the screen.
    terminal.write_to_pty(shell_kind.clear_screen_command().as_bytes());
    // Simulate enter key press
    terminal.write_to_pty(b"\x0d");
}
