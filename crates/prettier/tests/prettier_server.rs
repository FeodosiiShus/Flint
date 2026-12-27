//! Runs `prettier_server.js` in Node, the way the editor starts it.
#![forbid(
    clippy::excessive_nesting,
    clippy::let_underscore_must_use,
    clippy::mod_module_files,
    clippy::too_many_lines
)]
#![cfg_attr(dylint_lib = "lints", forbid(file_too_long))]

use prettier::{PRETTIER_SERVER_FILE, PRETTIER_SERVER_JS};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

// Stands in for the npm package: reads the project's `.prettierrc` as Prettier does and answers a
// format request with the options it was called with.
const FAKE_PRETTIER_PACKAGE: &str = r#"
    const fs = require("fs");
    const path = require("path");
    const configPath = path.join(__dirname, "../../.prettierrc");
    module.exports = {
      resolveConfig: async () =>
        fs.existsSync(configPath) ? JSON.parse(fs.readFileSync(configPath, "utf8")) : null,
      clearConfigCache: () => {},
      format: async (_, options) => JSON.stringify(options),
    };
"#;

#[test]
fn a_broken_config_is_reported_and_used_once_it_is_fixed() {
    let project = tempfile::tempdir().unwrap();
    let config = project.path().join(".prettierrc");
    fs::write(&config, r#"{ "semi": fal"#).unwrap();

    let mut server = ServerProcess::start(project.path());
    let response = server.format("index.js", None);
    assert!(
        response["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("SyntaxError")),
        "{response}"
    );

    fs::write(&config, r#"{ "semi": false }"#).unwrap();
    let response = server.request("prettier/clear_cache", Value::Null);
    assert_eq!(response["error"], Value::Null);
    let options = options_used(&server.format("index.js", None));
    assert_eq!(options["semi"], json!(false));
}

#[test]
fn the_parser_of_the_project_config_is_used() {
    let project = tempfile::tempdir().unwrap();
    let config = r#"{ "parser": "babel" }"#;
    fs::write(project.path().join(".prettierrc"), config).unwrap();

    let mut server = ServerProcess::start(project.path());
    let options = options_used(&server.format("page.custom", None));
    assert_eq!(options["parser"], json!("babel"));
    let options = options_used(&server.format("page.custom", Some("css")));
    assert_eq!(
        options["parser"],
        json!("css"),
        "a parser from the editor's settings wins"
    );
}

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn options_used(response: &Value) -> Value {
    let text = response["result"]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("formatting failed: {response}"));
    serde_json::from_str(text).unwrap()
}

struct ServerProcess {
    child: Child,
    stdout: BufReader<ChildStdout>,
    project: std::path::PathBuf,
    next_request_id: usize,
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl ServerProcess {
    #[allow(
        clippy::disallowed_methods,
        reason = "the test thread has nothing else to do while the process starts"
    )]
    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn start(project: &Path) -> Self {
        let package = project.join("node_modules/prettier");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("index.js"), FAKE_PRETTIER_PACKAGE).unwrap();
        let server_file = project.join(PRETTIER_SERVER_FILE);
        fs::write(&server_file, PRETTIER_SERVER_JS).unwrap();
        let mut child = Command::new("node")
            .arg(server_file)
            .arg(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("these tests need Node.js on PATH");
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdout,
            project: project.to_path_buf(),
            next_request_id: 1,
        }
    }

    fn format(&mut self, file: &str, parser: Option<&str>) -> Value {
        let options = json!({
            "filepath": self.project.join(file),
            "parser": parser,
            "plugins": [],
            "prettierOptions": null,
            "ignorePath": null,
        });
        self.request(
            "prettier/format",
            json!({ "text": "text", "options": options }),
        )
    }

    #[expect(clippy::unwrap_used, reason = "Has to return an error")]
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_request_id;
        self.next_request_id += 1;
        let message =
            json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        let stdin = self.child.stdin.as_mut().unwrap();
        // Writing to a server that has exited fails; the missing answer below reports it.
        write!(stdin, "Content-Length: {}\r\n\r\n{message}", message.len())
            .and_then(|()| stdin.flush())
            .ok();

        let mut header = String::new();
        self.stdout.read_line(&mut header).unwrap();
        let length = header
            .trim()
            .strip_prefix("Content-Length: ")
            .unwrap_or_else(|| panic!("prettier exited instead of answering {method}"))
            .parse()
            .unwrap();
        self.stdout.read_line(&mut String::new()).unwrap();
        let mut body = vec![0; length];
        self.stdout.read_exact(&mut body).unwrap();
        let response: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(response["id"], json!(id));
        response
    }
}
