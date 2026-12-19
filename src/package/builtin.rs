use crate::RCmd;
use crate::consts::{BASE_PACKAGES, RECOMMENDED_PACKAGES};
use crate::package::{Package, parse_description_file_in_folder};
use fs_err as fs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BuiltinPackages {
    pub(crate) packages: HashMap<String, Package>,
}

impl BuiltinPackages {
    /// If we fail to read it, consider we don't have it, no need to error
    pub fn load(path: impl AsRef<Path>) -> Option<Self> {
        let bytes = std::fs::read(path.as_ref()).ok()?;
        rmp_serde::from_slice(&bytes).ok()
    }

    pub fn persist(&self, path: impl AsRef<Path>) -> std::io::Result<()> {
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = rmp_serde::to_vec(self).expect("valid data");
        std::fs::write(path.as_ref(), bytes)
    }
}

pub fn get_builtin_versions_from_library(r_cmd: &impl RCmd) -> std::io::Result<BuiltinPackages> {
    match r_cmd.get_r_library() {
        Ok(p) => builtin_packages_in(p),
        Err(e) => {
            log::error!("Failed to find library: {e}");
            Ok(BuiltinPackages::default())
        }
    }
}

/// Reads the base and recommended packages installed in `library`.
///
/// R installs each package in a folder named after it, so only those folders
/// are read. The library's other packages are not builtins, and it can hold
/// folders that are not packages at all, such as the `_cache` that pak leaves
/// in a library it installs into.
fn builtin_packages_in(library: impl AsRef<Path>) -> std::io::Result<BuiltinPackages> {
    let mut builtins = BuiltinPackages::default();
    for entry in fs::read_dir(library.as_ref())? {
        let entry = entry?;
        let folder = entry.file_name();
        let Some(name) = folder.to_str() else {
            continue;
        };
        if !BASE_PACKAGES.contains(&name) && !RECOMMENDED_PACKAGES.contains(&name) {
            continue;
        }
        match parse_description_file_in_folder(entry.path()) {
            Ok(p) => {
                builtins.packages.insert(p.name.clone(), p);
            }
            Err(e) => {
                log::error!(
                    "Error parsing description file in {:?}: {}",
                    entry.path(),
                    e
                );
            }
        }
    }
    Ok(builtins)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_description(folder: &Path, package: &str) {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(
            folder.join("DESCRIPTION"),
            format!("Package: {package}\nVersion: 4.6.0\n"),
        )
        .unwrap();
    }

    fn names(builtins: &BuiltinPackages) -> Vec<String> {
        let mut names: Vec<_> = builtins.packages.keys().cloned().collect();
        names.sort();
        names
    }

    #[test]
    fn reads_only_base_and_recommended_packages() {
        let library = tempfile::tempdir().unwrap();
        write_description(&library.path().join("stats"), "stats");
        write_description(&library.path().join("MASS"), "MASS");
        write_description(&library.path().join("dplyr"), "dplyr");
        // Not a package: the folder pak creates in a library it installs into.
        std::fs::create_dir_all(library.path().join("_cache")).unwrap();

        let builtins = builtin_packages_in(library.path()).unwrap();
        assert_eq!(names(&builtins), ["MASS", "stats"]);
    }

    #[test]
    fn does_not_read_folders_not_named_after_a_builtin() {
        let library = tempfile::tempdir().unwrap();
        // A copy of a recommended package under another name. R does not see
        // it as survival; if rv read its DESCRIPTION, survival would be found.
        write_description(&library.path().join("survival.bak"), "survival");

        let builtins = builtin_packages_in(library.path()).unwrap();
        assert_eq!(names(&builtins), Vec::<String>::new());
    }
}
