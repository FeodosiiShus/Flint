use anyhow::{Context as _, Result};
use std::{fs, path::Path};

use cli::FORCE_CLI_MODE_ENV_VAR_NAME;

pub(super) fn launch_executable(
    executable: &Path,
    log_directory: &Path,
    url: String,
    user_data_dir: Option<&str>,
) -> Result<()> {
    let subprocess_stdout_file = fs::File::create(log_directory.join("zed_dev.log"))
        .with_context(|| format!("Log file creation in {log_directory:?}"))?;
    let subprocess_stdin_file = subprocess_stdout_file
        .try_clone()
        .with_context(|| format!("Cloning descriptor for file {subprocess_stdout_file:?}"))?;
    let mut command = std::process::Command::new(executable);
    command.env(FORCE_CLI_MODE_ENV_VAR_NAME, "");
    if let Some(dir) = user_data_dir {
        command.arg("--user-data-dir").arg(dir);
    }
    command
        .stderr(subprocess_stdout_file)
        .stdout(subprocess_stdin_file)
        .arg(url);

    command
        .spawn()
        .with_context(|| format!("Spawning {command:?}"))?;
    Ok(())
}
