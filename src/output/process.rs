use super::Manifest;
use crate::effect_output::{self, Call, OutputError, Reply, Result, VERSION};
use std::{
    io::{BufReader, BufWriter},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

pub struct Process {
    child: Child,
    requests: Sender<Call>,
    replies: Receiver<Result<Reply>>,
}

impl Process {
    pub fn open(spec: &Manifest) -> Result<Self> {
        let mut child = Command::new(&spec.executable)
            .env(crate::i18n::ENV, crate::i18n::language().code())
            .args(&spec.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()
            .map_err(OutputError::transport)?;
        let mut writer = BufWriter::new(child.stdin.take().unwrap());
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let (requests, incoming) = mpsc::channel();
        let (outgoing, replies) = mpsc::channel();
        // Both directions may block on a broken plugin. The owner holds the
        // process handle and can terminate it when the request deadline expires.
        thread::spawn(move || {
            while let Ok(call) = incoming.recv() {
                let reply = effect_output::write_line(&mut writer, &call)
                    .and_then(|_| effect_output::read_line(&mut reader))
                    .map_err(OutputError::transport)
                    .and_then(|line| serde_json::from_str(&line).map_err(OutputError::config));
                let failed = reply.is_err();
                if outgoing.send(reply).is_err() || failed {
                    break;
                }
            }
        });
        let mut process = Self {
            child,
            requests,
            replies,
        };
        match process.call(Call::Hello {
            version: VERSION,
            config: spec.config.clone(),
        })? {
            Reply::Hello { version: VERSION } => Ok(process),
            Reply::Error { error } => Err(error),
            _ => Err(OutputError::config(
                tr!("Incompatible effect output protocol version.", "Version du protocole de sortie effet incompatible."),
            )),
        }
    }
    pub fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }
    pub fn call(&mut self, call: Call) -> Result<Reply> {
        let deadline = if matches!(call, Call::Write { .. }) {
            2
        } else {
            30
        };
        self.requests
            .send(call)
            .map_err(|_| OutputError::transport(tr!("Plugin disconnected.", "Plugin déconnecté.")))?;
        self.replies
            .recv_timeout(Duration::from_secs(deadline))
            .map_err(|e| OutputError::transport(tr_format!("Plugin response unavailable · {e}", "Réponse du plugin indisponible · {e}")))?
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
