use crate::project::{Project, State};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 16 * 1024 * 1024;

pub struct Job<T> {
    pub label: &'static str,
    reply: Receiver<Result<T>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn start(label: &'static str, work: impl FnOnce() -> Result<T> + Send + 'static) -> Self {
        let (sender, reply) = mpsc::channel();
        let worker = sender.clone();
        if let Err(e) = thread::Builder::new().name(label.into()).spawn(move || {
            let _ = worker.send(work());
        }) {
            let _ = sender.send(Err(e.into()));
        }
        Self { label, reply }
    }

    pub fn poll(&self) -> Option<Result<T>> {
        match self.reply.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(anyhow::anyhow!("Worker stopped unexpectedly.")))
            }
        }
    }
}

fn check_extension(path: &Path, extension: &str) -> Result<()> {
    ensure!(
        path.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(extension))
            && path
                .file_name()
                .is_some_and(|s| !s.to_string_lossy().contains(':')),
        "Choose a .{extension} file."
    );
    Ok(())
}

fn read(path: &Path) -> Result<State> {
    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    ensure!(file.metadata()?.is_file(), "Choose a regular file.");
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT, "Project file exceeds 16 MiB.");
    let project = serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .context("Not a valid Outline project")?;
    State::new(project)
}

pub fn read_local(path: &Path) -> Result<State> {
    if path.try_exists()? {
        read(path)
    } else {
        State::new(Project::default())
    }
}

pub fn open(path: &Path) -> Result<State> {
    check_extension(path, "outline")?;
    read(path)
}

pub fn encode(project: &Project) -> Result<Vec<u8>> {
    project.validate()?;
    let bytes = serde_json::to_vec_pretty(project)?;
    ensure!(bytes.len() <= LIMIT, "Project file exceeds 16 MiB.");
    Ok(bytes)
}

pub fn save_local(path: &Path, project: &Project) -> Result<()> {
    pulse_ui::save(path, encode(project)?)
        .with_context(|| format!("Cannot save {}", path.display()))
}

pub fn write_new(path: &Path, extension: &str, data: &[u8]) -> Result<()> {
    check_extension(path, extension)?;
    let mut file = File::create_new(path).with_context(|| {
        format!(
            "Choose an unused filename. Cannot create {}",
            path.display()
        )
    })?;
    if let Err(e) = file.write_all(data).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(e).context("Could not finish writing the file");
    }
    Ok(())
}

pub fn replace(path: &Path, old: &Project, new: &Project) -> Result<Option<PathBuf>> {
    let backup = if old != &Project::default() {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let backup = path.with_file_name(format!("Previous-{stamp}.outline"));
        write_new(&backup, "outline", &encode(old)?)?;
        Some(backup)
    } else {
        None
    };
    save_local(path, new)?;
    Ok(backup)
}

pub fn filename(name: &str, suffix: &str) -> String {
    let safe: String = name
        .chars()
        .take(72)
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("Outline-{safe}{suffix}")
}
