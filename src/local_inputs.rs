//! Explicit inputs for a local package built from a repository subdirectory.
//! Local packages without a manifest keep their existing whole-tree behavior.

use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use fs_err as fs;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

const MANIFEST: &str = ".rv-build.toml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    include: Vec<PathBuf>,
    #[serde(default)]
    exclude: Vec<PathBuf>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(
        ErrorKind::InvalidInput,
        format!("{MANIFEST}: {}", message.into()),
    )
}

fn relative(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

impl Inputs {
    fn load(root: &Path, package: &Path) -> io::Result<Option<Self>> {
        let path = root.join(package).join(MANIFEST);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut inputs: Self = toml::from_str(&text).map_err(|e| invalid(e.to_string()))?;
        inputs.include.push(package.into());
        for path in inputs.include.iter().chain(&inputs.exclude) {
            if !relative(path) {
                return Err(invalid(format!(
                    "expected a repository-relative path, got {}",
                    path.display()
                )));
            }
        }
        for path in &inputs.exclude {
            if package.join("DESCRIPTION").starts_with(path)
                || package.join(MANIFEST).starts_with(path)
            {
                return Err(invalid(
                    "cannot exclude the package, DESCRIPTION or the input manifest",
                ));
            }
        }
        Ok(Some(inputs))
    }

    fn keep(&self, path: &Path) -> bool {
        !self.exclude.iter().any(|p| path.starts_with(p))
            && self
                .include
                .iter()
                .any(|p| path.starts_with(p) || p.starts_with(path))
    }
}

/// Use the same walk to test freshness and to stage a build. On install, hash
/// the staged bytes so a concurrent edit cannot mark older output up to date.
pub(crate) fn snapshot(
    root: &Path,
    directory: Option<&str>,
    destination: Option<&Path>,
) -> io::Result<Option<String>> {
    let Some(package) = directory.map(Path::new) else {
        return Ok(None);
    };
    let package = package.strip_prefix(".").unwrap_or(package);
    if !relative(package) {
        return Ok(None);
    }
    let Some(inputs) = Inputs::load(root, package)? else {
        return Ok(None);
    };
    let mut digest = Sha256::new();
    digest.update(b"rv-build-v1");
    let mut buffer = vec![0; 64 * 1024];
    for entry in WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| inputs.keep(e.path().strip_prefix(root).expect("walk starts at root")))
    {
        let entry = entry?;
        let path = entry.path();
        let name = path.strip_prefix(root).expect("walk starts at root");
        let target = destination.map(|dir| dir.join(name));
        let bytes = name.as_os_str().as_encoded_bytes();
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
        if entry.file_type().is_dir() {
            digest.update(b"D");
            if let Some(target) = target {
                fs::create_dir_all(target)?;
            }
        } else if entry.file_type().is_file() {
            digest.update(b"F");
            if let Some(target) = &target {
                fs::copy(path, target)?;
            }
            let mut file = fs::File::open(target.as_deref().unwrap_or(path))?;
            let metadata = file.metadata()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                digest.update((metadata.permissions().mode() & 0o777).to_le_bytes());
            }
            digest.update(metadata.len().to_le_bytes());
            loop {
                let count = file.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                digest.update(&buffer[..count]);
            }
        } else {
            return Err(invalid(format!(
                "expected a regular file or directory at {}",
                name.display()
            )));
        }
    }
    Ok(Some(format!("inputs:{}", hex::encode(digest.finalize()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in ["R/pkg/out", "core", ".git"] {
            fs::create_dir_all(root.join(path)).unwrap();
        }
        fs::write(root.join("R/pkg/DESCRIPTION"), "Package: example\n").unwrap();
        fs::write(root.join("R/pkg/.Rbuildignore"), "^tools$\n").unwrap();
        fs::write(root.join("core/input"), "one").unwrap();
        fs::write(root.join("R/pkg/out/log"), "log").unwrap();
        fs::write(root.join(".git/FETCH_HEAD"), "fetch").unwrap();
        dir
    }

    fn declare(root: &Path) {
        fs::write(
            root.join("R/pkg/.rv-build.toml"),
            "include = ['core', 'optional']\nexclude = ['R/pkg/out']\n",
        )
        .unwrap();
    }

    fn hash(root: &Path) -> String {
        snapshot(root, Some("R/pkg"), None).unwrap().unwrap()
    }

    #[test]
    fn only_a_subdirectory_manifest_opts_in() {
        let dir = fixture();
        let root = dir.path();
        assert_eq!(snapshot(root, Some("R/pkg"), None).unwrap(), None);
        declare(root);
        assert_eq!(snapshot(root, None, None).unwrap(), None);
        assert_eq!(
            snapshot(root, Some("./R/pkg"), None).unwrap().unwrap(),
            hash(root)
        );
    }

    #[test]
    fn stage_and_fingerprint_the_same_files_including_hidden_inputs() {
        let dir = fixture();
        let root = dir.path();
        declare(root);
        let stage = tempfile::tempdir().unwrap();
        let saved = snapshot(root, Some("R/pkg"), Some(stage.path()))
            .unwrap()
            .unwrap();
        assert_eq!(hash(root), saved);
        assert_eq!(hash(stage.path()), saved);
        assert!(stage.path().join("R/pkg/.Rbuildignore").is_file());
        assert!(!stage.path().join(".git").exists());
        assert!(!stage.path().join("R/pkg/out").exists());
        fs::write(root.join(".git/FETCH_HEAD"), "new").unwrap();
        fs::write(root.join("R/pkg/out/new"), "log").unwrap();
        assert_eq!(hash(root), saved);
        let source = root.join("core/input");
        let timestamp = source.metadata().unwrap().modified().unwrap();
        fs::write(&source, "two").unwrap();
        fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(timestamp)
            .unwrap();
        assert_ne!(hash(root), saved);
        assert_eq!(
            fs::read_to_string(stage.path().join("core/input")).unwrap(),
            "one"
        );
        assert_eq!(hash(stage.path()), saved);
    }

    #[test]
    fn input_names_contents_and_executable_bits_matter_but_timestamps_do_not() {
        let dir = fixture();
        let root = dir.path();
        declare(root);
        let saved = hash(root);
        let source = root.join("core/input");
        fs::write(&source, "one").unwrap();
        assert_eq!(hash(root), saved);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = source.metadata().unwrap().permissions().mode();
            fs::set_permissions(&source, std::fs::Permissions::from_mode(mode ^ 0o100)).unwrap();
            assert_ne!(hash(root), saved);
            fs::set_permissions(&source, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        let new = root.join("optional");
        fs::rename(&source, &new).unwrap();
        assert_ne!(hash(root), saved);
        fs::remove_file(&new).unwrap();
        assert_ne!(hash(root), saved);
        fs::write(&source, "one").unwrap();
        assert_eq!(hash(root), saved);
        fs::write(root.join("R/pkg/source.R"), "x <- 1").unwrap();
        assert_ne!(hash(root), saved);
    }

    #[test]
    fn invalid_manifests_do_not_fall_back_to_mtime() {
        let dir = fixture();
        let root = dir.path();
        for bad in [
            "include = [",
            "includes = []",
            "include = ['../other']",
            "include = ['/root']",
            "include = ['.']",
            "include = ['']",
            "include = []\nexclude = ['R']",
            "include = []\nexclude = ['R/pkg/DESCRIPTION']",
            "include = []\nexclude = ['R/pkg/.rv-build.toml']",
        ] {
            fs::write(root.join("R/pkg/.rv-build.toml"), bad).unwrap();
            let error = snapshot(root, Some("R/pkg"), None).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidInput, "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn selected_symlinks_are_rejected() {
        let dir = fixture();
        let root = dir.path();
        declare(root);
        std::os::unix::fs::symlink("../.git", root.join("core/link")).unwrap();
        assert!(snapshot(root, Some("R/pkg"), None).is_err());
    }
}
