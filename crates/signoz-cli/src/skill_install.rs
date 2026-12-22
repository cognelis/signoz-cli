use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use clap::ValueEnum;
use directories::BaseDirs;
use serde::Serialize;
use tempfile::NamedTempFile;

use crate::args::{SkillTarget, SkillTarget as Agent};

const SKILL: &[u8] = MARKDOWN.as_bytes();
pub(crate) const MARKDOWN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/signoz-cli/skills/signoz-cli/SKILL.md"
));
const OPENAI_METADATA: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/signoz-cli/skills/signoz-cli/agents/openai.yaml"
));

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallStatus {
    Installed,
    Updated,
    Unchanged,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    pub skill: &'static str,
    pub bundled_version: &'static str,
    pub installed_version: &'static str,
    pub agent: Agent,
    pub path: String,
    pub status: InstallStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct InstallTarget {
    agent: Agent,
    directory: PathBuf,
}

struct ManagedFile {
    relative_path: &'static str,
    contents: &'static [u8],
}

const CODEX_FILES: &[ManagedFile] = &[
    ManagedFile {
        relative_path: "SKILL.md",
        contents: SKILL,
    },
    ManagedFile {
        relative_path: "agents/openai.yaml",
        contents: OPENAI_METADATA,
    },
];
const CLAUDE_FILES: &[ManagedFile] = &[ManagedFile {
    relative_path: "SKILL.md",
    contents: SKILL,
}];

pub fn install(target: SkillTarget, dir: Option<&Path>) -> Result<Vec<InstallResult>, String> {
    install_targets(&environment_targets(target, dir)?)
}

pub fn status(target: SkillTarget, dir: Option<&Path>) -> Result<Vec<StatusResult>, String> {
    Ok(inspect_targets(&environment_targets(target, dir)?))
}

/// Include absent files and their parents so a report cannot prevent a later install.
pub(crate) fn conflicts_with_output(
    target: SkillTarget,
    dir: Option<&Path>,
    output: &Path,
) -> Result<bool, String> {
    Ok(environment_targets(target, dir)?.iter().any(|target| {
        target.agent.managed_files().iter().any(|file| {
            crate::config::paths_overlap(output, &target.directory.join(file.relative_path))
        })
    }))
}

pub fn targets() -> Result<Vec<serde_json::Value>, String> {
    SkillTarget::value_variants().iter().copied()
        .filter(|agent| !matches!(agent, Agent::All | Agent::Both))
        .map(|target| {
            let resolved = environment_targets(target, None)?;
            let directory = &resolved[0].directory;
            Ok(serde_json::json!({"target":target, "path":directory.parent().expect("Skill parent")}))
        }).collect()
}

fn inspect_targets(targets: &[InstallTarget]) -> Vec<StatusResult> {
    targets
        .iter()
        .map(|target| {
            let files: Vec<_> = target
                .agent
                .managed_files()
                .iter()
                .map(|file| (file.relative_path, file.contents))
                .collect();
            inspect_skill(target.agent, "signoz-cli", &target.directory, &files)
        })
        .collect()
}

fn environment_targets(
    target: SkillTarget,
    dir: Option<&Path>,
) -> Result<Vec<InstallTarget>, String> {
    if let Some(root) = dir {
        return Ok(vec![InstallTarget {
            agent: Agent::Custom,
            directory: root.join("signoz-cli"),
        }]);
    }
    let home = env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| BaseDirs::new().map(|directories| directories.home_dir().to_path_buf()));
    let claude_config = env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    resolve_targets(target, home.as_deref(), claude_config.as_deref())
}

fn resolve_targets(
    target: SkillTarget,
    home: Option<&Path>,
    claude_config: Option<&Path>,
) -> Result<Vec<InstallTarget>, String> {
    let home = home.filter(|path| !path.as_os_str().is_empty());
    let claude_config = claude_config.filter(|path| !path.as_os_str().is_empty());

    let agents: &[Agent] = match target {
        Agent::All | Agent::Both => &[Agent::Codex, Agent::Claude],
        _ => std::slice::from_ref(&target),
    };
    let mut targets = Vec::new();
    for &agent in agents {
        let root = match (agent, claude_config) {
            (Agent::Claude, Some(config)) => config.join("skills"),
            _ => home
                .ok_or("could not determine the home directory for Skill installation")?
                .join(agent.directory()),
        };
        let directory = root.join("signoz-cli");
        if targets
            .iter()
            .any(|other: &InstallTarget| other.directory == directory)
        {
            return Err(
                "Shared and Claude Skill directories conflict: different managed files".into(),
            );
        }
        targets.push(InstallTarget { agent, directory });
    }
    Ok(targets)
}

fn install_targets(targets: &[InstallTarget]) -> Result<Vec<InstallResult>, String> {
    for skill in inspect_targets(targets) {
        if let Some(relative) = skill.unreadable_files.first() {
            let path = Path::new(&skill.path).join(relative);
            return Err(format!(
                "failed to read managed Skill file {}",
                path.display()
            ));
        }
    }
    targets.iter().map(install_target).collect()
}

fn install_target(target: &InstallTarget) -> Result<InstallResult, String> {
    let managed_files = target.agent.managed_files();
    let skill_path = target.directory.join("SKILL.md");
    let skill_was_present = skill_path
        .try_exists()
        .map_err(|e| path_error("inspect", &skill_path, &e))?;
    let mut changes = Vec::new();

    for managed_file in managed_files {
        let path = target.directory.join(managed_file.relative_path);
        match read_managed(
            &target.directory,
            managed_file.relative_path,
            managed_file.contents.len(),
        ) {
            Ok(existing) if existing == managed_file.contents => {}
            Ok(_) => changes.push((path, managed_file.contents)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                changes.push((path, managed_file.contents));
            }
            Err(error) => return Err(path_error("read", &path, &error)),
        }
    }

    if changes.is_empty() {
        return Ok(InstallResult {
            bundled_version: env!("CARGO_PKG_VERSION"),
            installed_version: env!("CARGO_PKG_VERSION"),
            skill: "signoz-cli",
            agent: target.agent,
            path: target.directory.to_string_lossy().into_owned(),
            status: InstallStatus::Unchanged,
        });
    }

    for (path, contents) in changes {
        let parent = path.parent().ok_or_else(|| {
            format!(
                "managed Skill file has no parent directory: {}",
                path.display()
            )
        })?;
        fs::create_dir_all(parent)
            .map_err(|error| path_error("create directory for", &path, &error))?;
        atomic_write(&path, contents)?;
    }

    Ok(InstallResult {
        bundled_version: env!("CARGO_PKG_VERSION"),
        installed_version: env!("CARGO_PKG_VERSION"),
        skill: "signoz-cli",
        agent: target.agent,
        path: target.directory.to_string_lossy().into_owned(),
        status: if skill_was_present {
            InstallStatus::Updated
        } else {
            InstallStatus::Installed
        },
    })
}

/// Treat the selected agent's skills root as the base. Below it, only ordinary
/// directories and regular files are managed, including when repairing a partial install.
fn read_managed(directory: &Path, relative: &str, expected_len: usize) -> std::io::Result<Vec<u8>> {
    // Reject links before touching even a missing Skill beneath the selected root.
    for parent in directory.ancestors().skip(1).take(2) {
        if !parent.as_os_str().is_empty() && !fs::symlink_metadata(parent)?.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "unsafe Skill root",
            ));
        }
    }
    let mut path = directory.to_owned();
    for part in Path::new(relative).components() {
        if !fs::symlink_metadata(&path)?.file_type().is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "managed Skill parent is not a directory",
            ));
        }
        path.push(part);
    }
    if !fs::symlink_metadata(&path)?.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "managed Skill entry is not a regular file",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(expected_len as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| {
        format!(
            "managed Skill file has no parent directory: {}",
            path.display()
        )
    })?;
    let mut temporary = NamedTempFile::new_in(parent)
        .map_err(|error| path_error("create temporary file for", path, &error))?;
    temporary
        .write_all(contents)
        .map_err(|error| path_error("write", path, &error))?;
    temporary
        .flush()
        .map_err(|error| path_error("flush", path, &error))?;
    temporary
        .persist(path)
        .map_err(|error| path_error("persist", path, &error.error))?;
    Ok(())
}

fn path_error(action: &str, path: &Path, error: &std::io::Error) -> String {
    format!("failed to {action} {}: {error}", path.display())
}

impl Agent {
    fn managed_files(self) -> &'static [ManagedFile] {
        if self.shared() {
            CODEX_FILES
        } else {
            CLAUDE_FILES
        }
    }
}

pub(crate) fn bundled_skills() -> Vec<(&'static str, &'static str)> {
    vec![("signoz-cli", MARKDOWN)]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillStatus {
    Current,
    Different,
    Missing,
    Unreadable,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusResult {
    pub agent: Agent,
    pub skill: String,
    pub path: String,
    pub status: SkillStatus,
    pub bundled_version: &'static str,
    pub installed_version: Option<String>,
    pub changed_files: Vec<String>,
    pub missing_files: Vec<String>,
    pub unreadable_files: Vec<String>,
}

fn inspect_skill(
    agent: Agent,
    skill: &str,
    directory: &Path,
    files: &[(&str, &[u8])],
) -> StatusResult {
    let mut result = StatusResult {
        agent,
        skill: skill.into(),
        path: directory.to_string_lossy().into_owned(),
        status: SkillStatus::Current,
        bundled_version: env!("CARGO_PKG_VERSION"),
        installed_version: None,
        changed_files: Vec::new(),
        missing_files: Vec::new(),
        unreadable_files: Vec::new(),
    };
    for &(relative, expected) in files {
        let contents = read_managed(directory, relative, expected.len());
        match contents {
            Ok(bytes) => {
                if relative == "SKILL.md" {
                    result.installed_version =
                        crate::maintenance::skill_version(&String::from_utf8_lossy(&bytes))
                            .map(str::to_owned);
                }
                if bytes != expected {
                    result.changed_files.push(relative.into());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                result.missing_files.push(relative.into())
            }
            Err(_) => result.unreadable_files.push(relative.into()),
        }
    }
    result.status = if !result.unreadable_files.is_empty() {
        SkillStatus::Unreadable
    } else if result.missing_files.iter().any(|file| file == "SKILL.md") {
        SkillStatus::Missing
    } else if !result.changed_files.is_empty() || !result.missing_files.is_empty() {
        SkillStatus::Different
    } else {
        SkillStatus::Current
    };
    result
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use crate::args::SkillTarget;

    use super::{Agent, InstallStatus, install_targets, resolve_targets};

    #[test]
    fn all_resolves_codex_then_claude_under_home() {
        let home = Path::new("/home/tester");

        let targets = resolve_targets(SkillTarget::All, Some(home), None).unwrap();

        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].agent, Agent::Codex);
        assert_eq!(targets[0].directory, home.join(".agents/skills/signoz-cli"));
        assert_eq!(targets[1].agent, Agent::Claude);
        assert_eq!(targets[1].directory, home.join(".claude/skills/signoz-cli"));
    }

    #[test]
    fn claude_config_directory_works_without_home() {
        let config = Path::new("/custom/claude");

        let targets = resolve_targets(SkillTarget::Claude, None, Some(config)).unwrap();

        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].agent, Agent::Claude);
        assert_eq!(targets[0].directory, config.join("skills/signoz-cli"));
    }

    #[test]
    fn missing_required_home_errors_before_writing() {
        let claude_config = tempfile::tempdir().unwrap();

        let error = resolve_targets(SkillTarget::All, None, Some(claude_config.path()))
            .expect_err("Codex requires a home directory");

        assert!(
            error.contains("home directory"),
            "unexpected error: {error}"
        );
        assert!(!claude_config.path().join("skills").exists());
    }

    #[test]
    fn install_reports_installed_updated_then_unchanged() {
        let home = tempfile::tempdir().unwrap();
        let targets = resolve_targets(SkillTarget::Codex, Some(home.path()), None).unwrap();

        assert_eq!(
            install_targets(&targets).unwrap()[0].status,
            InstallStatus::Installed
        );
        fs::write(targets[0].directory.join("SKILL.md"), "stale").unwrap();
        assert_eq!(
            install_targets(&targets).unwrap()[0].status,
            InstallStatus::Updated
        );
        assert_eq!(
            install_targets(&targets).unwrap()[0].status,
            InstallStatus::Unchanged
        );
    }

    #[test]
    fn install_preserves_unmanaged_files() {
        let home = tempfile::tempdir().unwrap();
        let targets = resolve_targets(SkillTarget::Codex, Some(home.path()), None).unwrap();
        fs::create_dir_all(&targets[0].directory).unwrap();
        let notes = targets[0].directory.join("notes.txt");
        fs::write(&notes, "keep me").unwrap();

        install_targets(&targets).unwrap();

        assert_eq!(fs::read_to_string(notes).unwrap(), "keep me");
    }

    #[test]
    fn installs_skill_for_both_and_openai_metadata_only_for_codex() {
        let home = tempfile::tempdir().unwrap();
        let targets = resolve_targets(SkillTarget::All, Some(home.path()), None).unwrap();

        install_targets(&targets).unwrap();

        assert_eq!(
            fs::read(targets[0].directory.join("SKILL.md")).unwrap(),
            super::SKILL
        );
        assert_eq!(
            fs::read(targets[0].directory.join("agents/openai.yaml")).unwrap(),
            super::OPENAI_METADATA
        );
        assert_eq!(
            fs::read(targets[1].directory.join("SKILL.md")).unwrap(),
            super::SKILL
        );
        assert!(!targets[1].directory.join("agents/openai.yaml").exists());
    }

    #[test]
    fn results_serialize_as_expected_objects() {
        let home = tempfile::tempdir().unwrap();
        let targets = resolve_targets(SkillTarget::All, Some(home.path()), None).unwrap();

        let value = serde_json::to_value(install_targets(&targets).unwrap()).unwrap();

        assert_eq!(value[0]["agent"], "codex");
        assert_eq!(value[0]["path"].as_str(), targets[0].directory.to_str());
        assert_eq!(value[0]["status"], "installed");
        assert_eq!(value[1]["agent"], "claude");
        assert_eq!(value[1]["path"].as_str(), targets[1].directory.to_str());
        assert_eq!(value[1]["status"], "installed");
        for row in value.as_array().unwrap() {
            assert_eq!(row["skill"], "signoz-cli");
            assert_eq!(row["bundledVersion"], env!("CARGO_PKG_VERSION"));
            assert_eq!(row["installedVersion"], row["bundledVersion"]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn result_path_serializes_when_target_path_is_not_utf8() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};

        let root = tempfile::tempdir().unwrap();
        let home = root
            .path()
            .join(OsString::from_vec(vec![b'h', b'o', b'm', b'e', 0xff]));
        let targets = resolve_targets(SkillTarget::Codex, Some(&home), None).unwrap();

        #[cfg(not(target_os = "macos"))]
        let results = install_targets(&targets).unwrap();

        // macOS rejects invalid UTF-8 in filesystem operations, so install into
        // the valid temporary root before exercising the resolved report path.
        #[cfg(target_os = "macos")]
        let results = {
            use std::path::PathBuf;

            trait ReportPathForTest {
                fn from_directory(directory: &Path) -> Self;
            }

            impl ReportPathForTest for PathBuf {
                fn from_directory(directory: &Path) -> Self {
                    directory.to_path_buf()
                }
            }

            impl ReportPathForTest for String {
                fn from_directory(directory: &Path) -> Self {
                    directory.to_string_lossy().into_owned()
                }
            }

            let install_targets_resolved =
                resolve_targets(SkillTarget::Codex, Some(root.path()), None).unwrap();
            let mut results = install_targets(&install_targets_resolved).unwrap();
            results[0].path = ReportPathForTest::from_directory(&targets[0].directory);
            results
        };

        let value = serde_json::to_value(&results)
            .expect("reported paths use a guaranteed UTF-8 representation");

        assert!(value[0]["path"].is_string());
        assert_eq!(
            value[0]["path"].as_str(),
            Some(targets[0].directory.to_string_lossy().as_ref())
        );
    }
}
