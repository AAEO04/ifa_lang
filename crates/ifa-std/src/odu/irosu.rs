//! # Ìrosù Domain (1100)
//!
//! The Voice - Console Input/Output
//!
//! ## Methods
//! - `fo` - Print with newline
//! - `so` - Print without newline  
//! - `gbo` - Read input
//! - `awo` - Colored output
//! - `mo` - Clear screen

use crate::impl_odu_domain;
#[cfg(feature = "tui")]
use crossterm::{
    cursor, execute,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal,
};
use ifa_vm::IfaValue;
use std::io::{self, BufRead, Write};

use crate::sandbox_shim::{CapabilitySet, Ofun};

/// Ìrosù - The Voice (Console I/O)
#[derive(Default)]
pub struct Irosu {
    capabilities: CapabilitySet,
}

impl_odu_domain!(Irosu, "Ìrosù", "1100", "The Voice - Console I/O");

impl Irosu {
    pub fn new(capabilities: CapabilitySet) -> Self {
        Irosu { capabilities }
    }

    fn check(&self) -> bool {
        self.capabilities.check(&Ofun::Stdio)
    }

    /// Print with newline (fọ̀)
    pub fn fo(&self, value: &IfaValue) {
        if self.check() {
            println!("{}", value);
        }
    }

    /// Print without newline (sọ)
    pub fn so(&self, value: &IfaValue) {
        if self.check() {
            print!("{}", value);
            io::stdout().flush().ok();
        }
    }

    /// Print to standard error with newline (fọ̀ àṣìṣe)
    pub fn fo_asise(&self, value: &IfaValue) {
        if self.check() {
            eprintln!("{}", value);
        }
    }

    /// Read input from user (gbọ́)
    pub fn gbo(&self, prompt: &str) -> String {
        if !self.check() {
            return String::new();
        }

        if !prompt.is_empty() {
            print!("{}", prompt);
            io::stdout().flush().ok();
        }
        let mut input = String::new();
        io::stdin().lock().read_line(&mut input).ok();
        input.trim().to_string()
    }

    /// Read integer input
    pub fn gbo_nomba(&self, prompt: &str) -> i64 {
        self.gbo(prompt).parse().unwrap_or(0)
    }

    /// Read float input
    pub fn gbo_odidi(&self, prompt: &str) -> f64 {
        self.gbo(prompt).parse().unwrap_or(0.0)
    }

    /// Print with color (àwọ̀)
    #[allow(unused_variables)]
    pub fn awo(&self, text: &str, color: &str) {
        if !self.check() {
            return;
        }

        #[cfg(feature = "tui")]
        {
            let color_code = match color.to_lowercase().as_str() {
                "red" | "pupa" => Color::Red,
                "green" | "ewe" => Color::Green,
                "blue" | "bulu" => Color::Blue,
                "yellow" | "ofeefe" => Color::Yellow,
                "magenta" => Color::Magenta,
                "cyan" => Color::Cyan,
                "white" | "funfun" => Color::White,
                _ => Color::Reset,
            };

            let mut stdout = io::stdout();
            execute!(
                stdout,
                SetForegroundColor(color_code),
                Print(text),
                Print("\n"),
                ResetColor
            )
            .ok();
        }
        #[cfg(not(feature = "tui"))]
        {
            println!("{}", text);
        }
    }

    /// Clear screen (mọ́)
    pub fn mo(&self) {
        if !self.check() {
            return;
        }

        #[cfg(feature = "tui")]
        {
            let mut stdout = io::stdout();
            execute!(
                stdout,
                terminal::Clear(terminal::ClearType::All),
                cursor::MoveTo(0, 0)
            )
            .ok();
        }
        #[cfg(not(feature = "tui"))]
        {
            // Just print newlines for poor man's clear
            println!("\n\n\n\n\n");
        }
    }

    /// Flush stdout (sàn)
    pub fn san(&self) {
        if self.check() {
            io::stdout().flush().ok();
            io::stderr().flush().ok();
        }
    }

    /// Print to stderr (kígbe)
    pub fn kigbe(&self, text: &str) {
        if self.check() {
            eprintln!("[ERROR] {}", text);
        }
    }

    /// Emit a structured JSON log line to stderr respecting `Ofun::Stdio`.
    pub fn log_structured(&self, level: &str, msg: &str, fields: Option<&IfaValue>) {
        if !self.check() {
            return;
        }
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut obj = serde_json::Map::new();
        obj.insert("ts".into(), serde_json::Value::from(ts));
        obj.insert("level".into(), serde_json::Value::from(level));
        obj.insert("msg".into(), serde_json::Value::from(msg));
        if let Some(IfaValue::Map(map)) = fields {
            let mut extra = serde_json::Map::new();
            for (k, v) in map.borrow().iter() {
                extra.insert(k.to_string(), serde_json::Value::from(v.to_string()));
            }
            obj.insert("fields".into(), serde_json::Value::Object(extra));
        } else if let Some(val) = fields {
            obj.insert("data".into(), serde_json::Value::from(val.to_string()));
        }
        eprintln!("{}", serde_json::Value::Object(obj));
    }

    // --- English Aliases ---

    pub fn println(&self, value: &IfaValue) {
        self.fo(value);
    }
    pub fn print(&self, value: &IfaValue) {
        self.so(value);
    }
    pub fn listen(&self, prompt: &str) -> String {
        self.gbo(prompt)
    }
    pub fn error(&self, text: &str) {
        self.kigbe(text);
    }

    /// Print progress bar
    pub fn ilosiwaju(&self, current: usize, total: usize, width: usize) {
        if !self.check() {
            return;
        }

        let percent = (current * 100).checked_div(total).unwrap_or(0);
        let filled = width * current / total.max(1);
        let bar: String = "█".repeat(filled) + &"░".repeat(width - filled);
        print!("\r[{}] {}%", bar, percent);
        io::stdout().flush().ok();
        if current >= total {
            println!();
        }
    }

    // =========================================================================
    // AUDIO SECTION (The Voice Speaks)
    // =========================================================================

    /// Play audio file (sírò - to sound/ring)
    #[cfg(feature = "audio")]
    pub fn siro(&self, path: &str) -> Result<AudioHandle, String> {
        use rodio::{Decoder, OutputStream, Sink};
        use std::fs::File;
        use std::io::BufReader;

        let file = File::open(path).map_err(|e| format!("Cannot open audio: {}", e))?;
        let source = Decoder::new(BufReader::new(file))
            .map_err(|e| format!("Cannot decode audio: {}", e))?;

        let (stream, stream_handle) =
            OutputStream::try_default().map_err(|e| format!("No audio device: {}", e))?;

        let sink =
            Sink::try_new(&stream_handle).map_err(|e| format!("Cannot create sink: {}", e))?;

        sink.append(source);

        Ok(AudioHandle {
            _stream: stream,
            sink,
        })
    }

    /// Play audio (English alias)
    #[cfg(feature = "audio")]
    pub fn play(&self, path: &str) -> Result<AudioHandle, String> {
        self.siro(path)
    }

    /// Play audio and wait for completion (sírò kí o parí)
    #[cfg(feature = "audio")]
    pub fn siro_duro(&self, path: &str) -> Result<(), String> {
        let handle = self.siro(path)?;
        handle.sink.sleep_until_end();
        Ok(())
    }

    /// Play and wait (English alias)
    #[cfg(feature = "audio")]
    pub fn play_blocking(&self, path: &str) -> Result<(), String> {
        self.siro_duro(path)
    }

    /// Beep/alert sound (kígbe - to shout)
    #[cfg(feature = "audio")]
    pub fn kigbe_orin(&self) {
        // System beep via terminal bell
        print!("\x07");
        io::stdout().flush().ok();
    }

    /// System beep (English alias)
    #[cfg(feature = "audio")]
    pub fn beep(&self) {
        self.kigbe_orin();
    }
}

/// Handle to a playing audio stream
#[cfg(feature = "audio")]
pub struct AudioHandle {
    _stream: rodio::OutputStream,
    sink: rodio::Sink,
}

#[cfg(feature = "audio")]
impl AudioHandle {
    /// Stop playback (dúró orin)
    pub fn duro(&self) {
        self.sink.stop();
    }

    /// Stop playback (English alias)
    pub fn stop(&self) {
        self.duro();
    }

    /// Pause playback (dákẹ́)
    pub fn dake(&self) {
        self.sink.pause();
    }

    /// Pause (English alias)
    pub fn pause(&self) {
        self.dake();
    }

    /// Resume playback (tẹ̀síwájú)
    pub fn tesiwaju(&self) {
        self.sink.play();
    }

    /// Resume (English alias)
    pub fn resume(&self) {
        self.tesiwaju();
    }

    /// Set volume 0.0-1.0 (ohùn - voice level)
    pub fn ohun(&self, volume: f32) {
        self.sink.set_volume(volume.clamp(0.0, 1.0));
    }

    /// Set volume (English alias)
    pub fn volume(&self, level: f32) {
        self.ohun(level);
    }

    /// Check if still playing
    pub fn is_playing(&self) -> bool {
        !self.sink.empty() && !self.sink.is_paused()
    }

    /// Wait for audio to finish
    pub fn wait(&self) {
        self.sink.sleep_until_end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::OduDomain;

    #[test]
    fn test_irosu_creation() {
        let irosu = Irosu::default();
        assert_eq!(irosu.name(), "Ìrosù");
        assert_eq!(irosu.binary(), "1100");
    }
}
