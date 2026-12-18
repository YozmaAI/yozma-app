//! Reads the local `.env`. Values are only handed to code that sends them to Google.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct EnvFile {
    values: HashMap<String, String>,
}

impl std::fmt::Debug for EnvFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Only the names: this type holds secrets.
        f.debug_struct("EnvFile").field("keys", &self.values.keys().collect::<Vec<_>>()).finish()
    }
}

impl EnvFile {
    pub fn parse(content: &str) -> Self {
        let mut values = HashMap::new();
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((name, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|inner| inner.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|inner| inner.strip_suffix('\'')))
                .unwrap_or(value);
            if !value.is_empty() {
                values.insert(name.trim().to_string(), value.to_string());
            }
        }
        Self { values }
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        Ok(Self::parse(&std::fs::read_to_string(path)?))
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }
}

/// `YOZMA_ENV_FILE` if set, otherwise the nearest `.env` above the executable.
pub fn find_env_file() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("YOZMA_ENV_FILE") {
        return Some(PathBuf::from(path));
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).map(|dir| dir.join(".env")).find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_quoted_and_commented_lines_are_understood() {
        let env = EnvFile::parse("# comment\n\nA=1\nB = \"two\"\nC='three'\nD=\nnot a line\n");
        assert_eq!(env.get("A"), Some("1"));
        assert_eq!(env.get("B"), Some("two"));
        assert_eq!(env.get("C"), Some("three"));
        assert_eq!(env.get("D"), None);
    }

    #[test]
    fn debug_output_never_contains_values() {
        let env = EnvFile::parse("GEMINI_API_KEY=very-secret-value");
        assert!(!format!("{env:?}").contains("very-secret-value"));
    }
}
