//! Lichess standard move sounds: downloads Move.mp3, Capture.mp3, and
//! GenericNotify.mp3 into `assets/sound/standard/` and plays them on a dedicated
//! background audio thread via rodio.

use crate::net;
use rodio::{Decoder, OutputStream, Source};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundKind {
    Move,
    Capture,
    Notify,
}

impl SoundKind {
    fn filename(self) -> &'static str {
        match self {
            SoundKind::Move => "Move.mp3",
            SoundKind::Capture => "Capture.mp3",
            SoundKind::Notify => "GenericNotify.mp3",
        }
    }
}

pub struct SoundPlayer {
    tx: Option<Sender<SoundKind>>,
    pub enabled: bool,
}

impl SoundPlayer {
    pub fn new(assets_dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel::<SoundKind>();
        std::thread::Builder::new()
            .name("audio-thread".into())
            .spawn(move || audio_loop(assets_dir, rx))
            .ok();
        SoundPlayer { tx: Some(tx), enabled: true }
    }

    pub fn play(&self, kind: SoundKind) {
        if !self.enabled {
            return;
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(kind);
        }
    }
}

fn load_or_download(dir: &PathBuf, kind: SoundKind) -> Option<Vec<u8>> {
    let file = kind.filename();
    let local = dir.join(file);
    if let Ok(bytes) = std::fs::read(&local) {
        if bytes.len() > 100 {
            return Some(bytes);
        }
    }
    let url = format!("https://raw.githubusercontent.com/lichess-org/lila/master/public/sound/standard/{file}");
    if let Ok(bytes) = net::get_bytes(&url) {
        if bytes.len() > 100 {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(&local, &bytes);
            return Some(bytes);
        }
    }
    None
}

fn audio_loop(assets_dir: PathBuf, rx: mpsc::Receiver<SoundKind>) {
    let dir = assets_dir.join("sound").join("standard");
    let mut cache: HashMap<SoundKind, Vec<u8>> = HashMap::new();
    for k in [SoundKind::Move, SoundKind::Capture, SoundKind::Notify] {
        if let Some(bytes) = load_or_download(&dir, k) {
            cache.insert(k, bytes);
        }
    }

    let Ok((_stream, handle)) = OutputStream::try_default() else {
        // No audio device available: drain quietly without crashing.
        while rx.recv().is_ok() {}
        return;
    };

    while let Ok(kind) = rx.recv() {
        // Coalesce rapid repeats (e.g. holding arrow key).
        let mut last = kind;
        while let Ok(next) = rx.try_recv() {
            last = next;
        }
        let Some(bytes) = cache.get(&last) else { continue };
        if let Ok(src) = Decoder::new(Cursor::new(bytes.clone())) {
            let _ = handle.play_raw(src.convert_samples());
        }
    }
}
