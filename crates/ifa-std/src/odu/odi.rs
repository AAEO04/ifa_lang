//! # Òdí Domain (1001)
//!
//! The Seal - File I/O and Database
//!
//! Safe file operations with sandboxed paths and rusqlite for SQLite.

use crate::esu::Esu;
use crate::impl_odu_domain;
use ifa_vm::error::{IfaError, IfaResult};
#[cfg(feature = "database")]
use rusqlite::Connection;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use crate::sandbox_shim::Ofun;

/// Òdí - The Seal (Files/DB)
#[derive(Default)]
pub struct Odi {
    esu: Esu,
}

/// Open OS file handle managed by `ResourceRegistry`
pub struct FileResource {
    pub file: std::sync::Mutex<File>,
}

impl_odu_domain!(Odi, "Òdí", "1001", "The Seal - Files/Database");

impl Odi {
    /// Create with capabilities
    pub fn new(esu: Esu) -> Self {
        Odi { esu }
    }

    /// Check if read capability exists for path
    fn check_read(&self, path: &Path) -> IfaResult<PathBuf> {
        if path.is_symlink() {
            return Err(IfaError::PermissionDenied(format!(
                "Symlinks forbidden: {}",
                path.display()
            )));
        }
        let canonical = path
            .canonicalize()
            .map_err(|e| IfaError::IoError(e.to_string()))?;
        self.esu.enforce_crossroads(
            &Ofun::ReadFiles {
                root: canonical.clone(),
            },
            &format!("Òdí::ka({})", canonical.display()),
        )?;
        Ok(canonical)
    }

    /// Check if write capability exists for path
    fn check_write(&self, path: &Path) -> IfaResult<PathBuf> {
        if path.is_symlink() {
            return Err(IfaError::PermissionDenied(format!(
                "Symlinks forbidden: {}",
                path.display()
            )));
        }
        // File might not exist; canonicalize the nearest existing ancestor and reject `..`
        let parent = path.parent().unwrap_or(Path::new(""));
        let canonical = if let Ok(parent_canon) = parent.canonicalize() {
            parent_canon.join(path.file_name().unwrap_or_default())
        } else {
            let mut ancestor = parent;
            let mut tail_parts: Vec<&std::ffi::OsStr> = Vec::new();
            while !ancestor.as_os_str().is_empty() && !ancestor.exists() {
                if let Some(name) = ancestor.file_name() {
                    tail_parts.push(name);
                }
                ancestor = ancestor.parent().unwrap_or(Path::new(""));
            }
            for comp in path.components() {
                if matches!(comp, std::path::Component::ParentDir) {
                    return Err(IfaError::PermissionDenied(format!(
                        "Path traversal forbidden in non-existent path: {}",
                        path.display()
                    )));
                }
            }
            let base = if ancestor.as_os_str().is_empty() {
                std::env::current_dir().map_err(|e| IfaError::IoError(e.to_string()))?
            } else {
                ancestor
                    .canonicalize()
                    .map_err(|e| IfaError::IoError(e.to_string()))?
            };
            let mut resolved = base;
            for part in tail_parts.into_iter().rev() {
                resolved.push(part);
            }
            resolved.join(path.file_name().unwrap_or_default())
        };

        self.esu.enforce_crossroads(
            &Ofun::WriteFiles {
                root: canonical.clone(),
            },
            &format!("Òdí::kọ({})", canonical.display()),
        )?;
        Ok(canonical)
    }

    // =========================================================================
    // FILE OPERATIONS
    // =========================================================================

    /// Open a file handle with explicit mode (`r`, `w`, `a`, `rw`)
    pub fn open_file(&self, path: &str, mode: &str) -> IfaResult<File> {
        let p = Path::new(path);
        match mode {
            "r" => {
                let canonical = self.check_read(p)?;
                OpenOptions::new()
                    .read(true)
                    .open(&canonical)
                    .map_err(|e| IfaError::IoError(e.to_string()))
            }
            "w" => {
                let canonical = self.check_write(p)?;
                OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(&canonical)
                    .map_err(|e| IfaError::IoError(e.to_string()))
            }
            "a" => {
                let canonical = self.check_write(p)?;
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&canonical)
                    .map_err(|e| IfaError::IoError(e.to_string()))
            }
            "rw" | "r+" => {
                let _ = self.check_read(p)?;
                let canonical = self.check_write(p)?;
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(&canonical)
                    .map_err(|e| IfaError::IoError(e.to_string()))
            }
            other => Err(IfaError::ArgumentError(format!(
                "Odi.open: invalid mode '{other}' (expected r, w, a, or rw)"
            ))),
        }
    }

    /// Read file contents (kà)
    pub fn ka(&self, path: &str) -> IfaResult<String> {
        let canonical = self.check_read(Path::new(path))?;
        fs::read_to_string(&canonical).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Read file as bytes
    pub fn ka_bytes(&self, path: &str) -> IfaResult<Vec<u8>> {
        let canonical = self.check_read(Path::new(path))?;
        fs::read(&canonical).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Read file lines
    pub fn ka_ila(&self, path: &str) -> IfaResult<Vec<String>> {
        let canonical = self.check_read(Path::new(path))?;
        let file = File::open(&canonical).map_err(|e| IfaError::IoError(e.to_string()))?;
        let reader = BufReader::new(file);
        reader
            .lines()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Write file (kọ)
    pub fn ko(&self, path: &str, content: &str) -> IfaResult<()> {
        let canonical = self.check_write(Path::new(path))?;
        fs::write(&canonical, content).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Append to file (fí)
    pub fn fi(&self, path: &str, content: &str) -> IfaResult<()> {
        let canonical = self.check_write(Path::new(path))?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&canonical)
            .map_err(|e| IfaError::IoError(e.to_string()))?;
        file.write_all(content.as_bytes())
            .map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Check if file exists (wà)
    pub fn wa(&self, path: &str) -> bool {
        match self.check_read(Path::new(path)) {
            Ok(canonical) => canonical.exists(),
            Err(_) => false,
        }
    }

    /// Delete file (pa fáìlì)
    pub fn pa_faili(&self, path: &str) -> IfaResult<()> {
        let canonical = self.check_write(Path::new(path))?;
        fs::remove_file(&canonical).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Create directory (ṣẹ̀dá àpótí)
    pub fn seda_apoti(&self, path: &str) -> IfaResult<()> {
        let canonical = self.check_write(Path::new(path))?;
        fs::create_dir_all(&canonical).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// List directory (àkójọ)
    pub fn akojo(&self, path: &str) -> IfaResult<Vec<String>> {
        let canonical = self.check_read(Path::new(path))?;
        let entries = fs::read_dir(&canonical).map_err(|e| IfaError::IoError(e.to_string()))?;

        Ok(entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect())
    }

    /// Get file size
    pub fn iwon(&self, path: &str) -> IfaResult<u64> {
        let path = ifa_types::capability::canonicalize_safe(Path::new(path));
        self.check_read(&path)?;
        let meta = fs::metadata(&path).map_err(|e| IfaError::IoError(e.to_string()))?;
        Ok(meta.len())
    }

    /// File metadata (ìpò / stat): (size, is_file, is_dir, modified_unix_secs)
    pub fn stat(&self, path: &str) -> IfaResult<(u64, bool, bool, u64)> {
        let canonical = self.check_read(Path::new(path))?;
        let meta = fs::metadata(&canonical).map_err(|e| IfaError::IoError(e.to_string()))?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Ok((meta.len(), meta.is_file(), meta.is_dir(), modified))
    }

    /// Create a unique temporary file in the system temp directory (fìdí ìgbà)
    pub fn temp_file(&self, prefix: &str) -> IfaResult<String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);

        let dir = std::env::temp_dir();
        let safe_prefix: String = prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(32)
            .collect();
        let stem = if safe_prefix.is_empty() {
            "ifa_tmp"
        } else {
            safe_prefix.as_str()
        };

        for _ in 0..64 {
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = dir.join(format!("{}_{}_{}.tmp", stem, std::process::id(), seq));
            let checked = self.check_write(&candidate)?;
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&checked)
            {
                Ok(_) => return Ok(checked.to_string_lossy().into_owned()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(IfaError::IoError(e.to_string())),
            }
        }
        Err(IfaError::IoError(
            "Failed to create unique temporary file".into(),
        ))
    }

    /// Copy file (dà_kọ)
    pub fn copy(&self, src: &str, dst: &str) -> IfaResult<u64> {
        let src_canon = self.check_read(Path::new(src))?;
        let dst_canon = self.check_write(Path::new(dst))?;
        fs::copy(&src_canon, &dst_canon).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Rename / move file or directory (yí_orúkọ)
    pub fn rename(&self, src: &str, dst: &str) -> IfaResult<()> {
        let src_canon = self.check_write(Path::new(src))?;
        let dst_canon = self.check_write(Path::new(dst))?;
        fs::rename(&src_canon, &dst_canon).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Recursively delete directory (pa_apoti)
    pub fn remove_dir_all(&self, path: &str) -> IfaResult<()> {
        let canonical = self.check_write(Path::new(path))?;
        fs::remove_dir_all(&canonical).map_err(|e| IfaError::IoError(e.to_string()))
    }

    /// Join two path segments cleanly
    pub fn path_join(&self, a: &str, b: &str) -> String {
        Path::new(a).join(b).to_string_lossy().into_owned()
    }

    /// Parent directory name
    pub fn dirname(&self, path: &str) -> String {
        Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// File / final component name
    pub fn basename(&self, path: &str) -> String {
        Path::new(path)
            .file_name()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// File extension (without dot)
    pub fn ext(&self, path: &str) -> String {
        Path::new(path)
            .extension()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    // =========================================================================
    // DATABASE (SQLite)
    // =========================================================================

    /// Open SQLite database
    #[cfg(feature = "database")]
    pub fn so_db(&self, path: &str) -> IfaResult<Connection> {
        let path = ifa_types::capability::canonicalize_safe(Path::new(path));
        // DB requires both read and write
        self.check_read(&path)?;
        self.check_write(&path)?;
        Connection::open(&path).map_err(|e| IfaError::Custom(format!("Database error: {}", e)))
    }

    /// Open in-memory database
    #[cfg(feature = "database")]
    pub fn so_db_iranti(&self) -> IfaResult<Connection> {
        // No perms needed for in-memory
        Connection::open_in_memory().map_err(|e| IfaError::Custom(format!("Database error: {}", e)))
    }

    // =========================================================================
    // Ergonomic Aliases
    // =========================================================================

    pub fn read(&self, path: &str) -> IfaResult<String> {
        self.ka(path)
    }
    pub fn write(&self, path: &str, content: &str) -> IfaResult<()> {
        self.ko(path, content)
    }
    pub fn append(&self, path: &str, content: &str) -> IfaResult<()> {
        self.fi(path, content)
    }
    pub fn exists(&self, path: &str) -> bool {
        self.wa(path)
    }
    pub fn remove(&self, path: &str) -> IfaResult<()> {
        self.pa_faili(path)
    }
    pub fn delete(&self, path: &str) -> IfaResult<()> {
        self.pa_faili(path)
    }
    pub fn mkdir(&self, path: &str) -> IfaResult<()> {
        self.seda_apoti(path)
    }
    pub fn ls(&self, path: &str) -> IfaResult<Vec<String>> {
        self.akojo(path)
    }
    pub fn list(&self, path: &str) -> IfaResult<Vec<String>> {
        self.akojo(path)
    }
    pub fn size(&self, path: &str) -> IfaResult<u64> {
        self.iwon(path)
    }
    #[cfg(feature = "database")]
    pub fn open_db(&self, path: &str) -> IfaResult<Connection> {
        self.so_db(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox_shim::CapabilitySet;
    use tempfile::tempdir;

    #[test]
    fn test_file_ops() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("test.txt");
        let path_str = file_path.to_str().unwrap();

        // Grant read/write access to temp directory
        let mut caps = CapabilitySet::default();
        caps.grant(Ofun::ReadFiles {
            root: dir.path().to_path_buf(),
        });
        caps.grant(Ofun::WriteFiles {
            root: dir.path().to_path_buf(),
        });
        let odi = Odi::new(crate::Esu::new(caps));

        // Write
        odi.ko(path_str, "Hello, Ifá!").unwrap();
        assert!(odi.wa(path_str));

        // Read
        let content = odi.ka(path_str).unwrap();
        assert_eq!(content, "Hello, Ifá!");

        // Append
        odi.fi(path_str, "\nMore text").unwrap();
        let content = odi.ka(path_str).unwrap();
        assert!(content.contains("More text"));
    }

    #[test]
    fn test_sandbox() {
        let dir = tempdir().unwrap();

        // Create Odi with only read access to the temp directory
        let mut caps = CapabilitySet::default();
        caps.grant(Ofun::ReadFiles {
            root: dir.path().to_path_buf(),
        });
        let odi = Odi::new(crate::Esu::new(caps));

        // Reading within sandbox should work (if file exists)
        // Reading outside sandbox should fail capability check
        // 1. Reading allowed path should pass (logic check, file doesn't exist but capability does)
        let allowed_path = dir.path().join("allowed.txt");
        // We expect IoError (NotFound) not PermissionDenied
        if let Err(IfaError::PermissionDenied(_)) = odi.ka(allowed_path.to_str().unwrap()) {
            panic!("Should have permission!");
        }

        // 2. Reading disallowed path should fail
        let denied_path = if cfg!(windows) {
            PathBuf::from("C:\\Windows\\System32\\drivers\\etc\\hosts")
        } else {
            PathBuf::from("/etc/passwd")
        };

        match odi.ka(denied_path.to_str().unwrap()) {
            Err(IfaError::PermissionDenied(_)) => {} // Success!
            Err(e) => panic!("Expected PermissionDenied, got {:?}", e),
            Ok(_) => panic!("Should have been denied!"),
        }
    }

    #[test]
    fn test_open_file_modes_and_sandbox() {
        use std::io::{Read, Write};
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("handle.txt");
        let path_str = file_path.to_str().unwrap();

        let mut caps = CapabilitySet::default();
        caps.grant(Ofun::ReadFiles {
            root: dir.path().to_path_buf(),
        });
        caps.grant(Ofun::WriteFiles {
            root: dir.path().to_path_buf(),
        });
        let odi = Odi::new(crate::Esu::new(caps));

        {
            let mut f = odi.open_file(path_str, "w").unwrap();
            f.write_all(b"hello handle").unwrap();
        }
        {
            let mut f = odi.open_file(path_str, "r").unwrap();
            let mut buf = String::new();
            f.read_to_string(&mut buf).unwrap();
            assert_eq!(buf, "hello handle");
        }
        assert!(odi.open_file(path_str, "badmode").is_err());
    }
}
