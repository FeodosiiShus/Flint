use agent_client_protocol_schema::v1 as schema;

/// The command line a terminal sign-in runs. claude-agent-acp names its own
/// program in `_meta["terminal-auth"]`; otherwise only the arguments are
/// known, which go to the agent's program.
pub(super) fn terminal_command(method: &schema::AuthMethodTerminal) -> String {
    let named = method
        .meta
        .as_ref()
        .and_then(|meta| meta.get("terminal-auth"))
        .and_then(|terminal| {
            let command = terminal.get("command")?.as_str()?;
            let arguments = terminal
                .get("args")?
                .as_array()?
                .iter()
                .map(|argument| argument.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()?;
            Some(
                std::iter::once(command.to_string())
                    .chain(arguments)
                    .collect::<Vec<_>>(),
            )
        });
    named
        .unwrap_or_else(|| method.args.clone())
        .iter()
        .map(|part| shell_quote(&crate::adapter_install::lasting_path(part)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Starts the reason a sign-in failed, so its buttons stay to try again.
pub(super) const SIGN_IN_FAILED: &str = "Sign-in failed";

/// ACP's `auth_required` error, or the words agents use for it.
pub(crate) fn is_auth_error(reason: &str) -> bool {
    if reason.starts_with(SIGN_IN_FAILED) {
        return true;
    }
    let reason = reason.to_ascii_lowercase();
    reason.contains("auth_required")
        || reason.contains("authentication required")
        || reason.contains("not logged in")
        // omp without an account, which it reports as an internal error.
        || reason.contains("use /login, set an api key")
        || reason.contains("(-32000)") && reason.contains("auth")
}

/// `part` as a POSIX shell reads it back.
pub(crate) fn shell_quote(part: &str) -> String {
    let plain = !part.is_empty()
        && part
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-./=:@%+,".contains(character));
    if plain {
        part.to_string()
    } else {
        format!("'{}'", part.replace('\'', r"'\''"))
    }
}
