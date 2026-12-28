use std::process::ExitStatus;

use gpui::Context;

use crate::Terminal;

impl Terminal {
    pub(crate) fn write_process_ended(&mut self, exit_status: ExitStatus, cx: &mut Context<Self>) {
        let line = match exit_status.code() {
            Some(code) => format!("\r\nProcess ended with code {code}"),
            None => format!("\r\nProcess ended with {exit_status}"),
        };
        self.write_output(line.as_bytes(), cx);
    }
}
