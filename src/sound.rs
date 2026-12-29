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

enum SoundCmd {
    Play(SoundKind),
    SetPack(String),
}

pub struct SoundPlayer {
    tx: Option<Sender<SoundCmd>>,
    pub enabled: bool,
    pub pack: String,
}

impl SoundPlayer {
    pub fn new(assets_dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel::<SoundCmd>();
        std::thread::Builder::new()
            .name("audio-thread".into())
            .spawn(move || audio_loop(assets_dir, rx))
            .ok();
        SoundPlayer {
            tx: Some(tx),
            enabled: true,
            pack: "standard".into(),
        }
    }

    pub fn set_pack(&mut self, pack: &str) {
        self.pack = pack.to_string();
        if let Some(tx) = &self.tx {
            let _ = tx.send(SoundCmd::SetPack(self.pack.clone()));
        }
    }

    pub fn play(&self, kind: SoundKind) {
        if !self.enabled {
            return;
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(SoundCmd::Play(kind));
        }
    }
}

fn load_pack_bytes(assets_dir: &std::path::Path, pack: &str, kind: SoundKind) -> Option<Vec<u8>> {
    let base = match kind {
        SoundKind::Move => "Move",
        SoundKind::Capture => "Capture",
        SoundKind::Notify => "GenericNotify",
    };
    let plugin_dir = crate::plugins::plugins_root().join("sounds").join(pack);
    for stem in [base, "Notify"] {
        for ext in ["mp3", "wav", "ogg"] {
            let p = plugin_dir.join(format!("{stem}.{ext}"));
            if let Ok(bytes) = std::fs::read(&p) {
                if bytes.len() > 100 {
                    return Some(bytes);
                }
            }
        }
    }
    let asset_dir = assets_dir.join("sound").join(pack);
    for ext in ["mp3", "wav", "ogg"] {
        let p = asset_dir.join(format!("{base}.{ext}"));
        if let Ok(bytes) = std::fs::read(&p) {
            if bytes.len() > 100 {
                return Some(bytes);
            }
        }
    }
    load_or_download(&assets_dir.join("sound").join("standard"), kind)
}

fn load_or_download(dir: &std::path::Path, kind: SoundKind) -> Option<Vec<u8>> {
    let file = kind.filename();
    let local = dir.join(file);
    if let Ok(bytes) = std::fs::read(&local) {
        if bytes.len() > 100 {
            return Some(bytes);
        }
    }
    if !net::is_net_allowed() {
        return None;
    }
    let url = format!("https://raw.githubusercontent.com/lichess-org/lila/master/public/sound/standard/{file}");
    if let Ok(bytes) = net::get_bytes_limited(&url, 2 * 1024 * 1024) {
        if bytes.len() > 100 {
            let _ = crate::fs_atomic::write_atomic(&local, &bytes);
            return Some(bytes);
        }
    }
    None
}

fn audio_loop(assets_dir: PathBuf, rx: mpsc::Receiver<SoundCmd>) {
    let mut cache: HashMap<SoundKind, Vec<u8>> = HashMap::new();
    let reload = |pack: &str, cache: &mut HashMap<SoundKind, Vec<u8>>| {
        cache.clear();
        for k in [SoundKind::Move, SoundKind::Capture, SoundKind::Notify] {
            if let Some(bytes) = load_pack_bytes(&assets_dir, pack, k) {
                cache.insert(k, bytes);
            }
        }
    };
    reload("standard", &mut cache);

    let Ok((_stream, handle)) = OutputStream::try_default() else {
        while rx.recv().is_ok() {}
        return;
    };

    while let Ok(cmd) = rx.recv() {
        let mut last_play: Option<SoundKind> = None;
        let mut new_pack: Option<String> = None;
        match cmd {
            SoundCmd::Play(k) => last_play = Some(k),
            SoundCmd::SetPack(p) => new_pack = Some(p),
        }
        while let Ok(next) = rx.try_recv() {
            match next {
                SoundCmd::Play(k) => last_play = Some(k),
                SoundCmd::SetPack(p) => new_pack = Some(p),
            }
        }
        if let Some(p) = new_pack {
            reload(&p, &mut cache);
        }
        if let Some(last) = last_play {
            let Some(bytes) = cache.get(&last) else { continue };
            if let Ok(src) = Decoder::new(Cursor::new(bytes.clone())) {
                let _ = handle.play_raw(src.convert_samples());
            }
        }
    }
}
