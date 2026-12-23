use std::io;
use std::path::{Component, Path, PathBuf};

const APPLICATION_ID: &str = "com.obdium.app";
const CODE_DESCRIPTIONS_DATABASE: &str = "code-descriptions.sqlite";
const MODE22_DATABASE: &str = "model-pids.sqlite";
const BUNDLED_REQUESTS: &str = "requests.json";
const REQUESTS_LOG: &str = "requests.json";
const VPIC_ARCHIVE: &str = "vpic.sqlite.xz";
const VPIC_DATABASE: &str = "vpic.sqlite";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimePaths {
    resource_data_dir: PathBuf,
    app_data_dir: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RuntimePathsError {
    #[error("resource data directory must be absolute")]
    RelativeResourceDataDirectory,
    #[error("application data directory must be absolute")]
    RelativeAppDataDirectory,
    #[error("resource and application data directories must not overlap")]
    OverlappingResourceAndAppDataDirectory,
    #[error("runtime paths must be representable as UTF-8")]
    InvalidPathEncoding,
    #[error("application data directory is unavailable")]
    AppDataUnavailable,
}

impl RuntimePaths {
    pub fn new(
        resource_data_dir: impl Into<PathBuf>,
        app_data_dir: impl Into<PathBuf>,
    ) -> Result<Self, RuntimePathsError> {
        let resource_data_dir = resource_data_dir.into();
        if !resource_data_dir.is_absolute() {
            return Err(RuntimePathsError::RelativeResourceDataDirectory);
        }

        let app_data_dir = app_data_dir.into();
        if !app_data_dir.is_absolute() {
            return Err(RuntimePathsError::RelativeAppDataDirectory);
        }
        // The recording API accepts strings. Never redirect a file by replacing
        // invalid bytes or unpaired surrogates during path conversion.
        let resource = resource_data_dir
            .to_str()
            .ok_or(RuntimePathsError::InvalidPathEncoding)?;
        let writable = app_data_dir
            .to_str()
            .ok_or(RuntimePathsError::InvalidPathEncoding)?;
        if paths_overlap(resource, writable) {
            return Err(RuntimePathsError::OverlappingResourceAndAppDataDirectory);
        }

        Ok(Self {
            resource_data_dir,
            app_data_dir,
        })
    }

    /// Resolve the platform's standard per-user data root for the desktop app.
    /// Hosts with an app-specific path resolver should pass that result to `new`.
    pub fn for_current_user(
        resource_data_dir: impl Into<PathBuf>,
    ) -> Result<Self, RuntimePathsError> {
        let app_data_dir = current_user_data_root()
            .map(|root| root.join(APPLICATION_ID))
            .ok_or(RuntimePathsError::AppDataUnavailable)?;
        Self::new(resource_data_dir, app_data_dir)
    }

    pub fn resource_data_dir(&self) -> &Path {
        &self.resource_data_dir
    }

    pub fn app_data_dir(&self) -> &Path {
        &self.app_data_dir
    }

    pub fn code_descriptions_database(&self) -> PathBuf {
        self.resource_data_dir.join(CODE_DESCRIPTIONS_DATABASE)
    }

    pub fn mode22_database(&self) -> PathBuf {
        self.resource_data_dir.join(MODE22_DATABASE)
    }

    pub fn requests_log(&self) -> PathBuf {
        self.app_data_dir.join(REQUESTS_LOG)
    }

    pub fn bundled_requests(&self) -> PathBuf {
        self.resource_data_dir.join(BUNDLED_REQUESTS)
    }

    pub fn vpic_archive(&self) -> PathBuf {
        self.resource_data_dir.join(VPIC_ARCHIVE)
    }

    pub fn vpic_database(&self) -> PathBuf {
        self.app_data_dir.join(VPIC_DATABASE)
    }

    pub fn ensure_app_data_dir(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.app_data_dir)
    }
}

fn paths_overlap(left: &str, right: &str) -> bool {
    // Fold only comparison keys. Never change the actual paths used for I/O.
    #[cfg(windows)]
    let (left, right) = (left.to_uppercase(), right.to_uppercase());
    let left = normalize_absolute_path(Path::new(&left));
    let right = normalize_absolute_path(Path::new(&right));
    left.starts_with(&right) || right.starts_with(&left)
}

fn normalize_absolute_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if normalized.file_name().is_some() {
                    normalized.pop();
                }
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

#[cfg(target_os = "windows")]
fn current_user_data_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

#[cfg(target_os = "linux")]
fn current_user_data_root() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local").join("share"))
        })
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn current_user_data_root() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_resources_and_writable_data_under_distinct_roots() {
        let resource_root = std::env::temp_dir().join("obdium-resources");
        let app_data_root = std::env::temp_dir().join("obdium-user-data");
        let paths = RuntimePaths::new(&resource_root, &app_data_root).unwrap();

        assert_eq!(
            paths.code_descriptions_database(),
            resource_root.join(CODE_DESCRIPTIONS_DATABASE)
        );
        assert_eq!(paths.mode22_database(), resource_root.join(MODE22_DATABASE));
        assert_eq!(paths.vpic_archive(), resource_root.join(VPIC_ARCHIVE));
        assert_eq!(paths.vpic_database(), app_data_root.join(VPIC_DATABASE));
        assert_eq!(
            paths.bundled_requests(),
            resource_root.join(BUNDLED_REQUESTS)
        );
        assert_eq!(paths.requests_log(), app_data_root.join(REQUESTS_LOG));
    }

    #[test]
    fn rejects_relative_resource_and_user_data_roots() {
        let absolute = std::env::temp_dir();
        assert_eq!(
            RuntimePaths::new("relative-resources", &absolute),
            Err(RuntimePathsError::RelativeResourceDataDirectory)
        );
        assert_eq!(
            RuntimePaths::new(&absolute, "relative-user-data"),
            Err(RuntimePathsError::RelativeAppDataDirectory)
        );
        assert_eq!(
            RuntimePaths::new(&absolute, &absolute),
            Err(RuntimePathsError::OverlappingResourceAndAppDataDirectory)
        );
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn rejects_roots_that_would_change_when_converted_to_recording_strings() {
        #[cfg(windows)]
        let invalid = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[0xD800])
        };
        #[cfg(unix)]
        let invalid = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(vec![0xFF])
        };
        let root = std::env::temp_dir();
        let bad = root.join(invalid);
        let valid = root.join("dados");
        assert_eq!(
            RuntimePaths::new(&bad, &valid),
            Err(RuntimePathsError::InvalidPathEncoding)
        );
        assert_eq!(
            RuntimePaths::new(&valid, &bad),
            Err(RuntimePathsError::InvalidPathEncoding)
        );
    }

    #[cfg(windows)]
    #[test]
    fn rejects_windows_case_aliases_of_bundled_resources() {
        let root = std::env::temp_dir();
        let resources = root.join("OBDium").join("Data");
        let nested = root.join("obdium").join("DATA").join("logs");
        assert_eq!(
            RuntimePaths::new(&resources, &nested),
            Err(RuntimePathsError::OverlappingResourceAndAppDataDirectory)
        );
        assert_eq!(
            RuntimePaths::new(&nested, &resources),
            Err(RuntimePathsError::OverlappingResourceAndAppDataDirectory)
        );
    }

    #[test]
    fn rejects_nested_roots_and_normalized_aliases() {
        let parent = std::env::temp_dir().join("obdium-paths");
        let resource_root = parent.join("resources");
        let nested_user_data = resource_root.join("user-data");
        assert_eq!(
            RuntimePaths::new(&resource_root, nested_user_data),
            Err(RuntimePathsError::OverlappingResourceAndAppDataDirectory)
        );

        let aliased_user_data = parent.join("other").join("..").join("resources");
        assert_eq!(
            RuntimePaths::new(&resource_root, aliased_user_data),
            Err(RuntimePathsError::OverlappingResourceAndAppDataDirectory)
        );
    }
}
