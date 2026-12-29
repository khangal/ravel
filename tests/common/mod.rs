//! A throwaway home for each test. Nothing here reads or writes the real one.
#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;
use tempfile::TempDir;

pub const FIXTURE_ID: &str = "019b1234-aaaa-7000-8000-123456789abc";

/// The example from SPEC.md.
pub const BLUE: &str = r#"{
  "kind": "follow_up",
  "title": "Review blue deployment before removal",
  "body": "Blue is the rollback target. Check green error rates before deciding whether to remove blue.",
  "review_on": "2026-12-30",
  "key": "atlas-rollout-42-blue"
}"#;

pub struct Output {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    /// The single JSON object of a successful command.
    #[track_caller]
    pub fn json(&self) -> Value {
        assert_eq!(self.code, 0, "stderr: {}", self.stderr);
        serde_json::from_str(&self.stdout).expect("stdout is one JSON object")
    }

    /// A failure must leave stdout empty and explain itself on stderr.
    #[track_caller]
    pub fn fails(&self, code: i32, needle: &str) {
        assert_eq!(
            self.code, code,
            "stdout: {} stderr: {}",
            self.stdout, self.stderr
        );
        assert_eq!(self.stdout, "", "no partial output on failure");
        assert!(
            self.stderr.contains(needle),
            "{needle:?} not in {}",
            self.stderr
        );
    }
}

pub struct TestHome {
    _tmp: TempDir,
    pub root: PathBuf,
}

impl TestHome {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir(root.join("home")).unwrap();
        Self { _tmp: tmp, root }
    }

    /// A home holding the repository's fixture store and config.
    pub fn with_fixtures() -> Self {
        let home = Self::new();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        copy_tree(&fixtures.join("store"), &home.data());
        fs::create_dir_all(home.config()).unwrap();
        fs::copy(
            fixtures.join("config.toml"),
            home.config().join("config.toml"),
        )
        .unwrap();
        home.dir("dev/atlas/src");
        home
    }

    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config/ravel")
    }

    pub fn data(&self) -> PathBuf {
        self.root.join("data/ravel")
    }

    pub fn items(&self, slug: &str) -> PathBuf {
        self.data().join("projects").join(slug).join("items")
    }

    /// Create a directory under the temporary home.
    pub fn dir(&self, path: &str) -> PathBuf {
        let dir = self.home().join(path);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A directory bound to a new or existing project.
    #[track_caller]
    pub fn project(&self, slug: &str) -> PathBuf {
        let dir = self.dir(&format!("dev/{slug}"));
        let out = self.ravel(&dir, &["init", slug], "");
        assert_eq!(out.code, 0, "{}", out.stderr);
        dir
    }

    pub fn command(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ravel"));
        command
            .args(args)
            .current_dir(cwd)
            .env_clear()
            .env("HOME", self.home())
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_DATA_HOME", self.root.join("data"))
            .env("TZ", "Asia/Ulaanbaatar")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Run the real binary in its own process.
    pub fn ravel(&self, cwd: &Path, args: &[&str], stdin: &str) -> Output {
        self.ravel_with(cwd, args, stdin, &[])
    }

    /// The same with extra environment variables, as an agent would set them.
    pub fn ravel_with(
        &self,
        cwd: &Path,
        args: &[&str],
        stdin: &str,
        vars: &[(&str, &str)],
    ) -> Output {
        let mut command = self.command(cwd, args);
        let mut child = command.envs(vars.iter().copied()).spawn().unwrap();
        // A command that rejects its arguments exits without reading stdin.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let out = child.wait_with_output().unwrap();
        Output {
            code: out.status.code().unwrap(),
            stdout: String::from_utf8(out.stdout).unwrap(),
            stderr: String::from_utf8(out.stderr).unwrap(),
        }
    }

    /// Run the whole command in-process at a chosen moment.
    pub fn ravel_at(&self, now: &str, cwd: &Path, args: &[&str]) -> Output {
        self.in_process(now, cwd, args, None)
    }

    /// Run as if a person at a terminal typed `answer`.
    pub fn ravel_answering(&self, answer: &str, args: &[&str]) -> Output {
        let now = "2026-12-30T09:00:00+08:00[Asia/Ulaanbaatar]";
        self.in_process(now, &self.home(), args, Some(answer))
    }

    fn in_process(&self, now: &str, cwd: &Path, args: &[&str], answer: Option<&str>) -> Output {
        let env = ravel::Env {
            home: self.home(),
            config_dir: self.config(),
            data_dir: self.data(),
            claude_dir: self.home().join(".claude"),
            codex_dir: self.home().join(".codex"),
            program: env!("CARGO_BIN_EXE_ravel").into(),
            interactive: answer.is_some(),
            session: None,
            cwd: cwd.to_path_buf(),
            now: now.parse().unwrap(),
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let args = ["ravel"].iter().chain(args).map(Into::into);
        let code = ravel::run(
            args,
            || Ok(env),
            &mut answer.unwrap_or_default().as_bytes(),
            &mut stdout,
            &mut stderr,
        );
        Output {
            code: code.into(),
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
        }
    }

    /// Write an item file directly, as a hand edit or a sync would.
    pub fn write_item(&self, slug: &str, id: &str, content: &str) -> PathBuf {
        let path = self.items(slug).join(format!("{id}.md"));
        fs::write(&path, content).unwrap();
        path
    }

    pub fn item_files(&self, slug: &str) -> Vec<PathBuf> {
        fs::read_dir(self.items(slug))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect()
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
