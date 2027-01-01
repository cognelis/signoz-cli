use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use signoz_client::{ClientError, Credentials, ErrorCode, SigNozOrigin};

use crate::args::CredentialBackend;

/// `keychain`, `security`, or `file`; overrides the config file's `credential_store` setting.
pub const CREDENTIAL_STORE_ENV: &str = "SIGNOZ_CLI_CREDENTIAL_STORE";
/// The keyring service that names every stored API key.
const SERVICE: &str = "signoz-cli";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfileConfig {
    /// Legacy profiles predate tracking whether an API key was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_saved: Option<bool>,
    pub url: String,
    /// What the environment is for, so people and agents can choose the right profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConfigFile {
    #[serde(default)]
    pub language: crate::args::Language,
    #[serde(default)]
    pub current_profile: Option<String>,
    /// Where API keys are kept; the keychain when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_store: Option<CredentialBackend>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub credential_sources: BTreeMap<String, CredentialBackend>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pending_credential_cleanup: BTreeMap<String, Vec<CredentialBackend>>,
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileConfig>,
}

pub trait CredentialStore {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

impl<T: CredentialStore + ?Sized> CredentialStore for Box<T> {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        (**self).get(name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        (**self).set(name, value)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        (**self).delete(name)
    }
}

/// The operating-system keyring. On macOS each CLI build is approved separately.
pub struct SystemKeyring {
    service: String,
}

impl CredentialStore for SystemKeyring {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        match keyring::Entry::new(&self.service, name)
            .map_err(|error| error.to_string())?
            .get_password()
        {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        keyring::Entry::new(&self.service, name)
            .map_err(|error| error.to_string())?
            .set_password(value)
            .map_err(|error| error.to_string())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(&self.service, name).map_err(|error| error.to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// macOS `/usr/bin/security`: the same login keychain entries as [`SystemKeyring`], approved once
/// for that Apple-signed tool instead of for every CLI build.
pub struct SecurityCli {
    service: String,
    program: PathBuf,
}

/// The exit status `security` returns for an entry that does not exist.
const SECURITY_NOT_FOUND: i32 = 44;

impl SecurityCli {
    fn run(&self, arguments: &[&str], input: Option<&str>) -> Result<std::process::Output, String> {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new(&self.program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("cannot run /usr/bin/security: {error}"))?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        if let Some(input) = input {
            // A failed write surfaces as the command's own failure.
            let _ = stdin.write_all(input.as_bytes());
        }
        drop(stdin);
        child
            .wait_with_output()
            .map_err(|error| format!("cannot run /usr/bin/security: {error}"))
    }

    fn failure(action: &str, output: &std::process::Output) -> String {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if detail.is_empty() {
            format!("exit status {:?}", output.status.code())
        } else {
            detail
        };
        format!("the macOS keychain could not {action} the API key: {detail}")
    }
}

impl CredentialStore for SecurityCli {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        let output = self.run(
            &[
                "find-generic-password",
                "-s",
                &self.service,
                "-a",
                name,
                "-w",
            ],
            None,
        )?;
        match output.status.code() {
            Some(0) => {
                let value = String::from_utf8(output.stdout)
                    .map_err(|_| "the stored API key is not valid UTF-8".to_owned())?;
                let value = value.strip_suffix('\n').unwrap_or(&value);
                Ok((!value.is_empty()).then(|| value.to_owned()))
            }
            Some(SECURITY_NOT_FOUND) => Ok(None),
            _ => Err(Self::failure("read", &output)),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        if value.contains(['\n', '\r']) {
            return Err("API keys must not contain line breaks".into());
        }
        // The macOS -w prompt silently keeps only 128 bytes. Keep -X data on stdin.
        validate_profile_name(name)?;
        let command = format!(
            "add-generic-password -U -s {} -a {name} -X {}\n",
            self.service,
            hex_encode(value.as_bytes())
        );
        // security -i splits long lines. Write the same item through the native API instead.
        if command.len() >= 4096 {
            return SystemKeyring {
                service: self.service.clone(),
            }
            .set(name, value);
        }
        if self.run(&["-i"], Some(&command))?.status.success() {
            Ok(())
        } else {
            Err("the macOS keychain could not store the credential".into())
        }
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let output = self.run(
            &["delete-generic-password", "-s", &self.service, "-a", name],
            None,
        )?;
        match output.status.code() {
            Some(0 | SECURITY_NOT_FOUND) => Ok(()),
            _ => Err(Self::failure("remove", &output)),
        }
    }
}

/// API keys in `credentials.toml` beside the config file, readable only by its owner. Nothing
/// ever prompts, but the values are stored in plain text.
pub struct FileStore {
    path: PathBuf,
}

impl FileStore {
    pub fn beside(config_path: &Path) -> Result<Self, String> {
        Ok(Self {
            path: credential_namespace(config_path)?.file,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        use std::io::Read;

        let file = match open_private_file(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(BTreeMap::new());
            }
            Err(error) => return Err(format!("cannot read {}: {error}", self.path.display())),
        };
        let mut text = String::new();
        std::io::BufReader::new(file)
            .read_to_string(&mut text)
            .map_err(|_| format!("cannot read credentials file {}", self.path.display()))?;
        // TOML parse errors may include remote credentials in their source excerpts.
        toml::from_str(&text)
            .map_err(|_| format!("invalid credentials file {}", self.path.display()))
    }

    fn write(&self, credentials: &BTreeMap<String, String>) -> Result<(), String> {
        use std::io::Write;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let text = toml::to_string(credentials).map_err(|error| error.to_string())?;
        let parent = self.path.parent().ok_or("credential file has no parent")?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        temporary
            .write_all(text.as_bytes())
            .and_then(|()| temporary.flush())
            .map_err(|e| e.to_string())?;
        temporary
            .persist(&self.path)
            .map_err(|error| format!("cannot write {}: {}", self.path.display(), error.error))?;
        Ok(())
    }
}

impl CredentialStore for FileStore {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self.read()?.remove(name))
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let mut credentials = self.read()?;
        credentials.insert(name.to_owned(), value.to_owned());
        self.write(&credentials)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let mut credentials = self.read()?;
        if credentials.remove(name).is_some() {
            self.write(&credentials)?;
        }
        Ok(())
    }
}

/// `SIGNOZ_CLI_CREDENTIAL_STORE`, if set; it takes precedence over the config file.
pub fn credential_store_override() -> Result<Option<CredentialBackend>, String> {
    parse_credential_store(
        std::env::var(CREDENTIAL_STORE_ENV)
            .ok()
            .filter(|value| !value.is_empty())
            .as_deref(),
    )
}

fn parse_credential_store(value: Option<&str>) -> Result<Option<CredentialBackend>, String> {
    value
        .map(|value| {
            CredentialBackend::from_str(value, true).map_err(|_| {
                format!("{CREDENTIAL_STORE_ENV} must be keychain, security, or file, not '{value}'")
            })
        })
        .transpose()
}

struct CredentialNamespace {
    service: String,
    file: PathBuf,
}

// Resolve existing ancestor aliases, even on a first invocation before the config directory
// exists. The final filename identifies the settings that an atomic save will replace.
fn config_location(path: &Path) -> std::io::Result<PathBuf> {
    fn resolve_directory(path: &Path) -> std::io::Result<PathBuf> {
        match fs::canonicalize(path) {
            Ok(resolved) => Ok(resolved),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut parts = path.components();
                let last = parts.next_back().ok_or(error)?;
                let mut parent = resolve_directory(parts.as_path())?;
                match last {
                    std::path::Component::Normal(name) => parent.push(name),
                    std::path::Component::ParentDir => {
                        parent.pop();
                    }
                    _ => return Err(std::io::Error::other("cannot resolve config directory")),
                }
                Ok(parent)
            }
            Err(error) => Err(error),
        }
    }
    let absolute = std::path::absolute(path)?;
    let name = absolute
        .file_name()
        .ok_or_else(|| std::io::Error::other("the config path needs a filename"))?;
    Ok(resolve_directory(
        absolute
            .parent()
            .ok_or_else(|| std::io::Error::other("the config path needs a parent directory"))?,
    )?
    .join(name))
}

/// Account for relative paths and symlinked parent directories even before first save.
pub(crate) fn paths_overlap(a: &Path, b: &Path) -> bool {
    fn resolved(path: &Path) -> std::io::Result<PathBuf> {
        fs::canonicalize(path).or_else(|_| config_location(path))
    }
    a == b
        || matches!((resolved(a), resolved(b)), (Ok(x), Ok(y)) if x.starts_with(&y) || y.starts_with(&x))
}

fn lock_path(path: &Path) -> PathBuf {
    path.with_file_name(".signoz-cli.lock")
}

pub(crate) fn conflicts_with_config(output: &Path, path: &Path) -> bool {
    paths_overlap(output, path)
        || paths_overlap(output, &lock_path(path))
        || credential_namespace(path).is_ok_and(|ns| paths_overlap(output, &ns.file))
}

fn credential_namespace(path: &Path) -> Result<CredentialNamespace, String> {
    let path =
        config_location(path).map_err(|e| format!("cannot resolve configuration path: {e}"))?;
    let default = default_config_path()
        .ok()
        .and_then(|p| config_location(&p).ok());
    if default.as_deref() == Some(path.as_path()) {
        return Ok(CredentialNamespace {
            service: SERVICE.to_owned(),
            file: path.with_file_name("credentials.toml"),
        });
    }
    // Both keychain implementations use the same service. The fixed-size path digest
    // handles non-UTF-8 and arbitrarily long paths without incorporating profile names.
    #[cfg(unix)]
    let digest = {
        use std::os::unix::ffi::OsStrExt;
        ring::digest::digest(&ring::digest::SHA256, path.as_os_str().as_bytes())
    };
    #[cfg(windows)]
    let digest = {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<_> = path
            .as_os_str()
            .encode_wide()
            .flat_map(u16::to_le_bytes)
            .collect();
        ring::digest::digest(&ring::digest::SHA256, &wide)
    };
    let hex = hex_encode(digest.as_ref());
    Ok(CredentialNamespace {
        service: format!("{SERVICE}/{hex}"),
        file: path.with_file_name(format!(".{SERVICE}.credentials-{hex}.toml")),
    })
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(result, "{byte:02x}").expect("String writes cannot fail");
    }
    result
}

fn open_private_file(path: &Path) -> std::io::Result<fs::File> {
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        fs::File::from(open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?)
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT prevents a final link from redirecting this handle.
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x00200000)
            .open(path)?
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(std::io::Error::other(
            "credential path must be a regular file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != rustix::process::geteuid().as_raw() || metadata.mode() & 0o077 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "credential file must be owned by the current user and have owner-only permissions",
            ));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(std::io::Error::other(
                "refusing credential file reparse point",
            ));
        }
    }
    Ok(file)
}

/// Open a credential store; `security` exists only on macOS.
pub fn open_credential_store(
    backend: CredentialBackend,
    config_path: &Path,
) -> Result<Box<dyn CredentialStore>, String> {
    let namespace = credential_namespace(config_path)?;
    match backend {
        CredentialBackend::Keychain => Ok(Box::new(SystemKeyring {
            service: namespace.service,
        })),
        CredentialBackend::Security if cfg!(target_os = "macos") => Ok(Box::new(SecurityCli {
            service: namespace.service,
            program: PathBuf::from("/usr/bin/security"),
        })),
        CredentialBackend::Security => {
            Err("the security credential store is available only on macOS".into())
        }
        CredentialBackend::File => Ok(Box::new(FileStore {
            path: namespace.file,
        })),
    }
}

/// Where a backend keeps API keys, as shown to people.
pub fn credential_store_label(backend: CredentialBackend) -> &'static str {
    match backend {
        CredentialBackend::Keychain => "the operating-system keychain",
        CredentialBackend::Security => "the macOS keychain through /usr/bin/security",
        CredentialBackend::File => "the credentials file",
    }
}

#[derive(Debug)]
pub struct ResolvedConnection {
    pub origin: SigNozOrigin,
    pub credentials: Credentials,
    pub profile: Option<String>,
}

#[derive(Debug)]
pub struct ResolvedTarget {
    pub origin: SigNozOrigin,
    pub profile: Option<String>,
    credential_source: CredentialSource,
}

#[derive(Debug)]
enum CredentialSource {
    Environment { missing_message: &'static str },
    Profile,
}

/// Keep the lock inode stable across atomic replacement of the settings and credentials.
pub(crate) fn lock_config(path: &Path) -> Result<fs::File, String> {
    // Keep the lock name stable across upgrades for in-flight writers.
    let lock_path = lock_path(path);
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(&lock_path)
        .map_err(|error| format!("cannot open config lock: {error}"))?;
    let started = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if started.elapsed().as_secs() < 5 => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(error) => return Err(format!("cannot lock {}: {error}", path.display())),
        }
    }
}

impl ConfigFile {
    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
        toml::from_str(&text).map_err(|error| format!("invalid config: {error}"))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let text = toml::to_string_pretty(self).map_err(|error| error.to_string())?;
        let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
        fs::write(&temporary, text).map_err(|error| error.to_string())?;
        fs::rename(&temporary, path).map_err(|error| error.to_string())
    }

    pub fn add_profile(&mut self, name: &str, url: &str) -> Result<(), String> {
        validate_new_profile_name(name)?;
        if self.profiles.contains_key(name) {
            return Err(format!(
                "profile '{name}' already exists; remove it before using a different URL"
            ));
        }
        let origin = SigNozOrigin::parse(url)?;
        self.profiles.insert(
            name.to_owned(),
            ProfileConfig {
                url: origin.to_string(),
                description: None,
                key_saved: Some(false),
            },
        );
        Ok(())
    }

    /// Clear the old credential before changing its destination. Returns whether the URL changed.
    pub fn update_profile(
        &mut self,
        name: &str,
        url: &str,
        store: &dyn CredentialStore,
    ) -> Result<bool, ClientError> {
        validate_profile_name(name)
            .map_err(|error| ClientError::new(ErrorCode::Validation, error))?;
        let origin = SigNozOrigin::parse(url)
            .map_err(|error| ClientError::new(ErrorCode::Validation, error))?;
        let profile = self.profiles.get_mut(name).ok_or_else(|| {
            ClientError::new(
                ErrorCode::Config,
                format!("profile '{name}' does not exist"),
            )
        })?;
        if SigNozOrigin::parse(&profile.url).ok().as_ref() == Some(&origin) {
            return Ok(false);
        }
        store.delete(name).map_err(|error| {
            ClientError::new(
                ErrorCode::Config,
                format!("could not clear the old API key; profile URL was not changed: {error}"),
            )
        })?;
        profile.url = origin.to_string();
        profile.key_saved = Some(false);
        self.credential_sources.remove(name);
        Ok(true)
    }

    /// Used by onboarding, which replaces the credential and rolls it back if saving fails.
    pub(crate) fn upsert_profile(&mut self, name: &str, url: &str) -> Result<(), String> {
        if !self.profiles.contains_key(name) {
            validate_new_profile_name(name)?;
        }
        let url = SigNozOrigin::parse(url)?.to_string();
        match self.profiles.get_mut(name) {
            // Re-running setup keeps the profile's description.
            Some(profile) => profile.url = url,
            None => {
                self.profiles.insert(
                    name.to_owned(),
                    ProfileConfig {
                        url,
                        description: None,
                        key_saved: Some(false),
                    },
                );
            }
        }
        Ok(())
    }

    /// `SIGNOZ_CLI_CREDENTIAL_STORE`, then the config file, then the keychain.
    pub fn credential_backend(&self) -> Result<CredentialBackend, String> {
        Ok(credential_store_override()?
            .or(self.credential_store)
            .unwrap_or_default())
    }

    pub fn use_profile(&mut self, name: &str) -> Result<(), String> {
        if !self.profiles.contains_key(name) {
            return Err(format!("profile '{name}' does not exist"));
        }
        self.current_profile = Some(name.to_owned());
        Ok(())
    }

    pub fn remove_profile(
        &mut self,
        name: &str,
        store: &dyn CredentialStore,
    ) -> Result<(), String> {
        if self.profiles.remove(name).is_none() {
            return Err(format!("profile '{name}' does not exist"));
        }
        store.delete(name)?;
        self.credential_sources.remove(name);
        if self.current_profile.as_deref() == Some(name) {
            self.current_profile = None;
        }
        Ok(())
    }

    pub fn resolve(
        &self,
        explicit_url: Option<&str>,
        selected_profile: Option<&str>,
        environment_key: Option<&str>,
        store: &dyn CredentialStore,
    ) -> Result<ResolvedConnection, String> {
        let environment_url = std::env::var("SIGNOZ_URL").ok();
        self.resolve_inputs(
            explicit_url,
            selected_profile,
            environment_url.as_deref(),
            environment_key,
            store,
        )
    }

    pub fn resolve_target(
        &self,
        explicit_url: Option<&str>,
        selected_profile: Option<&str>,
    ) -> Result<ResolvedTarget, String> {
        let environment_url = std::env::var("SIGNOZ_URL").ok();
        self.resolve_target_inputs(explicit_url, selected_profile, environment_url.as_deref())
    }

    pub fn resolve_credentials(
        &self,
        target: ResolvedTarget,
        environment_key: Option<&str>,
        store: &dyn CredentialStore,
    ) -> Result<ResolvedConnection, String> {
        let key = match target.credential_source {
            CredentialSource::Environment { missing_message } => environment_key
                .map(str::to_owned)
                .filter(|key| !key.is_empty())
                .ok_or_else(|| missing_message.to_owned())?,
            CredentialSource::Profile => {
                let profile = target
                    .profile
                    .as_deref()
                    .expect("profile credential targets always carry a profile name");
                if let Some(key) = environment_key {
                    Some(key.to_owned())
                } else {
                    store.get(profile)?
                }
                .filter(|key| !key.is_empty())
                .ok_or_else(|| format!("profile '{profile}' has no API key; run auth login"))?
            }
        };
        Ok(ResolvedConnection {
            origin: target.origin,
            credentials: Credentials::new(key),
            profile: target.profile,
        })
    }

    fn resolve_inputs(
        &self,
        explicit_url: Option<&str>,
        selected_profile: Option<&str>,
        environment_url: Option<&str>,
        environment_key: Option<&str>,
        store: &dyn CredentialStore,
    ) -> Result<ResolvedConnection, String> {
        let target = self.resolve_target_inputs(explicit_url, selected_profile, environment_url)?;
        self.resolve_credentials(target, environment_key, store)
    }

    fn resolve_target_inputs(
        &self,
        explicit_url: Option<&str>,
        selected_profile: Option<&str>,
        environment_url: Option<&str>,
    ) -> Result<ResolvedTarget, String> {
        if let Some(name) = selected_profile
            && !self.profiles.contains_key(name)
        {
            return Err(format!("profile '{name}' does not exist"));
        }
        if let Some(url) = explicit_url {
            return Ok(ResolvedTarget {
                origin: SigNozOrigin::parse(url)?,
                profile: None,
                credential_source: CredentialSource::Environment {
                    missing_message: "SIGNOZ_API_KEY is required with --url or SIGNOZ_URL",
                },
            });
        }
        if let Some(profile_name) = selected_profile {
            return self.resolve_profile_target(profile_name);
        }
        if let Some(url) = environment_url {
            return Ok(ResolvedTarget {
                origin: SigNozOrigin::parse(url)?,
                profile: None,
                credential_source: CredentialSource::Environment {
                    missing_message: "SIGNOZ_API_KEY is required with SIGNOZ_URL",
                },
            });
        }
        let profile_name = self.current_profile.as_deref().ok_or_else(|| {
            "no connection: run `signoz-cli init`, or use --url with SIGNOZ_API_KEY".to_owned()
        })?;
        self.resolve_profile_target(profile_name)
    }

    fn resolve_profile_target(&self, profile_name: &str) -> Result<ResolvedTarget, String> {
        let profile = self
            .profiles
            .get(profile_name)
            .ok_or_else(|| format!("profile '{profile_name}' does not exist"))?;
        Ok(ResolvedTarget {
            origin: SigNozOrigin::parse(&profile.url)?,
            profile: Some(profile_name.to_owned()),
            credential_source: CredentialSource::Profile,
        })
    }
}

pub fn default_config_path() -> Result<PathBuf, String> {
    ProjectDirs::from("dev", "signoz", "signoz-cli")
        .map(|directories| directories.config_dir().join("config.toml"))
        .ok_or_else(|| "unable to determine the operating-system config directory".to_owned())
}

pub(crate) fn validate_new_profile_name(name: &str) -> Result<(), String> {
    if name.len() > 64
        || !name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
    {
        return Err(
            "profile names must be 1–64 characters and start with a letter or digit".into(),
        );
    }
    validate_profile_name(name)
}

pub(crate) fn validate_profile_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
    {
        return Err("profile names may contain only letters, numbers, '.', '-' and '_'".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryStore(Mutex<HashMap<String, String>>);

    impl CredentialStore for MemoryStore {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            Ok(self.0.lock().unwrap().get(name).cloned())
        }
        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            self.0.lock().unwrap().insert(name.into(), value.into());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    #[test]
    fn persists_profiles_without_secrets_and_resolves_selected_profile() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let store = MemoryStore::default();
        let mut config = ConfigFile::default();
        config
            .add_profile("prod", "https://signoz.example.com")
            .unwrap();
        config.current_profile = Some("prod".into());
        store.set("prod", "never-serialize-this").unwrap();
        config.save(&path).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("never-serialize-this")
        );
        let resolved = config.resolve(None, None, None, &store).unwrap();
        assert_eq!(resolved.origin.as_str(), "https://signoz.example.com");
        assert!(!format!("{:?}", resolved.credentials).contains("never-serialize-this"));
    }

    #[test]
    fn removing_a_profile_deletes_its_credential() {
        let store = MemoryStore::default();
        let mut config = ConfigFile::default();
        config.add_profile("dev", "http://localhost:3301").unwrap();
        store.set("dev", "secret").unwrap();
        config.remove_profile("dev", &store).unwrap();
        assert_eq!(store.get("dev").unwrap(), None);
    }

    #[test]
    fn adding_an_existing_profile_never_rebinds_its_credential_to_a_new_origin() {
        let store = MemoryStore::default();
        let mut config = ConfigFile::default();
        config
            .add_profile("prod", "https://original.signoz.example.com")
            .unwrap();
        store.set("prod", "original-secret").unwrap();
        let error = config
            .add_profile("prod", "https://attacker.invalid")
            .unwrap_err();
        assert!(error.contains("already exists"));
        assert_eq!(
            config.profiles["prod"].url,
            "https://original.signoz.example.com"
        );
        assert_eq!(
            store.get("prod").unwrap().as_deref(),
            Some("original-secret")
        );
    }

    #[test]
    fn changing_a_profile_url_requires_a_new_key_and_preserves_other_profiles() {
        for new_url in [
            "https://other.example.com",
            "http://signoz.example.com",
            "https://signoz.example.com/another-instance",
        ] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("config.toml");
            let store = MemoryStore::default();
            let mut config = ConfigFile::default();
            config
                .add_profile("prod", "https://signoz.example.com")
                .unwrap();
            config
                .add_profile("test", "https://test.example.com")
                .unwrap();
            config.use_profile("prod").unwrap();
            store.set("prod", "old-key").unwrap();
            store.set("test", "test-key").unwrap();

            assert!(config.update_profile("prod", new_url, &store).unwrap());
            config.save(&path).unwrap();
            let config = ConfigFile::load(&path).unwrap();
            assert_eq!(config.profiles["prod"].url, new_url);
            assert_eq!(config.current_profile.as_deref(), Some("prod"));
            assert_eq!(store.get("prod").unwrap(), None);
            assert_eq!(store.get("test").unwrap().as_deref(), Some("test-key"));
            let error = config
                .resolve_inputs(None, Some("prod"), None, None, &store)
                .unwrap_err();
            assert!(error.contains("auth login"));

            store.set("prod", "new-key").unwrap();
            let connection = config
                .resolve_inputs(None, Some("prod"), None, None, &store)
                .unwrap();
            assert_eq!(connection.origin.as_str(), new_url);
        }
    }

    #[test]
    fn an_equivalent_or_invalid_url_never_clears_the_key() {
        let store = MemoryStore::default();
        let mut config = ConfigFile::default();
        config
            .add_profile("prod", "https://signoz.example.com")
            .unwrap();
        store.set("prod", "old-key").unwrap();
        assert!(
            !config
                .update_profile("prod", "https://SIGNOZ.example.com:443/", &store)
                .unwrap()
        );
        assert_eq!(
            config
                .update_profile("prod", "file:///tmp/signoz", &store)
                .unwrap_err()
                .code(),
            ErrorCode::Validation
        );
        assert_eq!(config.profiles["prod"].url, "https://signoz.example.com");
        assert_eq!(store.get("prod").unwrap().as_deref(), Some("old-key"));
    }

    #[test]
    fn failure_to_clear_a_key_prevents_changing_its_destination() {
        struct UnavailableStore;
        impl CredentialStore for UnavailableStore {
            fn get(&self, _: &str) -> Result<Option<String>, String> {
                panic!("must not read keys")
            }
            fn set(&self, _: &str, _: &str) -> Result<(), String> {
                panic!("must not write keys")
            }
            fn delete(&self, _: &str) -> Result<(), String> {
                Err("keyring unavailable".into())
            }
        }
        let mut config = ConfigFile::default();
        config
            .add_profile("prod", "https://original.example.com")
            .unwrap();
        assert!(
            !config
                .update_profile("prod", "https://original.example.com/", &UnavailableStore)
                .unwrap()
        );
        let error = config
            .update_profile("prod", "https://new.example.com", &UnavailableStore)
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::Config);
        assert_eq!(config.profiles["prod"].url, "https://original.example.com");
        assert_eq!(
            config
                .update_profile("missing", "https://new.example.com", &UnavailableStore)
                .unwrap_err()
                .code(),
            ErrorCode::Config
        );
    }

    #[test]
    fn upsert_profile_adds_and_then_updates_a_validated_origin() {
        let mut config = ConfigFile::default();
        config
            .upsert_profile("prod", "https://first.signoz.example.com/")
            .unwrap();
        assert_eq!(
            config.profiles["prod"].url,
            "https://first.signoz.example.com"
        );

        config.profiles.get_mut("prod").unwrap().description = Some("Production".into());
        config
            .upsert_profile("prod", "https://second.signoz.example.com")
            .unwrap();
        assert_eq!(
            config.profiles["prod"].url,
            "https://second.signoz.example.com"
        );
        assert_eq!(
            config.profiles["prod"].description.as_deref(),
            Some("Production")
        );
    }

    #[test]
    fn environment_key_does_not_touch_the_keyring() {
        struct FailingStore;
        impl CredentialStore for FailingStore {
            fn get(&self, _: &str) -> Result<Option<String>, String> {
                Err("keyring unavailable".into())
            }
            fn set(&self, _: &str, _: &str) -> Result<(), String> {
                unreachable!()
            }
            fn delete(&self, _: &str) -> Result<(), String> {
                unreachable!()
            }
        }
        let mut config = ConfigFile::default();
        config
            .add_profile("ci", "https://signoz.example.com")
            .unwrap();
        let resolved = config
            .resolve(None, Some("ci"), Some("environment-secret"), &FailingStore)
            .unwrap();
        assert_eq!(resolved.profile.as_deref(), Some("ci"));
    }

    #[test]
    fn target_selection_needs_no_key_and_preserves_connection_precedence() {
        let mut config = ConfigFile::default();
        config
            .add_profile("selected", "https://selected.example.com")
            .unwrap();
        config
            .add_profile("current", "https://current.example.com")
            .unwrap();
        config.current_profile = Some("current".into());

        let explicit = config
            .resolve_target_inputs(
                Some("https://explicit.example.com"),
                Some("selected"),
                Some("https://environment.example.com"),
            )
            .unwrap();
        assert_eq!(explicit.origin.as_str(), "https://explicit.example.com");
        assert_eq!(explicit.profile, None);

        let selected = config
            .resolve_target_inputs(
                None,
                Some("selected"),
                Some("https://environment.example.com"),
            )
            .unwrap();
        assert_eq!(selected.origin.as_str(), "https://selected.example.com");
        assert_eq!(selected.profile.as_deref(), Some("selected"));

        let environment = config
            .resolve_target_inputs(None, None, Some("https://environment.example.com"))
            .unwrap();
        assert_eq!(
            environment.origin.as_str(),
            "https://environment.example.com"
        );
        assert_eq!(environment.profile, None);

        let current = config.resolve_target_inputs(None, None, None).unwrap();
        assert_eq!(current.origin.as_str(), "https://current.example.com");
        assert_eq!(current.profile.as_deref(), Some("current"));
    }

    #[test]
    fn credential_resolution_happens_after_target_selection() {
        let store = MemoryStore::default();
        let mut config = ConfigFile::default();
        config
            .add_profile("prod", "https://signoz.example.com")
            .unwrap();
        store.set("prod", "keyring-secret").unwrap();

        let target = config
            .resolve_target_inputs(None, Some("prod"), None)
            .unwrap();
        let resolved = config.resolve_credentials(target, None, &store).unwrap();
        assert_eq!(resolved.profile.as_deref(), Some("prod"));
        assert!(!format!("{:?}", resolved.credentials).contains("keyring-secret"));

        let target = config
            .resolve_target_inputs(Some("https://direct.example.com"), None, None)
            .unwrap();
        let error = config
            .resolve_credentials(target, None, &store)
            .unwrap_err();
        assert!(error.contains("SIGNOZ_API_KEY"));
    }

    #[test]
    fn explicit_profile_wins_over_environment_url() {
        let store = MemoryStore::default();
        let mut config = ConfigFile::default();
        config
            .add_profile("prod", "https://profile.signoz.example.com")
            .unwrap();
        let resolved = config
            .resolve_inputs(
                None,
                Some("prod"),
                Some("https://environment.signoz.example.com"),
                Some("environment-secret"),
                &store,
            )
            .unwrap();
        assert_eq!(
            resolved.origin.as_str(),
            "https://profile.signoz.example.com"
        );
        assert_eq!(resolved.profile.as_deref(), Some("prod"));
    }

    #[test]
    fn explicit_url_wins_over_profile_and_environment_url() {
        let store = MemoryStore::default();
        let mut config = ConfigFile::default();
        config
            .add_profile("prod", "https://profile.signoz.example.com")
            .unwrap();
        let resolved = config
            .resolve_inputs(
                Some("https://explicit.signoz.example.com"),
                Some("prod"),
                Some("https://environment.signoz.example.com"),
                Some("environment-secret"),
                &store,
            )
            .unwrap();
        assert_eq!(
            resolved.origin.as_str(),
            "https://explicit.signoz.example.com"
        );
        assert_eq!(resolved.profile, None);
    }

    #[test]
    fn file_store_keeps_api_keys_readable_only_by_their_owner() {
        let directory = tempfile::tempdir().unwrap();
        let store = FileStore::beside(&directory.path().join("config.toml")).unwrap();
        assert_eq!(store.get("prod").unwrap(), None);
        store.set("prod", "prod-key").unwrap();
        store.set("test", "test-key").unwrap();
        assert_eq!(store.get("prod").unwrap().as_deref(), Some("prod-key"));
        store.delete("prod").unwrap();
        assert_eq!(store.get("prod").unwrap(), None);
        assert_eq!(store.get("test").unwrap().as_deref(), Some("test-key"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(store.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn credential_store_settings_parse_and_default_to_the_keychain() {
        assert_eq!(parse_credential_store(None), Ok(None));
        assert_eq!(
            parse_credential_store(Some("security")),
            Ok(Some(CredentialBackend::Security))
        );
        assert_eq!(
            parse_credential_store(Some("FILE")),
            Ok(Some(CredentialBackend::File))
        );
        assert!(
            parse_credential_store(Some("vault"))
                .unwrap_err()
                .contains(CREDENTIAL_STORE_ENV)
        );
        assert_eq!(
            ConfigFile::default().credential_store.unwrap_or_default(),
            CredentialBackend::Keychain
        );
    }
    #[test]
    fn default_namespace_is_unchanged_and_custom_config_locations_are_stable() {
        let default = default_config_path().unwrap();
        let location = credential_namespace(&default).unwrap();
        assert_eq!(location.service, SERVICE);
        assert_eq!(location.file.file_name().unwrap(), "credentials.toml");
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("nested").join("one.toml");
        let before = credential_namespace(&first).unwrap();
        fs::create_dir(first.parent().unwrap()).unwrap();
        fs::write(&first, "").unwrap();
        let after = credential_namespace(&dir.path().join("nested/../nested/one.toml")).unwrap();
        let other = credential_namespace(&dir.path().join("nested/two.toml")).unwrap();
        assert_eq!(before.service, after.service);
        assert_eq!(before.file, after.file);
        assert_ne!(after.service, other.service);
        assert_ne!(after.file, other.file);
        assert_ne!(after.service, SERVICE);
    }

    #[cfg(unix)]
    #[test]
    fn security_cli_routes_each_config_and_account_to_its_own_item() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("security-fixture");
        fs::write(&program,r#"#!/usr/bin/env python3
import hashlib, json, pathlib, sys
args=sys.argv[1:]
if args == ['-i']:
    line = sys.stdin.buffer.read()
    assert len(line) < 4096 and line.count(b'\n') == 1
    args = line.decode('ascii').split()
    assert args[0] == 'add-generic-password' and '-U' in args and '-X' in args
service,account=(args[args.index(k)+1] for k in ['-s','-a'])
item=pathlib.Path(__file__).with_name(hashlib.sha256(json.dumps([service,account]).encode()).hexdigest())
if args[0]=='add-generic-password':
    if args[-1] == '-w':
        item.write_bytes(sys.stdin.buffer.readline().rstrip(b'\n')[:128])
    else:
        assert sys.argv[1:] == ['-i']
        item.write_bytes(bytes.fromhex(args[args.index('-X')+1]))
elif not item.exists(): sys.exit(44)
elif args[0]=='find-generic-password': print(item.read_text())
elif args[0]=='delete-generic-password': item.unlink()
else: sys.exit(1)
"#).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let left = SecurityCli {
            service: credential_namespace(&dir.path().join("one.toml"))
                .unwrap()
                .service,
            program: program.clone(),
        };
        let right = SecurityCli {
            service: credential_namespace(&dir.path().join("two.toml"))
                .unwrap()
                .service,
            program,
        };
        for account in ["same", "second-profile"] {
            let long = "test-key/+=".repeat(64);
            left.set(account, "first").unwrap();
            left.set(account, &long).unwrap();
            right.set(account, "private-two").unwrap();
            assert_eq!(left.get(account).unwrap(), Some(long));
            left.delete(account).unwrap();
            assert_eq!(left.get(account).unwrap(), None);
            assert_eq!(right.get(account).unwrap().as_deref(), Some("private-two"));
        }
        keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
        left.set("long", &"x".repeat(65536)).unwrap();
        assert_eq!(left.get("long").unwrap(), None);
        for invalid in ["invalid name", "bad\nname", "a -s other"] {
            assert!(left.set(invalid, "test").is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_credential_files_are_refused_for_reads_writes_and_logout() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let store = FileStore::beside(&dir.path().join("one.toml")).unwrap();
        let external = dir.path().join("outside");
        fs::write(&external, "prod='fixture'").unwrap();
        fs::set_permissions(&external, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&external, store.path()).unwrap();
        for kind in ["link", "permissions", "fifo"] {
            match kind {
                "permissions" => {
                    fs::remove_file(store.path()).unwrap();
                    fs::write(store.path(), "prod='fixture'").unwrap();
                    fs::set_permissions(store.path(), fs::Permissions::from_mode(0o644)).unwrap();
                }
                "fifo" => {
                    fs::remove_file(store.path()).unwrap();
                    assert!(
                        std::process::Command::new("mkfifo")
                            .arg(store.path())
                            .status()
                            .unwrap()
                            .success()
                    );
                }
                _ => (),
            }
            assert!(store.get("prod").is_err(), "{kind}");
            assert!(store.set("prod", "replacement").is_err(), "{kind}");
            assert!(store.delete("prod").is_err(), "{kind}");
        }
        assert_eq!(fs::read_to_string(external).unwrap(), "prod='fixture'");
    }
}
