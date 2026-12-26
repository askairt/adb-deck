use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundFx {
    FolderOpen,
    TaskDone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PostAction {
    #[default]
    None,
    CloseApp,
    SleepOs,
    ShutdownOs,
}

impl PostAction {
    pub const ALL: [Self; 4] = [
        Self::None,
        Self::CloseApp,
        Self::SleepOs,
        Self::ShutdownOs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Do nothing",
            Self::CloseApp => "Close app",
            Self::SleepOs => "Sleep OS",
            Self::ShutdownOs => "Shutdown OS",
        }
    }
}

/// Play a lightweight synthesized UI sound effect asynchronously (Windows + Linux).
pub fn play_fx(fx: SoundFx, enabled: bool) {
    if !enabled {
        return;
    }
    let wav = match fx {
        SoundFx::FolderOpen => folder_open_wav(),
        SoundFx::TaskDone => task_done_wav(),
    };

    #[cfg(windows)]
    {
        // PlaySoundW with SND_MEMORY (0x0004) | SND_ASYNC (0x0001) | SND_NODEFAULT (0x0002)
        // `wav` is `'static`, so the buffer stays valid for the entire async playback.
        #[link(name = "winmm")]
        extern "system" {
            fn PlaySoundW(
                psz_sound: *const u8,
                hmod: *mut core::ffi::c_void,
                fdw_sound: u32,
            ) -> i32;
        }
        const SND_ASYNC: u32 = 0x0001;
        const SND_NODEFAULT: u32 = 0x0002;
        const SND_MEMORY: u32 = 0x0004;
        unsafe {
            PlaySoundW(
                wav.as_ptr(),
                core::ptr::null_mut(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }

    #[cfg(not(windows))]
    {
        let file_name = match fx {
            SoundFx::FolderOpen => "adb-deck-sfx-folder-open.wav",
            SoundFx::TaskDone => "adb-deck-sfx-task-done.wav",
        };
        let path = std::env::temp_dir().join(file_name);
        if !path.is_file() {
            let _ = std::fs::write(&path, wav);
        }
        std::thread::spawn(move || {
            use std::process::{Command, Stdio};
            for player in ["pw-play", "paplay", "aplay"] {
                if let Ok(mut child) = Command::new(player)
                    .arg(&path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    let _ = child.wait();
                    return;
                }
            }
        });
    }
}

/// Execute OS-level sleep or shutdown asynchronously (Windows + Linux).
pub fn execute_os_power_action(action: PostAction) {
    match action {
        PostAction::None | PostAction::CloseApp => {}
        PostAction::SleepOs => {
            std::thread::spawn(|| {
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("rundll32.exe")
                        .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                        .spawn();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new("systemctl")
                        .arg("suspend")
                        .spawn();
                }
            });
        }
        PostAction::ShutdownOs => {
            std::thread::spawn(|| {
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("shutdown")
                        .args(["/s", "/t", "5"])
                        .spawn();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new("systemctl")
                        .arg("poweroff")
                        .spawn();
                }
            });
        }
    }
}

fn folder_open_wav() -> &'static [u8] {
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    WAV.get_or_init(|| {
        // Soft 45ms rising click/pop (520 Hz -> 880 Hz)
        let sr = 22_050u32;
        let len = (sr as f32 * 0.045) as usize;
        let mut samples = Vec::with_capacity(len);
        let mut phase = 0.0f32;
        for i in 0..len {
            let t = i as f32 / len as f32;
            let freq = 520.0 + 360.0 * t;
            let env = (t * 14.0).min(1.0) * (-t * 7.0).exp();
            phase += 2.0 * std::f32::consts::PI * freq / sr as f32;
            let s = (phase.sin() * env * 0.28 * i16::MAX as f32) as i16;
            samples.push(s);
        }
        encode_wav_pcm16(sr, &samples)
    })
}

fn task_done_wav() -> &'static [u8] {
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    WAV.get_or_init(|| {
        // Pleasant two-note chime (C6 1046.5 Hz -> E6 1318.5 Hz, 260ms total)
        let sr = 22_050u32;
        let note1 = (sr as f32 * 0.11) as usize;
        let note2 = (sr as f32 * 0.16) as usize;
        let mut samples = Vec::with_capacity(note1 + note2);
        for (count, freq) in [(note1, 1046.5f32), (note2, 1318.5f32)] {
            for i in 0..count {
                let t = i as f32 / count as f32;
                let env = (t * 20.0).min(1.0) * (-t * 4.5).exp();
                let phase = 2.0 * std::f32::consts::PI * freq * (i as f32 / sr as f32);
                let s = (phase.sin() * env * 0.30 * i16::MAX as f32) as i16;
                samples.push(s);
            }
        }
        encode_wav_pcm16(sr, &samples)
    })
}

fn encode_wav_pcm16(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity((44 + data_bytes) as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
